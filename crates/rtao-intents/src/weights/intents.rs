// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/weights.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Weight delegation and legacy hash commits use the same upstream file at a68c6e8c65411a842fbf69269dc385aa13041391.
// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_intents_table.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! Weight intent behavior, with state checks performed before signing.

use std::time::SystemTime;

use rtao_catalog::ErrorCode;
use rtao_client::{Snapshot, View, ViewExt};
use rtao_primitives::{AccountId, H256, MechId, NetUid, NetUidStorageIndex, Ratio, Uid};
use rtao_runtime::runtime_apis::subnet_registration_runtime_api::GET_MECH_WEIGHT_DELEGATE;
use rtao_runtime::{calls::subtensor_module as calls, storage::subtensor_module as st};
use rtao_tx::{BuildCx, Built, ChainError, Intent, IntentError, PreflightCx};
use serde_json::json;

use super::{ConformState, NULL_ROW_CAP_SPEC, TimelockCommitRequest, WeightsError, null_row_cap};
use crate::{
    CommitWeightHash, CommitWeights, RevealWeights, SetMechWeightDelegate, SetWeights, WeightsArg,
};

struct CheckedState {
    conform: ConformState,
    commit_reveal: bool,
    max_row_len: Option<u16>,
}

impl CheckedState {
    fn conform_row(
        &self,
        uids: &[Uid],
        weights: &[f64],
        netuid: NetUid,
        raw_u16: bool,
    ) -> Result<(Vec<Uid>, Vec<u16>), IntentError> {
        let row =
            super::conform(uids, weights, self.conform, netuid, raw_u16).map_err(math_error)?;
        if let Some(cap) = self.max_row_len {
            check_null_row_len(netuid, row.0.len(), cap)?;
        }
        Ok(row)
    }
}

fn check_null_row_len(netuid: NetUid, len: usize, cap: u16) -> Result<(), IntentError> {
    if len <= usize::from(cap) {
        return Ok(());
    }
    Err(IntentError::Chain(ChainError::with_code(
        format!(
            "Null subnet {netuid} accepts at most {cap} weights in one row at its current mechanism count (2500 // mechanism count, at least 1); the row encodes {len} weights."
        ),
        Some("TooManyWeightsForNullMechanism".into()),
        ErrorCode::LimitExceeded,
    )))
}

struct CommitRow {
    netuid: NetUid,
    mechid: MechId,
    row: (Vec<Uid>, Vec<u16>),
    version_key: u64,
    commit_reveal_version: u16,
    for_hotkey: Option<AccountId>,
}

fn semantic(message: String, code: ErrorCode) -> IntentError {
    IntentError::Chain(ChainError::with_code(message, None, code))
}

fn math_error(error: WeightsError) -> IntentError {
    match error.code() {
        Some(code) => semantic(error.to_string(), code),
        None => IntentError::Validation(error.to_string()),
    }
}

fn pairs(
    uids: Option<&[Uid]>,
    weights: Option<&WeightsArg>,
) -> Result<(Vec<Uid>, Vec<f64>), IntentError> {
    weights
        .ok_or_else(|| {
            IntentError::Validation(
        "Provide weights as a {uid: weight} mapping, or uids and weights as parallel lists.".into()
    )
        })?
        .as_pairs(uids)
}

fn count(uids: Option<&[Uid]>, weights: Option<&WeightsArg>) -> usize {
    uids.map_or_else(
        || match weights {
            Some(WeightsArg::Map(values)) => values.len(),
            _ => 0,
        },
        <[Uid]>::len,
    )
}

// py: weights.py::_preflight. Registration precedes the Null permit, then rate.
async fn checked(
    snapshot: &Snapshot,
    hotkey: AccountId,
    netuid: NetUid,
    mechid: MechId,
) -> Result<CheckedState, IntentError> {
    let index = NetUidStorageIndex::new(netuid, mechid)?;
    let (uid, enabled, rate, last, min, max, mode) = snapshot
        .fetch((
            st::UIDS.at((netuid, hotkey)),
            st::COMMIT_REVEAL_WEIGHTS_ENABLED.at((netuid,)),
            st::WEIGHTS_SET_RATE_LIMIT.at((netuid,)),
            st::LAST_UPDATE.at((index,)),
            st::MIN_ALLOWED_WEIGHTS.at((netuid,)),
            st::MAX_WEIGHTS_LIMIT.at((netuid,)),
            st::SUBNET_EPOCH_CONSENSUS.at((netuid,)),
        ))
        .await?;
    let uid = uid.ok_or_else(|| {
        semantic(
            format!(
                "Hotkey {} is not registered on netuid {netuid}.",
                hotkey.to_ss58(42)
            ),
            ErrorCode::NotRegistered,
        )
    })?;
    let is_null = null_mode(&mode.to_json(), true);
    if is_null {
        let permits = snapshot.storage(&st::VALIDATOR_PERMIT, (netuid,)).await?;
        if !permits.get(usize::from(uid)).copied().unwrap_or(false) {
            return Err(semantic(
                format!(
                    "Only the sole Null validator permit holder may set weights on netuid {netuid}."
                ),
                ErrorCode::NotAuthorized,
            ));
        }
    }
    let (min, max_row_len) =
        if is_null && snapshot.state_runtime().await?.spec_version() >= NULL_ROW_CAP_SPEC {
            let (mechanisms, subnet_n) = snapshot
                .fetch((
                    st::MECHANISM_COUNT_CURRENT.at((netuid,)),
                    st::SUBNETWORK_N.at((netuid,)),
                ))
                .await?;
            let cap = null_row_cap(mechanisms);
            (min.min(cap).min(subnet_n), Some(cap))
        } else {
            (min, None)
        };
    if rate != 0
        && let Some(&last) = last.get(usize::from(uid)).filter(|last| **last > 0)
    {
        let since = i128::from(snapshot.block().number) - i128::from(last);
        if since < i128::from(rate) {
            let remaining = i128::from(rate) - since;
            let seconds = (remaining as f64 * snapshot.block_time().await?.as_secs_f64()) as i128;
            return Err(semantic(
                format!(
                    "Weights on netuid {netuid} were last set {since} blocks ago; the rate limit is {rate} blocks. Retry in ~{remaining} blocks (~{seconds}s)."
                ),
                ErrorCode::RateLimited,
            ));
        }
    }
    Ok(CheckedState {
        conform: ConformState {
            uid: Uid(uid),
            min_allowed_weights: min,
            max_weight_limit: max,
        },
        commit_reveal: enabled,
        max_row_len,
    })
}

async fn delegate_at(
    snapshot: &Snapshot,
    netuid: NetUid,
    mechid: MechId,
    hotkey: &str,
) -> Result<(AccountId, Option<AccountId>), IntentError> {
    let target: AccountId = hotkey
        .parse()
        .map_err(|error| IntentError::Validation(format!("Invalid validator hotkey: {error}")))?;
    let delegate = snapshot
        .call(&GET_MECH_WEIGHT_DELEGATE, (netuid, mechid, target))
        .await?;
    Ok((target, delegate))
}

async fn authorized_target(
    snapshot: &Snapshot,
    signer: AccountId,
    netuid: NetUid,
    mechid: MechId,
    hotkey: &str,
) -> Result<AccountId, IntentError> {
    let (target, delegate) = delegate_at(snapshot, netuid, mechid, hotkey).await?;
    if delegate != Some(signer) {
        return Err(semantic(
            format!(
                "{signer} is not the current weight delegate for {target} on netuid {netuid}, mechanism {mechid}."
            ),
            ErrorCode::NotAuthorized,
        ));
    }
    Ok(target)
}

