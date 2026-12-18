// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/lending.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
//! State-aware lending closes and preservation of approved short limits.
#![cfg(feature = "lending")]
#![allow(clippy::unwrap_used)]

use anyhow::Result;
use rtao_client::{BlockRef, Client, ClientConfig, Network, Snapshot};
use rtao_intents::{CloseBuyLong, CloseLong, CloseShort};
use rtao_primitives::{AccountId, NetUid, Ratio};
use rtao_signer::{Coldkey, SignerRole};
use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};
use rtao_tx::{
    BuildCx, Built, FactsTitle, Intent, IntentError, IntentPreflight, OriginView, PreflightCx,
    Signed, Spend, SystemClock, pinned,
};
use serde_json::{Value, json};

const API: &str = "LendingRuntimeApi";
const HOLDER: AccountId = AccountId([1; 32]);
const PAYER: AccountId = AccountId([2; 32]);
const SUBNET: NetUid = NetUid(7);
const RAO: u64 = 1_000_000_000;

fn short_result(cost: u64) -> Value {
    json!({"Ok": {"interest": 2, "cost": cost, "refund": 5}})
}

async fn fixture(free: u64, cost: u64) -> Result<(Client, Snapshot, FakeChain)> {
    let mut state = FakeState::try_default()?;
    for (account, amount) in [(HOLDER, free), (PAYER, 20 * RAO)] {
        state.seed_python(
            "System",
            "Account",
            &[json!(account)],
            json!({"data": {"free": amount}}),
        )?;
    }
    state.seed_runtime(API, "quote_close_short", short_result(cost))?;
    state.seed_runtime(
        API,
        "quote_close_long",
        json!({"Ok": {
            "interest_burned": 9, "alpha_sold": 12, "lifted_tao": RAO,
            "collateral_returned": 300_000_000, "lifted_alpha": 20,
        }}),
    )?;
    state.seed_runtime(
        API,
        "quote_close_buy_long",
        json!({"Ok": {
            "interest_burned": 9, "interest_alpha_sold": 12, "lifted_tao": RAO,
            "collateral_returned": 300_000_000, "lifted_alpha": 20, "alpha_sold": 1_100_000_000u64,
        }}),
    )?;
    let chain = FakeChain::from_state(state);
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    let client = Client::from_rpc(RpcClient::new(chain.clone()), config).await?;
    let snapshot = client.at(BlockRef::Finalized).await?;
    Ok((client, snapshot, chain))
}

async fn build<I: Intent>(intent: &I, snapshot: &Snapshot) -> Result<Built, IntentError> {
    intent
        .build(&BuildCx {
            view: snapshot,
            origin: OriginView::Account(HOLDER),
            runtime: &snapshot.block().runtime,
            clock: &SystemClock,
            spec: I::SPEC,
        })
        .await
}

async fn preview<I: Intent>(
    intent: &I,
    snapshot: &Snapshot,
    built: &Built,
    client: &Client,
) -> Result<IntentPreflight, IntentError> {
    intent
        .preflight(&PreflightCx {
            view: snapshot,
            runtime: &snapshot.block().runtime,
            clock: &SystemClock,
            spec: I::SPEC,
            client,
            dispatch_origin: HOLDER,
            fee_payer: PAYER,
            call: &built.call,
        })
        .await
}

fn assert_policy<I: Intent<Role = Coldkey, Origin = Signed>>(
    intent: &I,
    spend: Spend,
    shield_default: bool,
) -> Result<()> {
    assert_eq!(intent.signer_role()?, SignerRole::Coldkey);
    assert_eq!(intent.touches_netuids().as_slice(), &[SUBNET]);
    assert_eq!(intent.spend(), spend);
    assert_eq!(I::SPEC.mev_shield_default, shield_default);
    assert!(!I::SPEC.mev_shield_required);
    Ok(())
}

