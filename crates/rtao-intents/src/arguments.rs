// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/_money.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/weights.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/staking.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/_money.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
//! JSON input carriers shared by generated intent fields.

use rtao_primitives::{Ratio, Uid};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[cfg(feature = "children")]
pub(crate) use crate::children::{children, take};
#[cfg(any(
    feature = "batch",
    feature = "crowdloan",
    feature = "multisig",
    feature = "proxy"
))]
pub(crate) use crate::nested_json::check_call_budget as check_nested_json;
#[cfg(any(feature = "batch", feature = "multisig"))]
pub(crate) use crate::nested_json::check_items_budget as check_nested_items;
#[cfg(feature = "staking")]
pub(crate) use crate::staking_baskets::legs as basket_legs;

/// Resolve an exact TAO field without permitting alpha currencies or `all`.
#[cfg(any(
    feature = "crowdloan",
    feature = "gamma",
    feature = "lending",
    feature = "root",
    feature = "staking"
))]
pub(crate) fn tao_amount(
    amount: &rtao_primitives::Amount,
) -> Result<rtao_primitives::Balance<rtao_primitives::Tao>, rtao_tx::IntentError> {
    match amount {
        rtao_primitives::Amount::Exact(money) => {
            Ok(money.resolve(rtao_primitives::NetUid::ROOT)?.tao()?)
        }
        rtao_primitives::Amount::All => Err(rtao_primitives::UnitError::AllNotAllowed.into()),
    }
}

/// Normalize beta share input before constructing the typed intent.
#[cfg(feature = "staking")]
pub(crate) fn canonicalize_beta_shares(
    args: &mut serde_json::Value,
) -> Result<(), rtao_tx::IntentError> {
    if let Some(value) = args.get_mut("shares") {
        let text = rtao_primitives::gamma::gamma_amount_json(value, true).map_err(|_| {
            rtao_tx::IntentError::validation(format!("invalid beta share amount: {value}"))
        })?;
        *value = serde_json::Value::String(text);
    }
    Ok(())
}

/// Resolve explicit beta shares to raw units. The chain resolves `all` during execution.
#[cfg(feature = "staking")]
pub(crate) fn beta_shares(
    amount: &rtao_primitives::Amount,
) -> Result<Option<u64>, rtao_tx::IntentError> {
    use rtao_primitives::{Amount, Money};
    use rtao_tx::IntentError;

    match amount {
        Amount::All => Ok(None),
        Amount::Exact(Money::Untagged { rao: 0 }) => Err(IntentError::validation(
            "beta share amount must be greater than zero.",
        )),
        Amount::Exact(Money::Untagged { rao }) => Ok(Some(*rao)),
        Amount::Exact(Money::Tagged(balance)) => Err(IntentError::validation(format!(
            "beta share amounts are plain numbers, not a Balance: {balance}."
        ))),
    }
}

/// Resolve exact subnet currency, including TAO on root, to its call wire type.
// Current alpha pass-throughs use custom `all` resolvers. Keep the exact helper
// available for reviewed generated mappings without imposing an alpha-only tag
// on root, where Python's alpha_amount intentionally accepts netuid-zero TAO.
#[allow(dead_code)]
pub(crate) fn alpha_amount(
    amount: &rtao_primitives::Amount,
    netuid: rtao_primitives::NetUid,
) -> Result<rtao_primitives::AlphaBalance, rtao_tx::IntentError> {
    match amount {
        rtao_primitives::Amount::Exact(money) => {
            Ok(rtao_primitives::AlphaBalance(money.resolve(netuid)?.rao))
        }
        rtao_primitives::Amount::All => Err(rtao_primitives::UnitError::AllNotAllowed.into()),
    }
}

/// Python's weights mapping or parallel-list input, decoded through a JSON value.
#[derive(Debug, Clone, PartialEq)]
pub enum WeightsArg {
    /// UID strings and corresponding relative weights, in JSON object order.
    Map(BTreeMap<String, Ratio>),
    /// Relative weights paired with the separate `uids` field.
    List(Vec<Ratio>),
}