async fn delegate_warnings<V: View + ?Sized>(
    cx: &PreflightCx<'_, V>,
    netuid: NetUid,
    mechid: MechId,
    for_hotkey: Option<&str>,
) -> Result<Vec<String>, IntentError> {
    let Some(hotkey) = for_hotkey else {
        return Ok(vec![]);
    };
    let snapshot = View::pin(cx.view).await?;
    let (_, delegate) = delegate_at(&snapshot, netuid, mechid, hotkey).await?;
    if delegate == Some(cx.dispatch_origin) {
        return Ok(vec![]);
    }
    let delegate = delegate.map_or_else(|| "none".to_owned(), |account| account.to_ss58(42));
    Ok(vec![format!(
        "{} is not the current weight delegate for {hotkey} on netuid {netuid}, mechanism {mechid} (delegate: {delegate}); the chain will reject the call",
        cx.dispatch_origin.to_ss58(42),
    )])
}

async fn weight_context<V: View + ?Sized>(
    cx: &BuildCx<'_, V>,
    netuid: NetUid,
    mechid: MechId,
    for_hotkey: Option<&str>,
) -> Result<(Snapshot, CheckedState, Option<AccountId>), IntentError> {
    let snapshot = View::pin(cx.view).await?;
    let signer = cx.hotkey_address(None)?;
    let target = match for_hotkey {
        Some(hotkey) => Some(authorized_target(&snapshot, signer, netuid, mechid, hotkey).await?),
        None => None,
    };
    let state = checked(&snapshot, target.unwrap_or(signer), netuid, mechid).await?;
    Ok((snapshot, state, target))
}

fn null_mode(mode: &serde_json::Value, allow_numeric: bool) -> bool {
    mode == &json!("Null")
        || mode == &json!({"Null": null})
        || allow_numeric && mode.as_u64() == Some(1)
}

async fn ensure_raw_null(snapshot: &Snapshot, netuid: NetUid) -> Result<(), IntentError> {
    // Preserve Python's separate explicit-raw gate, including its mode forms.
    let mode = snapshot
        .storage(&st::SUBNET_EPOCH_CONSENSUS, (netuid,))
        .await?
        .to_json();
    if !null_mode(&mode, false) {
        return Err(IntentError::Validation(
            "raw_u16 requires a subnet running Null consensus.".into(),
        ));
    }
    Ok(())
}

/// The tag a timelocked commit carries (D-122): the chain's stored
/// `CommitRevealWeightsVersion`, as [`rtao_core::commit_reveal::select_tag`]
/// follows it, unless the caller asked for a version other than the
/// generated default, which is kept as an explicit override.
fn commit_tag(requested: u16, stored: u16) -> u16 {
    use rtao_core::commit_reveal::{RevealEvidence, Unreviewed, select_tag};
    if requested != crate::generated::defaults::commit_weights::commit_reveal_version() {
        return requested;
    }
    select_tag(true, stored, None, RevealEvidence::None, Unreviewed::Follow)
        .tag()
        .unwrap_or(stored)
}

async fn timelocked<V: View + ?Sized>(
    cx: &BuildCx<'_, V>,
    snapshot: &Snapshot,
    commit: CommitRow,
) -> Result<Built, IntentError> {
    let CommitRow {
        netuid,
        mechid,
        row,
        version_key,
        commit_reveal_version,
        for_hotkey,
    } = commit;
    let (tempo, reveal, last_epoch, pending, epoch_index, since, stored_tag) = snapshot
        .fetch((
            st::TEMPO.at((netuid,)),
            st::REVEAL_PERIOD_EPOCHS.at((netuid,)),
            st::LAST_EPOCH_BLOCK.at((netuid,)),
            st::PENDING_EPOCH_AT.at((netuid,)),
            st::SUBNET_EPOCH_INDEX.at((netuid,)),
            st::BLOCKS_SINCE_LAST_STEP.at((netuid,)),
            st::COMMIT_REVEAL_WEIGHTS_VERSION.at(()),
        ))
        .await?;
    let commit_reveal_version = commit_tag(commit_reveal_version, stored_tag);
    let now = cx
        .clock
        .now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|error| IntentError::Validation(error.to_string()))?
        .as_secs_f64();
    let commit = super::commit::encrypt_at(TimelockCommitRequest {
        now,
        hotkey: match for_hotkey {
            Some(target) => target,
            None => AccountId(cx.hotkey_public_key()?),
        },
        row,
        version_key,
        state: rtao_core::timelock::epoch_schedule::EpochScheduleState {
            current_block: snapshot.block().number,
            tempo,
            last_epoch_block: last_epoch,
            pending_epoch_at: pending,
            subnet_epoch_index: epoch_index,
            blocks_since_last_step: since,
        },
        reveal_period_epochs: reveal,
        block_time: snapshot.block_time().await?.as_secs_f64(),
    })
    .await
    .map_err(|error| IntentError::Validation(error.to_string()))?;
    let call = match for_hotkey {
        Some(hotkey) => calls::commit_timelocked_mechanism_weights_for(
            netuid,
            mechid,
            hotkey,
            commit.ciphertext,
            commit.reveal_round,
            commit_reveal_version,
        ),
        None => calls::commit_timelocked_mechanism_weights(
            netuid,
            mechid,
            commit.ciphertext,
            commit.reveal_round,
            commit_reveal_version,
        ),
    };
    let mut built = Built::new(call.compose(cx.runtime)?);
    built
        .extras
        .insert("reveal_round".into(), json!(commit.reveal_round));
    Ok(built)
}

async fn clipping_warning<V: View + ?Sized>(
    cx: &PreflightCx<'_, V>,
    netuid: NetUid,
    weights: &[f64],
) -> Result<Vec<String>, IntentError> {
    let max = cx.view.storage(&st::MAX_WEIGHTS_LIMIT, (netuid,)).await?;
    let limit = f64::from(max) / f64::from(u16::MAX);
    let total = super::math::python_sum(weights.iter().copied());
    let largest = weights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Ok(
        if weights.len() > 1 && total > 0.0 && limit < 1.0 && largest / total > limit {
            vec![format!(
                "largest weight exceeds the subnet's max_weight_limit ({limit:.4} of total); weights will be clipped to conform"
            )]
        } else {
            vec![]
        },
    )
}

impl Intent for SetWeights {
    fn summary(&self) -> String {
        format!(
            "set weights on netuid {} for {} uids",
            self.netuid,
            count(self.uids.as_deref(), self.weights.as_ref())
        )
    }
    fn validate(&self) -> Result<(), IntentError> {
        pairs(self.uids.as_deref(), self.weights.as_ref()).map(|_| ())
    }
    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let (uids, weights) = pairs(self.uids.as_deref(), self.weights.as_ref())?;
        let (snapshot, state, for_hotkey) =
            weight_context(cx, self.netuid, self.mechid, self.for_hotkey.as_deref()).await?;
        if self.raw_u16 {
            ensure_raw_null(&snapshot, self.netuid).await?;
        }
        let row = state.conform_row(&uids, &weights, self.netuid, self.raw_u16)?;
        if state.commit_reveal {
            timelocked(
                cx,
                &snapshot,
                CommitRow {
                    netuid: self.netuid,
                    mechid: self.mechid,
                    row,
                    version_key: self.version_key,
                    commit_reveal_version:
                        crate::generated::defaults::commit_weights::commit_reveal_version(),
                    for_hotkey,
                },
            )
            .await
        } else {
            let uids = row.0.into_iter().map(|uid| uid.0).collect();
            let call = match for_hotkey {
                Some(hotkey) => calls::set_mechanism_weights_for(
                    self.netuid,
                    self.mechid,
                    hotkey,
                    uids,
                    row.1,
                    self.version_key,
                ),
                None => calls::set_mechanism_weights(
                    self.netuid,
                    self.mechid,
                    uids,
                    row.1,
                    self.version_key,
                ),
            };
            Ok(Built::new(call.compose(cx.runtime)?))
        }
    }
    async fn effects<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        let enabled = cx
            .view
            .storage(&st::COMMIT_REVEAL_WEIGHTS_ENABLED, (self.netuid,))
            .await?;
        let mode = if enabled {
            "timelocked commit (commit-reveal enabled; chain auto-reveals)"
        } else {
            "direct plaintext set"
        };
        Ok(vec![self.summary(), format!("submission path: {mode}")])
    }
    async fn warnings<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        if self.for_hotkey.is_some() {
            return delegate_warnings(cx, self.netuid, self.mechid, self.for_hotkey.as_deref())
                .await;
        }
        if self.raw_u16 {
            return Ok(vec![]);
        }
        let (_, weights) = pairs(self.uids.as_deref(), self.weights.as_ref())?;
        clipping_warning(cx, self.netuid, &weights).await
    }
}

