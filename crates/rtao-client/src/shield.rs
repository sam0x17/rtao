// Derived from RaoFoundation/subtensor sdk/python/bittensor/executor.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/executor.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/_substrate.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
//! Paired-nonce MEV shield submission and bounded inner-receipt resolution.

mod payer;

use crate::{
    BlockRef, CallBytes, Client, ClientError, ExtrinsicReport, Mortality, Period, PoolRejection,
    SubmitFailure, SubmitOptions, ViewExt, Wait,
    submit::{
        OperationLimit, SubmissionAttempt, SubmissionLimits, submission_attempt_error, unknown_fate,
    },
};
use rtao_core::CoreError;
use rtao_primitives::{AccountId, Balance, CryptoType, H256, Tao, TaoBalance};
use rtao_runtime::models::ProxyType;
use rtao_signer::{SignPurpose, Signer};
use serde_json::json;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

/// The announced key can only land in the block immediately before expiry.
/// Earlier pallets have no advertised window.
struct ShieldKey {
    bytes: Vec<u8>,
    expires_at: Option<u32>,
}

impl ShieldKey {
    async fn check_before_broadcast(&self, chain: &Client) -> Result<(), ClientError> {
        use rtao_runtime::storage::{mev_shield as shield, system};
        let Some(expiry) = self.expires_at else {
            return Ok(());
        };
        let runtime = chain.runtime_for(None).await?;
        let (height, next, next_expiry, pending, pending_expiry) = chain
            .fetch_latest(
                &runtime,
                (
                    system::NUMBER.at(()),
                    shield::NEXT_KEY.at(()),
                    shield::NEXT_KEY_EXPIRES_AT.at(()),
                    shield::PENDING_KEY.at(()),
                    shield::PENDING_KEY_EXPIRES_AT.at(()),
                ),
            )
            .await?;
        let slot = match expiry.checked_sub(height) {
            Some(3) => (next, next_expiry),
            Some(2) => (pending, pending_expiry),
            _ => (None, None),
        };
        if slot.0.as_ref() != Some(&self.bytes) || slot.1 != self.expires_at {
            return Err(ClientError::Protocol(
                "Shield key window closed or announcement changed during signing".into(),
            ));
        }
        Ok(())
    }
}

/// Bytes ML-KEM-768 sealing adds to a signed inner transaction.
#[doc(alias = "bittensor._transport.extrinsics.SHIELD_ENCRYPTION_OVERHEAD")]
pub const SHIELD_ENCRYPTION_OVERHEAD: usize = 16 + 2 + 1088 + 24 + 16;

/// The real account and optional forced permission of a proxied Shield carrier.
#[derive(Clone, Debug)]
pub struct ShieldCarrierProxy {
    /// The real account in the outer `Proxy.proxy` call.
    pub real: AccountId,
    /// The proxy type required by that outer call, when explicitly selected.
    pub force_proxy_type: Option<ProxyType>,
}

/// Ciphertext size for a signed inner transaction of `extrinsic_size` bytes.
#[doc(alias = "bittensor._transport.extrinsics.shielded_ciphertext_size")]
pub fn shielded_ciphertext_size(extrinsic_size: usize) -> Result<usize, ClientError> {
    let maximum = rtao_catalog::py::MAX_SHIELDED_CIPHERTEXT_BYTES;
    let size = extrinsic_size.saturating_add(SHIELD_ENCRYPTION_OVERHEAD);
    if u64::try_from(size).map_or(true, |size| size > maximum) {
        return Err(ClientError::ShieldCarrierTooLarge);
    }
    Ok(size)
}

// Price and check the same SCALE envelope, including compact length and nonce.
// The placeholder has the signing scheme's full signature or authority proof length.
fn carrier_size(
    runtime: &crate::RuntimeHandle,
    call: &CallBytes,
    account: AccountId,
    placeholder: &[u8],
    version: u8,
    params: &rtao_core::extrinsic::TxParams,
) -> Result<usize, ClientError> {
    let (inner, _) = runtime
        .core()
        .encode_signed_extrinsic(call.as_bytes(), account.0, placeholder, version, params)
        .map_err(CoreError::from)?;
    shielded_ciphertext_size(inner.len())
}

/// The only mortal periods accepted by the runtime's shield mortality check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShieldPeriod {
    /// Four blocks; permits at most one block of finality lag.
    P4,
    /// Eight blocks; permits at most five blocks of finality lag.
    #[default]
    P8,
}
impl ShieldPeriod {
    /// Exact era period in blocks.
    pub const fn get(self) -> u64 {
        match self {
            Self::P4 => 4,
            Self::P8 => 8,
        }
    }
}
impl TryFrom<u64> for ShieldPeriod {
    type Error = ClientError;
    fn try_from(period: u64) -> Result<Self, Self::Error> {
        match period {
            4 => Ok(Self::P4),
            8 => Ok(Self::P8),
            _ => Err(ClientError::Protocol(
                "shield period must be exactly 4 or 8 blocks".into(),
            )),
        }
    }
}

/// Runtime-bounded encrypted carrier payload, validated before carrier signing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShieldCiphertext(Vec<u8>);
impl ShieldCiphertext {
    /// Reject a payload above the extracted Python/runtime ciphertext bound.
    pub fn new(bytes: Vec<u8>) -> Result<Self, ClientError> {
        let length = u64::try_from(bytes.len())
            .map_err(|_| ClientError::Protocol("shield ciphertext length overflows u64".into()))?;
        if length > rtao_catalog::py::MAX_SHIELDED_CIPHERTEXT_BYTES {
            return Err(ClientError::Protocol(format!(
                "shield ciphertext has {length} bytes; maximum is {}",
                rtao_catalog::py::MAX_SHIELDED_CIPHERTEXT_BYTES
            )));
        }
        Ok(Self(bytes))
    }
    /// Encrypt signed inner bytes with the core's key-hash-prefixed envelope.
    pub async fn seal(next_key: &[u8], inner: &[u8]) -> Result<Self, ClientError> {
        let next_key = next_key.to_vec();
        let inner = inner.to_vec();
        let sealed = rtao_core::offload(move || rtao_core::mlkem::seal(&next_key, &inner, true))
            .await
            .map_err(|error| {
                ClientError::Protocol(format!("shield encryption task failed: {error}"))
            })?
            .map_err(CoreError::from)?;
        Self::new(sealed)
    }
    /// Borrow the validated ciphertext.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
    /// Consume the validated ciphertext for metadata-directed composition.
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// Exact identities of the transmitted carrier and encrypted inner extrinsic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShieldReport {
    /// Identity of the only extrinsic transmitted to the author RPC.
    pub carrier_hash: H256,
    /// Identity scanned for after carrier inclusion.
    pub inner_hash: H256,
    /// Both transactions' fees when this client resolved the inner receipt
    /// (Python v488 `shield_carrier_fee_rao`/`shield_inner_fee_rao`); `None`
    /// for a receipt recovered from the journal.
    pub fees: Option<ShieldFees>,
}

/// The fees of a resolved Shield pair: the report's own `fee` is their sum
/// when both are known (Python v488 `_resolve_shielded_inner`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShieldFees {
    /// The carrier's event-derived fee.
    pub carrier: Option<TaoBalance>,
    /// The inner extrinsic's event-derived fee; zero when it expired unincluded.
    pub inner: Option<TaoBalance>,
}

