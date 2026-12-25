// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_lending_commands.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
//! Pinned sizing, review, and policy for the two long opening intents.
#![cfg(feature = "lending")]
#![allow(clippy::expect_used)]

use anyhow::Result;
use rtao_client::{BlockRef, Client, ClientConfig, Network, Snapshot};
use rtao_core::{ops::runtime_api::runtime_api_method, runtime::TypeSpec};
use rtao_intents::{OpenBuyLong, OpenLong};
use rtao_primitives::{AccountId, NetUid};
use rtao_runtime::calls::lending;
use rtao_testkit::{FakeChain, FakeState, fakes::fill_defaults, rpc::RpcClient};
use rtao_tx::{
    BuildCx, Built, Intent, IntentPreflight, OriginView, PreflightCx, Spend, SystemClock, pinned,
};
use serde_json::{Value, json};

const API: &str = "LendingRuntimeApi";
const ORIGIN: AccountId = AccountId([11; 32]);
const PAYER: AccountId = AccountId([12; 32]);
const HOTKEY: AccountId = AccountId([13; 32]);
const SUBNET: NetUid = NetUid(7);
const RAO: u64 = 1_000_000_000;

fn quote(lifted: u64, required: u64, bought: Option<u64>) -> Value {
    let mut quote = json!({"Ok": {"lifted_alpha": lifted, "required_alpha": required}});
    if let Some(bought) = bought {
        quote["Ok"]["alpha_bought"] = json!(bought);
    }
    quote
}

fn fake_state(room: u64, stake: u64) -> Result<FakeState> {
    let mut state = FakeState::try_default()?;
    state.seed_runtime(
        API,
        "market_v2",
        json!({"long_cap_room": room, "long_base_rate_bps": 2_000}),
    )?;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_info_for_hotkey_coldkey_netuid",
        json!({"stake": stake}),
    )?;
    state.seed_runtime(API, "quote_open_long", quote(RAO, 1_500_000_000, None))?;
    state.seed_runtime(
        API,
        "quote_open_buy_long",
        quote(RAO, 1_500_000_000, Some(900_000_000)),
    )?;
    Ok(state)
}

async fn client(state: FakeState) -> Result<(Client, Snapshot, FakeChain)> {
    let chain = FakeChain::from_state(state);
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    let client = Client::from_rpc(RpcClient::new(chain.clone()), config).await?;
    let snapshot = client.at(BlockRef::Finalized).await?;
    Ok((client, snapshot, chain))
}

async fn build<I: Intent>(intent: &I, view: &Snapshot) -> Result<Built, rtao_tx::IntentError> {
    intent
        .build(&BuildCx {
            view,
            origin: OriginView::Account(ORIGIN),
            runtime: &view.block().runtime,
            clock: &SystemClock,
            spec: I::SPEC,
        })
        .await
}

async fn preview<I: Intent>(
    intent: &I,
    view: &Snapshot,
    client: &Client,
    built: &Built,
) -> Result<IntentPreflight, rtao_tx::IntentError> {
    intent
        .preflight(&PreflightCx {
            view,
            runtime: &view.block().runtime,
            clock: &SystemClock,
            spec: I::SPEC,
            client,
            dispatch_origin: ORIGIN,
            fee_payer: PAYER,
            call: &built.call,
        })
        .await
}