impl Intent for CommitWeights {
    fn summary(&self) -> String {
        format!(
            "commit weights on netuid {} for {} uids",
            self.netuid,
            count(self.uids.as_deref(), self.weights.as_ref())
        )
    }
    fn validate(&self) -> Result<(), IntentError> {
        pairs(self.uids.as_deref(), self.weights.as_ref()).map(|_| ())
    }
    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let (uids, weights) = pairs(self.uids.as_deref(), self.weights.as_ref())?;
        let (snapshot, state, for_hotkey) =
            weight_context(cx, self.netuid, self.mechid, self.for_hotkey.as_deref()).await?;
        if self.raw_u16 {
            ensure_raw_null(&snapshot, self.netuid).await?;
        }
        let row = state.conform_row(&uids, &weights, self.netuid, self.raw_u16)?;
        timelocked(
            cx,
            &snapshot,
            CommitRow {
                netuid: self.netuid,
                mechid: self.mechid,
                row,
                version_key: self.version_key,
                commit_reveal_version: self.commit_reveal_version,
                for_hotkey,
            },
        )
        .await
    }
    async fn warnings<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        if self.for_hotkey.is_some() {
            return delegate_warnings(cx, self.netuid, self.mechid, self.for_hotkey.as_deref())
                .await;
        }
        if self.raw_u16 {
            return Ok(vec![]);
        }
        let (_, weights) = pairs(self.uids.as_deref(), self.weights.as_ref())?;
        clipping_warning(cx, self.netuid, &weights).await
    }
}

impl Intent for RevealWeights {
    fn summary(&self) -> String {
        format!(
            "reveal weights on netuid {} for {} uids",
            self.netuid,
            self.uids.len()
        )
    }
    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let weights = self
            .weights
            .iter()
            .map(|ratio: &Ratio| ratio.get())
            .collect::<Vec<_>>();
        let row = super::normalize(&self.uids, &weights).map_err(math_error)?;
        if row.0.is_empty() {
            return Err(IntentError::Validation(
                "All weights are zero; nothing to reveal.".into(),
            ));
        }
        // Every permitted mechanism count is a positive u8. Rows that fit
        // even at its upper bound need no state reads for the cap.
        let check_cap = row.0.len() > usize::from(null_row_cap(MechId(u8::MAX)));
        let target = if check_cap || self.for_hotkey.is_some() {
            let snapshot = View::pin(cx.view).await?;
            let target = match self.for_hotkey.as_deref() {
                Some(hotkey) => Some(
                    authorized_target(
                        &snapshot,
                        cx.hotkey_address(None)?,
                        self.netuid,
                        self.mechid,
                        hotkey,
                    )
                    .await?,
                ),
                None => None,
            };
            if check_cap && snapshot.state_runtime().await?.spec_version() >= NULL_ROW_CAP_SPEC {
                let mode = snapshot
                    .storage(&st::SUBNET_EPOCH_CONSENSUS, (self.netuid,))
                    .await?;
                if null_mode(&mode.to_json(), true) {
                    let mechanisms = snapshot
                        .storage(&st::MECHANISM_COUNT_CURRENT, (self.netuid,))
                        .await?;
                    check_null_row_len(self.netuid, row.0.len(), null_row_cap(mechanisms))?;
                }
            }
            target
        } else {
            None
        };
        let uids = row.0.into_iter().map(|uid| uid.0).collect();
        let call = match target {
            Some(target) => calls::reveal_mechanism_weights_for(
                self.netuid,
                self.mechid,
                target,
                uids,
                row.1,
                self.salt.clone(),
                self.version_key,
            ),
            None if self.mechid != MechId(0) => calls::reveal_mechanism_weights(
                self.netuid,
                self.mechid,
                uids,
                row.1,
                self.salt.clone(),
                self.version_key,
            ),
            None => calls::reveal_weights(
                self.netuid,
                uids,
                row.1,
                self.salt.clone(),
                self.version_key,
            ),
        };
        Ok(Built::new(call.compose(cx.runtime)?))
    }

    async fn warnings<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        delegate_warnings(cx, self.netuid, self.mechid, self.for_hotkey.as_deref()).await
    }
}

impl CommitWeightHash {
    fn parsed_hash(&self) -> Result<H256, IntentError> {
        let invalid = || IntentError::validation("commit_hash must be a 0x-prefixed H256");
        let hash = self.commit_hash.strip_prefix("0x").ok_or_else(invalid)?;
        let mut bytes = [0; 32];
        hex::decode_to_slice(hash, &mut bytes).map_err(|_| invalid())?;
        Ok(H256(bytes))
    }
}

impl Intent for CommitWeightHash {
    fn summary(&self) -> String {
        format!(
            "commit weight hash on netuid {}, mechanism {}",
            self.netuid, self.mechid
        )
    }

    fn validate(&self) -> Result<(), IntentError> {
        self.parsed_hash().map(|_| ())
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let hash = self.parsed_hash()?;
        let call = match self.for_hotkey.as_deref() {
            Some(hotkey) => {
                let snapshot = View::pin(cx.view).await?;
                let signer = cx.hotkey_address(None)?;
                let target =
                    authorized_target(&snapshot, signer, self.netuid, self.mechid, hotkey).await?;
                calls::commit_mechanism_weights_for(self.netuid, self.mechid, target, hash)
            }
            None => calls::commit_mechanism_weights(self.netuid, self.mechid, hash),
        };
        Ok(Built::new(call.compose(cx.runtime)?))
    }

    async fn warnings<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        delegate_warnings(cx, self.netuid, self.mechid, self.for_hotkey.as_deref()).await
    }
}

impl Intent for SetMechWeightDelegate {
    fn summary(&self) -> String {
        let action = match self
            .delegate
            .as_deref()
            .filter(|address| !address.is_empty())
        {
            Some(address) => format!("authorize {address}"),
            None => "revoke weight delegate".into(),
        };
        format!(
            "{action} for the signing hotkey on netuid {}, mechanism {}",
            self.netuid, self.mechid
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let delegate = self
            .delegate
            .as_deref()
            .map(str::parse::<AccountId>)
            .transpose()
            .map_err(|err| IntentError::Validation(format!("Invalid weight delegate: {err}")))?;
        let call = calls::set_mech_weight_delegate(self.netuid, self.mechid, delegate);
        Ok(Built::new(call.compose(cx.runtime)?))
    }
}

#[cfg(test)]
#[allow(clippy::panic, clippy::unwrap_used)]
mod tests {
    use super::*;
    use rtao_client::{BlockRef, Client, ClientConfig, Network, ReadKind};
    use rtao_core::codec::Value;
    use rtao_testkit::rpc::RpcClient;
    use rtao_testkit::{FakeChain, FakeState, RecordingView};
    use rtao_tx::{Clock, OriginView};
    use std::time::Duration;