/// Shield preparation, admission and receipt-wait options.
#[derive(Clone, Debug)]
pub struct ShieldOptions {
    /// Restricted era shared by both signed extrinsics.
    pub period: ShieldPeriod,
    /// Return after carrier pool acceptance or resolved inner inclusion/finality.
    pub wait: Wait,
    /// Optional maximum inner-call fee, enforced before either signature.
    pub max_fee: Option<Balance<Tao>>,
    /// How long to wait for finality to leave room in the era before anchoring.
    ///
    /// The era is anchored at the finalized head. Fast development chains
    /// finalize in bursts, so a lag that would leave too little of the era for
    /// inclusion usually clears within a few seconds; a stalled or distant
    /// finality still refuses.
    pub finality_wait: Duration,
    /// Re-seals after a carrier whose decrypted inner was proven never included.
    ///
    /// The inner is proven absent through its finalized era expiry, so it never
    /// executed. Each retry costs one more carrier fee and must fit the
    /// original deadlines. If admission has already closed when absence is
    /// proven, the paid carrier's receipt is returned without another attempt.
    pub dropped_inner_retries: u32,
    /// Re-seals after a carrier lost its nonce to another transaction.
    ///
    /// A retry needs proof that the carrier was never included: the author
    /// refused it as stale or outbid, or the pool marked it invalid or usurped
    /// while the account nonce moved past it and finalized history then passed
    /// its era without it. Each retry waits one block, doubling to eight, and
    /// re-seals with a fresh key, anchor and nonce pair within this
    /// invocation's deadlines. A journaled submission counts these re-seals
    /// in its persisted pair budget and re-seals only after a finalized
    /// absence certificate past the era, reconciling again after a block
    /// backoff at most this many times while finality catches up.
    pub nonce_conflict_retries: u32,
    /// Shared deadlines, reconciliation and metadata-signing display settings.
    ///
    /// Its mortality, nonce and wait are replaced by the shield's paired nonces,
    /// restricted period and `wait` above.
    pub submit: SubmitOptions,
}
impl Default for ShieldOptions {
    fn default() -> Self {
        Self {
            period: ShieldPeriod::P8,
            wait: Wait::Inclusion,
            max_fee: None,
            finality_wait: SHIELD_FINALITY_WAIT,
            dropped_inner_retries: SHIELD_DROPPED_INNER_RETRIES,
            nonce_conflict_retries: SHIELD_NONCE_CONFLICT_RETRIES,
            submit: SubmitOptions::default(),
        }
    }
}

/// Default re-seals after a carrier whose decrypted inner was proven never included.
pub const SHIELD_DROPPED_INNER_RETRIES: u32 = 3;
/// Default re-seals after a carrier proven to have lost its nonce, never included.
pub const SHIELD_NONCE_CONFLICT_RETRIES: u32 = 10;

/// How a carrier failure may show that its nonce was taken.
#[derive(Clone, Copy)]
enum NonceConflict {
    /// The author refused the bytes, so they never entered any pool.
    Refused,
    /// The pool accepted and then discarded the carrier, which may have been
    /// gossiped; absence must be proven before re-sealing.
    Pooled,
}

fn nonce_conflict(error: &SubmitFailure, refused: bool) -> Option<NonceConflict> {
    let SubmitFailure::Pool(rejection) = error else {
        return None;
    };
    match rejection {
        PoolRejection::Stale | PoolRejection::PriorityTooLow if refused => {
            Some(NonceConflict::Refused)
        }
        PoolRejection::Watch(_)
            if !refused && matches!(rejection.name(), Some("Invalid" | "Usurped")) =>
        {
            Some(NonceConflict::Pooled)
        }
        _ => None,
    }
}

const DROPPED_INNER: &str =
    "the MEV shield accepted the encrypted submission, but the decrypted extrinsic (";

/// Whether a shielded report is an included carrier whose inner is proven
/// absent through finalized era expiry, so the call never executed.
fn inner_proven_dropped(report: &ExtrinsicReport) -> bool {
    !report.success
        && report.error.is_none()
        && report
            .shield
            .as_ref()
            .is_some_and(|shield| shield.carrier_hash == report.hash)
        && report.message.starts_with(DROPPED_INNER)
}

/// Default wait for finality to come within a shield era before refusing.
pub const SHIELD_FINALITY_WAIT: Duration = Duration::from_secs(60);
/// Interval between finality-lag checks while waiting for an era anchor.
const SHIELD_FINALITY_POLL: Duration = Duration::from_millis(100);

enum CarrierConflict {
    /// Proven never included; a fresh pair may be sealed.
    Reseal,
    /// Found in finalized history after all.
    Included(Box<ExtrinsicReport>),
    /// No proof; the original failure stands.
    Unproven,
}

struct ShieldReceiptWindow {
    finalized_anchor: u64,
    expiry: u64,
    period: ShieldPeriod,
}

/// Reconciled logical readiness before resolving a private shield signer.
/// Neither variant is a reusable author-I/O permit.
pub enum JournalShieldReadiness {
    /// Fresh preparation is permitted while this account/operation owner lives.
    Ready(crate::journal::JournalPreparation),
    /// An exact historical finalized inner effect already resolves the operation.
    Finalized(Box<ExtrinsicReport>),
}

fn recovered_call_result(
    binding: &crate::journal::JournalBinding,
    call: &CallBytes,
    report: Box<ExtrinsicReport>,
) -> Result<ExtrinsicReport, SubmitFailure> {
    if let Err(cause) = binding.check_recovered_call(&report, call) {
        return Err(SubmitFailure::RecoveryContext {
            receipt: report,
            cause,
        });
    }
    Ok(*report)
}

impl Client {
    /// Quote the carrier for `call` without signing or disclosing it.
    ///
    /// The inner transaction is sized as it would be signed: a zero
    /// signature in the complete envelope at the next nonce plus one, with a
    /// mortal era of `period` blocks (exactly 4 or 8); the carrier holds a zero
    /// ciphertext of that size plus [`SHIELD_ENCRYPTION_OVERHEAD`] and is priced at the next
    /// nonce with the same era. A call whose encrypted size would exceed the
    /// runtime's ciphertext bound is refused, as its submission would be.
    #[doc(alias = "bittensor.executor.estimate_shielded_carrier_fee")]
    pub async fn estimate_shielded_carrier_fee(
        &self,
        payer: AccountId,
        call: CallBytes,
        period: u64,
    ) -> Result<Balance<Tao>, ClientError> {
        self.estimate_shielded_carrier_fee_as(
            payer,
            crate::ProbeSigner::Classical(CryptoType::Sr25519),
            call,
            period,
        )
        .await
    }

    /// [`Self::estimate_shielded_carrier_fee`] for a payer of any signing
    /// scheme: both the inner transaction (inside the ciphertext) and the
    /// carrier carry a placeholder signature or proof of its length (D-149).
    pub async fn estimate_shielded_carrier_fee_as(
        &self,
        payer: AccountId,
        signer: crate::ProbeSigner<'_>,
        call: CallBytes,
        period: u64,
    ) -> Result<Balance<Tao>, ClientError> {
        self.quote_shielded_carrier_fee(payer, signer, call, period, None)
            .await
    }

    /// Quote `Proxy.proxy(real, submit_encrypted)` with the delegate's signing
    /// envelope. The caller supplies the already composed inner call and the
    /// delegate's public signing identity.
    pub async fn estimate_proxied_shielded_carrier_fee(
        &self,
        delegate: AccountId,
        signer: crate::ProbeSigner<'_>,
        call: CallBytes,
        period: u64,
        proxy: ShieldCarrierProxy,
    ) -> Result<Balance<Tao>, ClientError> {
        self.quote_shielded_carrier_fee(delegate, signer, call, period, Some(proxy))
            .await
    }

