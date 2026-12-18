// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_lending_commands.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
//! Root lending calls and readback through an encoded fake Finney runtime.
#![cfg(feature = "lending_admin")]

use anyhow::{Context, Result};
use rtao_client::{BlockRef, Client, ClientConfig, Network};
use rtao_core::{codec::value::to_corpus_json, runtime::TypeSpec};
use rtao_intents::AnyIntent;
use rtao_primitives::AccountId;
use rtao_signer::{BoxFuture, DynKeySource, KeyView, Signer, SignerError, SignerRole};
use rtao_testkit::{FakeChain, FakeState, fixtures::catalog_samples::COLD, rpc::RpcClient};
use rtao_tx::{Executor, PlanOptions};
use serde_json::{Value, json};
use std::sync::Arc;

struct PublicSudo;

impl KeyView for PublicSudo {
    fn coldkey_address(&self) -> Result<AccountId, SignerError> {
        Ok(COLD)
    }

    fn hotkey_address(&self) -> Result<AccountId, SignerError> {
        Ok(COLD)
    }

    fn hotkey_public_key(&self) -> Result<[u8; 32], SignerError> {
        Ok(COLD.0)
    }
}

impl DynKeySource for PublicSudo {
    #[allow(clippy::panic)]
    fn signer_for<'a>(
        &'a self,
        _: SignerRole,
    ) -> BoxFuture<'a, Result<Arc<dyn Signer>, SignerError>> {
        panic!("planning must not acquire a signer")
    }
}

async fn fixture() -> Result<(Client, FakeChain)> {
    let mut state = FakeState::try_default()?;
    state.seed_python("Sudo", "Key", &[], json!(COLD.to_string()))?;
    state.seed_runtime(
        "LendingRuntimeApi",
        "params",
        json!({
            "is_shorting_enabled": true,
            "short": {
                "cover_bps": 40_000,
                "max_short_share_bps": 5_000,
                "max_short_duration_blocks": 40_000,
            },
            "lending": {
                "min_notional": 200_000_001,
                "apr_bps": 1_800,
                "yield_margin_bps": 0,
                "rate_cap_bps": 20_000,
                "charge_interval_blocks": 1_800,
            },
        }),
    )?;
    state.seed_runtime(
        "LendingRuntimeApi",
        "long_params",
        json!({
            "is_longing_enabled": true,
            "is_buy_longing_enabled": false,
            "long": {
                "dump_cover_bps": 15_000,
                "max_long_share_bps": 20_000,
                "max_long_duration_blocks": 40_000,
                "apr_bps": 1_800,
                "rate_cap_bps": 20_000,
            },
        }),
    )?;
    let chain = FakeChain::from_state(state);
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    let client = Client::from_rpc(RpcClient::new(chain.clone()), config).await?;
    Ok((client, chain))
}

fn sudo_call(runtime: &rtao_runtime::RuntimeHandle, bytes: &[u8]) -> Result<Value> {
    let decoded = runtime
        .core()
        .decode_spec(&TypeSpec::Call, bytes, true)
        .map_err(rtao_core::CoreError::from)?;
    let outer = to_corpus_json(&decoded);
    assert_eq!(outer["call_module"], "Sudo");
    assert_eq!(outer["call_function"], "sudo");
    let inner = outer["call_args"]
        .as_array()
        .and_then(|args| args.first())
        .context("sudo RuntimeCall")?;
    assert_eq!(inner["value"]["call_module"], "Lending");
    Ok(inner["value"].clone())
}