    const NETUID: NetUid = NetUid(3);
    const MECHID: MechId = MechId(1);
    const HOTKEY: AccountId = AccountId([7; 32]);

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> SystemTime {
            SystemTime::UNIX_EPOCH + Duration::from_secs_f64(1_752_076_800.25)
        }
    }

    async fn fixture(null: bool, enabled: bool) -> (Snapshot, FakeChain) {
        let mut state = FakeState::default();
        state
            .seed_typed("SubtensorModule", "Uids", (NETUID, HOTKEY), 2u16)
            .unwrap();
        state
            .seed_typed(
                "SubtensorModule",
                "CommitRevealWeightsEnabled",
                (NETUID,),
                enabled,
            )
            .unwrap();
        state
            .seed_typed("SubtensorModule", "WeightsSetRateLimit", (NETUID,), 3u64)
            .unwrap();
        state
            .seed_typed(
                "SubtensorModule",
                "LastUpdate",
                (NetUidStorageIndex::new(NETUID, MECHID).unwrap(),),
                vec![0u64, 0, 97],
            )
            .unwrap();
        // Reading the bare netuid would incorrectly reject this mechanism.
        state
            .seed_typed(
                "SubtensorModule",
                "LastUpdate",
                (NetUidStorageIndex(NETUID.0),),
                vec![0u64, 0, 100],
            )
            .unwrap();
        state
            .seed_typed("SubtensorModule", "MinAllowedWeights", (NETUID,), 2u16)
            .unwrap();
        state
            .seed_typed("SubtensorModule", "MaxWeightsLimit", (NETUID,), u16::MAX)
            .unwrap();
        state
            .seed_python(
                "SubtensorModule",
                "SubnetEpochConsensus",
                &[json!(NETUID.0)],
                if null {
                    json!({"Null":null})
                } else {
                    json!({"Yuma":null})
                },
            )
            .unwrap();
        state
            .seed_typed(
                "SubtensorModule",
                "ValidatorPermit",
                (NETUID,),
                vec![false, false, true],
            )
            .unwrap();
        state
            .seed_typed(
                "SubtensorModule",
                "MechanismCountCurrent",
                (NETUID,),
                MechId(2),
            )
            .unwrap();
        state
            .seed_typed("SubtensorModule", "Tempo", (NETUID,), 20u16)
            .unwrap();
        state
            .seed_typed("SubtensorModule", "RevealPeriodEpochs", (NETUID,), 1u64)
            .unwrap();
        state
            .seed_typed("SubtensorModule", "LastEpochBlock", (NETUID,), 90u64)
            .unwrap();
        state
            .seed_typed("SubtensorModule", "PendingEpochAt", (NETUID,), 0u64)
            .unwrap();
        state
            .seed_typed("SubtensorModule", "SubnetEpochIndex", (NETUID,), 5u64)
            .unwrap();
        state
            .seed_typed("SubtensorModule", "BlocksSinceLastStep", (NETUID,), 15u64)
            .unwrap();
        let fake = FakeChain::from_state(state);
        let mut config =
            ClientConfig::new(Network::resolve_with("ws://127.0.0.1:9944", |_| None).unwrap())
                .unwrap();
        config.runtime_cache_dir = None;
        config.config_store = None;
        config.track_heads = false;
        let client = Client::from_rpc(RpcClient::new(fake.clone()), config)
            .await
            .unwrap();
        let snapshot = client.at(BlockRef::Best).await.unwrap();
        fake.mutate_state(|state| state.requests.clear());
        (snapshot, fake)
    }

    fn input(values: &[f64]) -> SetWeights {
        SetWeights {
            netuid: NETUID,
            mechid: MECHID,
            version_key: 123,
            for_hotkey: None,
            raw_u16: false,
            uids: Some((0..values.len()).map(|index| Uid(index as u16)).collect()),
            weights: Some(WeightsArg::List(
                values
                    .iter()
                    .map(|value| Ratio::new(*value).unwrap())
                    .collect(),
            )),
        }
    }

    async fn build<I: Intent>(intent: &I, view: &Snapshot) -> Result<Built, IntentError> {
        let runtime = View::runtime(view).await?;
        intent
            .build(&BuildCx {
                view,
                origin: OriginView::Account(HOTKEY),
                runtime: &runtime,
                clock: &FixedClock,
                spec: I::SPEC,
            })
            .await
    }

    #[tokio::test]
    async fn weight_delegate_authorization_and_revocation_encode_on_the_hotkey_intent() {
        use rtao_tx::IntentInterface;

        let (snapshot, fake) = fixture(false, false).await;
        let delegate = AccountId([9; 32]);
        let address = delegate.to_ss58(42);
        for args in [
            json!({"netuid":3,"mechid":1,"delegate":address}),
            json!({"netuid":3,"mechid":1,"delegate":null}),
            json!({"netuid":3}),
        ] {
            let operation = "set_mech_weight_delegate";
            let dynamic = crate::AnyIntent::from_tool(operation, args.clone()).unwrap();
            let crate::AnyIntent::SetMechWeightDelegate(intent) = dynamic else {
                panic!("expected the typed weight delegation intent");
            };
            let (option, action) = match args.get("delegate").and_then(serde_json::Value::as_str) {
                Some(_) => (1, format!("authorize {address}")),
                None => (0, "revoke weight delegate".to_owned()),
            };
            let mechanism = if args.get("mechid").is_some() { 1 } else { 0 };
            // Pinned SCALE layout: pallet/call, subnet u16, mechanism u8, Option<AccountId32>.
            let mut expected = vec![7, 170, 3, 0, mechanism, option];
            if option == 1 {
                expected.extend_from_slice(&delegate.0);
            }
            assert_eq!(
                build(&intent, &snapshot).await.unwrap().call.as_bytes(),
                expected
            );
            assert_eq!(
                intent.summary(),
                format!("{action} for the signing hotkey on netuid 3, mechanism {mechanism}")
            );
        }
        for address in ["", "bad address"] {
            let invalid = SetMechWeightDelegate {
                netuid: NETUID,
                mechid: MECHID,
                delegate: Some(address.into()),
            };
            assert!(matches!(
                build(&invalid, &snapshot).await,
                Err(IntentError::Validation(_))
            ));
        }
        assert_eq!(SetMechWeightDelegate::SPEC.signer, "hotkey");
        assert_eq!(
            SetMechWeightDelegate::SPEC.verify,
            Some("mech_weight_delegate")
        );
        assert!(fake.requests().is_empty());
    }

