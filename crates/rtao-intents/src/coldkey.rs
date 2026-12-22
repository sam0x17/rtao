// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/coldkey.py @ 8cf229f8ef969389d054a4c161b53ffd164a041f (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/coldkey.py @ 26b0fa5537fa93668b3292f3f00563fcc9e291f3 (Apache-2.0); modified by rtao.
//! Move coldkey ownership or manage a previously announced swap.

use rtao_client::{View, ViewExt};
use rtao_core::{codec::Value, value_ext::ValueExt};
use rtao_primitives::{DynBalance, NetUid, Spend};
use rtao_runtime::{calls::subtensor_module, constants, models::ProxyType, storage};
use rtao_tx::{BuildCx, Built, Intent, IntentError, IntentPreflight, PreflightCx};

pub use crate::{
    ClearColdkeySwapAnnouncement, DisputeColdkeySwap, ReleaseOwnColdkeySwapDestinationReservation,
    SwapColdkey, SwapColdkeyAnnounced,
};

impl Intent for SwapColdkey {
    fn summary(&self) -> String {
        format!(
            "SWAP coldkey to {} (moves all ownership)",
            self.new_coldkey_ss58
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let call = subtensor_module::swap_coldkey(self.new_coldkey_ss58.account());
        Ok(Built::new(call.compose(cx.runtime)?))
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        let account = cx
            .view
            .storage(
                &storage::system::ACCOUNT,
                (self.new_coldkey_ss58.account(),),
            )
            .await?;
        // Finney 601 moved the recyclable fee into configurable storage.
        let cost = if cx
            .runtime
            .storage_entry("TransactionFeeParameters", "ColdkeySwapCost")
            .is_some()
        {
            cx.view
                .storage_dyn("TransactionFeeParameters", "ColdkeySwapCost", &[])
                .await?
                .as_u128()
                .and_then(|value| u64::try_from(value).ok())
                .ok_or_else(|| {
                    IntentError::validation(
                        "TransactionFeeParameters.ColdkeySwapCost is not native u64",
                    )
                })?
        } else {
            cx.view
                .constant(&constants::subtensor_module::KEY_SWAP_COST)
                .await?
                .0
        };
        let balance = |field| {
            account
                .as_core()
                .field("data")
                .and_then(|data| data.field(field))
                .and_then(Value::as_u128)
                .and_then(|value| u64::try_from(value).ok())
                .map(|rao| DynBalance::from_rao(rao, NetUid::ROOT))
                .ok_or_else(|| {
                    IntentError::validation(format!(
                        "System.Account.data.{field} is not native u64"
                    ))
                })
        };
        let facts = vec![
            (
                "Key swap cost".into(),
                format!(
                    "{} recycled on success",
                    DynBalance::from_rao(cost, NetUid::ROOT).to_python_string()
                ),
            ),
            (
                "Destination free TAO".into(),
                balance("free")?.to_python_string(),
            ),
            (
                "Destination reserved TAO".into(),
                balance("reserved")?.to_python_string(),
            ),
        ];
        let effects = std::iter::once(self.summary())
            .chain(facts.iter().map(|(key, value)| format!("{key}: {value}")))
            .collect();
        Ok(IntentPreflight {
            facts,
            effects,
            warnings: self.warnings(cx).await?,
            blocks: self.blocks(cx).await?,
            ..Default::default()
        })
    }

    async fn warnings<V: View + ?Sized>(
        &self,
        _cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        Ok(vec![
            "irreversible: balance, stake, and subnet ownership move to the new coldkey".into(),
            "make sure you control the new coldkey and have its mnemonic backed up".into(),
            "if the destination already holds assets, the swap merges into it".into(),
        ])
    }

    async fn blocks<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        if cx.fee_payer == cx.dispatch_origin {
            return Ok(vec![]);
        }
        let (grants, _) = cx
            .view
            .storage(&storage::proxy::PROXIES, (cx.dispatch_origin,))
            .await?;
        let mut applicable = grants
            .iter()
            .filter(|grant| grant.delegate == cx.fee_payer)
            .peekable();
        if applicable.peek().is_some()
            && !applicable.any(|grant| grant.proxy_type == ProxyType::Any && grant.delay == 0)
        {
            return Ok(vec![
                "a proxied coldkey swap needs an Any proxy grant with delay 0".into(),
            ]);
        }
        Ok(vec![])
    }