impl WeightsArg {
    /// Resolve and validate the two accepted input shapes using Python's wording.
    pub fn as_pairs(
        &self,
        uids: Option<&[Uid]>,
    ) -> Result<(Vec<Uid>, Vec<f64>), rtao_tx::IntentError> {
        match self {
            Self::Map(_) if uids.is_some() => Err(rtao_tx::IntentError::Validation("Pass weights as a {uid: weight} mapping OR as parallel uids/weights lists, not both.".into())),
            Self::Map(values) => {
                let mut pairs = values.iter().map(|(uid,weight)| {
                    let parsed=rtao_primitives::pyfmt::parse_integer(uid).ok_or_else(||rtao_tx::IntentError::Validation(format!("invalid literal for int() with base 10: {}",rtao_primitives::pyfmt::string_repr(uid))))?;
                    u16::try_from(parsed).map(|uid| (Uid(uid), weight.get())).map_err(|_| rtao_tx::IntentError::Validation("UIDs must be in 0..65535.".into()))
                }).collect::<Result<Vec<_>,_>>()?;
                pairs.sort_by_key(|(uid,_)| *uid);
                if pairs.windows(2).any(|pair| pair[0].0 == pair[1].0) { return Err(rtao_tx::IntentError::Validation("Duplicate UIDs in weights; each UID may appear once.".into())); }
                Ok(pairs.into_iter().unzip())
            }
            Self::List(values) => {
                let uids = uids.ok_or_else(|| rtao_tx::IntentError::Validation("Provide weights as a {uid: weight} mapping, or uids and weights as parallel lists.".into()))?;
                let unique: std::collections::BTreeSet<_> = uids.iter().collect();
                if unique.len() != uids.len() { return Err(rtao_tx::IntentError::Validation("Duplicate UIDs in weights; each UID may appear once.".into())); }
                Ok((uids.to_vec(), values.iter().map(|v| v.get()).collect()))
            }
        }
    }
}

impl Serialize for WeightsArg {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Map(value) => value.serialize(serializer),
            Self::List(value) => value.serialize(serializer),
        }
    }
}
impl<'de> Deserialize<'de> for WeightsArg {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        match serde_json::Value::deserialize(deserializer)? {
            serde_json::Value::Object(mut value) => {
                for weight in value.values_mut() {
                    coerce_weight_boolean(weight);
                }
                serde_json::from_value(serde_json::Value::Object(value))
                    .map(Self::Map)
                    .map_err(D::Error::custom)
            }
            serde_json::Value::Array(mut value) => {
                for weight in &mut value {
                    coerce_weight_boolean(weight);
                }
                serde_json::from_value(serde_json::Value::Array(value))
                    .map(Self::List)
                    .map_err(D::Error::custom)
            }
            _ => Err(D::Error::custom("weights must be a UID mapping or list")),
        }
    }
}

// `_as_pairs` applies float(weight), for which Python bools are 0.0 and 1.0.
// Keep this coercion at the weights boundary; other Ratio fields remain numeric.
fn coerce_weight_boolean(value: &mut serde_json::Value) {
    if let serde_json::Value::Bool(boolean) = value {
        *value = serde_json::Value::from(u8::from(*boolean));
    }
}

#[cfg(feature = "weights")]
pub(crate) fn canonical_weights(
    uids: &mut Option<Vec<Uid>>,
    weights: &mut Option<WeightsArg>,
) -> Result<(), rtao_tx::IntentError> {
    let values = weights.as_ref().ok_or_else(|| {
        rtao_tx::IntentError::Validation(
            "Provide weights as a {uid: weight} mapping, or uids and weights as parallel lists."
                .into(),
        )
    })?;
    let (destinations, values) = values.as_pairs(uids.as_deref())?;
    *uids = Some(destinations);
    *weights = Some(WeightsArg::List(
        values
            .into_iter()
            .map(Ratio::new)
            .collect::<Result<Vec<_>, _>>()?,
    ));
    Ok(())
}

#[cfg(feature = "weights")]
pub(crate) fn weights_json(
    op: &str,
    intent: &impl Serialize,
    uids: Option<&[Uid]>,
    weights: Option<&WeightsArg>,
) -> serde_json::Value {
    let mut result = crate::args_with_op(op, intent);
    if let Some(weights) = weights
        && let Ok((uids, values)) = weights.as_pairs(uids)
    {
        result["uids"] = serde_json::json!(uids);
        result["weights"] = serde_json::json!(values);
    }
    result
}