    #[tokio::test]
    async fn legacy_weight_hash_preserves_call_bytes_and_checks_the_effective_delegate() {
        use rtao_tx::IntentInterface;

        let (snapshot, fake) = fixture(false, false).await;
        let crate::AnyIntent::CommitWeightHash(mut intent) = crate::AnyIntent::from_tool(
            "commit_weight_hash",
            json!({"netuid": NETUID.0, "commit_hash": format!("0x{}", "ab".repeat(32))}),
        )
        .unwrap() else {
            panic!("expected the legacy weight hash intent");
        };
        let mut direct_bytes = vec![7, 115, 3, 0, 0];
        direct_bytes.extend([0xab; 32]);
        let direct = build(&intent, &snapshot).await.unwrap();
        assert_eq!(direct.call.as_bytes(), direct_bytes);
        assert_eq!(
            intent.summary(),
            "commit weight hash on netuid 3, mechanism 0"
        );
        assert_eq!(CommitWeightHash::SPEC.signer, "hotkey");
        assert!(fake.requests().is_empty());

        let target = AccountId([9; 32]);
        let address = target.to_ss58(42);
        intent.mechid = MECHID;
        intent.for_hotkey = Some(address.clone());
        let mut input = NETUID.0.to_le_bytes().to_vec();
        input.push(MECHID.0);
        input.extend(target.0);
        let method = "SubnetRegistrationRuntimeApi_get_mech_weight_delegate";
        let mut delegated_bytes = vec![7, 172, 3, 0, 1];
        delegated_bytes.extend(target.0);
        delegated_bytes.extend([0xab; 32]);

        let runtime = View::runtime(&snapshot).await.unwrap();
        let preview = PreflightCx {
            view: &snapshot,
            runtime: &runtime,
            clock: &FixedClock,
            spec: CommitWeightHash::SPEC,
            client: snapshot.client(),
            dispatch_origin: HOTKEY,
            fee_payer: HOTKEY,
            call: &direct.call,
        };
        for delegate in [Some(HOTKEY), Some(AccountId([6; 32])), None] {
            let mut reply = vec![u8::from(delegate.is_some())];
            if let Some(account) = delegate {
                reply.extend(account.0);
            }
            fake.mutate_state(|state| state.seed_runtime_encoded(method, input.clone(), reply));
            let built = build(&intent, &snapshot).await;
            let warnings = intent.warnings(&preview).await.unwrap();
            if delegate == Some(HOTKEY) {
                assert_eq!(built.unwrap().call.as_bytes(), delegated_bytes);
                assert!(warnings.is_empty());
            } else {
                assert_eq!(built.unwrap_err().code(), ErrorCode::NotAuthorized);
                let current = delegate.map_or_else(|| "none".to_owned(), |value| value.to_ss58(42));
                assert_eq!(
                    warnings,
                    [format!(
                        "{} is not the current weight delegate for {address} on netuid 3, mechanism 1 (delegate: {current}); the chain will reject the call",
                        HOTKEY.to_ss58(42)
                    )]
                );
            }
        }
        let reads = fake.requests().len();
        for invalid in [
            "ab".repeat(32),
            "0x01".to_owned(),
            format!("0x{}", "gg".repeat(32)),
        ] {
            intent.commit_hash = invalid;
            assert!(matches!(intent.validate(), Err(IntentError::Validation(_))));
            assert!(matches!(
                build(&intent, &snapshot).await,
                Err(IntentError::Validation(_))
            ));
        }
        assert_eq!(fake.requests().len(), reads);
    }

    #[tokio::test]
    async fn plaintext_uses_mechanism_index_and_coalesced_pinned_preflight() {
        let (snapshot, fake) = fixture(false, false).await;
        let intent: SetWeights = input(&[1.0, 2.0, 3.0]);
        let built = build(&intent, &snapshot).await.unwrap();
        let expected = calls::set_mechanism_weights(
            NETUID,
            MECHID,
            vec![0, 1, 2],
            vec![21845, 43690, 65535],
            123,
        )
        .compose(&View::runtime(&snapshot).await.unwrap())
        .unwrap();
        assert_eq!(built.call.as_bytes(), expected.as_bytes());
        assert!(built.extras.is_empty());
        let requests = fake.requests();
        let queries = requests
            .iter()
            .filter(|request| request.method == "state_queryStorageAt")
            .collect::<Vec<_>>();
        assert_eq!(queries.len(), 1);
        assert_eq!(queries[0].params[0].as_array().unwrap().len(), 7);
        assert_eq!(
            queries[0].params[1],
            json!(format!("0x{}", hex::encode(snapshot.block().hash.0)))
        );
        assert!(
            !requests
                .iter()
                .any(|request| request.method.starts_with("author_"))
        );
    }

    #[tokio::test]
    async fn null_permit_blocks_self_weights_before_conforming_or_crypto() {
        let (snapshot, fake) = fixture(true, false).await;
        fake.mutate_state(|state| {
            state
                .seed_typed(
                    "SubtensorModule",
                    "ValidatorPermit",
                    (NETUID,),
                    vec![false, false, false],
                )
                .unwrap()
        });
        let mut intent = input(&[1.0]);
        intent.uids = Some(vec![Uid(2)]);
        let error = build(&intent, &snapshot).await.unwrap_err();
        assert_eq!(error.code(), ErrorCode::NotAuthorized);
        assert_eq!(
            error.to_string(),
            "Only the sole Null validator permit holder may set weights on netuid 3."
        );
        assert!(
            !fake
                .requests()
                .iter()
                .any(|request| request.method.starts_with("author_"))
        );
    }

    // pyt: unit/test_null_weights.py::test_weight_preflight_effective_minimum_matches_runtime
    // pyt: unit/test_null_weights.py::test_weight_preflight_row_cap_matches_runtime
    #[tokio::test]
    async fn weight_preflight_clamps_only_null_minimums_and_caps() {
        for (null, mechanisms, subnet_n, minimum, cap) in [
            (true, 0, 100, 100, Some(2500)),
            (true, 1, 100, 100, Some(2500)),
            (true, 2, 2500, 1024, Some(1250)),
            (true, 3, 2500, 833, Some(833)),
            (true, 16, 256, 156, Some(156)),
            (false, 1, 100, 1024, None),
            (false, 16, 100, 1024, None),
        ] {
            let (snapshot, chain) = fixture(null, false).await;
            chain.mutate_state(|state| {
                state
                    .seed(&st::MIN_ALLOWED_WEIGHTS, (NETUID,), 1024u16)
                    .unwrap();
                state
                    .seed(&st::MECHANISM_COUNT_CURRENT, (NETUID,), MechId(mechanisms))
                    .unwrap();
                state.seed(&st::SUBNETWORK_N, (NETUID,), subnet_n).unwrap();
            });
            let state = checked(&snapshot, HOTKEY, NETUID, MECHID).await.unwrap();
            assert_eq!(state.conform.min_allowed_weights, minimum);
            assert_eq!(state.max_row_len, cap);
        }
    }

    // pyt: unit/test_null_weights.py::test_null_row_above_the_cap_is_rejected_before_signing_or_encrypting
    #[tokio::test]
    async fn null_row_cap_checks_nonzero_weights_before_call_or_encryption() {
        for enabled in [false, true] {
            let (snapshot, chain) = fixture(true, enabled).await;
            chain.mutate_state(|state| {
                state
                    .seed(&st::MIN_ALLOWED_WEIGHTS, (NETUID,), 1024u16)
                    .unwrap();
                state
                    .seed(&st::MECHANISM_COUNT_CURRENT, (NETUID,), MechId(16))
                    .unwrap();
                state.seed(&st::SUBNETWORK_N, (NETUID,), 256u16).unwrap();
            });
            let too_short = build(&input(&[1.0; 155]), &snapshot).await.unwrap_err();
            assert!(too_short.to_string().contains("at least 156 weights"));

            let mut raw = input(&[7.0; 157]);
            raw.raw_u16 = true;
            let commit = CommitWeights {
                netuid: NETUID,
                mechid: MECHID,
                uids: raw.uids.clone(),
                weights: raw.weights.clone(),
                version_key: raw.version_key,
                for_hotkey: None,
                raw_u16: false,
                commit_reveal_version: 4,
            };
            let view = RecordingView::new(snapshot);
            let snapshot = View::pin(&view).await.unwrap();
            for error in [
                build(&raw, &snapshot).await.unwrap_err(),
                build(&input(&[1.0; 157]), &snapshot).await.unwrap_err(),
                build(&commit, &snapshot).await.unwrap_err(),
            ] {
                let IntentError::Chain(error) = error else {
                    panic!("expected the Null cap error")
                };
                assert_eq!(error.code, ErrorCode::LimitExceeded);
                assert_eq!(
                    error.name.as_deref(),
                    Some("TooManyWeightsForNullMechanism")
                );
            }
            assert!(
                !view
                    .touches()
                    .iter()
                    .any(|touch| touch.item == "RevealPeriodEpochs")
            );
            assert!(build(&input(&[1.0; 156]), &snapshot).await.is_ok());
            let mut values = [7.0; 157];
            values[156] = 0.0;
            let zero_tail = SetWeights {
                raw_u16: true,
                ..input(&values)
            };
            assert!(build(&zero_tail, &snapshot).await.is_ok());
        }
    }