    fn spend(&self) -> Spend {
        Spend::Unbounded
    }

    fn affects_all_subnets(&self) -> bool {
        true
    }
}

impl Intent for SwapColdkeyAnnounced {
    fn summary(&self) -> String {
        format!(
            "SWAP coldkey to {} (moves all ownership)",
            self.new_coldkey_ss58
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        crate::generated::passthrough::swap_coldkey_announced(self, cx).await
    }

    async fn warnings<V: View + ?Sized>(
        &self,
        _cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        Ok(vec![
            "irreversible: balance, stake, and subnet ownership move to the new coldkey".into(),
            "the new coldkey must match the announced hash exactly".into(),
        ])
    }

    fn spend(&self) -> Spend {
        Spend::Unbounded
    }

    fn affects_all_subnets(&self) -> bool {
        true
    }
}

impl Intent for ClearColdkeySwapAnnouncement {
    fn summary(&self) -> String {
        "clear the pending coldkey swap announcement".into()
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        crate::generated::passthrough::clear_coldkey_swap_announcement(self, cx).await
    }
}

impl Intent for ReleaseOwnColdkeySwapDestinationReservation {
    fn summary(&self) -> String {
        "release this account's coldkey-swap destination reservation".into()
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        crate::generated::passthrough::release_own_coldkey_swap_destination_reservation(self, cx)
            .await
    }
}

impl Intent for DisputeColdkeySwap {
    fn summary(&self) -> String {
        "dispute the pending coldkey swap (freezes it for governance)".into()
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        crate::generated::passthrough::dispute_coldkey_swap(self, cx).await
    }