    async fn quote_shielded_carrier_fee(
        &self,
        payer: AccountId,
        signer: crate::ProbeSigner<'_>,
        call: CallBytes,
        period: u64,
        proxy: Option<ShieldCarrierProxy>,
    ) -> Result<Balance<Tao>, ClientError> {
        let period = ShieldPeriod::try_from(period)?.get();
        self.ensure_signing().await?;
        let runtime = self.refresh_runtime().await?;
        call.ensure_runtime(&runtime).map_err(ClientError::from)?;
        let nonce = self.nonces().reported(&payer).await?;
        let inner_nonce = nonce
            .checked_add(1)
            .ok_or_else(|| ClientError::Protocol("account nonce overflow".into()))?;
        let genesis = self.genesis().0;
        let params = |nonce| rtao_core::extrinsic::TxParams {
            // Only the encoded length matters for the quote: a mortal era is
            // always two bytes, whatever its phase.
            era: rtao_core::codec::Value::record(vec![
                (
                    "period".into(),
                    rtao_core::codec::Value::Uint(period.into()),
                ),
                ("current".into(), rtao_core::codec::Value::Uint(0)),
            ]),
            nonce,
            tip: 0,
            tip_asset_id: None,
            genesis_hash: genesis,
            era_block_hash: genesis,
            metadata_hash: None,
        };
        let (placeholder, version) = signer.placeholder(payer);
        let size = carrier_size(
            &runtime,
            &call,
            payer,
            &placeholder,
            version,
            &params(inner_nonce),
        )?;
        let carrier =
            crate::compose::shield_carrier(&runtime, ShieldCiphertext::new(vec![0; size])?, proxy)?;
        let (outer, _) = runtime
            .core()
            .encode_signed_extrinsic(
                carrier.as_bytes(),
                payer.0,
                &placeholder,
                version,
                &params(nonce),
            )
            .map_err(CoreError::from)?;
        let request = rtao_core::ops::fee::request(&outer, None).map_err(CoreError::from)?;
        let response: serde_json::Value = self
            .submit_client()
            .await?
            .request(request.method, request.params)
            .await?;
        let fee = rtao_core::ops::fee::decode(runtime.core(), &response)
            .map_err(CoreError::from)
            .map_err(ClientError::from)?;
        Ok(Balance::from_rao(fee.partial_fee))
    }

    /// Sign and seal an inner call, then transmit only its signed carrier.
    ///
    /// The carrier uses nonce n and the inner n+1. Both share one finalized era
    /// anchor. Shielded carriers are never retried after rejection or unknown
    /// fate, except after proven non-inclusion of a carrier that lost its
    /// nonce to another transaction, up to
    /// [`ShieldOptions::nonce_conflict_retries`] times. When the carrier was
    /// included but the decrypted inner is proven absent through its finalized
    /// era expiry, the call never executed, so it is re-sealed with a fresh key
    /// and nonce pair, up to [`ShieldOptions::dropped_inner_retries`] more
    /// times. On fast development chains the per-block key rotation leaves a
    /// carrier well under a second to land.
    pub async fn submit_shielded(
        &self,
        call: CallBytes,
        signer: &dyn Signer,
        opts: &ShieldOptions,
    ) -> Result<ExtrinsicReport, SubmitFailure> {
        let limits = SubmissionLimits::new(&opts.submit)?;
        if opts.submit.journal.is_some() {
            match self
                .prepare_journal_shield_with_limits(opts, limits)
                .await?
            {
                JournalShieldReadiness::Finalized(report) => {
                    let verify = || {
                        let binding = opts
                            .submit
                            .journal
                            .as_ref()
                            .ok_or(crate::journal::JournalError::Identity)?;
                        if binding.record()?.intent.account != signer.account() {
                            return Err(crate::journal::JournalError::RecoveryContext(
                                crate::journal::RecoveryContextError::AccountMismatch,
                            ));
                        }
                        binding.check_recovered_call(&report, &call)
                    };
                    if let Err(cause) = verify() {
                        return Err(SubmitFailure::RecoveryContext {
                            receipt: report,
                            cause,
                        });
                    }
                    return Ok(*report);
                }
                JournalShieldReadiness::Ready(owner) => {
                    return Box::pin(
                        self.submit_journal_shield_owned(call, signer, opts, owner, limits),
                    )
                    .await;
                }
            }
        }
        let mut retries = opts.dropped_inner_retries;
        let mut conflicts = 0;
        loop {
            let report = loop {
                let proven = AtomicBool::new(false);
                let watch = (conflicts < opts.nonce_conflict_retries).then_some(&proven);
                // Keep the signing/recovery state machine out of every caller's
                // future frame. This remains one owned, cancellable operation.
                match Box::pin(self.submit_shielded_attempt(
                    call.clone(),
                    signer,
                    opts,
                    limits,
                    watch,
                ))
                .await
                {
                    Ok(report) => break report,
                    Err(error) if proven.load(Ordering::Acquire) => {
                        let block = limits.admission.run(self, self.block_time()).await?;
                        let delay = crate::nonce::block_backoff(block, conflicts);
                        conflicts += 1;
                        tracing::warn!(
                            %error,
                            attempt = conflicts,
                            ?delay,
                            "shield carrier lost its nonce to another transaction and was \
                             proven never included; re-sealing with a fresh nonce pair"
                        );
                        limits
                            .admission
                            .run(self, async {
                                tokio::time::sleep(delay).await;
                                Ok::<(), ClientError>(())
                            })
                            .await?;
                    }
                    Err(error) => return Err(error),
                }
            };
            // Acknowledgment released admission for the receipt scan, but
            // a fresh carrier would require admission again.
            if retries == 0
                || !inner_proven_dropped(&report)
                || limits.admission.check(self).is_err()
            {
                return Ok(report);
            }
            retries -= 1;
            tracing::warn!(
                carrier = %crate::hash_hex(report.hash),
                "shielded inner extrinsic was dropped before its era expired; re-sealing"
            );
        }
    }