    #[tokio::test]
    async fn legacy_reveals_apply_the_null_row_cap_from_the_activation_state() {
        use std::sync::Arc;

        let (snapshot, chain) = fixture(true, true).await;
        let delegate_target = AccountId([9; 32]);
        chain.mutate_state(|state| {
            let previous = Arc::new(
                rtao_core::runtime::Runtime::parse(
                    &state.runtime.metadata_bytes,
                    NULL_ROW_CAP_SPEC - 1,
                    state.runtime.transaction_version,
                    42,
                )
                .unwrap(),
            );
            for height in [97, 98] {
                state.set_runtime_at(state.block_hash(height).unwrap(), previous.clone());
            }
            state
                .seed(&st::MECHANISM_COUNT_CURRENT, (NETUID,), MechId(16))
                .unwrap();
            let mut input = NETUID.0.to_le_bytes().to_vec();
            input.push(MECHID.0);
            input.extend(delegate_target.0);
            let mut output = vec![1];
            output.extend(HOTKEY.0);
            state.seed_runtime_encoded(
                "SubnetRegistrationRuntimeApi_get_mech_weight_delegate",
                input,
                output,
            );
        });
        let prior = snapshot.client().at(BlockRef::Number(98)).await.unwrap();
        let activation = snapshot.client().at(BlockRef::Number(99)).await.unwrap();
        assert_eq!(
            activation.block().runtime.spec_version(),
            NULL_ROW_CAP_SPEC - 1
        );
        assert!(activation.state_runtime().await.unwrap().spec_version() >= NULL_ROW_CAP_SPEC);

        let mut reveal = RevealWeights {
            netuid: NETUID,
            mechid: MECHID,
            uids: (0..157).map(Uid).collect(),
            weights: vec![Ratio::new(1.0).unwrap(); 157],
            salt: vec![7],
            version_key: 123,
            for_hotkey: None,
        };
        assert!(build(&reveal, &prior).await.is_ok());
        let (yuma, yuma_chain) = fixture(false, true).await;
        yuma_chain.mutate_state(|state| {
            state
                .seed(&st::MECHANISM_COUNT_CURRENT, (NETUID,), MechId(16))
                .unwrap();
        });
        assert!(build(&reveal, &yuma).await.is_ok());
        for target in [None, Some(delegate_target.to_ss58(42))] {
            reveal.for_hotkey = target;
            let error = build(&reveal, &activation).await.unwrap_err();
            let IntentError::Chain(error) = error else {
                panic!("expected the Null cap error")
            };
            assert_eq!(error.code, ErrorCode::LimitExceeded);
            assert_eq!(
                error.name.as_deref(),
                Some("TooManyWeightsForNullMechanism")
            );
        }
        reveal.weights[156] = Ratio::new(0.0).unwrap();
        assert!(build(&reveal, &activation).await.is_ok());
    }

    #[tokio::test]
    async fn raw_null_ratios_are_retained_and_yuma_is_refused() {
        let (snapshot, _) = fixture(true, false).await;
        let mut intent = input(&[1.0, 2.0, 3.0]);
        intent.raw_u16 = true;
        let built = build(&intent, &snapshot).await.unwrap();
        let expected =
            calls::set_mechanism_weights(NETUID, MECHID, vec![0, 1, 2], vec![1, 2, 3], 123)
                .compose(&View::runtime(&snapshot).await.unwrap())
                .unwrap();
        assert_eq!(built.call.as_bytes(), expected.as_bytes());
        let (yuma, _) = fixture(false, false).await;
        assert_eq!(
            build(&intent, &yuma).await.unwrap_err().to_string(),
            "raw_u16 requires a subnet running Null consensus."
        );
    }

    #[tokio::test]
    async fn registration_and_rate_errors_keep_codes_order_and_wait_hint() {
        let (snapshot, fake) = fixture(true, false).await;
        fake.mutate_state(|state| {
            let info = state
                .runtime
                .storage_entry("SubtensorModule", "Uids")
                .unwrap();
            let key = state
                .runtime
                .storage_key(
                    info,
                    &[
                        Value::Int(i128::from(NETUID.0)),
                        Value::Bytes(HOTKEY.0.to_vec()),
                    ],
                )
                .unwrap();
            state.seed_encoded(key, None);
            state
                .seed_typed(
                    "SubtensorModule",
                    "ValidatorPermit",
                    (NETUID,),
                    vec![false, false, false],
                )
                .unwrap();
        });
        let intent = input(&[1.0, 2.0]);
        assert_eq!(
            build(&intent, &snapshot).await.unwrap_err().code(),
            ErrorCode::NotRegistered
        );
        let (snapshot, fake) = fixture(false, false).await;
        fake.mutate_state(|state| {
            state
                .seed_typed(
                    "SubtensorModule",
                    "LastUpdate",
                    (NetUidStorageIndex::new(NETUID, MECHID).unwrap(),),
                    vec![0u64, 0, 101],
                )
                .unwrap()
        });
        let error = build(&intent, &snapshot).await.unwrap_err();
        assert_eq!(error.code(), ErrorCode::RateLimited);
        assert_eq!(
            error.to_string(),
            "Weights on netuid 3 were last set -1 blocks ago; the rate limit is 3 blocks. Retry in ~4 blocks (~48s)."
        );
    }

    #[tokio::test]
    async fn adaptive_and_forced_commits_share_corrected_round_and_extras() {
        let (snapshot, _) = fixture(false, true).await;
        let set = input(&[1.0, 2.0, 3.0]);
        let adaptive = build(&set, &snapshot).await.unwrap();
        let expected_round = rtao_core::timelock::timelock_commit::reveal_round_at(
            1_752_076_800.25,
            &rtao_core::timelock::epoch_schedule::EpochScheduleState {
                current_block: snapshot.block().number,
                tempo: 20,
                last_epoch_block: 90,
                pending_epoch_at: 0,
                subnet_epoch_index: 5,
                blocks_since_last_step: 15,
            },
            1,
            snapshot.block_time().await.unwrap().as_secs_f64(),
        )
        .unwrap();
        assert_eq!(
            adaptive.extras.get("reveal_round"),
            Some(&json!(expected_round))
        );
        assert_eq!(&adaptive.call.as_bytes()[..2], &[7, 118]);
        let (disabled, _) = fixture(false, false).await;
        let force = CommitWeights {
            netuid: set.netuid,
            uids: set.uids,
            weights: set.weights,
            mechid: set.mechid,
            version_key: set.version_key,
            for_hotkey: None,
            raw_u16: false,
            commit_reveal_version: 4,
        };
        let forced = build(&force, &disabled).await.unwrap();
        assert_eq!(
            forced.extras.get("reveal_round"),
            Some(&json!(expected_round))
        );
        assert_eq!(&forced.call.as_bytes()[..2], &[7, 118]);
        assert_ne!(
            adaptive.call.as_bytes(),
            forced.call.as_bytes(),
            "encryption is randomized"
        );
    }

