// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/staking.py @ 8f13c4442fd62a29c7f850e1244cc9053104ebb1 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/bittensor-core/src/policy/financial/staking.rs @ 8f13c4442fd62a29c7f850e1244cc9053104ebb1 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/bittensor-core/src/policy/financial.rs @ 8f13c4442fd62a29c7f850e1244cc9053104ebb1 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/staking.py @ 6a972693ae9580541225bd37696ac2fee26b8ae9 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/staking.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_redeem_basket.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
//! Basket deposits, redemptions and rebalances, reward routing and alpha consolidation.

use rtao_client::{View, ViewExt};
use rtao_primitives::{AlphaBalance, Amount, DynBalance, NetUid, ResolvedAmount, Spend};
use rtao_runtime::{
    calls::subtensor_module as calls, runtime_apis::beta_basket_runtime_api as api,
};
use rtao_tx::{BuildCx, Built, Intent, IntentError, PreflightCx};
use serde_json::{Value, json};
use smallvec::{SmallVec, smallvec};

pub use crate::{
    RedeemBasket, SetAutoStake, SetRejectStakingHotkeyGrowth, StakeIntoBasket, SwapBasket,
    SwapBasketMany, UnstakeAllAlpha,
};

fn amount_summary(amount: &Amount, netuid: NetUid, all: &str) -> String {
    match amount.resolve(netuid, true) {
        Ok(ResolvedAmount::Exact(amount)) => amount.to_string(),
        Ok(ResolvedAmount::All) => all.into(),
        // Invalid programmatic values are rejected by validate before execution.
        Err(_) => match amount {
            Amount::All => all.into(),
            Amount::Exact(amount) => amount.to_decimal_string(),
        },
    }
}

fn exact_rao(amount: &Amount, netuid: NetUid) -> Result<u64, IntentError> {
    match amount.resolve(netuid, false)? {
        ResolvedAmount::Exact(amount) => Ok(amount.rao),
        ResolvedAmount::All => Err(rtao_primitives::UnitError::AllNotAllowed.into()),
    }
}

impl Intent for SetAutoStake {
    fn summary(&self) -> String {
        let target = self
            .hotkey_ss58
            .as_ref()
            .map_or_else(|| "the wallet hotkey".into(), ToString::to_string);
        format!("auto-stake rewards on netuid {} to {target}", self.netuid)
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        crate::generated::passthrough::set_auto_stake(self, cx).await
    }
}

// py: sdk/python/bittensor/intents/staking.py:25-57
impl Intent for SetRejectStakingHotkeyGrowth {
    fn summary(&self) -> String {
        let action = if self.enabled { "reject" } else { "allow" };
        format!("{action} staking-hotkey list growth caused by other accounts")
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        crate::generated::passthrough::set_reject_staking_hotkey_growth(self, cx).await
    }
}

impl Intent for UnstakeAllAlpha {
    fn summary(&self) -> String {
        format!("unstake ALL alpha from {}", self.hotkey_ss58)
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        crate::generated::passthrough::unstake_all_alpha(self, cx).await
    }

    async fn warnings<V: View + ?Sized>(
        &self,
        _cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        Ok(vec![
            "removes all alpha stake from this hotkey across every subnet".into(),
        ])
    }

    fn affects_all_subnets(&self) -> bool {
        true
    }
}

impl Intent for StakeIntoBasket {
    fn summary(&self) -> String {
        format!(
            "buy into {}'s basket with {}",
            self.hotkey_ss58,
            amount_summary(&self.amount_tao, NetUid::ROOT, "ALL free TAO")
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let amount =
            crate::arguments::stakeable_amount(&self.amount_tao, cx, Some("stake_into_basket"))
                .await?;
        Ok(Built::new(
            rtao_tx::pinned::compose_staking_call("stake_into_basket", |_| async move {
                Ok(calls::stake_into_basket(self.hotkey_ss58.account(), amount)
                    .compose(cx.runtime)?)
            })
            .await?,
        ))
    }

    async fn warnings<V: View + ?Sized>(
        &self,
        _cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        Ok(if matches!(self.amount_tao, Amount::All) {
            vec![
                "deploys the entire free balance (minus the existential deposit and fee headroom)"
                    .into(),
            ]
        } else {
            vec![]
        })
    }

    // The validator allocates this deposit across its basket at execution.
    // No fixed subnet list can describe that exposure at approval time.
    fn affects_all_subnets(&self) -> bool {
        true
    }

    fn spend(&self) -> Spend {
        crate::arguments::tao_amount(&self.amount_tao).map_or(Spend::Unbounded, Spend::Bounded)
    }

    fn validate(&self) -> Result<(), IntentError> {
        self.amount_tao.resolve(NetUid::ROOT, true)?;
        Ok(())
    }
}

impl Intent for RedeemBasket {
    fn summary(&self) -> String {
        let shares = match &self.shares {
            Amount::All => "ALL".to_owned(),
            Amount::Exact(amount) => amount.to_decimal_string(),
        };
        let mut summary = format!(
            "redeem {shares} β from {}'s basket to free TAO",
            self.hotkey_ss58
        );
        if let Ok(floor) = crate::arguments::tao_amount(&self.min_tao_out)
            && !floor.is_zero()
        {
            let floor = DynBalance::from(floor);
            summary.push_str(&format!(" (at least {floor} out)"));
        }
        summary
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let shares = crate::arguments::beta_shares(&self.shares)?;
        let min_tao_out = crate::arguments::tao_amount(&self.min_tao_out)?.to_wire();
        Ok(Built::new(
            rtao_tx::pinned::compose_staking_call("redeem_basket", |_| async move {
                Ok(
                    calls::redeem_basket(self.hotkey_ss58.account(), shares, min_tao_out)
                        .compose(cx.runtime)?,
                )
            })
            .await?,
        ))
    }