    /// Reconcile a journaled shield operation before a caller unlocks its signer.
    /// Holds actual account/operation ownership for preparation, or returns the
    /// exact historical effect.
    pub async fn prepare_journal_shield(
        &self,
        opts: &ShieldOptions,
    ) -> Result<JournalShieldReadiness, SubmitFailure> {
        Box::pin(
            self.prepare_journal_shield_with_limits(opts, SubmissionLimits::new(&opts.submit)?),
        )
        .await
    }
    async fn prepare_journal_shield_with_limits(
        &self,
        opts: &ShieldOptions,
        limits: SubmissionLimits,
    ) -> Result<JournalShieldReadiness, SubmitFailure> {
        if opts.wait != Wait::Finalization {
            return Err(ClientError::Journal(crate::journal::JournalError::Blocked(
                "durable shield requires finalized inner wait".into(),
            ))
            .into());
        }
        let binding = opts
            .submit
            .journal
            .as_ref()
            .ok_or_else(|| ClientError::Journal(crate::journal::JournalError::Identity))?;
        let owner = binding.reserve().map_err(ClientError::Journal)?;
        let scoped = owner.binding();
        let record = scoped.record().map_err(ClientError::Journal)?;
        if record.intent.genesis != self.genesis() {
            return Err(ClientError::Journal(crate::journal::JournalError::Identity).into());
        }
        limits.full.run(self, self.native_author_session()).await?;
        if let Some(pair) = record.shield_pairs.iter().rev().find(|p| {
            matches!(
                p.phase,
                crate::journal::PairPhase::DispatchAuthorized { .. }
            )
        }) {
            let inner = record
                .attempt(pair.inner)
                .map_err(ClientError::Journal)?
                .hash;
            let carrier = record
                .attempt(
                    pair.carrier
                        .ok_or(ClientError::Journal(crate::journal::JournalError::Identity))?,
                )
                .map_err(ClientError::Journal)?
                .hash;
            let pending = |reason| SubmitFailure::PendingShield {
                operation: binding.id().to_owned(),
                pair: pair.id,
                carrier_hash: carrier,
                inner_hash: inner,
                reason,
            };
            match limits
                .full
                .run(
                    self,
                    Box::pin(async {
                        scoped
                            .recover(self, 128)
                            .await
                            .map_err(ClientError::Journal)
                    }),
                )
                .await
            {
                Ok(crate::journal::RecoveryStatus::Finalized(report)) => {
                    return Ok(JournalShieldReadiness::Finalized(report));
                }
                Ok(crate::journal::RecoveryStatus::Rebuildable) => {}
                Ok(crate::journal::RecoveryStatus::Unresolved(reason)) => {
                    return Err(pending(reason));
                }
                Err(_) => {
                    return Err(pending(
                        crate::journal::RecoveryReason::FinalizedUnavailable,
                    ));
                }
            }
        }
        limits.admission.check(self)?;
        let policy = scoped
            .shield_policy(
                opts.period.get(),
                opts.dropped_inner_retries,
                opts.nonce_conflict_retries,
                opts.max_fee.map(|f| f.rao()),
            )
            .map_err(ClientError::Journal)?;
        let preparation = scoped.claim_shield(policy).map_err(ClientError::Journal)?;
        limits
            .admission
            .run(self, async {
                scoped
                    .qualify_shield_head(self)
                    .await
                    .map_err(ClientError::Journal)
            })
            .await?;
        limits.admission.run(self, self.ensure_signing()).await?;
        drop(preparation);
        Ok(JournalShieldReadiness::Ready(owner))
    }
    async fn submit_journal_shield_owned(
        &self,
        call: CallBytes,
        signer: &dyn Signer,
        opts: &ShieldOptions,
        owner: crate::journal::JournalPreparation,
        limits: SubmissionLimits,
    ) -> Result<ExtrinsicReport, SubmitFailure> {
        let mut scoped = opts.clone();
        scoped.submit.journal = Some(owner.binding());
        let mut last = None;
        let mut waits = 0;
        // This invocation cannot renew the persisted pair limit or either
        // original deadline, even when a typed negative result permits reseal.
        // A pair that is not yet provable, such as a carrier that lost its
        // nonce, is reconciled again after a block backoff, at most
        // `nonce_conflict_retries` times, before it is reported as pending.
        let pairs = opts
            .dropped_inner_retries
            .saturating_add(opts.nonce_conflict_retries);
        for _ in 0..=pairs {
            // Bound the parent future and debug-build polling stack across this
            // large signing/RPC state machine. This does not spawn or detach it.
            let result =
                Box::pin(self.submit_shielded_attempt(call.clone(), signer, &scoped, limits, None))
                    .await;
            let Err(error @ SubmitFailure::PendingShield { .. }) = result else {
                return result;
            };
            let SubmitFailure::PendingShield {
                operation,
                pair,
                carrier_hash,
                inner_hash,
                ..
            } = &error
            else {
                return Err(error);
            };
            let (operation, pair) = (operation.clone(), *pair);
            let (carrier_hash, inner_hash) = (*carrier_hash, *inner_hash);
            let pending = |reason| SubmitFailure::PendingShield {
                operation: operation.clone(),
                pair,
                carrier_hash,
                inner_hash,
                reason,
            };
            let binding = scoped
                .submit
                .journal
                .as_ref()
                .ok_or(ClientError::Journal(crate::journal::JournalError::Identity))?;
            loop {
                match limits
                    .full
                    .run(
                        self,
                        Box::pin(async {
                            binding
                                .recover(self, 128)
                                .await
                                .map_err(ClientError::Journal)
                        }),
                    )
                    .await
                {
                    Ok(crate::journal::RecoveryStatus::Finalized(report)) => {
                        return recovered_call_result(binding, &call, report);
                    }
                    Ok(crate::journal::RecoveryStatus::Rebuildable) => {
                        last = Some(error);
                        break;
                    }
                    Ok(crate::journal::RecoveryStatus::Unresolved(
                        reason @ crate::journal::RecoveryReason::AwaitingFinality { .. },
                    )) if waits < opts.nonce_conflict_retries => {
                        // The pair is authorized and may still execute: a
                        // failed block-time read keeps its pending identity.
                        let block = limits.full.run(self, self.block_time()).await;
                        let Ok(block) = block else {
                            return Err(pending(reason));
                        };
                        let delay = crate::nonce::block_backoff(block, waits);
                        waits += 1;
                        tracing::info!(
                            operation = %operation,
                            pair,
                            attempt = waits,
                            ?delay,
                            "journaled shield pair awaits finalized expiry; reconciling again"
                        );
                        let slept = limits
                            .full
                            .run(self, async {
                                tokio::time::sleep(delay).await;
                                Ok::<(), ClientError>(())
                            })
                            .await;
                        if slept.is_err() {
                            return Err(pending(reason));
                        }
                    }
                    Ok(crate::journal::RecoveryStatus::Unresolved(reason)) => {
                        return Err(pending(reason));
                    }
                    Err(_) => {
                        return Err(pending(
                            crate::journal::RecoveryReason::FinalizedUnavailable,
                        ));
                    }
                }
            }
            tracing::warn!(
                operation = %operation,
                pair,
                "journaled shield pair proven never executed; a new pair may follow \
                 within the persisted pair budget"
            );
        }
        Err(last.unwrap_or_else(|| {
            ClientError::Journal(crate::journal::JournalError::Blocked(
                "shield invocation exhausted its original attempt budget".into(),
            ))
            .into()
        }))
    }