    /// A commit follows the chain's stored tag unless the caller asked for
    /// another version than the default (D-122).
    #[test]
    fn commit_tags_follow_the_stored_version_by_default() {
        let default = crate::generated::defaults::commit_weights::commit_reveal_version();
        assert_eq!(default, 4);
        assert_eq!(super::commit_tag(default, 4), 4);
        assert_eq!(super::commit_tag(default, 5), 5);
        assert_eq!(super::commit_tag(default, 9), 9);
        assert_eq!(super::commit_tag(3, 5), 3, "an explicit version is kept");
    }

    /// `SetWeights` and a default `CommitWeights` on a commit-reveal subnet
    /// tag the commit with the chain's stored version, not a compiled one
    /// (D-122). The call closes with `.., reveal_round: u64, version: u16`.
    #[tokio::test]
    async fn timelocked_intents_tag_commits_with_the_stored_version() {
        let (snapshot, fake) = fixture(false, true).await;
        fake.mutate_state(|state| {
            state
                .seed_typed("SubtensorModule", "CommitRevealWeightsVersion", (), 5u16)
                .unwrap();
        });
        let set = input(&[1.0, 2.0, 3.0]);
        let built = build(&set, &snapshot).await.unwrap();
        assert!(built.call.as_bytes().ends_with(&5u16.to_le_bytes()));
        let commit = CommitWeights {
            netuid: set.netuid,
            uids: set.uids.clone(),
            weights: set.weights.clone(),
            mechid: set.mechid,
            version_key: set.version_key,
            for_hotkey: None,
            raw_u16: false,
            commit_reveal_version: 4,
        };
        let built = build(&commit, &snapshot).await.unwrap();
        assert!(built.call.as_bytes().ends_with(&5u16.to_le_bytes()));
        let explicit = CommitWeights {
            commit_reveal_version: 3,
            ..commit
        };
        let built = build(&explicit, &snapshot).await.unwrap();
        assert!(built.call.as_bytes().ends_with(&3u16.to_le_bytes()));
    }

    #[tokio::test]
    async fn null_commit_preserves_python_preflight_and_schedule_reads() {
        let (snapshot, fake) = fixture(true, true).await;
        let view = RecordingView::new(snapshot);
        let snapshot = View::pin(&view).await.unwrap();
        let mut intent = input(&[1.0, 2.0, 3.0]);
        intent.raw_u16 = true;
        let built = build(&intent, &snapshot).await.unwrap();
        assert_eq!(&built.call.as_bytes()[..2], &[7, 118]);
        let actual = view
            .touches()
            .into_iter()
            .filter(|touch| touch.kind == ReadKind::Storage)
            .map(|touch| {
                assert_eq!(touch.at, Some(snapshot.block().hash));
                assert_eq!(touch.pallet_or_api, "SubtensorModule");
                touch.item
            })
            .collect::<std::collections::BTreeSet<_>>();
        let mut expected: std::collections::BTreeSet<String> = [
            "BlocksSinceLastStep",
            "CommitRevealWeightsEnabled",
            "CommitRevealWeightsVersion",
            "LastEpochBlock",
            "LastUpdate",
            "MaxWeightsLimit",
            "MinAllowedWeights",
            "PendingEpochAt",
            "RevealPeriodEpochs",
            "SubnetEpochConsensus",
            "SubnetEpochIndex",
            "Tempo",
            "Uids",
            "ValidatorPermit",
            "WeightsSetRateLimit",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        if snapshot.block().runtime.spec_version() >= NULL_ROW_CAP_SPEC {
            expected.extend([
                String::from("MechanismCountCurrent"),
                String::from("SubnetworkN"),
            ]);
        }
        assert_eq!(actual, expected);
        assert!(
            fake.requests()
                .iter()
                .all(|request| !request.method.starts_with("author_"))
        );
    }

    #[tokio::test]
    async fn legacy_reveal_quantizes_without_reading_registration_or_limits() {
        let (snapshot, fake) = fixture(false, false).await;
        let reveal = RevealWeights {
            netuid: NETUID,
            uids: vec![Uid(0), Uid(1), Uid(2)],
            weights: vec![
                Ratio::new(1.0).unwrap(),
                Ratio::new(2.0).unwrap(),
                Ratio::new(3.0).unwrap(),
            ],
            salt: vec![0, 123, u16::MAX],
            version_key: 123,
            mechid: MechId(0),
            for_hotkey: None,
        };
        let built = build(&reveal, &snapshot).await.unwrap();
        let expected = calls::reveal_weights(
            NETUID,
            vec![0, 1, 2],
            vec![21845, 43690, 65535],
            reveal.salt.clone(),
            123,
        )
        .compose(&View::runtime(&snapshot).await.unwrap())
        .unwrap();
        assert_eq!(built.call.as_bytes(), expected.as_bytes());
        assert!(fake.requests().is_empty());
        let mut zero = reveal;
        zero.weights = vec![Ratio::new(0.0).unwrap(); 3];
        assert_eq!(
            build(&zero, &snapshot).await.unwrap_err().to_string(),
            "All weights are zero; nothing to reveal."
        );
    }

    #[tokio::test]
    async fn delegated_weights_check_the_exact_target_and_origin() {
        use rtao_client::DynView;
        use rtao_tx::DynIntent;

        let (snapshot, fake) = fixture(false, false).await;
        let target = AccountId([9; 32]);
        let mut api_input = NETUID.0.to_le_bytes().to_vec();
        api_input.extend(MECHID.0.to_le_bytes());
        api_input.extend(target.0);
        let method = "SubnetRegistrationRuntimeApi_get_mech_weight_delegate";
        let mut delegate = vec![1];
        delegate.extend(HOTKEY.0);
        fake.mutate_state(|state| {
            state
                .seed_typed("SubtensorModule", "Uids", (NETUID, target), 2u16)
                .unwrap();
            state.seed_runtime_encoded(method, api_input.clone(), delegate);
        });
        let mut set = input(&[1.0, 2.0, 3.0]);
        set.for_hotkey = Some(target.to_ss58(42));
        let runtime = View::runtime(&snapshot).await.unwrap();
        let built = build(&set, &snapshot).await.unwrap();
        let expected = calls::set_mechanism_weights_for(
            NETUID,
            MECHID,
            target,
            vec![0, 1, 2],
            vec![21845, 43690, 65535],
            123,
        )
        .compose(&runtime)
        .unwrap();
        assert_eq!(built.call.as_bytes(), expected.as_bytes());

        let mut reveal = RevealWeights {
            netuid: NETUID,
            mechid: MECHID,
            uids: vec![Uid(0), Uid(1), Uid(2)],
            weights: vec![
                Ratio::new(1.0).unwrap(),
                Ratio::new(2.0).unwrap(),
                Ratio::new(3.0).unwrap(),
            ],
            salt: vec![7],
            version_key: 123,
            for_hotkey: set.for_hotkey.clone(),
        };
        let built = build(&reveal, &snapshot).await.unwrap();
        let expected = calls::reveal_mechanism_weights_for(
            NETUID,
            MECHID,
            target,
            vec![0, 1, 2],
            vec![21845, 43690, 65535],
            vec![7],
            123,
        )
        .compose(&runtime)
        .unwrap();
        assert_eq!(built.call.as_bytes(), expected.as_bytes());

        let commit = CommitWeights {
            netuid: NETUID,
            mechid: MECHID,
            uids: set.uids.clone(),
            weights: set.weights.clone(),
            version_key: set.version_key,
            for_hotkey: set.for_hotkey.clone(),
            raw_u16: false,
            commit_reveal_version: 4,
        };
        let hash = CommitWeightHash {
            netuid: NETUID,
            mechid: MECHID,
            for_hotkey: set.for_hotkey.clone(),
            commit_hash: format!("0x{}", "ab".repeat(32)),
        };
        let intents: [&dyn DynIntent; 4] = [&set, &commit, &reveal, &hash];
        let warnings_context = |spec| PreflightCx {
            view: &snapshot as &dyn DynView,
            runtime: &runtime,
            clock: &FixedClock,
            spec,
            client: snapshot.client(),
            dispatch_origin: HOTKEY,
            fee_payer: HOTKEY,
            call: &built.call,
        };
        for intent in intents {
            assert!(
                intent
                    .warnings_dyn(&warnings_context(intent.spec()))
                    .await
                    .unwrap()
                    .is_empty()
            );
        }
        let mut wrong = vec![1];
        wrong.extend([5; 32]);
        for (reply, current_delegate) in [
            (wrong, AccountId([5; 32]).to_ss58(42)),
            (vec![0], "none".into()),
        ] {
            fake.mutate_state(|state| state.seed_runtime_encoded(method, api_input.clone(), reply));
            for intent in intents {
                let warnings = intent
                    .warnings_dyn(&warnings_context(intent.spec()))
                    .await
                    .unwrap();
                assert_eq!(warnings.len(), 1);
                assert!(warnings[0].contains(&format!("(delegate: {current_delegate})")));
            }
            assert_eq!(
                build(&set, &snapshot).await.unwrap_err().code(),
                ErrorCode::NotAuthorized,
            );
            assert_eq!(
                build(&reveal, &snapshot).await.unwrap_err().code(),
                ErrorCode::NotAuthorized,
            );
        }
        reveal.for_hotkey = None;
        let built = build(&reveal, &snapshot).await.unwrap();
        let expected = calls::reveal_mechanism_weights(
            NETUID,
            MECHID,
            vec![0, 1, 2],
            vec![21845, 43690, 65535],
            vec![7],
            123,
        )
        .compose(&runtime)
        .unwrap();
        assert_eq!(built.call.as_bytes(), expected.as_bytes());
    }

    // pyt: unit/test_intents_table.py::TestExecuteFlow::test_hotkey_intents_sign_with_hotkey
    #[tokio::test]
    async fn production_set_weights_executes_with_wallet_hotkey_and_native_mechanism_call() {
        use rtao_client::Inclusion;
        use rtao_core::{runtime::TypeSpec, value_ext::ValueExt};
        use rtao_primitives::CryptoType;
        use rtao_signer::{
            BoxFuture, DynKeySource, KeyView, KeypairSigner, Signer, SignerError, SignerRole,
        };
        use rtao_tx::ExecuteOptions;
        use std::sync::{Arc, Mutex};

        struct Wallet {
            coldkey: KeypairSigner,
            hotkey: KeypairSigner,
            acquired: Mutex<Vec<SignerRole>>,
        }
        impl KeyView for Wallet {
            fn hotkey_address(&self) -> Result<AccountId, SignerError> {
                Ok(self.hotkey.account())
            }
            fn hotkey_public_key(&self) -> Result<[u8; 32], SignerError> {
                Ok(self.hotkey.account().0)
            }
            fn coldkey_address(&self) -> Result<AccountId, SignerError> {
                Ok(self.coldkey.account())
            }
        }
        impl DynKeySource for Wallet {
            fn signer_for<'a>(
                &'a self,
                role: SignerRole,
            ) -> BoxFuture<'a, Result<Arc<dyn Signer>, SignerError>> {
                Box::pin(async move {
                    self.acquired.lock().unwrap().push(role);
                    let key = match role {
                        SignerRole::Hotkey => &self.hotkey,
                        SignerRole::Coldkey => &self.coldkey,
                    };
                    Ok(Arc::new(key.clone()) as Arc<dyn Signer>)
                })
            }
        }