#[tokio::test]
async fn short_close_bounds_buyback_and_keeps_the_approved_cap() -> Result<()> {
    let (client, snapshot, chain) = fixture(0, RAO + 1).await?;
    let short: CloseShort = serde_json::from_value(json!({"netuid": SUBNET}))?;
    assert_policy(&short, Spend::None, true)?;
    let approved = build(&short, &snapshot).await?;
    let composed = |netuid, cap| {
        rtao_runtime::calls::lending::close_short(netuid, cap)
            .compose(&snapshot.block().runtime)
            .unwrap()
    };
    assert_eq!(
        approved.call.as_bytes(),
        composed(SUBNET, 1_050_000_002).as_bytes()
    );
    for (fraction, expected) in [(0.0, RAO + 1), (0.10, 1_100_000_002), (0.02, 1_020_000_002)] {
        let intent = CloseShort {
            netuid: SUBNET,
            rate_tolerance: Ratio::new(fraction)?,
        };
        assert_eq!(
            build(&intent, &snapshot).await?.call.as_bytes(),
            composed(SUBNET, expected).as_bytes()
        );
    }
    for fraction in [-0.01, 1.0] {
        let intent = CloseShort {
            netuid: SUBNET,
            rate_tolerance: Ratio::new(fraction)?,
        };
        assert!(build(&intent, &snapshot).await.is_err());
    }

    let shown = preview(&short, &snapshot, &approved, &client).await?;
    assert_eq!(shown.facts_title, FactsTitle::Quote);
    assert_eq!(
        shown.preview,
        json!({
            "interest_tao": "0.000000002",
            "buyback_cost_tao": "1.000000001",
            "max_tao_in": "1.050000002",
            "refund_tao": "0.000000005",
        })
        .as_object()
        .unwrap()
        .clone()
    );
    assert!(shown.blocks.is_empty());
    assert!(
        shown
            .effects
            .iter()
            .any(|effect| effect.starts_with("most accepted:"))
    );
    let args = [HOLDER.0.as_slice(), &SUBNET.0.to_le_bytes()].concat();
    assert!(chain.requests().iter().any(|request| {
        request.method == "state_call"
            && request.params[0] == "LendingRuntimeApi_quote_close_short"
            && request.params[1] == format!("0x{}", hex::encode(&args))
    }));

    chain.mutate_state(|state| {
        state
            .seed_runtime(API, "quote_close_short", short_result(2 * RAO))
            .unwrap()
    });
    let fresh = build(&short, &snapshot).await?;
    assert_ne!(fresh.call.as_bytes(), approved.call.as_bytes());
    let inputs = pinned::PinnedInputs::decode(&approved.call, &snapshot.block().runtime)?;
    let rebuilt = pinned::scope(inputs, build(&short, &snapshot)).await?;
    assert_eq!(rebuilt.call.as_bytes(), approved.call.as_bytes());
    let other = CloseShort {
        netuid: NetUid(8),
        rate_tolerance: short.rate_tolerance,
    };
    let inputs = pinned::PinnedInputs::decode(&approved.call, &snapshot.block().runtime)?;
    let changed = pinned::scope(inputs, build(&other, &snapshot)).await?;
    assert_ne!(changed.call.as_bytes(), approved.call.as_bytes());

    chain.mutate_state(|state| {
        state
            .seed_runtime(API, "quote_close_short", short_result(u64::MAX))
            .unwrap()
    });
    assert!(
        build(&short, &snapshot)
            .await
            .unwrap_err()
            .to_string()
            .contains("exceeds native u64")
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn closing_long_and_buying_long_use_their_respective_repayment_sources() -> Result<()> {
    let (client, snapshot, chain) = fixture(0, RAO).await?;
    let long = CloseLong { netuid: SUBNET };
    let buying = CloseBuyLong { netuid: SUBNET };
    assert_policy(&long, Spend::Unbounded, false)?;
    assert_policy(&buying, Spend::None, true)?;
    let l = build(&long, &snapshot).await?;
    let b = build(&buying, &snapshot).await?;
    let runtime = &snapshot.block().runtime;
    assert_eq!(
        l.call.as_bytes(),
        rtao_runtime::calls::lending::close_long(SUBNET)
            .compose(runtime)?
            .as_bytes()
    );
    assert_eq!(
        b.call.as_bytes(),
        rtao_runtime::calls::lending::close_buy_long(SUBNET)
            .compose(runtime)?
            .as_bytes()
    );
    let long_preview = preview(&long, &snapshot, &l, &client).await?;
    assert_eq!(long_preview.facts_title, FactsTitle::Quote);
    assert_eq!(long_preview.blocks.len(), 1);
    assert!(long_preview.blocks[0].contains("more TAO"));
    assert_eq!(long_preview.preview["repay_tao"], "1");
    assert_eq!(long_preview.preview["collateral_returned_alpha"], "0.3");
    assert!(!long_preview.preview.contains_key("repay_alpha_sold"));
    let buying_preview = preview(&buying, &snapshot, &b, &client).await?;
    assert_eq!(buying_preview.facts_title, FactsTitle::Quote);
    assert!(buying_preview.blocks.is_empty());
    assert_eq!(buying_preview.preview["repay_tao"], "1");
    assert_eq!(buying_preview.preview["repay_alpha_sold"], "1.1");
    assert_eq!(buying_preview.preview["collateral_returned_alpha"], "0.3");

    chain.mutate_state(|state| {
        state
            .seed_python(
                "System",
                "Account",
                &[json!(HOLDER)],
                json!({"data": {"free": RAO}}),
            )
            .unwrap();
    });
    assert!(
        preview(&long, &snapshot, &l, &client)
            .await?
            .blocks
            .is_empty()
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn lending_failures_keep_the_runtime_error_names() -> Result<()> {
    let (client, snapshot, chain) = fixture(RAO, RAO).await?;
    for (method, index) in [("quote_close_short", 5), ("quote_close_buy_long", 13)] {
        chain.mutate_state(|state| {
            state
                .seed_runtime(
                    API,
                    method,
                    json!({"Err": {"Module": {
                        "index": 35, "error": [index, 0, 0, 0],
                    }}}),
                )
                .unwrap();
        });
    }
    let short: CloseShort = serde_json::from_value(json!({"netuid": SUBNET}))?;
    assert!(
        matches!(&build(&short, &snapshot).await, Err(IntentError::Chain(error)) if error.name.as_deref() == Some("NoPosition"))
    );
    let buying = CloseBuyLong { netuid: SUBNET };
    let built = build(&buying, &snapshot).await?;
    assert!(
        matches!(&preview(&buying, &snapshot, &built, &client).await, Err(IntentError::Chain(error)) if error.name.as_deref() == Some("CloseInsolvent"))
    );
    client.close().await;
    Ok(())
}