    #[cfg(test)]
    async fn submit_shielded_once(
        &self,
        call: CallBytes,
        signer: &dyn Signer,
        opts: &ShieldOptions,
    ) -> Result<ExtrinsicReport, SubmitFailure> {
        Box::pin(self.submit_shielded_attempt(
            call,
            signer,
            opts,
            SubmissionLimits::new(&opts.submit)?,
            None,
        ))
        .await
    }
    /// One sealed pair. With `conflict`, a carrier failure that is proven to
    /// have lost its nonce and never been included sets it before returning.
    async fn submit_shielded_attempt(
        &self,
        call: CallBytes,
        signer: &dyn Signer,
        opts: &ShieldOptions,
        limits: SubmissionLimits,
        conflict: Option<&AtomicBool>,
    ) -> Result<ExtrinsicReport, SubmitFailure> {
        // Durable submissions stay fail-closed with their own recovery.
        let conflict = conflict.filter(|_| opts.submit.journal.is_none());
        let mut submit = opts.submit.clone();
        submit.mortality = Mortality::Mortal(Period::new(opts.period.get()));
        // Resolve the carrier on inclusion; finality is verified for the inner
        // against the canonical chain, including a reorg during the wait.
        submit.wait = if opts.wait == Wait::Pool {
            Wait::Pool
        } else {
            Wait::Inclusion
        };
        let attempted_hash = SubmissionAttempt::default();
        let authorization = std::sync::OnceLock::<(u64, H256, H256)>::new();
        // Keep the signing and recovery state off the polling stack of the
        // deadline wrapper, especially when journal reads nest inside it.
        let operation = Box::pin(async {
            let account = signer.account();
            let crypto_type = signer.crypto_type();
            let mut durable: Option<(
                crate::journal::ShieldPreparation,
                crate::journal::QualifiedShieldRuntime,
            )> = if let Some(binding) = &opts.submit.journal {
                if opts.wait != Wait::Finalization {
                    return Err(ClientError::Journal(crate::journal::JournalError::Blocked(
                        "durable shield requires finalized inner wait".into(),
                    ))
                    .into());
                }
                if binding
                    .record()
                    .map_err(ClientError::Journal)?
                    .intent
                    .account
                    != account
                {
                    return Err(ClientError::Journal(crate::journal::JournalError::Identity).into());
                }
                limits
                    .admission
                    .run(self, self.native_author_session())
                    .await?;
                let policy = binding
                    .shield_policy(
                        opts.period.get(),
                        opts.dropped_inner_retries,
                        opts.nonce_conflict_retries,
                        opts.max_fee.map(|fee| fee.rao()),
                    )
                    .map_err(ClientError::Journal)?;
                let retained = binding.record().map_err(ClientError::Journal)?;
                if let Some(pair) = retained.shield_pairs.iter().rev().find(|p| {
                    matches!(
                        p.phase,
                        crate::journal::PairPhase::DispatchAuthorized { .. }
                    )
                }) {
                    let inner = retained
                        .attempt(pair.inner)
                        .map_err(ClientError::Journal)?
                        .hash;
                    let carrier =
                        retained
                            .attempt(pair.carrier.ok_or(ClientError::Journal(
                                crate::journal::JournalError::Identity,
                            ))?)
                            .map_err(ClientError::Journal)?
                            .hash;
                    match limits
                        .admission
                        .run(self, async {
                            binding
                                .recover(self, 128)
                                .await
                                .map_err(ClientError::Journal)
                        })
                        .await?
                    {
                        crate::journal::RecoveryStatus::Finalized(report) => {
                            return recovered_call_result(binding, &call, report);
                        }
                        crate::journal::RecoveryStatus::Rebuildable => {}
                        crate::journal::RecoveryStatus::Unresolved(reason) => {
                            return Err(SubmitFailure::PendingShield {
                                operation: binding.id().to_owned(),
                                pair: pair.id,
                                carrier_hash: carrier,
                                inner_hash: inner,
                                reason,
                            });
                        }
                    }
                }
                let preparation = binding.claim_shield(policy).map_err(ClientError::Journal)?;
                let context = limits
                    .admission
                    .run(self, async {
                        binding
                            .qualify_shield_head(self)
                            .await
                            .map_err(ClientError::Journal)
                    })
                    .await?;
                Some((preparation, context))
            } else {
                None
            };
            // Historical reconciliation above must work even when the current
            // runtime cannot sign. New preparation still checks signing status.
            limits.admission.run(self, self.ensure_signing()).await?;
            if let Some(max_fee) = opts.max_fee {
                let fee = limits
                    .admission
                    .run(
                        self,
                        self.estimate_weight_as(
                            call.clone(),
                            account,
                            crate::ProbeSigner::of(signer),
                        ),
                    )
                    .await?;
                if fee.partial_fee > max_fee.rao() {
                    return Err(ClientError::Protocol(format!(
                        "inner shield fee {} rao exceeds maximum {} rao",
                        fee.partial_fee,
                        max_fee.rao()
                    ))
                    .into());
                }
            }
            // NextKey rotates every block and the carrier is included where it
            // is submitted, so the key and the era guard's best height come
            // from the submission endpoint. A lagging read endpoint would
            // yield an expired key and an undecryptable, silently dropped
            // inner. Without a submission endpoint this is the client itself.
            let chain = limits.admission.run(self, self.submit_client()).await?;
            // Fail before signer preparation when the shield is inactive.
            limits.admission.run(self, chain.shield_next_key()).await?;
            limits
                .admission
                .run(self, async {
                    signer
                        .prepare_shielded()
                        .await
                        .map_err(ClientError::Signing)
                })
                .await?;
            if signer.account() != account || signer.crypto_type() != crypto_type {
                return Err(
                    ClientError::Signing(rtao_signer::SignerError::InvalidSignature(
                        "signer identity changed during shield preparation".into(),
                    ))
                    .into(),
                );
            }
            // Interactive preparation may span many blocks. Both heights used
            // by the era guard must be observed after the signer is ready.
            // Wait, within the admission deadline, until finality leaves at
            // least half the era for inclusion before anchoring it. After the
            // wait, proceed if the era can still cover inclusion, else refuse.
            // The anchor is the read endpoint's finalized head, where the
            // signing payload resolves it; best is the submission endpoint's.
            // A lagging read endpoint only widens the measured lag.
            //
            // The pair is leased only once an anchor passes, so a refusal
            // reserves nothing. A fresh lease may wait several blocks for this
            // account's pending carriers, which ages that anchor; after such a
            // wait the anchor is chosen again, holding the lease.
            let mut leased = None;
            let (finalized, (carrier_lease, inner_lease), authority) = loop {
                let waiting = tokio::time::Instant::now();
                let finalized = loop {
                    // Both heights come from headers alone; neither block's
                    // runtime is needed to measure the era headroom.
                    let best = limits.admission.run(self, chain.best_number()).await?;
                    let finalized = limits.admission.run(self, self.finalized_number()).await?;
                    let roomy = best.saturating_sub(finalized) <= era_headroom_lag(opts.period);
                    match check_era(opts.period, best, finalized) {
                        Ok(()) if roomy || waiting.elapsed() >= opts.finality_wait => {
                            break finalized;
                        }
                        Err(refusal) if waiting.elapsed() >= opts.finality_wait => {
                            return Err(refusal);
                        }
                        _ => {
                            limits
                                .admission
                                .run(self, async {
                                    tokio::time::sleep(SHIELD_FINALITY_POLL).await;
                                    Ok::<(), ClientError>(())
                                })
                                .await?;
                        }
                    }
                };
                if let Some((pair, authority)) = leased.take() {
                    break (finalized, pair, authority);
                }
                if durable.is_some() {
                    // Other clients/restarts sharing the journal do not share
                    // this connection's nonce cache. The account owner is held
                    // here; resolve the actual author endpoint before
                    // allocating a pair.
                    self.nonces().clear_account(&account);
                }
                // A hashed or post-quantum signer signs both proofs from one
                // finalized authority snapshot (D-149).
                let (pair, waited, authority) = match signer.authority() {
                    Some(authority) => {
                        let (pair, waited, snapshot) = limits
                            .admission
                            .run(self, self.authority_pair(authority))
                            .await?;
                        (pair, waited, Some(snapshot))
                    }
                    None => {
                        let (pair, waited) = limits
                            .admission
                            .run(self, self.nonces().lease_pair_waited(&account))
                            .await?;
                        (pair, waited, None)
                    }
                };
                if !waited {
                    break (finalized, pair, authority);
                }
                leased = Some((pair, authority));
            };
            let inner = limits
                .admission
                .run(
                    self,
                    self.prepare_at_nonce_anchored(
                        call,
                        signer,
                        &submit,
                        inner_lease.value(),
                        Some(finalized),
                    ),
                )
                .await?;
            let receipt_window = ShieldReceiptWindow {
                finalized_anchor: finalized,
                expiry: inner.expiry().ok_or_else(|| {
                    ClientError::Protocol("shielded inner extrinsic has no mortal expiry".into())
                })?,
                period: opts.period,
            };
            if let Some((preparation, context)) = &mut durable {
                let binding =
                    opts.submit.journal.as_ref().ok_or_else(|| {
                        ClientError::Journal(crate::journal::JournalError::Identity)
                    })?;
                *context = limits
                    .admission
                    .run(self, async {
                        binding
                            .qualify_shield_head(self)
                            .await
                            .map_err(ClientError::Journal)
                    })
                    .await?;
                limits
                    .admission
                    .run(self, async {
                        preparation
                            .check_inner(&chain, &inner, context)
                            .await
                            .map_err(ClientError::Journal)
                    })
                    .await?;
            }
            // Raw submissions can skip the quote. Recheck the actual leased
            // nonce and prepared parameters before requesting either signature.
            let (placeholder, version) = crate::ProbeSigner::of(signer).placeholder(account);
            carrier_size(
                &inner.runtime,
                inner.call(),
                account,
                &placeholder,
                version,
                &inner.params(),
            )?;
            // Do not ask for an inner approval if the earliest carrier
            // would land at or after the exclusive end of the signed era.
            let has_window = inner
                .runtime
                .storage_entry("MevShield", "NextKeyExpiresAt")
                .is_some();
            if has_window {
                limits
                    .admission
                    .run(self, chain.shield_key_window(receipt_window.expiry))
                    .await?;
            }
            let (inner_bytes, inner_hash) = self
                .sign_prepared_as(
                    limits.admission,
                    &inner,
                    signer,
                    authority.as_ref(),
                    1,
                    SignPurpose::ShieldInner,
                )
                .await?;
            let pair = if let Some((preparation, context)) = &durable {
                Some(
                    limits
                        .admission
                        .run(self, async {
                            preparation
                                .publish_inner(&inner, &inner_bytes, inner_hash, context)
                                .await
                                .map_err(ClientError::Journal)
                        })
                        .await?,
                )
            } else {
                None
            };
            // Seal with the key current now: signer preparation and the
            // finality wait can outlast a key rotation on fast chains, and a
            // stale key leaves the inner undecryptable and silently dropped.
            let next_key = if has_window {
                limits
                    .admission
                    .run(self, chain.shield_key_window(receipt_window.expiry))
                    .await?
            } else {
                ShieldKey {
                    bytes: limits.admission.run(self, chain.shield_next_key()).await?,
                    expires_at: None,
                }
            };
            let ciphertext = limits
                .admission
                .run(self, ShieldCiphertext::seal(&next_key.bytes, &inner_bytes))
                .await?;
            let runtime = limits.admission.run(self, self.refresh_runtime()).await?;
            inner
                .call()
                .ensure_runtime(&runtime)
                .map_err(ClientError::from)?;
            let carrier = crate::compose::shield_carrier(&runtime, ciphertext, None)
                .map_err(ClientError::from)?;
            let unsigned = limits
                .admission
                .run(
                    self,
                    self.prepare_at_nonce_anchored(
                        carrier,
                        signer,
                        &submit,
                        carrier_lease.value(),
                        Some(finalized),
                    ),
                )
                .await?;
            let current_best = limits
                .admission
                .run(self, chain.at(BlockRef::Best))
                .await?
                .block()
                .number;
            check_era(opts.period, current_best, finalized)?;
            let runtime = limits.admission.run(self, self.refresh_runtime()).await?;
            inner
                .call()
                .ensure_runtime(&runtime)
                .map_err(ClientError::from)?;
            let (bytes, hash) = self
                .sign_prepared_as(
                    limits.admission,
                    &unsigned,
                    signer,
                    authority.as_ref(),
                    0,
                    SignPurpose::ShieldCarrier,
                )
                .await?;
            let current_best = limits
                .admission
                .run(self, chain.at(BlockRef::Best))
                .await?
                .block()
                .number;
            check_era(opts.period, current_best, finalized)?;
            let mut inner_lease = Some(inner_lease);
            let runtime = limits.admission.run(self, self.refresh_runtime()).await?;
            inner
                .call()
                .ensure_runtime(&runtime)
                .map_err(ClientError::from)?;
            let ownership = if let Some((preparation, context)) = durable.take() {
                let pair = pair
                    .ok_or_else(|| ClientError::Journal(crate::journal::JournalError::Identity))?;
                limits
                    .admission
                    .run(self, async {
                        preparation
                            .publish_carrier(
                                pair,
                                &unsigned,
                                &bytes,
                                hash,
                                &next_key.bytes,
                                &context,
                            )
                            .await
                            .map_err(ClientError::Journal)
                    })
                    .await?;
                let binding =
                    opts.submit.journal.as_ref().ok_or_else(|| {
                        ClientError::Journal(crate::journal::JournalError::Identity)
                    })?;
                let fresh = limits
                    .admission
                    .run(self, async {
                        binding
                            .qualify_shield_head(self)
                            .await
                            .map_err(ClientError::Journal)
                    })
                    .await?;
                limits
                    .admission
                    .run(self, next_key.check_before_broadcast(&chain))
                    .await?;
                // Retain identities outside the deadline-cancelled future. A
                // publication error around authorization may still be durable.
                let _ = authorization.set((pair, hash, inner_hash));
                let (owner, _retirement) = limits
                    .admission
                    .run(self, async {
                        preparation
                            .authorize(&chain, pair, &inner, &unsigned, &fresh)
                            .await
                            .map_err(ClientError::Journal)
                    })
                    .await?;
                Some(owner)
            } else {
                limits
                    .admission
                    .run(self, next_key.check_before_broadcast(&chain))
                    .await?;
                None
            };
            let mut carrier_report = match self
                .send_and_watch(
                    &bytes,
                    hash,
                    &submit,
                    limits.admission,
                    &attempted_hash,
                    ownership,
                )
                .await
            {
                Ok(report) => {
                    limits.full.check(self)?;
                    carrier_lease.settle();
                    report
                }
                Err(error) => {
                    drop(carrier_lease);
                    drop(inner_lease.take());
                    let error =
                        submission_attempt_error(self, signer.account(), error, &attempted_hash);
                    if (submit.reconcile && unknown_fate(&error)) || attempted_hash.was_retracted()
                    {
                        limits.full.check(self)?;
                        self.reconcile(hash, unsigned.submission_head(), unsigned.expiry())
                            .await?
                    } else if let Some(proven) = conflict
                        && let Some(kind) = nonce_conflict(&error, attempted_hash.was_refused())
                    {
                        limits.full.check(self)?;
                        match self
                            .prove_carrier_conflict(kind, account, hash, &unsigned)
                            .await?
                        {
                            CarrierConflict::Reseal => {
                                proven.store(true, Ordering::Release);
                                return Err(error);
                            }
                            CarrierConflict::Included(report) => *report,
                            CarrierConflict::Unproven => return Err(error),
                        }
                    } else {
                        return Err(error);
                    }
                }
            };
            carrier_report.shield = Some(ShieldReport {
                carrier_hash: hash,
                inner_hash,
                fees: None,
            });
            if opts.wait == Wait::Pool && carrier_report.block_number.is_none() {
                limits.full.check(self)?;
                if let Some(lease) = inner_lease.take() {
                    lease.settle();
                }
                return Ok(carrier_report);
            }
            if !carrier_report.success {
                if opts.wait == Wait::Finalization {
                    let block = carrier_report.block_number.ok_or_else(|| {
                        ClientError::Protocol(
                            "failed shield carrier has no inclusion height".into(),
                        )
                    })?;
                    let interval = self.block_time().await?;
                    let max_polls = rtao_catalog::py::SHIELDED_POLL_ATTEMPTS_PER_BLOCK
                        .saturating_mul(opts.period.get().saturating_add(1));
                    // The carrier's receipt is read where it was submitted.
                    let canonical = chain
                        .shield_finalized_hash(block, interval, max_polls, limits.full)
                        .await?;
                    if chain
                        .find_extrinsic_complete(hash, canonical, block)
                        .await?
                        .is_none()
                    {
                        carrier_report = self
                            .reconcile(hash, unsigned.submission_head(), unsigned.expiry())
                            .await?;
                    } else {
                        carrier_report = self.resolve_extrinsic(hash, canonical, true).await?;
                    }
                    carrier_report.shield = Some(ShieldReport {
                        carrier_hash: hash,
                        inner_hash,
                        fees: None,
                    });
                }
                if !carrier_report.success {
                    return Ok(carrier_report);
                }
            }
            let report = self
                .resolve_shielded_inner(
                    carrier_report,
                    inner_hash,
                    receipt_window,
                    opts.wait,
                    limits.full,
                )
                .await?;
            limits.full.check(self)?;
            if report.hash == inner_hash
                && let Some(lease) = inner_lease.take()
            {
                lease.settle();
            }
            Ok(report)
        });
        let outcome = limits.full.run(self, operation).await.map_err(|error| {
            submission_attempt_error(self, signer.account(), error, &attempted_hash)
        });
        let Some(binding) = &opts.submit.journal else {
            return outcome;
        };
        let Some(&(pair, carrier_hash, inner_hash)) = authorization.get() else {
            return outcome;
        };
        let pending = |reason| SubmitFailure::PendingShield {
            operation: binding.id().to_owned(),
            pair,
            carrier_hash,
            inner_hash,
            reason,
        };
        match outcome {
            Ok(report)
                if report.hash == inner_hash && report.inclusion == crate::Inclusion::Finalized =>
            {
                if binding.observed(&report).await.is_err() {
                    return Err(pending(crate::journal::RecoveryReason::ReceiptUnavailable));
                }
                match binding
                    .record()
                    .and_then(|r| r.finalized_effect().map(|effect| effect.map(|a| a.hash)))
                {
                    Ok(Some(hash)) if hash == inner_hash => Ok(report),
                    _ => Err(pending(crate::journal::RecoveryReason::EvidenceConflict)),
                }
            }
            // Even Closed/Policy/pool rejection or a finalized failed CARRIER
            // leaves the authorized inner explicitly unresolved, never failed.
            _ => Err(pending(crate::journal::RecoveryReason::InnerUnresolved)),
        }
    }

