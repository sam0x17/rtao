// Derived from RaoFoundation/subtensor sdk/python/bittensor/shielding.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
//! Read-only fee sponsorship for a proxy-wrapped Shield carrier.

use crate::{ClientError, Snapshot, ViewExt};
use rtao_core::codec::Value;
use rtao_primitives::{AccountId, receiving::raw_bytes};
use rtao_runtime::{models::ProxyType, storage};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Floor {
    Unrestricted,
    Committed,
    PostQuantum,
}

fn commitment(record: &serde_json::Value) -> Result<Floor, ClientError> {
    if record.is_null() {
        return Ok(Floor::Unrestricted);
    }
    let invalid = || ClientError::Protocol("invalid PqKeys.PqCommitmentOf record".into());
    let alg = &record["alg"];
    let name = alg
        .as_str()
        .or_else(|| {
            let fields = alg.as_object()?;
            if fields.len() != 1 {
                return None;
            }
            fields.keys().next().map(String::as_str)
        })
        .ok_or_else(invalid)?;
    let hash = raw_bytes(&record["hash"])
        .filter(|v| v.len() == 32)
        .ok_or_else(invalid)?;
    Ok(
        if matches!(name, "MlDsa65" | "mlDsa65") && hash.iter().any(|b| *b != 0) {
            Floor::PostQuantum
        } else {
            Floor::Committed
        },
    )
}

async fn present(
    view: &Snapshot,
    pallet: &str,
    item: &str,
    keys: &[Value],
) -> Result<bool, ClientError> {
    if view.block().runtime.storage_entry(pallet, item).is_none() {
        return Ok(false);
    }
    view.storage_exists(pallet, item, keys).await
}

async fn policy(view: &Snapshot, account: AccountId, real: bool) -> Result<Floor, ClientError> {
    let key = [Value::Bytes(account.0.to_vec())];
    let hashed = |item| present(view, "HashedAccounts", item, &key);
    let mldsa = hashed("MlDsaAccounts").await?;
    let derived = hashed("DerivedAuthorities").await?;
    let registered = hashed("Accounts").await?;
    let stateless = hashed("StatelessPqAuthorities").await?;
    let revealed = present(view, "PqKeys", "PqKeyOf", &key).await?;
    let bound = if view
        .block()
        .runtime
        .storage_entry("PqKeys", "PqCommitmentOf")
        .is_some()
    {
        commitment(
            &view
                .storage_dyn("PqKeys", "PqCommitmentOf", &key)
                .await?
                .to_json(),
        )?
    } else {
        Floor::Unrestricted
    };
    // A derived real requires a PQ delegate. A derived delegate alone
    // satisfies only a committed floor, unless its proof has been verified.
    if mldsa || stateless || revealed || (real && derived) || bound == Floor::PostQuantum {
        Ok(Floor::PostQuantum)
    } else if registered || derived {
        Ok(Floor::Committed)
    } else {
        Ok(bound)
    }
}

impl Snapshot {
    /// Resolve the payer of a proxied Shield carrier at this snapshot.
    ///
    /// The real account must consent, accept the delegate's authority and
    /// grant a zero-delay proxy capable of carrying Shield. Missing maps on
    /// older runtimes count as absent. Read and decode errors propagate.
    /// This does not authorize a submission or check the inner call.
    pub async fn shield_carrier_fee_payer(
        &self,
        real: AccountId,
        delegate: AccountId,
    ) -> Result<AccountId, ClientError> {
        let pair = [
            Value::Bytes(real.0.to_vec()),
            Value::Bytes(delegate.0.to_vec()),
        ];
        if !present(self, "Proxy", "RealPaysFeeConsentV1", &pair).await? {
            return Ok(delegate);
        }
        let floor = policy(self, real, true).await?;
        if floor != Floor::Unrestricted {
            let verified = present(self, "HashedAccounts", "VerifiedDerivedPq", &pair[1..]).await?;
            let authority = policy(self, delegate, false).await?;
            let eligible = match floor {
                Floor::PostQuantum => verified || authority == Floor::PostQuantum,
                Floor::Committed => authority != Floor::Unrestricted,
                Floor::Unrestricted => true,
            };
            if !eligible {
                return Ok(delegate);
            }
        }
        if self
            .block()
            .runtime
            .storage_entry("Proxy", "Proxies")
            .is_none()
        {
            return Ok(delegate);
        }
        let (grants, _) = self.storage(&storage::proxy::PROXIES, (real,)).await?;
        let sponsors = grants.iter().any(|grant| {
            grant.delegate == delegate
                && grant.delay == 0
                && !matches!(
                    grant.proxy_type,
                    ProxyType::Validate
                        | ProxyType::Weights
                        | ProxyType::Triumvirate
                        | ProxyType::Senate
                        | ProxyType::Governance
                        | ProxyType::RootWeights
                        | ProxyType::GammaSpend
                )
        });
        Ok(if sponsors { real } else { delegate })
    }
}