    fn affects_all_subnets(&self) -> bool {
        true
    }

    fn validate(&self) -> Result<(), IntentError> {
        crate::arguments::beta_shares(&self.shares)?;
        crate::arguments::tao_amount(&self.min_tao_out)?;
        Ok(())
    }
}

impl Intent for SwapBasket {
    fn summary(&self) -> String {
        let amount = amount_summary(&self.amount, self.origin_netuid, "the whole holding");
        let note = match self.min_amount_out.resolve(self.dest_netuid, false) {
            Ok(ResolvedAmount::Exact(floor)) if floor.rao > 0 => {
                format!(" (at least {floor} out)")
            }
            _ => String::new(),
        };
        format!(
            "rebalance {}'s basket: sell {amount} on netuid {} to buy netuid {}{note}",
            self.hotkey_ss58, self.origin_netuid, self.dest_netuid
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        // Keep constructor refusals before the all-holding runtime lookup.
        self.validate()?;
        let amount = match self.amount.resolve(self.origin_netuid, true)? {
            ResolvedAmount::Exact(amount) => amount.rao,
            ResolvedAmount::All => {
                let amount =
                    match rtao_tx::pinned::approved_staking_amount("swap_basket", "amount")? {
                        Some(amount) => amount,
                        None => cx
                            .view
                            .call(&api::GET_VALIDATOR_BASKET, (self.hotkey_ss58.account(),))
                            .await?
                            .into_iter()
                            .find(|(netuid, _, _)| *netuid == self.origin_netuid)
                            .map_or(0, |(_, amount, _)| amount.0),
                    };
                if amount == 0 {
                    return Err(IntentError::validation(format!(
                        "nothing to sell: {}'s basket holds nothing on netuid {}",
                        self.hotkey_ss58, self.origin_netuid
                    )));
                }
                amount
            }
        };
        let min_amount_out = exact_rao(&self.min_amount_out, self.dest_netuid)?;
        Ok(Built::new(
            rtao_tx::pinned::compose_staking_call("swap_basket", |_| async move {
                Ok(calls::swap_basket(
                    self.hotkey_ss58.account(),
                    self.origin_netuid,
                    self.dest_netuid,
                    AlphaBalance(amount),
                    min_amount_out,
                )
                .compose(cx.runtime)?)
            })
            .await?,
        ))
    }

    fn touches_netuids(&self) -> SmallVec<[NetUid; 2]> {
        smallvec![self.origin_netuid, self.dest_netuid]
    }

    fn validate(&self) -> Result<(), IntentError> {
        if self.origin_netuid == self.dest_netuid {
            return Err(IntentError::validation(
                "swap_basket: origin and destination netuid must differ",
            ));
        }
        self.amount.resolve(self.origin_netuid, true)?;
        self.min_amount_out.resolve(self.dest_netuid, false)?;
        Ok(())
    }
}

/// One native, ordered runtime basket trade.
pub(crate) type BasketLeg = (NetUid, NetUid, AlphaBalance, u64);

struct NormalizedLeg {
    origin: NetUid,
    destination: NetUid,
    amount: DynBalance,
    floor: DynBalance,
}

// The shared financial policy checks the raw subnet before Python calls int().
// Keep the native storage bound even for values that fit the policy's u16.
fn leg_netuid(value: &Value) -> Result<NetUid, IntentError> {
    let text = match value {
        Value::String(text) => text.as_str(),
        Value::Number(number) => number.as_str(),
        _ => {
            return Err(IntentError::validation(
                "expected a decimal string or number",
            ));
        }
    };
    let integer = text
        .parse::<i128>()
        .map_err(|_| IntentError::validation("expected an exact integer"))?;
    let raw =
        u16::try_from(integer).map_err(|_| IntentError::validation("invalid staking netuid"))?;
    Ok(NetUid::new(raw)?)
}

fn leg_amount(value: &Value, netuid: NetUid) -> Result<DynBalance, IntentError> {
    // Clone only scalar values; malformed nested JSON never enters recursive
    // deserialization or cloning. Python's Decimal(str(bool)) rejects bools.
    let scalar = match value {
        Value::String(value) => Value::String(value.clone()),
        Value::Number(value) => Value::Number(value.clone()),
        _ => {
            return Err(IntentError::validation(format!(
                "alpha amount for netuid {netuid} must be a finite number"
            )));
        }
    };
    let amount: Amount = serde_json::from_value(scalar)?;
    if matches!(amount, Amount::All) {
        return Err(IntentError::validation(format!(
            "alpha amount for netuid {netuid} does not accept 'all'."
        )));
    }
    match amount.resolve(netuid, false)? {
        ResolvedAmount::Exact(amount) => Ok(amount),
        ResolvedAmount::All => Err(rtao_primitives::UnitError::AllNotAllowed.into()),
    }
}

fn decimal_amount(amount: &DynBalance) -> String {
    // Python's format(Decimal(rao) / 1e9, "f") does not retain insignificant
    // fractional zeroes. Nine digits remain available before this trimming.
    amount
        .to_decimal_string()
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

fn normalized_legs(values: &[Value]) -> Result<Vec<NormalizedLeg>, IntentError> {
    // Match SwapBasketMany.__post_init__: object shapes, then the policy
    // for the entire batch, then monetary conversion in leg order.
    let rows = values.iter().map(Value::as_object);
    if let Some(index) = rows.clone().position(|row| row.is_none()) {
        return Err(IntentError::validation(format!(
            "swap_basket_many: leg {index} must be an object"
        )));
    }
    if !(1..=128).contains(&values.len()) {
        return Err(IntentError::validation(
            "swap_basket_many requires 1 to 128 legs",
        ));
    }
    let mut routes = Vec::with_capacity(values.len());
    for row in rows.flatten() {
        for name in ["origin_netuid", "dest_netuid", "amount"] {
            if !row.contains_key(name) {
                return Err(IntentError::validation(format!(
                    "missing basket leg field {name}"
                )));
            }
        }
        if let Some(name) = row.keys().find(|name| {
            !matches!(
                name.as_str(),
                "origin_netuid" | "dest_netuid" | "amount" | "min_amount_out"
            )
        }) {
            return Err(IntentError::validation(format!(
                "unknown basket leg field {name}"
            )));
        }
        let origin = leg_netuid(&row["origin_netuid"])?;
        let destination = leg_netuid(&row["dest_netuid"])?;
        if origin == destination {
            return Err(IntentError::validation(
                "basket leg origin and destination must differ",
            ));
        }
        routes.push((row, origin, destination));
    }
    routes
        .into_iter()
        .map(|(fields, origin, destination)| {
            Ok(NormalizedLeg {
                origin,
                destination,
                amount: leg_amount(&fields["amount"], origin)?,
                floor: leg_amount(
                    fields.get("min_amount_out").unwrap_or(&json!(0)),
                    destination,
                )?,
            })
        })
        .collect()
}

/// Normalize Python's constructor-owned leg dictionaries in their input order.
pub(crate) fn canonical_legs(values: &mut [Value]) -> Result<(), IntentError> {
    let normalized = normalized_legs(values)?;
    for (value, leg) in values.iter_mut().zip(normalized) {
        *value = json!({
            "origin_netuid": leg.origin.0,
            "dest_netuid": leg.destination.0,
            "amount": decimal_amount(&leg.amount),
            "min_amount_out": decimal_amount(&leg.floor),
        });
    }
    Ok(())
}

/// Checked ordered tuples consumed by the generated `swap_basket_many` binding.
pub(crate) fn legs(values: &[Value]) -> Result<Vec<BasketLeg>, IntentError> {
    normalized_legs(values).map(|legs| {
        legs.into_iter()
            .map(|leg| {
                (
                    leg.origin,
                    leg.destination,
                    AlphaBalance(leg.amount.rao),
                    leg.floor.rao,
                )
            })
            .collect()
    })
}

/// Match constructor normalization for programmatically assembled leg inputs.
pub(crate) fn many_json(intent: &SwapBasketMany) -> Value {
    let mut value = crate::args_with_op("swap_basket_many", intent);
    if let Ok(normalized) = normalized_legs(&intent.legs) {
        value["legs"] = Value::Array(
            normalized
                .into_iter()
                .map(|leg| {
                    json!({
                        "origin_netuid": leg.origin.0,
                        "dest_netuid": leg.destination.0,
                        "amount": decimal_amount(&leg.amount),
                        "min_amount_out": decimal_amount(&leg.floor),
                    })
                })
                .collect(),
        );
    }
    value
}

impl Intent for SwapBasketMany {
    fn summary(&self) -> String {
        format!(
            "rebalance {}'s basket atomically across {} legs",
            self.hotkey_ss58,
            self.legs.len()
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        crate::generated::passthrough::swap_basket_many(self, cx).await
    }

    fn touches_netuids(&self) -> SmallVec<[NetUid; 2]> {
        let mut touched = SmallVec::new();
        if let Ok(legs) = normalized_legs(&self.legs) {
            for netuid in legs
                .into_iter()
                .flat_map(|leg| [leg.origin, leg.destination])
            {
                if !touched.contains(&netuid) {
                    touched.push(netuid);
                }
            }
        }
        touched
    }

    fn validate(&self) -> Result<(), IntentError> {
        normalized_legs(&self.legs)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtao_client::{BlockRef, Client, ClientConfig, DynView, Network, Snapshot};
    use rtao_primitives::{AccountId, Alpha, Balance, Tao};
    use rtao_runtime::{CallBytes, RuntimeHandle};
    use rtao_signer::{KeyView, SignerError};
    use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};
    use rtao_tx::{DynIntent, IntentInterface, OriginView, Policy, SystemClock};
    use std::collections::BTreeSet;

    const ORIGIN: AccountId = AccountId([7; 32]);
    const HOTKEY: AccountId = AccountId([8; 32]);

    struct PublicKeys;
    impl KeyView for PublicKeys {
        fn hotkey_address(&self) -> Result<AccountId, SignerError> {
            Ok(HOTKEY)
        }
        fn hotkey_public_key(&self) -> Result<[u8; 32], SignerError> {
            Ok(HOTKEY.0)
        }
        fn coldkey_address(&self) -> Result<AccountId, SignerError> {
            Ok(AccountId([9; 32]))
        }
    }

    async fn fixture(
        free: u64,
        deposit: u64,
        holdings: Value,
    ) -> anyhow::Result<(FakeChain, Client, Snapshot)> {
        let mut state = FakeState::try_default()?;
        state.seed_python(
            "System",
            "Account",
            &[json!(ORIGIN.to_string())],
            json!({"data":{"free":free}}),
        )?;
        state.seed_python(
            "System",
            "Account",
            &[json!(AccountId([9; 32]).to_string())],
            json!({"data":{"free":u64::MAX}}),
        )?;
        state.seed_constant("Balances", "ExistentialDeposit", json!(deposit))?;
        state.seed_runtime("BetaBasketRuntimeApi", "get_validator_basket", holdings)?;
        let chain = FakeChain::from_state(state);
        let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
        config.track_heads = false;
        config.runtime_cache_dir = None;
        config.config_store = None;
        let client = Client::from_rpc(RpcClient::new(chain.clone()), config).await?;
        let snapshot = client.at(BlockRef::Finalized).await?;
        Ok((chain, client, snapshot))
    }

    fn decode(call: &CallBytes, runtime: &RuntimeHandle) -> anyhow::Result<Value> {
        let value = runtime
            .core()
            .decode_spec(&rtao_core::runtime::TypeSpec::Call, call.as_bytes(), true)
            .map_err(rtao_core::CoreError::from)?;
        Ok(rtao_core::codec::value::to_corpus_json(&value))
    }

    async fn build(
        intent: &dyn DynIntent,
        snapshot: &Snapshot,
        origin: OriginView<'_>,
    ) -> Result<Built, IntentError> {
        intent
            .build_dyn(&BuildCx {
                view: snapshot as &dyn DynView,
                origin,
                runtime: &snapshot.block().runtime,
                clock: &SystemClock,
                spec: intent.spec(),
            })
            .await
    }

    fn call_prefix(index: u8) -> Vec<u8> {
        let mut bytes = vec![7, index];
        bytes.extend_from_slice(HOTKEY.as_bytes());
        bytes
    }

    #[tokio::test]
    async fn redemption_composes_exact_beta_and_leaves_all_to_the_chain() -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(0, 0, json!([])).await?;
        let requests = chain.requests().len();
        for (fields, shares, floor) in [
            (json!({}), None, 0_u64),
            (json!({"shares":"all"}), None, 0),
            (
                json!({"shares":" 15.50e0 ", "min_tao_out":"10.25"}),
                Some(15_500_000_000_u64),
                10_250_000_000,
            ),
            (json!({"shares":"0.000000001"}), Some(1), 0),
            (json!({"shares":"18446744073.709551615"}), Some(u64::MAX), 0),
        ] {
            let mut fields = fields;
            fields["hotkey_ss58"] = json!(HOTKEY.to_string());
            let intent = crate::AnyIntent::from_tool("redeem_basket", fields)?;
            let crate::AnyIntent::RedeemBasket(intent) = intent else {
                anyhow::bail!("unexpected intent type for redeem_basket");
            };
            let built = build(&intent, &snapshot, OriginView::Account(ORIGIN)).await?;
            let mut expected = call_prefix(182);
            match shares {
                Some(shares) => {
                    expected.push(1);
                    expected.extend_from_slice(&shares.to_le_bytes());
                }
                None => expected.push(0),
            }
            expected.extend_from_slice(&floor.to_le_bytes());
            assert_eq!(built.call.as_bytes(), expected);
            assert!(intent.affects_all_subnets());
            assert_eq!(intent.spend(), Spend::None);
            if shares.is_none() {
                assert_eq!(intent.to_json()["shares"], "all");
            }
        }
        assert_eq!(RedeemBasket::SPEC.signer, "coldkey");
        assert!(RedeemBasket::SPEC.mev_shield_default);
        assert_eq!(chain.requests().len(), requests);
        client.close().await;
        Ok(())
    }

    #[test]
    fn redemption_rejects_invalid_shares_and_floors() -> anyhow::Result<()> {
        for shares in [
            json!("0"),
            json!("-1"),
            json!("0.0000000001"),
            json!("18446744073.709551616"),
            json!(true),
            Value::Null,
        ] {
            let args = json!({"hotkey_ss58":HOTKEY.to_string(), "shares":shares});
            assert!(
                crate::AnyIntent::from_tool("redeem_basket", args).is_err(),
                "{shares}"
            );
        }
        let tagged = RedeemBasket {
            hotkey_ss58: HOTKEY.into(),
            shares: Balance::<Tao>::from_rao(1).into(),
            min_tao_out: Amount::parse("0")?,
        };
        assert!(
            matches!(tagged.validate(), Err(error) if error.to_string().contains("plain numbers")),
            "beta shares cannot carry a TAO tag"
        );
        let all_floor = RedeemBasket {
            shares: Amount::All,
            min_tao_out: Amount::All,
            ..tagged
        };
        assert!(all_floor.validate().is_err());
        Ok(())
    }

    #[tokio::test]
    async fn routing_and_consolidation_encode_public_keys_without_state_reads() -> anyhow::Result<()>
    {
        let (chain, client, snapshot) = fixture(0, 0, json!([])).await?;
        let requests = chain.requests().len();
        for explicit in [false, true] {
            let spelling = HOTKEY.to_ss58(2);
            let intent = SetAutoStake {
                netuid: NetUid(3),
                hotkey_ss58: explicit.then(|| spelling.parse()).transpose()?,
            };
            let built = build(
                &intent,
                &snapshot,
                if explicit {
                    OriginView::Account(ORIGIN)
                } else {
                    OriginView::Keys(&PublicKeys)
                },
            )
            .await?;
            // Pinned dispatch index and SCALE field widths, independent of the builder.
            let mut expected = vec![7, 114, 3, 0];
            expected.extend_from_slice(HOTKEY.as_bytes());
            assert_eq!(built.call.as_bytes(), expected);
            assert!(built.extras.is_empty());
            assert_eq!(
                intent.summary(),
                format!(
                    "auto-stake rewards on netuid 3 to {}",
                    if explicit {
                        &spelling
                    } else {
                        "the wallet hotkey"
                    }
                )
            );
            assert_eq!(intent.touches_netuids().as_slice(), [NetUid(3)]);
            assert_eq!(intent.spend(), Spend::None);
            assert_eq!(
                intent.to_json()["hotkey_ss58"],
                if explicit {
                    json!(spelling)
                } else {
                    Value::Null
                }
            );
        }
        let sweep = UnstakeAllAlpha {
            hotkey_ss58: HOTKEY.into(),
        };
        let built = build(&sweep, &snapshot, OriginView::Account(ORIGIN)).await?;
        assert_eq!(built.call.as_bytes(), call_prefix(84));
        assert!(sweep.affects_all_subnets());
        assert!(sweep.touches_netuids().is_empty());
        assert_eq!(sweep.spend(), Spend::None);
        let preview = sweep
            .preflight(&PreflightCx {
                view: &snapshot,
                runtime: &snapshot.block().runtime,
                clock: &SystemClock,
                spec: UnstakeAllAlpha::SPEC,
                client: &client,
                dispatch_origin: ORIGIN,
                fee_payer: ORIGIN,
                call: &built.call,
            })
            .await?;
        assert_eq!(
            preview.effects,
            [format!("unstake ALL alpha from {HOTKEY}")]
        );
        assert_eq!(
            preview.warnings,
            ["removes all alpha stake from this hotkey across every subnet"]
        );
        assert_eq!(chain.requests().len(), requests);
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn deposit_keeps_full_u64_amount_and_all_resolves_effective_origin() -> anyhow::Result<()>
    {
        let (chain, client, snapshot) = fixture(2_000_500_101, 100, json!([])).await?;
        for (amount, rao) in [
            (Balance::<Tao>::from_rao(u64::MAX).into(), u64::MAX),
            (Amount::All, 2_000_000_001),
        ] {
            let intent = StakeIntoBasket {
                hotkey_ss58: HOTKEY.into(),
                amount_tao: amount,
            };
            intent.validate()?;
            let before = chain.requests().len();
            let built = build(&intent, &snapshot, OriginView::Account(ORIGIN)).await?;
            let mut expected = call_prefix(147);
            expected.extend_from_slice(&rao.to_le_bytes());
            assert_eq!(built.call.as_bytes(), expected);
            assert_eq!(
                CallBytes::decode(&expected, &snapshot.block().runtime)?,
                built.call
            );
            let preview = intent
                .preflight(&PreflightCx {
                    view: &snapshot,
                    runtime: &snapshot.block().runtime,
                    clock: &SystemClock,
                    spec: StakeIntoBasket::SPEC,
                    client: &client,
                    dispatch_origin: ORIGIN,
                    fee_payer: AccountId([9; 32]),
                    call: &built.call,
                })
                .await?;
            assert_eq!(preview.effects, [intent.summary()]);
            if matches!(intent.amount_tao, Amount::All) {
                assert_eq!(intent.spend(), Spend::Unbounded);
                assert_eq!(
                    preview.warnings,
                    [
                        "deploys the entire free balance (minus the existential deposit and fee headroom)"
                    ]
                );
                let account = snapshot
                    .block()
                    .runtime
                    .storage_entry("System", "Account")
                    .ok_or_else(|| anyhow::anyhow!("System.Account is absent"))?;
                let origin_key = snapshot
                    .block()
                    .runtime
                    .core()
                    .storage_key(account, &[rtao_core::codec::Value::Str(ORIGIN.to_string())])
                    .map_err(rtao_core::CoreError::from)?;
                let requests = chain.requests();
                let reads = &requests[before..];
                // Typed storage uses the pinned batch RPC even for one key.
                // Assert the effective origin's account, distinct from the
                // preview's fee payer, rather than only the transport method.
                assert_eq!(reads.len(), 1);
                assert_eq!(reads[0].method, "state_queryStorageAt");
                assert_eq!(
                    reads[0].params,
                    json!([
                        [format!("0x{}", hex::encode(origin_key))],
                        format!("0x{}", hex::encode(snapshot.block().hash.0))
                    ])
                );
                assert_eq!(
                    intent.summary(),
                    format!("buy into {HOTKEY}'s basket with ALL free TAO")
                );
            } else {
                assert_eq!(
                    intent.spend(),
                    Spend::Bounded(Balance::<Tao>::from_rao(u64::MAX))
                );
                assert!(preview.warnings.is_empty());
                assert_eq!(chain.requests().len(), before);
            }
            assert!(intent.touches_netuids().is_empty());
            assert!(intent.affects_all_subnets());
            assert!(Policy::default().check(&intent, None).is_empty());
            for allowed in [BTreeSet::new(), BTreeSet::from([NetUid::ROOT, NetUid(1)])] {
                let policy = Policy {
                    allowed_netuids: Some(allowed),
                    ..Default::default()
                };
                assert_eq!(policy.check(&intent, None).len(), 1);
                assert_eq!(
                    policy.check(&intent.safety()?, None),
                    policy.check(&intent, None)
                );
            }
        }
        let bad = StakeIntoBasket {
            hotkey_ss58: HOTKEY.into(),
            amount_tao: Balance::<Alpha>::new(NetUid(3), 1)?.into(),
        };
        assert!(bad.validate().is_err());
        assert_eq!(bad.spend(), Spend::Unbounded);
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn all_deposit_refuses_exhausted_ed_and_fee_headroom() -> anyhow::Result<()> {
        for free in [0, 99, 100, 500_099, 500_100] {
            let (_chain, client, snapshot) = fixture(free, 100, json!([])).await?;
            let intent = StakeIntoBasket {
                hotkey_ss58: HOTKEY.into(),
                amount_tao: Amount::All,
            };
            let error = build(&intent, &snapshot, OriginView::Account(ORIGIN))
                .await
                .err()
                .ok_or_else(|| anyhow::anyhow!("empty all-deposit unexpectedly built"))?;
            assert_eq!(
                error.to_string(),
                format!(
                    "nothing to stake: free balance {} does not cover the existential deposit plus the transaction fee",
                    DynBalance::from_rao(free, NetUid::ROOT)
                )
            );
            client.close().await;
        }
        Ok(())
    }

    #[tokio::test]
    async fn single_rebalance_preserves_root_alpha_units_and_resolves_only_all()
    -> anyhow::Result<()> {
        let (chain, client, snapshot) =
            fixture(0, 0, json!([[0, u64::MAX, 0], [3, 17, 0]])).await?;
        for (origin, destination, amount, expected_amount, floor) in [
            (NetUid::ROOT, NetUid(3), Amount::All, u64::MAX, 11),
            (
                NetUid(3),
                NetUid::ROOT,
                Balance::<Alpha>::new(NetUid(3), 9)?.into(),
                9,
                u64::MAX,
            ),
        ] {
            let floor = DynBalance::from_rao(floor, destination);
            let intent = SwapBasket {
                hotkey_ss58: HOTKEY.into(),
                origin_netuid: origin,
                dest_netuid: destination,
                amount,
                min_amount_out: floor.clone().into(),
            };
            let before = chain.requests().len();
            let built = build(&intent, &snapshot, OriginView::Account(ORIGIN)).await?;
            let mut expected = call_prefix(150);
            expected.extend_from_slice(&origin.0.to_le_bytes());
            expected.extend_from_slice(&destination.0.to_le_bytes());
            expected.extend_from_slice(&expected_amount.to_le_bytes());
            expected.extend_from_slice(&floor.rao.to_le_bytes());
            assert_eq!(built.call.as_bytes(), expected);
            let decoded = decode(&built.call, &snapshot.block().runtime)?;
            assert_eq!(decoded["call_function"], "swap_basket");
            assert_eq!(decoded["call_args"][3]["value"], json!(expected_amount));
            assert_eq!(decoded["call_args"][4]["value"], json!(floor.rao));
            assert_eq!(intent.touches_netuids().as_slice(), [origin, destination]);
            assert_eq!(intent.spend(), Spend::None);
            assert!(
                intent
                    .summary()
                    .ends_with(&format!(" (at least {floor} out)"))
            );
            if matches!(intent.amount, Amount::All) {
                assert!(intent.summary().contains("sell the whole holding"));
                assert!(
                    chain.requests()[before..]
                        .iter()
                        .any(|request| request.method == "state_call")
                );
            } else {
                assert_eq!(chain.requests().len(), before);
            }
        }
        let missing = SwapBasket {
            hotkey_ss58: HOTKEY.into(),
            origin_netuid: NetUid(4),
            dest_netuid: NetUid::ROOT,
            amount: Amount::All,
            min_amount_out: Balance::<Tao>::ZERO.into(),
        };
        assert_eq!(
            build(&missing, &snapshot, OriginView::Account(ORIGIN))
                .await
                .err()
                .map(|error| error.to_string()),
            Some(format!(
                "nothing to sell: {HOTKEY}'s basket holds nothing on netuid 4"
            ))
        );
        let invalid = SwapBasket {
            dest_netuid: missing.origin_netuid,
            ..missing
        };
        let before = chain.requests().len();
        assert_eq!(
            build(&invalid, &snapshot, OriginView::Account(ORIGIN))
                .await
                .err()
                .map(|error| error.to_string()),
            Some("swap_basket: origin and destination netuid must differ".into())
        );
        assert_eq!(chain.requests().len(), before);
        client.close().await;
        Ok(())
    }

    #[test]
    fn basket_leg_constructor_normalizes_exact_money_and_keeps_input_order() -> anyhow::Result<()> {
        let mut values = vec![
            json!({"origin_netuid":"+003","dest_netuid":"-0","amount":"9007199.254740993","min_amount_out":"18446744073.709551615"}),
            json!({"origin_netuid":0,"dest_netuid":"1","amount":1}),
            json!({"origin_netuid":1,"dest_netuid":3,"amount":"0.000000001","min_amount_out":0}),
        ];
        let expected = vec![
            (
                NetUid(3),
                NetUid::ROOT,
                AlphaBalance(9_007_199_254_740_993),
                u64::MAX,
            ),
            (NetUid::ROOT, NetUid(1), AlphaBalance(1_000_000_000), 0),
            (NetUid(1), NetUid(3), AlphaBalance(1), 0),
        ];
        assert_eq!(legs(&values)?, expected);
        canonical_legs(&mut values)?;
        assert_eq!(
            values,
            vec![
                json!({"origin_netuid":3,"dest_netuid":0,"amount":"9007199.254740993","min_amount_out":"18446744073.709551615"}),
                json!({"origin_netuid":0,"dest_netuid":1,"amount":"1","min_amount_out":"0"}),
                json!({"origin_netuid":1,"dest_netuid":3,"amount":"0.000000001","min_amount_out":"0"}),
            ]
        );
        assert_eq!(legs(&values)?, expected);
        let intent = SwapBasketMany {
            hotkey_ss58: HOTKEY.into(),
            legs: values.clone(),
        };
        assert_eq!(
            intent.touches_netuids().as_slice(),
            [NetUid(3), NetUid::ROOT, NetUid(1)]
        );
        assert_eq!(many_json(&intent)["legs"], json!(values));
        let tool = crate::AnyIntent::from_tool(
            "swap_basket_many",
            json!({"hotkey_ss58": HOTKEY.to_string(), "legs": values}),
        )?;
        assert_eq!(tool.to_json()["legs"], many_json(&intent)["legs"]);
        assert_eq!(
            crate::AnyIntent::from_tool("swap_basket_many", tool.to_json())?.to_json(),
            tool.to_json()
        );
        assert_eq!(intent.spend(), Spend::None);
        assert_eq!(
            intent.summary(),
            format!("rebalance {HOTKEY}'s basket atomically across 3 legs")
        );
        let policy = Policy {
            allowed_netuids: Some(BTreeSet::from([NetUid(3)])),
            ..Policy::default()
        };
        assert_eq!(
            policy.check(&intent, None),
            [
                "netuid 0 not in allowed_netuids [3]",
                "netuid 1 not in allowed_netuids [3]"
            ]
        );
        Ok(())
    }

    #[test]
    fn basket_rejects_lossy_subnet_coercion_before_build() {
        for bad in [
            json!(false),
            json!(true),
            json!(null),
            json!(1.0),
            json!(2.9),
            json!("1.0"),
            json!("٣"),
            json!(" 1 "),
            json!("1_0"),
            json!("1e1"),
            json!(-1),
            json!(NetUid::LIMIT),
            json!(65536),
            json!("340282366920938463463374607431768211456"),
        ] {
            for field in ["origin_netuid", "dest_netuid"] {
                let mut row = json!({"origin_netuid":4,"dest_netuid":5,"amount":1});
                row[field] = bad.clone();
                let mut rows = vec![row];
                let original = rows.clone();
                assert!(canonical_legs(&mut rows).is_err(), "{field} = {bad}");
                assert_eq!(rows, original);
                assert!(
                    crate::AnyIntent::from_tool(
                        "swap_basket_many",
                        json!({"hotkey_ss58": HOTKEY.to_string(), "legs": rows}),
                    )
                    .is_err()
                );
            }
        }
    }

    #[test]
    fn basket_checks_all_shapes_then_all_routes_before_amounts() {
        let bad_money = json!({"origin_netuid":1,"dest_netuid":0,"amount":"all"});
        let bad_route = json!({"origin_netuid":2,"dest_netuid":2,"amount":0});
        for (rows, expected) in [
            (
                vec![json!({}), json!(null)],
                "swap_basket_many: leg 1 must be an object",
            ),
            (
                vec![bad_money.clone(), json!({"origin_netuid":1})],
                "missing basket leg field dest_netuid",
            ),
            (
                vec![
                    bad_money.clone(),
                    json!({"origin_netuid":1,"dest_netuid":0,"amount":0,"other":1}),
                ],
                "unknown basket leg field other",
            ),
            (
                vec![bad_money, bad_route],
                "basket leg origin and destination must differ",
            ),
        ] {
            assert_eq!(
                legs(&rows).err().map(|e| e.to_string()),
                Some(expected.into())
            );
        }
    }

    #[test]
    fn basket_leg_constructor_refuses_invalid_shapes_and_amounts_in_order() -> anyhow::Result<()> {
        let valid = json!({"origin_netuid":1,"dest_netuid":0,"amount":0});
        assert_eq!(
            legs(&[]).err().map(|error| error.to_string()),
            Some("swap_basket_many requires 1 to 128 legs".into())
        );
        assert_eq!(
            legs(&vec![valid.clone(); 129])
                .err()
                .map(|error| error.to_string()),
            Some("swap_basket_many requires 1 to 128 legs".into())
        );
        assert_eq!(legs(&vec![valid.clone(); 128])?.len(), 128);
        for (bad, expected) in [
            (json!(null), "swap_basket_many: leg 0 must be an object"),
            (
                json!({"z":1,"a":2}),
                "missing basket leg field origin_netuid",
            ),
            (
                json!({"origin_netuid":1,"dest_netuid":1,"amount":"bad"}),
                "basket leg origin and destination must differ",
            ),
            (
                json!({"origin_netuid":1,"dest_netuid":0,"amount":"all"}),
                "alpha amount for netuid 1 does not accept 'all'.",
            ),
        ] {
            assert_eq!(
                legs(&[bad]).err().map(|error| error.to_string()),
                Some(expected.into())
            );
        }
        for bad in [
            json!(-1),
            json!("18446744073.709551616"),
            json!("NaN"),
            json!("Infinity"),
            json!([]),
            json!({}),
            json!(null),
            json!(true),
            json!(false),
        ] {
            let mut bad_leg = valid.clone();
            bad_leg["amount"] = bad;
            assert!(legs(&[bad_leg]).is_err());
        }
        let floor_all =
            json!({"origin_netuid":0,"dest_netuid":1,"amount":0,"min_amount_out":"all"});
        assert!(legs(&[floor_all]).is_err());
        let wrong_unit = SwapBasket {
            hotkey_ss58: HOTKEY.into(),
            origin_netuid: NetUid(3),
            dest_netuid: NetUid::ROOT,
            amount: Balance::<Tao>::ZERO.into(),
            min_amount_out: Balance::<Tao>::ZERO.into(),
        };
        assert!(wrong_unit.validate().is_err());
        let wrong_floor = SwapBasket {
            amount: Balance::<Alpha>::new(NetUid(3), 0)?.into(),
            min_amount_out: Balance::<Alpha>::new(NetUid(3), 0)?.into(),
            ..wrong_unit
        };
        assert!(wrong_floor.validate().is_err());
        Ok(())
    }

    #[tokio::test]
    async fn multi_rebalance_encodes_ordered_native_tuples_without_state_reads()
    -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture(0, 0, json!([])).await?;
        let intent = SwapBasketMany {
            hotkey_ss58: HOTKEY.into(),
            legs: vec![
                json!({"origin_netuid":3,"dest_netuid":0,"amount":"18446744073.709551615","min_amount_out":"0.000000001"}),
                json!({"origin_netuid":0,"dest_netuid":1,"amount":"0.000000002"}),
            ],
        };
        let requests = chain.requests().len();
        let built = build(&intent, &snapshot, OriginView::Account(ORIGIN)).await?;
        let mut expected = call_prefix(151);
        expected.push(8); // SCALE compact length: two trade tuples.
        for (origin, destination, amount, floor) in [(3u16, 0u16, u64::MAX, 1u64), (0, 1, 2, 0)] {
            expected.extend_from_slice(&origin.to_le_bytes());
            expected.extend_from_slice(&destination.to_le_bytes());
            expected.extend_from_slice(&amount.to_le_bytes());
            expected.extend_from_slice(&floor.to_le_bytes());
        }
        assert_eq!(built.call.as_bytes(), expected);
        assert_eq!(
            CallBytes::decode(&expected, &snapshot.block().runtime)?,
            built.call
        );
        assert!(built.extras.is_empty());
        assert_eq!(chain.requests().len(), requests);
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }
}