    /// Decide whether a failed carrier lost its nonce and was never included.
    ///
    /// An author refusal never entered a pool. A carrier the pool accepted and
    /// then discarded counts only when the account nonce has moved past it,
    /// so another transaction holds that nonce, and finalized history then
    /// passes its era without it. Reconciliation can instead find it included,
    /// and its inner is then resolved like any included carrier.
    async fn prove_carrier_conflict(
        &self,
        kind: NonceConflict,
        account: AccountId,
        hash: H256,
        unsigned: &crate::UnsignedExtrinsic,
    ) -> Result<CarrierConflict, SubmitFailure> {
        if matches!(kind, NonceConflict::Refused) {
            return Ok(CarrierConflict::Reseal);
        }
        match self.nonces().fresh(&account).await {
            Ok(next) if next > unsigned.nonce() => {}
            Ok(_) => return Ok(CarrierConflict::Unproven),
            Err(error) => {
                self.ensure_open()?;
                tracing::warn!(
                    %error,
                    "cannot read the account nonce after a discarded shield carrier; not re-sealing"
                );
                return Ok(CarrierConflict::Unproven);
            }
        }
        match self
            .reconcile(hash, unsigned.submission_head(), unsigned.expiry())
            .await
        {
            Ok(report) => Ok(CarrierConflict::Included(Box::new(report))),
            Err(SubmitFailure::Expired { .. }) => Ok(CarrierConflict::Reseal),
            Err(error) => {
                tracing::warn!(
                    %error,
                    carrier = %crate::hash_hex(hash),
                    "cannot prove that the discarded shield carrier was never included; \
                     not re-sealing"
                );
                Ok(CarrierConflict::Unproven)
            }
        }
    }