#[tokio::test]
async fn explicit_tao_sizes_both_loans_and_retains_the_approved_buy_bound() -> Result<()> {
    let (client, view, chain) = client(fake_state(9 * RAO, 10 * RAO)?).await?;
    let args = json!({"netuid": SUBNET, "hotkey_ss58": HOTKEY, "tao": "1"});
    let borrow: OpenLong = serde_json::from_value(args.clone())?;
    let buy: OpenBuyLong = serde_json::from_value(args)?;
    assert_eq!(borrow.spend(), Spend::Unbounded);
    assert_eq!(buy.spend(), Spend::Unbounded);
    let borrowed = build(&borrow, &view).await?;
    let bought = build(&buy, &view).await?;
    let runtime = &view.block().runtime;
    assert_eq!(
        borrowed.call,
        lending::open_long(SUBNET, RAO, 525_000_000, HOTKEY).compose(runtime)?
    );
    assert_eq!(
        bought.call,
        lending::open_buy_long(SUBNET, RAO, 525_000_000, HOTKEY, 855_000_000).compose(runtime)?
    );
    let review = preview(&borrow, &view, &client, &borrowed).await?;
    assert!(review.blocks.is_empty());
    assert_eq!(
        Value::Object(review.preview),
        json!({"borrowed_tao": "1", "collateral_alpha": "0.525", "lifted_alpha": "1"})
    );
    assert!(
        review
            .effects
            .iter()
            .any(|line| line.starts_with("least collateral:"))
    );

    chain.mutate_state(|state| {
        state
            .seed_runtime(
                API,
                "quote_open_buy_long",
                quote(RAO, 1_750_000_000, Some(1_100_000_000)),
            )
            .expect("update the buy quote");
    });
    let approved = pinned::PinnedInputs::decode(&bought.call, runtime)?;
    let rebuilt = pinned::scope(approved, build(&buy, &view)).await?;
    assert_eq!(rebuilt.call, bought.call);
    let review = preview(&buy, &view, &client, &rebuilt).await?;
    assert_eq!(review.preview["bought_alpha"], "1.1");
    assert_eq!(review.preview["min_alpha_out"], "0.855");
    assert_eq!(review.preview["collateral_alpha"], "0.525");
    assert!(
        review
            .blocks
            .iter()
            .any(|line| line.contains("does not meet the cover"))
    );
    let changed: OpenBuyLong =
        serde_json::from_value(json!({"netuid": SUBNET, "hotkey_ss58": HOTKEY, "tao": "1.1"}))?;
    let approval = pinned::PinnedInputs::decode(&bought.call, runtime)?;
    let changed_call = pinned::scope(approval, build(&changed, &view)).await?;
    assert_ne!(changed_call.call, bought.call);
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn refused_requotes_keep_the_chain_error_in_both_preflights() -> Result<()> {
    let (client, view, chain) = client(fake_state(9 * RAO, 10 * RAO)?).await?;
    let args = json!({"netuid": SUBNET, "hotkey_ss58": HOTKEY, "tao": "1"});
    let borrow: OpenLong = serde_json::from_value(args.clone())?;
    let buy: OpenBuyLong = serde_json::from_value(args)?;
    let borrowed = build(&borrow, &view).await?;
    let bought = build(&buy, &view).await?;
    // Force a refusal after composition so the error must survive the
    // preflight hook, independently of the initial sizing quote.
    chain.mutate_state(|state| {
        for (method, index) in [("quote_open_long", 18), ("quote_open_buy_long", 3)] {
            state
                .seed_runtime(
                    API,
                    method,
                    json!({"Err":{"Module":{"index":35,"error":[index,0,0,0]}}}),
                )
                .expect("seed a refused quote");
        }
    });
    for (result, name, code, guide) in [
        (
            preview(&borrow, &view, &client, &borrowed).await,
            "InsufficientStake",
            "insufficient_balance",
            "LEND-E018",
        ),
        (
            preview(&buy, &view, &client, &bought).await,
            "PositionExists",
            "already_exists",
            "LEND-E003",
        ),
    ] {
        let error = result.expect_err("a refused quote must block the preview");
        assert!(matches!(error, rtao_tx::IntentError::Chain(_)));
        let rtao_tx::TxError::Chain(chain) = rtao_tx::TxError::from(error) else {
            anyhow::bail!("transaction conversion lost the chain refusal");
        };
        assert_eq!(chain.pallet(), Some("Lending"));
        assert_eq!(chain.name.as_deref(), Some(name));
        assert_eq!(chain.code.as_str(), code);
        assert_eq!(chain.lending_guide(false).map(|g| g.code), Some(guide));
    }
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn alpha_sizing_uses_the_cushioned_cover_and_market_cap() -> Result<()> {
    for (room, collateral, usable, minimum, expected) in
        [(9, 3, 2u64, 1, 2), (1, 3, 2, 1, 1), (7, 6, 5, 5, 5)]
    {
        let mut state = fake_state(room, 10 * RAO)?;
        for tao in 1u64..=room {
            let result = if tao < minimum {
                json!({"Err": {"Module": {"index": 35, "error": [9, 0, 0, 0]}}})
            } else {
                quote(tao, 2 * tao, None)
            };
            let bytes = {
                let info = runtime_api_method(&state.runtime, API, "quote_open_long")?;
                state.runtime.encode_spec(
                    &TypeSpec::Id(info.output),
                    &fill_defaults(&state.runtime, info.output, result)?,
                )?
            };
            let input = [
                SUBNET.0.to_le_bytes().as_slice(),
                &tao.to_le_bytes(),
                &usable.to_le_bytes(),
            ]
            .concat();
            state.seed_runtime_encoded("LendingRuntimeApi_quote_open_long", input, bytes);
        }
        let (client, view, _) = client(state).await?;
        let borrow: OpenLong = serde_json::from_value(
            json!({"netuid": SUBNET, "hotkey_ss58": HOTKEY, "alpha": format!("0.00000000{collateral}")}),
        )?;
        assert_eq!(
            build(&borrow, &view).await?.call,
            lending::open_long(SUBNET, expected, collateral, HOTKEY)
                .compose(&view.block().runtime)?,
        );
        client.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn explicit_collateral_is_preserved_and_preflight_blocks_missing_stake_or_cover() -> Result<()>
{
    let (client, view, chain) = client(fake_state(9 * RAO, 100_000_000)?).await?;
    let buy: OpenBuyLong = serde_json::from_value(json!({
        "netuid": SUBNET, "hotkey_ss58": HOTKEY, "tao": "1", "collateral": "0.4",
    }))?;
    let built = build(&buy, &view).await?;
    assert_eq!(
        built.call,
        lending::open_buy_long(SUBNET, RAO, 400_000_000, HOTKEY, 855_000_000)
            .compose(&view.block().runtime)?
    );
    let review = preview(&buy, &view, &client, &built).await?;
    assert!(
        review
            .blocks
            .iter()
            .any(|line| line.contains("does not meet the cover"))
    );
    assert!(
        review
            .blocks
            .iter()
            .any(|line| line.contains("cannot lock"))
    );
    let stake_input = [
        HOTKEY.0.as_slice(),
        ORIGIN.0.as_slice(),
        &SUBNET.0.to_le_bytes(),
    ]
    .concat();
    assert!(chain.requests().iter().any(|request| {
        request.method == "state_call"
            && request.params[0] == "StakeInfoRuntimeApi_get_stake_info_for_hotkey_coldkey_netuid"
            && request.params[1] == format!("0x{}", hex::encode(&stake_input))
    }));
    client.close().await;
    Ok(())
}

#[test]
fn rejects_missing_or_conflicting_amounts_and_an_invalid_tolerance() -> Result<()> {
    for (arguments, diagnostic) in [
        (json!({}), "pass --tao or --alpha"),
        (json!({"tao": 1, "alpha": 1}), "pass --tao or --alpha"),
        (
            json!({"alpha": 1, "collateral": 1}),
            "pass --alpha or --collateral",
        ),
        (json!({"tao": 1, "rate_tolerance": 1}), "must be a fraction"),
        (json!({"tao": "all"}), "all"),
    ] {
        let mut input = json!({"netuid": SUBNET, "hotkey_ss58": HOTKEY});
        input
            .as_object_mut()
            .expect("base intent arguments")
            .extend(arguments.as_object().expect("overrides").clone());
        let borrow: OpenLong = serde_json::from_value(input.clone())?;
        let buy: OpenBuyLong = serde_json::from_value(input)?;
        for result in [borrow.validate(), buy.validate()] {
            assert!(
                result
                    .expect_err("intent must reject invalid arguments")
                    .to_string()
                    .contains(diagnostic)
            );
        }
    }
    Ok(())
}