#[tokio::test]
async fn switches_and_multipliers_are_distinct_root_calls() -> Result<()> {
    let (client, chain) = fixture().await?;
    let snapshot = client.at(BlockRef::Finalized).await?;
    let runtime = &snapshot.block().runtime;
    for (op, call, input, encoded) in [
        (
            "set_shorting_enabled",
            "set_is_shorting_enabled",
            json!({"enabled":false}),
            json!(false),
        ),
        (
            "set_longing_enabled",
            "set_is_longing_enabled",
            json!({"enabled":true}),
            json!(true),
        ),
        (
            "set_buy_longing_enabled",
            "set_is_buy_longing_enabled",
            json!({"enabled":false}),
            json!(false),
        ),
        (
            "set_short_funding",
            "set_short_funding",
            json!({"kind":" MINT "}),
            json!("Mint"),
        ),
        (
            "set_short_funding",
            "set_short_funding",
            json!({"kind":"lift"}),
            json!("Lift"),
        ),
        (
            "set_short_yield_per_root_proportion",
            "set_short_yield_per_root_proportion",
            json!({"multiplier":0}),
            json!(0),
        ),
        (
            "set_long_yield_per_root_proportion",
            "set_long_yield_per_root_proportion",
            json!({"multiplier":1000}),
            json!(1000),
        ),
    ] {
        let intent = AnyIntent::from_tool(op, input)?;
        assert!(matches!(
            (op, &intent),
            ("set_shorting_enabled", AnyIntent::SetShortingEnabled(_))
                | ("set_longing_enabled", AnyIntent::SetLongingEnabled(_))
                | (
                    "set_buy_longing_enabled",
                    AnyIntent::SetBuyLongingEnabled(_)
                )
                | ("set_short_funding", AnyIntent::SetShortFunding(_))
                | (
                    "set_short_yield_per_root_proportion",
                    AnyIntent::SetShortYieldPerRootProportion(_)
                )
                | (
                    "set_long_yield_per_root_proportion",
                    AnyIntent::SetLongYieldPerRootProportion(_)
                )
        ));
        if op == "set_short_funding" {
            assert_eq!(
                intent.to_json()["kind"],
                encoded.as_str().context("variant")?.to_ascii_lowercase()
            );
        }
        let plan = Executor::new(client.clone())
            .plan_dyn(intent.as_dyn(), &PublicSudo, &PlanOptions::default())
            .await?;
        assert_eq!(plan.signer, SignerRole::Coldkey);
        let inner = sudo_call(runtime, plan.call().as_bytes())?;
        assert_eq!(inner["call_function"], call);
        let arg = &inner["call_args"][0]["value"];
        assert!(
            arg == &encoded || encoded.as_str().is_some_and(|kind| arg.get(kind).is_some()),
            "{inner}"
        );
    }
    assert!(chain.mutate_state(|state| state.submissions.is_empty()));
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn parameter_plans_merge_the_pinned_group_and_explain_rate_changes() -> Result<()> {
    let (client, _) = fixture().await?;
    let snapshot = client.at(BlockRef::Finalized).await?;
    let runtime = &snapshot.block().runtime;
    for (op, input, omitted, unchanged) in [
        (
            "set_short_params",
            json!({"cover_bps":55_000}),
            "max_short_duration_blocks",
            40_000,
        ),
        (
            "set_long_params",
            json!({"apr_bps":2_000}),
            "dump_cover_bps",
            15_000,
        ),
        (
            "set_lending_params",
            json!({"apr_bps":2_000, "min_notional_tao":"0.300000001"}),
            "charge_interval_blocks",
            1_800,
        ),
    ] {
        let intent = AnyIntent::from_tool(op, input)?;
        assert!(matches!(
            (op, &intent),
            ("set_short_params", AnyIntent::SetShortParams(_))
                | ("set_long_params", AnyIntent::SetLongParams(_))
                | ("set_lending_params", AnyIntent::SetLendingParams(_))
        ));
        assert!(intent.as_dyn().requires_build_for_policy_dyn());
        let (plan, review) = Executor::new(client.clone())
            .plan_and_preflight_dyn(intent.as_dyn(), &PublicSudo, &PlanOptions::default())
            .await?;
        let inner = sudo_call(runtime, plan.call().as_bytes())?;
        assert_eq!(inner["call_function"], op);
        let encoded = &inner["call_args"][0]["value"];
        assert_eq!(encoded[omitted], unchanged);
        assert_eq!(*encoded, review.preview["new"]);
        assert_eq!(review.preview["in_force"][omitted], unchanged);
        assert_eq!(review.facts_title.as_str(), "Parameters");
        if op == "set_lending_params" {
            assert_eq!(encoded["min_notional"], 300_000_001);
            assert_eq!(encoded["apr_bps"], 2_000);
            assert!(
                review
                    .warnings
                    .iter()
                    .any(|text| text.contains("open positions pay the higher rate"))
            );
        } else {
            assert!(review.warnings.is_empty());
        }
    }
    let invalid = AnyIntent::from_tool("set_long_params", json!({"rate_cap_bps":100}))?;
    let err = Executor::new(client.clone())
        .plan_dyn(invalid.as_dyn(), &PublicSudo, &PlanOptions::default())
        .await;
    assert!(err.is_err_and(|err| err.to_string().contains("at least apr_bps")));
    client.close().await;
    Ok(())
}

#[test]
fn invalid_root_inputs_are_refused_before_planning() {
    for (op, input, diagnostic) in [
        ("set_short_funding", json!({"kind":"borrow"}), "lift, mint"),
        (
            "set_short_yield_per_root_proportion",
            json!({"multiplier":1001}),
            "0 to 1,000",
        ),
        ("set_long_params", json!({}), "at least one parameter"),
        ("set_short_params", json!({"cover_bps":9999}), "10,000"),
        (
            "set_lending_params",
            json!({"min_notional_tao":"all"}),
            "all",
        ),
    ] {
        assert!(
            AnyIntent::from_tool(op, input).is_err_and(|err| err.to_string().contains(diagnostic)),
            "{op}"
        );
    }
}