    async fn shield_key_window(&self, inner_end: u64) -> Result<ShieldKey, ClientError> {
        use rtao_runtime::storage::{mev_shield as shield, system};
        let runtime = self.runtime_for(None).await?;
        let (height, key, expiry) = self
            .fetch_latest(
                &runtime,
                (
                    system::NUMBER.at(()),
                    shield::NEXT_KEY.at(()),
                    shield::NEXT_KEY_EXPIRES_AT.at(()),
                ),
            )
            .await?;
        let bytes = key
            .filter(|k| !k.is_empty())
            .ok_or_else(|| ClientError::Protocol("MEV Shield NextKey not available".into()))?;
        let expires_at = expiry.ok_or_else(|| {
            ClientError::Protocol("MEV Shield NextKey has no NextKeyExpiresAt".into())
        })?;
        if expires_at.checked_sub(height) != Some(3) {
            return Err(ClientError::Protocol(
                "invalid Shield key window for the announced NextKey".into(),
            ));
        }
        if u64::from(expires_at) > inner_end {
            return Err(ClientError::Protocol(
                "Shield carrier would land after the inner transaction expires".into(),
            ));
        }
        Ok(ShieldKey {
            bytes,
            expires_at: Some(expires_at),
        })
    }

    /// Read the freshest MevShield NextKey this endpoint has.
    ///
    /// The key rotates every block and the author only accepts a carrier
    /// sealed to the key at the parent of the block it builds, so it is read
    /// without a block hash. A node answers from its best state, as a read at
    /// its best header would; an endpoint whose headers trail its state would
    /// otherwise return a key that has already expired. The era guard reads
    /// its best height separately.
    async fn shield_next_key(&self) -> Result<Vec<u8>, ClientError> {
        for attempt in 0..=2 {
            if let Some(key) = self
                .storage_unpinned(&rtao_runtime::storage::mev_shield::NEXT_KEY, ())
                .await?
                && !key.is_empty()
            {
                return Ok(key);
            }
            if attempt < 2 {
                tokio::time::sleep(self.block_time().await?).await;
            }
        }
        Err(ClientError::Protocol(
            "MEV Shield NextKey not available; is the MevShield pallet active?".into(),
        ))
    }

    async fn shield_block_hash(&self, number: u64) -> Result<Option<H256>, ClientError> {
        let value: serde_json::Value = self.request("chain_getBlockHash", json!([number])).await?;
        if value.is_null() {
            Ok(None)
        } else {
            crate::parse_hash(&value).map(Some)
        }
    }

    async fn resolve_shielded_inner(
        &self,
        mut outer: ExtrinsicReport,
        inner_hash: H256,
        window: ShieldReceiptWindow,
        wait: Wait,
        limit: OperationLimit,
    ) -> Result<ExtrinsicReport, SubmitFailure> {
        let Some(included_at) = outer.block_number else {
            return Ok(outer);
        };
        let deadline = window.expiry;
        let interval = self.block_time().await?;
        let max_polls = rtao_catalog::py::SHIELDED_POLL_ATTEMPTS_PER_BLOCK
            .checked_mul(window.period.get().saturating_add(1))
            .ok_or_else(|| ClientError::Protocol("shield poll bound overflow".into()))?;
        // The inner's receipt is scanned on the endpoint that received the
        // carrier, which sees best-chain blocks before any read endpoint.
        let chain = self.submit_client().await?;
        let mut block = included_at;
        // Python shares the missing-height allowance across the era range.
        // Four misses at one not-yet-produced height must not expire the scan.
        let mut waits_left = max_polls;
        let mut reorgs_left = rtao_catalog::py::SHIELDED_FINALITY_RPC_RETRIES;
        while block <= deadline {
            limit.check(self)?;
            let Some(block_hash) = chain.shield_block_hash(block).await? else {
                waits_left -= 1;
                if waits_left == 0 {
                    return Err(ClientError::Protocol(format!(
                        "shielded inner receipt remains unresolved: block {block} is unavailable after {max_polls} polls; canonical era expiry and absence have not been established"
                    ))
                    .into());
                }
                tokio::time::sleep(interval).await;
                continue;
            };
            if chain
                .find_extrinsic_complete(inner_hash, block_hash, block)
                .await?
                .is_none()
            {
                if block == deadline {
                    break;
                }
                block += 1;
                continue;
            }
            let resolved_hash = if wait == Wait::Finalization {
                chain
                    .shield_finalized_hash(block, interval, max_polls, limit)
                    .await?
            } else {
                block_hash
            };
            if resolved_hash != block_hash {
                let mut found = None;
                for attempt in 0..rtao_catalog::py::SHIELDED_FINALITY_RPC_RETRIES {
                    limit.check(self)?;
                    match tokio::time::timeout(
                        interval.max(Duration::from_millis(100)),
                        chain.find_extrinsic_complete(inner_hash, resolved_hash, block),
                    )
                    .await
                    {
                        Ok(Ok(receipt)) => {
                            found = Some(receipt);
                            break;
                        }
                        result => {
                            if attempt + 1 == rtao_catalog::py::SHIELDED_FINALITY_RPC_RETRIES {
                                return Err(ClientError::Protocol(format!("could not verify shielded inner extrinsic finalization after {} canonical receipt RPC attempts ({result:?})", rtao_catalog::py::SHIELDED_FINALITY_RPC_RETRIES)).into());
                            }
                            tokio::time::sleep(interval).await;
                        }
                    }
                }
                if found.flatten().is_none() {
                    // The finalized branch can include the inner at an earlier
                    // scanned height than the orphan. Revisit the finite era
                    // range after a reorg instead of only advancing.
                    if reorgs_left == 0 {
                        return Err(ClientError::Protocol(
                            "shield receipt chain kept reorganizing after finality".into(),
                        )
                        .into());
                    }
                    reorgs_left -= 1;
                    block = included_at;
                    continue;
                }
            }
            let inner = chain
                .resolve_extrinsic(inner_hash, resolved_hash, wait == Wait::Finalization)
                .await?;
            return Ok(with_shield_fees(&outer, inner));
        }
        // Seeing every best-chain height does not prove absence: an earlier
        // lookup may have inspected an orphan. First establish finalized
        // expiry, then rescan its canonical ancestors from the signing anchor.
        // The anchor also covers a carrier re-included earlier after a reorg.
        chain
            .shield_finalized_hash(deadline, interval, max_polls, limit)
            .await?;
        for height in window.finalized_anchor..=deadline {
            limit.check(self)?;
            let hash = chain.shield_block_hash(height).await?.ok_or_else(|| {
                ClientError::Protocol(format!(
                    "finalized shield receipt block {height} is unavailable; canonical absence has not been established"
                ))
            })?;
            if chain
                .find_extrinsic_complete(inner_hash, hash, height)
                .await?
                .is_some()
            {
                let inner = chain.resolve_extrinsic(inner_hash, hash, true).await?;
                return Ok(with_shield_fees(&outer, inner));
            }
        }
        outer.success = false;
        outer.message = format!(
            "{DROPPED_INNER}{}) was not included before its era expired",
            crate::hash_hex(inner_hash)
        );
        // Only the carrier was paid (Python v488).
        if let Some(shield) = &mut outer.shield {
            shield.fees = Some(ShieldFees {
                carrier: outer.fee,
                inner: Some(TaoBalance(0)),
            });
        }
        Ok(outer)
    }

