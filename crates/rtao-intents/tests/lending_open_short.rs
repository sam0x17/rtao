// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/lending.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
//! Short quote limits, collateral and reviewed call reconstruction.
#![cfg(feature = "lending")]
#![allow(clippy::unwrap_used)]

use anyhow::Result;
use rtao_client::{BlockRef, Client, ClientConfig, Network, Snapshot};
use rtao_intents::{OpenShort, OpenShortWithRootStake};
use rtao_primitives::{AccountId, Amount, Balance, NetUid, Tao};
use rtao_runtime::calls::lending;
use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};
use rtao_tx::{
    BuildCx, Built, FactsTitle, Intent, IntentError, IntentPreflight, OriginView, PreflightCx,
    Spend, SystemClock, pinned,
};
use serde_json::{Value, json};

const HOLDER: AccountId = AccountId([1; 32]);
const PAYER: AccountId = AccountId([2; 32]);
const HOTKEY: AccountId = AccountId([3; 32]);
const NET: NetUid = NetUid(7);
const RAO: u64 = 1_000_000_000;

fn opening_quote(proceeds: u64, cover: u64) -> Value {
    json!({"Ok": {"proceeds": proceeds, "notional": RAO, "cover": cover,
                  "min_collateral": cover - proceeds}})
}

async fn fixture(free: u64, staked: u64) -> Result<(Client, Snapshot, FakeChain)> {
    let mut state = FakeState::try_default()?;
    for (account, amount) in [(HOLDER, free), (PAYER, 10 * RAO)] {
        state.seed_python(
            "System",
            "Account",
            &[json!(account)],
            json!({"data": {"free": amount}}),
        )?;
    }
    state.seed_runtime(
        "LendingRuntimeApi",
        "quote_open_short",
        opening_quote(RAO, 2 * RAO),
    )?;
    state.seed_runtime("LendingRuntimeApi", "market_v2",
        json!({"netuid": NET, "base_rate_bps": 600, "long_base_rate_bps": 700, "long_cap_room": RAO}))?;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_info_for_hotkey_coldkey_netuid",
        json!({
            "hotkey": HOTKEY, "coldkey": HOLDER, "netuid": 0, "stake": staked,
        }),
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
    call: &Built,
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
            call: &call.call,
        })
        .await
}