    async fn warnings<V: View + ?Sized>(
        &self,
        _cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        Ok(vec![
            "blocks the swap until the triumvirate resolves the dispute".into(),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtao_client::{BlockRef, Client, ClientConfig, DynView, Network, Snapshot};
    use rtao_core::runtime::Runtime;
    use rtao_primitives::{AccountId, Spend, Ss58Address};
    use rtao_runtime::{CallBytes, RuntimeHandle};
    use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};
    use rtao_tx::{DynIntent, OriginView, SystemClock};
    use serde_json::{Value, json};

    const ORIGIN: AccountId = AccountId([7; 32]);

    async fn fixture() -> anyhow::Result<(FakeChain, Client, Snapshot)> {
        fixture_with_state(FakeState::try_default()?).await
    }

    async fn fixture_with_state(state: FakeState) -> anyhow::Result<(FakeChain, Client, Snapshot)> {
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
        let decoded = runtime
            .core()
            .decode_spec(&rtao_core::runtime::TypeSpec::Call, call.as_bytes(), true)
            .map_err(rtao_core::CoreError::from)?;
        Ok(rtao_core::codec::value::to_corpus_json(&decoded))
    }

    #[tokio::test]
    async fn immediate_swap_uses_pinned_balances_and_requires_a_zero_delay_any_grant()
    -> anyhow::Result<()> {
        let intent = SwapColdkey {
            new_coldkey_ss58: AccountId([10; 32]).to_string().parse()?,
            hashed_descriptor: None,
        };
        assert_eq!(intent.spend(), Spend::Unbounded);
        assert!(intent.affects_all_subnets());
        let runtime = Runtime::parse(
            include_bytes!("../../../vendor/metadata/finney/600.v15.scale"),
            600,
            3,
            42,
        )?;
        check_immediate_swap(FakeState::try_finney(runtime)?, &intent, "τ0.100000000").await
    }

    #[tokio::test]
    async fn immediate_swap_previews_the_configured_and_default_costs_on_runtime_601()
    -> anyhow::Result<()> {
        let intent = SwapColdkey {
            new_coldkey_ss58: AccountId([10; 32]).to_string().parse()?,
            hashed_descriptor: None,
        };
        for (stored, expected) in [
            (Some(2_500_000_000_u64), "τ2.500000000"),
            (Some(0), "τ0.000000000"),
            (None, "τ0.100000000"),
        ] {
            let runtime = Runtime::parse(
                include_bytes!("../../../vendor/metadata/finney/601.v15.scale"),
                601,
                3,
                42,
            )?;
            let entry = runtime
                .storage_entry("TransactionFeeParameters", "ColdkeySwapCost")
                .ok_or_else(|| anyhow::anyhow!("missing coldkey swap cost storage"))?;
            let key = runtime.storage_key(entry, &[])?;
            let mut state = FakeState::try_finney(runtime)?;
            state.seed_encoded(key, stored.map(|rao| rao.to_le_bytes().to_vec()));
            check_immediate_swap(state, &intent, expected).await?;
        }
        Ok(())
    }

    async fn check_immediate_swap(
        state: FakeState,
        intent: &SwapColdkey,
        swap_cost: &str,
    ) -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture_with_state(state).await?;
        let runtime = &snapshot.block().runtime;
        let destination = intent.new_coldkey_ss58.account();
        let delegate = AccountId([11; 32]);
        let intent = intent as &dyn DynIntent;
        let call = intent
            .build_dyn(&BuildCx {
                view: &snapshot as &dyn DynView,
                origin: OriginView::Account(ORIGIN),
                runtime,
                clock: &SystemClock,
                spec: intent.spec(),
            })
            .await?
            .call;
        let decoded = decode(&call, runtime)?;
        assert_eq!(decoded["call_function"], "swap_coldkey");
        assert_eq!(decoded["call_args"][0]["name"], "destination_coldkey");
        assert_eq!(decoded["call_args"][0]["value"], json!(destination));
        chain.mutate_state(|state| {
            state.seed_python(
                "System",
                "Account",
                &[json!(destination)],
                json!({"data":{"free":1_000_000_000_u64,"reserved":2_000_000_000_u64}}),
            )
        })?;
        for (grant, delay, permitted) in [
            ("NonTransfer", 0, false),
            ("Any", 1, false),
            ("Any", 0, true),
        ] {
            chain.mutate_state(|state| {
                state.seed_python(
                    "Proxy",
                    "Proxies",
                    &[json!(ORIGIN)],
                    json!([[{"delegate":delegate,"proxy_type":grant,"delay":delay}],0]),
                )
            })?;
            let preview = intent
                .preflight_dyn(&PreflightCx {
                    view: &snapshot as &dyn DynView,
                    runtime,
                    clock: &SystemClock,
                    spec: intent.spec(),
                    client: &client,
                    dispatch_origin: ORIGIN,
                    fee_payer: delegate,
                    call: &call,
                })
                .await?;
            assert_eq!(preview.blocks.is_empty(), permitted);
            assert_eq!(
                preview.facts,
                vec![
                    (
                        "Key swap cost".into(),
                        format!("{swap_cost} recycled on success")
                    ),
                    ("Destination free TAO".into(), "τ1.000000000".into()),
                    ("Destination reserved TAO".into(), "τ2.000000000".into()),
                ]
            );
            assert_eq!(preview.effects.len(), 4);
        }
        client.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn coldkey_swaps_keep_ss58_spelling_but_encode_one_account_across_prefixes()
    -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture().await?;
        let runtime = &snapshot.block().runtime;
        let requests = chain.requests().len();
        let account = AccountId::ZERO;
        let mut swapped = vec![7, 126];
        swapped.extend_from_slice(account.as_bytes());
        // The pinned core accepts registered network formats; arbitrary custom
        // prefixes can be rendered but are refused by its SS58 parser.
        for prefix in [0, 2, 42, 110] {
            let spelling = account.to_ss58(prefix);
            let swap = SwapColdkeyAnnounced {
                new_coldkey_ss58: spelling.parse()?,
            };
            let intent = &swap as &dyn DynIntent;
            let summary = format!("SWAP coldkey to {spelling} (moves all ownership)");
            let bytes = swapped.as_slice();
            assert_eq!(intent.summary_dyn(), summary);
            assert_eq!(intent.to_json_dyn()["new_coldkey_ss58"], spelling);
            assert_eq!(
                crate::AnyIntent::from_tool(intent.spec().name, intent.to_json_dyn())?.to_json(),
                intent.to_json_dyn()
            );
            let built = intent
                .build_dyn(&BuildCx {
                    view: &snapshot as &dyn DynView,
                    origin: OriginView::Account(ORIGIN),
                    runtime,
                    clock: &SystemClock,
                    spec: intent.spec(),
                })
                .await?;
            assert_eq!(built.call.as_bytes(), bytes);
            assert_eq!(CallBytes::decode(bytes, runtime)?, built.call);
            assert!(built.extras.is_empty());
            let decoded = decode(&built.call, runtime)?;
            assert_eq!(decoded["call_module"], "SubtensorModule");
            assert_eq!(decoded["call_function"], "swap_coldkey_announced");
            assert_eq!(decoded["call_args"][0]["name"], "new_coldkey");
            assert_eq!(decoded["call_args"][0]["value"], json!(account.to_string()));
        }
        let unknown_format = account.to_ss58(1000);
        assert!(unknown_format.parse::<Ss58Address>().is_err());
        assert!(
            crate::AnyIntent::from_tool(
                "swap_coldkey_announced",
                json!({"new_coldkey_ss58":unknown_format}),
            )
            .is_err()
        );
        assert!(
            crate::AnyIntent::from_tool(
                "announce_coldkey_swap",
                json!({"new_coldkey_ss58":account.to_ss58(42)}),
            )
            .is_err()
        );
        assert_eq!(chain.requests().len(), requests);
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn coldkey_clear_dispute_and_release_encode_exact_zero_argument_calls()
    -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture().await?;
        let runtime = &snapshot.block().runtime;
        let requests = chain.requests().len();
        let clear = ClearColdkeySwapAnnouncement {};
        let dispute = DisputeColdkeySwap {};
        let release = ReleaseOwnColdkeySwapDestinationReservation {};
        for (intent, bytes) in [
            (&clear as &dyn DynIntent, [7u8, 133]),
            (&dispute as &dyn DynIntent, [7u8, 127]),
            (&release as &dyn DynIntent, [7u8, 154]),
        ] {
            let built = intent
                .build_dyn(&BuildCx {
                    view: &snapshot as &dyn DynView,
                    origin: OriginView::Account(ORIGIN),
                    runtime,
                    clock: &SystemClock,
                    spec: intent.spec(),
                })
                .await?;
            assert_eq!(built.call.as_bytes(), bytes.as_slice());
            assert_eq!(CallBytes::decode(&bytes, runtime)?, built.call);
            assert!(built.extras.is_empty());
            let decoded = decode(&built.call, runtime)?;
            assert_eq!(decoded["call_module"], "SubtensorModule");
            assert_eq!(decoded["call_function"], intent.spec().name);
            assert_eq!(decoded["call_args"], json!([]));
        }
        assert_eq!(chain.requests().len(), requests);
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn coldkey_preflights_keep_exact_warnings_and_inherited_policy_facts()
    -> anyhow::Result<()> {
        let (chain, client, snapshot) = fixture().await?;
        let runtime = &snapshot.block().runtime;
        let requests = chain.requests().len();
        let address: Ss58Address = AccountId::ZERO.into();
        let swap = SwapColdkeyAnnounced {
            new_coldkey_ss58: address.clone(),
        };
        let clear = ClearColdkeySwapAnnouncement {};
        let dispute = DisputeColdkeySwap {};
        let release = ReleaseOwnColdkeySwapDestinationReservation {};
        for (intent, summary, warnings, all_subnets) in [
            (
                &swap as &dyn DynIntent,
                format!("SWAP coldkey to {address} (moves all ownership)"),
                vec![
                    "irreversible: balance, stake, and subnet ownership move to the new coldkey",
                    "the new coldkey must match the announced hash exactly",
                ],
                true,
            ),
            (
                &clear as &dyn DynIntent,
                "clear the pending coldkey swap announcement".into(),
                vec![],
                false,
            ),
            (
                &dispute as &dyn DynIntent,
                "dispute the pending coldkey swap (freezes it for governance)".into(),
                vec!["blocks the swap until the triumvirate resolves the dispute"],
                false,
            ),
            (
                &release as &dyn DynIntent,
                "release this account's coldkey-swap destination reservation".into(),
                vec![],
                false,
            ),
        ] {
            intent.validate_dyn()?;
            let built = intent
                .build_dyn(&BuildCx {
                    view: &snapshot as &dyn DynView,
                    origin: OriginView::Account(ORIGIN),
                    runtime,
                    clock: &SystemClock,
                    spec: intent.spec(),
                })
                .await?;
            let preview = intent
                .preflight_dyn(&PreflightCx {
                    view: &snapshot as &dyn DynView,
                    runtime,
                    clock: &SystemClock,
                    spec: intent.spec(),
                    client: &client,
                    dispatch_origin: ORIGIN,
                    fee_payer: ORIGIN,
                    call: &built.call,
                })
                .await?;
            assert_eq!(preview.effects, vec![summary]);
            assert_eq!(preview.warnings, warnings);
            assert!(preview.blocks.is_empty());
            assert!(preview.required_free.is_none());
            assert!(preview.available_free.is_none());
            assert!(preview.estimated_fee.is_none());
            assert!(preview.facts.is_empty());
            assert_eq!(
                intent.spend_dyn(),
                if all_subnets {
                    Spend::Unbounded
                } else {
                    Spend::None
                }
            );
            assert_eq!(intent.affects_all_subnets_dyn(), all_subnets);
            assert!(intent.touches_netuids_dyn().is_empty());
            assert_eq!(intent.spec().signer, "coldkey");
            assert_eq!(intent.spec().origin, "signed");
            assert!(intent.spec().verify.is_none());
            assert!(intent.spec().all_amount_fields.is_empty());
            assert_eq!(
                crate::AnyIntent::from_tool(intent.spec().name, intent.to_json_dyn())?.to_json(),
                intent.to_json_dyn()
            );
        }
        assert_eq!(chain.requests().len(), requests);
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[test]
    fn coldkey_tool_inputs_reject_unknown_missing_and_malformed_fields() {
        for op in ["announce_coldkey_swap", "swap_coldkey_announced"] {
            for args in [
                json!({}),
                json!({"new_coldkey_ss58":"invalid address"}),
                json!({"new_coldkey_ss58":null}),
                json!({"new_coldkey_ss58":AccountId::ZERO.to_string(),"unexpected":true}),
            ] {
                assert!(crate::AnyIntent::from_tool(op, args).is_err(), "{op}");
            }
        }
        for op in [
            "clear_coldkey_swap_announcement",
            "dispute_coldkey_swap",
            "release_own_coldkey_swap_destination_reservation",
        ] {
            assert!(crate::AnyIntent::from_tool(op, json!({})).is_ok(), "{op}");
            for args in [json!({"unexpected":true}), json!([])] {
                assert!(crate::AnyIntent::from_tool(op, args).is_err(), "{op}");
            }
        }
    }
}