        let wallet = Wallet {
            coldkey: KeypairSigner::from_seed(&[5; 32], CryptoType::Ed25519).unwrap(),
            hotkey: KeypairSigner::from_seed(&[7; 32], CryptoType::Ed25519).unwrap(),
            acquired: Mutex::new(Vec::new()),
        };
        assert_ne!(wallet.hotkey.account(), wallet.coldkey.account());
        let (snapshot, fake) = fixture(false, false).await;
        fake.mutate_state(|state| {
            state
                .seed_typed(
                    "SubtensorModule",
                    "Uids",
                    (NETUID, wallet.hotkey.account()),
                    2u16,
                )
                .unwrap();
            state.set_nonce(wallet.hotkey.account().to_string(), 9);
            for account in [wallet.hotkey.account(), wallet.coldkey.account()] {
                state
                    .seed_python(
                        "System",
                        "Account",
                        &[json!(account)],
                        json!({"data":{"free":1_000_000_000_000_u64}}),
                    )
                    .unwrap();
            }
        });
        let executor = crate::executor(snapshot.client().clone());
        // Keep the fixture's registration, mechanism-indexed rate limit and minimum
        // count. These three scores satisfy that existing admission contract.
        let intent = input(&[1.0, 2.0, 3.0]);
        let runtime = executor.client().refresh_runtime().await.unwrap();
        let expected = calls::set_mechanism_weights(
            NETUID,
            MECHID,
            vec![0, 1, 2],
            vec![21845, 43690, 65535],
            123,
        )
        .compose(&runtime)
        .unwrap();
        assert_eq!(&expected.as_bytes()[..2], &[7, 119]);
        let options = ExecuteOptions {
            replan_owner_rate_limit: false,
            deadline: Some(Duration::from_secs(5)),
            ..Default::default()
        };
        let result = tokio::time::timeout(
            Duration::from_secs(10),
            executor.execute_dyn(&intent, &wallet, &options),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(result.success);
        assert_eq!(result.inclusion, Inclusion::Finalized);
        assert!(
            result
                .events
                .iter()
                .any(|event| event.matches("System", "ExtrinsicSuccess"))
        );
        assert_eq!(*wallet.acquired.lock().unwrap(), vec![SignerRole::Hotkey]);
        let submitted = fake.state().lock().unwrap().submissions.clone();
        assert_eq!(submitted.len(), 1);
        let decoded = runtime
            .core()
            .decode_extrinsic(&submitted[0], true)
            .unwrap();
        let account = decoded
            .field("address")
            .and_then(ValueExt::as_str)
            .unwrap()
            .parse::<AccountId>()
            .unwrap();
        assert_eq!(account, wallet.hotkey.account());
        assert_ne!(account, wallet.coldkey.account());
        let call = runtime
            .core()
            .decode_spec(&TypeSpec::Call, expected.as_bytes(), true)
            .unwrap();
        assert_eq!(decoded.field("call"), Some(&call));
        assert!(submitted[0].ends_with(expected.as_bytes()));
        assert_eq!(decoded.field("nonce").and_then(ValueExt::as_u128), Some(9));
        let signature = decoded
            .field("signature")
            .and_then(|value| value.variant("Ed25519"))
            .and_then(ValueExt::value_bytes)
            .unwrap();
        assert_eq!(signature.len(), 64);
        assert!(signature.iter().any(|byte| *byte != 0));
        assert_eq!(
            fake.requests()
                .iter()
                .filter(|request| request.method.starts_with("author_submit"))
                .count(),
            1
        );
        executor.client().close().await;
    }

    include!("null_weights_tests.rs");
}