    async fn shield_finalized_hash(
        &self,
        block: u64,
        interval: Duration,
        max_polls: u64,
        limit: OperationLimit,
    ) -> Result<H256, SubmitFailure> {
        let mut failures = 0;
        let mut finalized = false;
        for poll in 0..max_polls {
            limit.check(self)?;
            match tokio::time::timeout(
                interval.max(Duration::from_secs(1)),
                self.at(BlockRef::Finalized),
            )
            .await
            {
                Ok(Ok(head)) => {
                    failures = 0;
                    if head.block().number >= block {
                        finalized = true;
                        break;
                    }
                }
                result => {
                    failures += 1;
                    if failures >= rtao_catalog::py::SHIELDED_FINALITY_RPC_RETRIES {
                        return Err(ClientError::Protocol(format!("could not verify shielded inner extrinsic finalization after {failures} consecutive finalized-head RPC attempts ({result:?})")).into());
                    }
                }
            }
            if poll + 1 < max_polls {
                tokio::time::sleep(interval).await;
            }
        }
        if !finalized {
            return Err(ClientError::Protocol(format!(
                "shielded inner extrinsic at block {block} did not finalize after {max_polls} polls"
            ))
            .into());
        }
        for attempt in 0..rtao_catalog::py::SHIELDED_FINALITY_RPC_RETRIES {
            limit.check(self)?;
            if let Ok(Ok(Some(hash))) = tokio::time::timeout(
                interval.max(Duration::from_millis(100)),
                self.shield_block_hash(block),
            )
            .await
            {
                return Ok(hash);
            }
            if attempt + 1 < rtao_catalog::py::SHIELDED_FINALITY_RPC_RETRIES {
                tokio::time::sleep(interval).await;
            }
        }
        Err(ClientError::Protocol(format!("could not verify shielded inner extrinsic finalization after {} canonical block-hash RPC attempts", rtao_catalog::py::SHIELDED_FINALITY_RPC_RETRIES)).into())
    }
}

/// The finality lag that still leaves the carrier and its decrypted inner
/// extrinsic half the era to be included; waits aim for this, refusals use
/// `check_era`. Fast chains reach it right after each finality burst.
fn era_headroom_lag(period: ShieldPeriod) -> u64 {
    period.get() / 2
}

fn check_era(period: ShieldPeriod, best: u64, finalized: u64) -> Result<(), SubmitFailure> {
    let finality_lag = best.saturating_sub(finalized);
    if finality_lag >= period.get().saturating_sub(2) {
        Err(SubmitFailure::ShieldEraExpired {
            period: period.get(),
            finality_lag,
        })
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod durable_tests;

/// Python v488 `_resolve_shielded_inner`: the inner receipt carries the
/// carrier's shield metadata, and its fee totals both transactions when both
/// are known.
fn with_shield_fees(outer: &ExtrinsicReport, mut inner: ExtrinsicReport) -> ExtrinsicReport {
    let fees = ShieldFees {
        carrier: outer.fee,
        inner: inner.fee,
    };
    inner.fee = match (fees.carrier, fees.inner) {
        (Some(carrier), Some(own)) => carrier.0.checked_add(own.0).map(TaoBalance),
        _ => None,
    };
    inner.shield = outer.shield.map(|shield| ShieldReport {
        fees: Some(fees),
        ..shield
    });
    inner
}

#[cfg(test)]
mod shield_fee_tests {
    use super::*;

    fn report(hash: u8, fee: Option<u64>, success: bool) -> ExtrinsicReport {
        ExtrinsicReport {
            hash: H256([hash; 32]),
            success,
            message: if success { "Success" } else { "failed" }.into(),
            inclusion: crate::Inclusion::InBlock,
            block_hash: Some(H256([9; 32])),
            block_number: Some(26),
            extrinsic_index: Some(u32::from(hash)),
            extrinsic_id: Some(format!("26-{hash:04}")),
            fee: fee.map(TaoBalance),
            weight: rtao_core::DynValue::new(rtao_core::codec::Value::Null),
            events: Vec::new(),
            error: None,
            shield: None,
        }
    }

    // Python v488 `test_shield_receipt_totals_both_fees_without_changing_inner_outcome`.
    #[test]
    fn resolved_inner_receipts_total_both_known_fees_and_keep_the_inner_outcome() {
        for success in [false, true] {
            for (outer_fee, inner_fee) in [
                (Some(350_181), Some(1_320_116)),
                (Some(0), Some(0)),
                (None, Some(7)),
                (Some(9), None),
            ] {
                let mut outer = report(6, outer_fee, true);
                outer.shield = Some(ShieldReport {
                    carrier_hash: H256([6; 32]),
                    inner_hash: H256([7; 32]),
                    fees: None,
                });
                let resolved = with_shield_fees(&outer, report(7, inner_fee, success));
                let expected = match (outer_fee, inner_fee) {
                    (Some(outer), Some(inner)) => Some(TaoBalance(outer + inner)),
                    _ => None,
                };
                assert_eq!(resolved.fee, expected);
                assert_eq!(resolved.success, success);
                assert_eq!(resolved.hash, H256([7; 32]));
                assert_eq!(resolved.extrinsic_id.as_deref(), Some("26-0007"));
                assert_eq!(
                    resolved.shield.and_then(|shield| shield.fees),
                    Some(ShieldFees {
                        carrier: outer_fee.map(TaoBalance),
                        inner: inner_fee.map(TaoBalance),
                    })
                );
            }
        }
    }
}