#[tokio::test]
async fn open_short_keeps_the_pallet_of_a_refused_quote() -> Result<()> {
    let (client, snapshot, chain) = fixture(RAO, 0).await?;
    let intent: OpenShort = serde_json::from_value(json!({"netuid": NET, "alpha": "1"}))?;
    for (pallet, variant, name, guide) in [
        (35, 12, "Lending", Some("LEND-E012")),
        (5, 2, "Balances", None),
    ] {
        chain.mutate_state(|state| {
            state.seed_runtime(
                "LendingRuntimeApi",
                "quote_open_short",
                json!({"Err":{"Module":{"index":pallet,"error":[variant,0,0,0]}}}),
            )
        })?;
        assert!(matches!(
            build(&intent, &snapshot).await,
            Err(IntentError::Chain(error)) if error.pallet() == Some(name)
                && error.name.as_deref() == Some("InsufficientBalance")
                && error.lending_guide(false).map(|guide| guide.code) == guide
        ));
    }
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn open_short_uses_exact_collateral_and_freezes_derived_inputs() -> Result<()> {
    let (client, snapshot, chain) = fixture(RAO, 0).await?;
    let intent: OpenShort = serde_json::from_value(json!({"netuid": NET, "alpha": "1"}))?;
    let built = build(&intent, &snapshot).await?;
    let exact = lending::open_short(NET, RAO, 1_150_000_000, 950_000_000)
        .compose(&snapshot.block().runtime)?;
    assert_eq!(built.call.as_bytes(), exact.as_bytes());
    assert_eq!(intent.spend(), Spend::Unbounded);
    let shown = preview(&intent, &snapshot, &built, &client).await?;
    assert_eq!(shown.facts_title, FactsTitle::Quote);
    assert_eq!(shown.preview["collateral_tao"], "1.15");
    assert_eq!(shown.preview["min_tao_out"], "0.95");
    assert!(shown.blocks.iter().any(|line| line.contains("cannot pay")));
    assert!(shown.effects.iter().any(|line| line.contains("6.00%")));

    let explicit = OpenShort {
        collateral: Some(Amount::parse("0.55")?),
        ..intent.clone()
    };
    assert_eq!(
        explicit.spend(),
        Spend::Bounded(Balance::<Tao>::from_rao(550_000_000))
    );
    let explicit_call = build(&explicit, &snapshot).await?;
    let expected = lending::open_short(NET, RAO, 550_000_000, 950_000_000)
        .compose(&snapshot.block().runtime)?;
    assert_eq!(explicit_call.call.as_bytes(), expected.as_bytes());
    let explicit_preview = preview(&explicit, &snapshot, &explicit_call, &client).await?;
    assert_eq!(explicit_preview.preview["collateral_tao"], "0.55");
    assert!(
        explicit_preview
            .blocks
            .iter()
            .any(|line| line.contains("below"))
    );
    assert!(
        OpenShort {
            alpha: Amount::All,
            ..intent.clone()
        }
        .validate()
        .is_err()
    );

    chain.mutate_state(|state| {
        state
            .seed_runtime(
                "LendingRuntimeApi",
                "quote_open_short",
                opening_quote(2 * RAO, 3 * RAO),
            )
            .unwrap()
    });
    assert_ne!(
        build(&intent, &snapshot).await?.call.as_bytes(),
        built.call.as_bytes()
    );
    let approval = pinned::PinnedInputs::decode(&built.call, &snapshot.block().runtime)?;
    let rebuilt = pinned::scope(approval, build(&intent, &snapshot)).await?;
    assert_eq!(rebuilt.call.as_bytes(), built.call.as_bytes());
    let saved_review = preview(&intent, &snapshot, &rebuilt, &client).await?;
    assert_eq!(saved_review.preview["proceeds_tao"], "2");
    assert_eq!(saved_review.preview["collateral_tao"], "1.15");
    assert_eq!(saved_review.preview["min_tao_out"], "0.95");
    let changed = OpenShort {
        netuid: NetUid(8),
        ..intent
    };
    let approval = pinned::PinnedInputs::decode(&built.call, &snapshot.block().runtime)?;
    let rebuilt = pinned::scope(approval, build(&changed, &snapshot)).await?;
    assert_ne!(rebuilt.call.as_bytes(), built.call.as_bytes());
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn open_short_with_root_stake_checks_the_dispatch_holders_root_position() -> Result<()> {
    let (client, snapshot, chain) = fixture(0, 2 * RAO).await?;
    let intent: OpenShortWithRootStake =
        serde_json::from_value(json!({"netuid": NET, "alpha": "1", "hotkey_ss58": HOTKEY}))?;
    assert_eq!(intent.touches_netuids().as_slice(), &[NetUid::ROOT, NET]);
    assert_eq!(intent.spend(), Spend::Unbounded);
    let call = build(&intent, &snapshot).await?;
    let expected =
        lending::open_short_with_root_stake(NET, RAO, 1_150_000_000, 950_000_000, HOTKEY)
            .compose(&snapshot.block().runtime)?;
    assert_eq!(call.call.as_bytes(), expected.as_bytes());
    let shown = preview(&intent, &snapshot, &call, &client).await?;
    assert_eq!(shown.preview["hotkey"], json!(HOTKEY));
    assert_eq!(shown.preview["collateral_tao"], "1.15");
    let args = [HOTKEY.0.as_slice(), HOLDER.0.as_slice(), &[0, 0]].concat();
    assert!(chain.requests().iter().any(|request| {
        request.method == "state_call"
            && request.params[0] == "StakeInfoRuntimeApi_get_stake_info_for_hotkey_coldkey_netuid"
            && request.params[1] == format!("0x{}", hex::encode(&args))
    }));
    chain.mutate_state(|state| {
        state
            .seed_runtime(
                "LendingRuntimeApi",
                "quote_open_short",
                opening_quote(RAO, 4 * RAO),
            )
            .unwrap();
    });
    // Current sizing would require more than the holder has on root. The
    // saved call still locks the original amount and the review shows it.
    let saved_review = preview(&intent, &snapshot, &call, &client).await?;
    assert_eq!(saved_review.preview["collateral_tao"], "1.15");
    chain.mutate_state(|state| {
        state
            .seed_runtime(
                "StakeInfoRuntimeApi",
                "get_stake_info_for_hotkey_coldkey_netuid",
                Value::Null,
            )
            .unwrap()
    });
    assert!(
        preview(&intent, &snapshot, &call, &client)
            .await
            .unwrap_err()
            .to_string()
            .contains("Not enough free root stake")
    );
    client.close().await;
    Ok(())
}