#[cfg(any(feature = "crowdloan", feature = "staking"))]
/// Resolve exact or all-free TAO using the effective coldkey at this view.
pub(crate) async fn stakeable_amount<V: rtao_client::View + ?Sized>(
    amount: &rtao_primitives::Amount,
    cx: &rtao_tx::BuildCx<'_, V>,
    function: Option<&str>,
) -> Result<rtao_primitives::TaoBalance, rtao_tx::IntentError> {
    use rtao_client::ViewExt;
    use rtao_primitives::{DynBalance, NetUid, ResolvedAmount, TaoBalance};
    use rtao_tx::IntentError;
    const ALL_FEE_HEADROOM_RAO: u64 = 500_000;
    match amount.resolve(NetUid::ROOT, true)? {
        ResolvedAmount::Exact(amount) => Ok(amount.tao()?.to_wire()),
        ResolvedAmount::All => {
            // A later multisig round rebuilding its call keeps round 1's amount.
            if let Some(function) = function
                && let Some(approved) =
                    rtao_tx::pinned::approved_staking_amount(function, "amount_staked")?
            {
                return Ok(TaoBalance(approved));
            }
            let free = rtao_tx::multisig::free_balance(cx.view, cx.coldkey_address()?).await?;
            let deposit = cx
                .view
                .constant(&rtao_runtime::constants::balances::EXISTENTIAL_DEPOSIT)
                .await?;
            let amount = free
                .rao()
                .checked_sub(deposit.0)
                .and_then(|amount| amount.checked_sub(ALL_FEE_HEADROOM_RAO))
                .filter(|amount| *amount > 0)
                .ok_or_else(|| {
                    IntentError::validation(format!(
                        "nothing to stake: free balance {} does not cover the existential deposit plus the transaction fee",
                        DynBalance::from(free)
                    ))
                })?;
            Ok(TaoBalance(amount))
        }
    }
}

#[cfg(all(
    test,
    any(feature = "crowdloan", feature = "root", feature = "staking")
))]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::tao_amount;
    use rtao_primitives::{Alpha, Amount, Balance, Money, NetUid, Tao, UnitError};
    use rtao_tx::IntentError;

    #[test]
    fn exact_tao_fields_preserve_native_rao_at_both_boundaries() {
        for rao in [0, 1, u64::MAX] {
            let expected = Balance::<Tao>::from_rao(rao);
            for amount in [Amount::from(Money::from_rao(rao)), Amount::from(expected)] {
                let resolved = tao_amount(&amount).unwrap();
                assert_eq!(resolved, expected);
                assert_eq!(resolved.to_wire().0, rao);
            }
        }
    }

    #[test]
    fn exact_tao_fields_refuse_draining_and_alpha() {
        assert!(matches!(
            tao_amount(&Amount::All),
            Err(IntentError::UnitMismatch(UnitError::AllNotAllowed))
        ));
        let alpha = Balance::<Alpha>::new(NetUid(1), 1).unwrap();
        assert!(matches!(
            tao_amount(&alpha.into()),
            Err(IntentError::UnitMismatch(UnitError::UnitMismatch {
                expected: NetUid::ROOT,
                actual: NetUid(1),
            }))
        ));
    }
}

#[cfg(test)]
mod alpha_amount_tests {
    use super::alpha_amount;
    use rtao_primitives::{AlphaBalance, Amount, DynBalance, Money, NetUid, UnitError};
    use rtao_tx::IntentError;

    #[test]
    fn exact_alpha_fields_keep_native_boundaries_and_root_tao() -> Result<(), IntentError> {
        for netuid in [NetUid::ROOT, NetUid(513)] {
            for rao in [0, 1, 9_007_199_254_740_993, u64::MAX] {
                for amount in [
                    Amount::from(Money::from_rao(rao)),
                    Amount::from(DynBalance::from_rao(rao, netuid)),
                ] {
                    assert_eq!(alpha_amount(&amount, netuid)?, AlphaBalance(rao));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn exact_alpha_fields_refuse_wrong_siblings_and_all() {
        for (expected, actual) in [
            (NetUid::ROOT, NetUid(513)),
            (NetUid(513), NetUid::ROOT),
            (NetUid(513), NetUid(514)),
        ] {
            let amount = DynBalance::from_rao(1, actual).into();
            assert!(matches!(
                alpha_amount(&amount, expected),
                Err(IntentError::UnitMismatch(UnitError::UnitMismatch {
                    expected: want,
                    actual: got,
                })) if want == expected && got == actual
            ));
        }
        for netuid in [NetUid::ROOT, NetUid(513)] {
            assert!(matches!(
                alpha_amount(&Amount::All, netuid),
                Err(IntentError::UnitMismatch(UnitError::AllNotAllowed))
            ));
        }
        assert!(matches!(
            alpha_amount(&Money::from_rao(1).into(), NetUid(4096)),
            Err(IntentError::UnitMismatch(UnitError::InvalidIdentifier {
                kind: "netuid",
                value: 4096,
                limit: 4096,
            }))
        ));
    }
}
