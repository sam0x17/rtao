// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/gamma.py @ b6a81d144078eac18bd25c3af7cb31579bb670f3 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_gamma.py @ b6a81d144078eac18bd25c3af7cb31579bb670f3 (Apache-2.0); modified by rtao.
//! Gamma intents: chain units, quotes, deposit previews and input checks.
#![cfg(feature = "gamma")]
#![allow(clippy::unwrap_used)] // Assertions must fail when fake-chain fixtures are invalid.

use anyhow::Result;
use rtao_client::{BlockRef, Client, ClientConfig, Network, Snapshot};
use rtao_core::{DynValue, codec::Value as CoreValue};
use rtao_intents::{
    AnyIntent, CloseGammaDeposit, MintGamma, MintGammaWithStake, MoveGamma,
    SetGammaDepositDailySpendCap,
};
use rtao_primitives::{AccountId, AlphaBalance, NetUid, Spend, TaoBalance};
use rtao_runtime::calls::subtensor_module as calls;
use rtao_signer::{KeyView, SignerError};
use rtao_testkit::{
    FakeChain, FakeState,
    fixtures::catalog_samples::{COLD, HOT, OTHER_HOT, intent_state},
    rpc::RpcClient,
};
use rtao_tx::{BuildCx, Intent, IntentError, IntentInterface, OriginView, SystemClock};
use serde_json::{Value, json};

const RAO: u64 = 1_000_000_000;
const NET: NetUid = NetUid(1);

struct Keys;

impl KeyView for Keys {
    fn hotkey_address(&self) -> Result<AccountId, SignerError> {
        Ok(HOT)
    }
    fn hotkey_public_key(&self) -> Result<[u8; 32], SignerError> {
        Ok(HOT.0)
    }
    fn coldkey_address(&self) -> Result<AccountId, SignerError> {
        Ok(COLD)
    }
}

fn units(value: u128) -> DynValue {
    DynValue::new(CoreValue::Uint(value))
}

async fn client(state: FakeState) -> Result<(Client, FakeChain)> {
    let fake = FakeChain::from_state(state);
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    Ok((
        Client::from_rpc(RpcClient::new(fake.clone()), config).await?,
        fake,
    ))
}

fn state() -> Result<FakeState> {
    let runtime = FakeState::try_default()?.runtime;
    Ok(intent_state(runtime, "mint_gamma")?)
}

fn any(op: &str, args: Value) -> Result<AnyIntent, IntentError> {
    AnyIntent::from_tool(op, args)
}

async fn build<I: Intent>(intent: &I, snapshot: &Snapshot) -> Result<Vec<u8>, IntentError> {
    let built = intent
        .build(&BuildCx {
            view: snapshot,
            origin: OriginView::Keys(&Keys),
            runtime: &snapshot.block().runtime,
            clock: &SystemClock,
            spec: I::SPEC,
        })
        .await?;
    Ok(built.call.as_bytes().to_vec())
}

fn mint(args: Value) -> MintGamma {
    match any("mint_gamma", args).unwrap() {
        AnyIntent::MintGamma(intent) => intent,
        other => unreachable!("{other:?}"),
    }
}

// pyt: unit/test_gamma.py::test_calls_carry_chain_units
#[tokio::test]
async fn calls_carry_chain_units() -> Result<()> {
    let (client, _) = client(state()?).await?;
    let snapshot = client.at(BlockRef::Best).await?;
    let runtime = &snapshot.block().runtime;
    let compose = |call: rtao_runtime::Call| call.compose(runtime).unwrap().as_bytes().to_vec();
    let hot = HOT.to_string();
    let other = OTHER_HOT.to_string();
    // The fake's defaults: 1 alpha staked, and every mint quotes 400 gamma.
    let intent: MintGamma = mint(json!({"netuid": 1, "hotkey_ss58": hot, "amount_tao": 1.0}));
    assert_eq!(
        build(&intent, &snapshot).await?,
        compose(calls::mint_gamma(
            HOT,
            NET,
            TaoBalance(RAO),
            units(u128::from(380 * RAO)),
            None
        ))
    );
    let AnyIntent::MintGammaWithStake(intent) = any(
        "mint_gamma_with_stake",
        json!({"netuid": 1, "hotkey_ss58": hot, "origin_hotkey_ss58": other, "amount_alpha": 1.0}),
    )?
    else {
        unreachable!()
    };
    assert_eq!(
        build(&intent, &snapshot).await?,
        compose(calls::mint_gamma_with_stake(
            OTHER_HOT,
            HOT,
            NET,
            AlphaBalance(RAO),
            units(u128::from(380 * RAO)),
            None
        ))
    );
    for (amount, sent) in [
        (json!("1.5"), 1_500_000_000u128),
        (json!("all"), u128::from(u64::MAX)),
    ] {
        let AnyIntent::MoveGamma(intent) = any(
            "move_gamma",
            json!({"netuid": 1, "origin_hotkey_ss58": other, "destination_hotkey_ss58": hot, "amount_gamma": amount}),
        )?
        else {
            unreachable!()
        };
        assert_eq!(
            build(&intent, &snapshot).await?,
            compose(calls::move_gamma(OTHER_HOT, HOT, NET, units(sent)))
        );
    }
    for (args, cap) in [
        (
            json!({"daily_spend_cap_gamma": "2.5"}),
            Some(2_500_000_000u128),
        ),
        (json!({"daily_spend_cap_gamma": 0}), Some(0)),
        (json!({"remove_cap": true}), None),
    ] {
        let mut args = args;
        args["netuid"] = json!(1);
        args["hotkey_ss58"] = json!(hot);
        let AnyIntent::SetGammaDepositDailySpendCap(intent) =
            any("set_gamma_deposit_daily_spend_cap", args)?
        else {
            unreachable!()
        };
        assert_eq!(
            build(&intent, &snapshot).await?,
            compose(calls::set_gamma_deposit_daily_spend_cap(
                HOT,
                NET,
                cap.map(units)
            ))
        );
    }
    assert!(
        any(
            "set_gamma_deposit_spender",
            json!({"netuid": 1, "hotkey_ss58": hot})
        )
        .is_err()
    );
    let AnyIntent::DepositGamma(intent) = any(
        "deposit_gamma",
        json!({"netuid": NET, "hotkey_ss58": HOT, "amount_gamma": "all", "daily_spend_cap_gamma": 0}),
    )?
    else {
        unreachable!()
    };
    assert_eq!(
        build(&intent, &snapshot).await?,
        compose(calls::deposit_gamma(
            HOT,
            NET,
            units(u128::from(u64::MAX)),
            Some(units(0))
        ))
    );
    let AnyIntent::WithdrawGamma(intent) = any(
        "withdraw_gamma",
        json!({"netuid": NET, "hotkey_ss58": HOT, "amount_gamma": "1.000000001"}),
    )?
    else {
        unreachable!()
    };
    assert_eq!(
        build(&intent, &snapshot).await?,
        compose(calls::withdraw_gamma(HOT, NET, units(1_000_000_001)))
    );
    let AnyIntent::TransferGamma(intent) = any(
        "transfer_gamma",
        json!({"netuid": NET, "dest_coldkey_ss58": OTHER_HOT,
               "origin_hotkey_ss58": HOT, "destination_hotkey_ss58": OTHER_HOT,
               "amount_gamma": "0.100000001"}),
    )?
    else {
        unreachable!()
    };
    assert_eq!(
        build(&intent, &snapshot).await?,
        compose(calls::transfer_gamma(
            OTHER_HOT,
            Some(HOT),
            Some(OTHER_HOT),
            NET,
            units(100_000_001)
        ))
    );
    let AnyIntent::SpendGamma(intent) = any(
        "spend_gamma",
        json!({"netuid":1,"service_hotkey_ss58":other,"amount_gamma":"0.5"}),
    )?
    else {
        unreachable!()
    };
    assert_eq!(rtao_intents::SpendGamma::SPEC.signer, "hotkey");
    assert_eq!(
        build(&intent, &snapshot).await?,
        compose(calls::spend_gamma(
            OTHER_HOT,
            NET,
            units(u128::from(RAO / 2))
        ))
    );
    #[cfg(feature = "serving")]
    {
        assert_eq!(rtao_intents::SetService::SPEC.signer, "coldkey");
        for (selected, expected, url) in [
            (Some(OTHER_HOT.into()), OTHER_HOT, "https://example.org"),
            (None, HOT, ""),
        ] {
            let service = rtao_intents::SetService {
                netuid: NET,
                hotkey_ss58: selected,
                url: url.into(),
            };
            assert_eq!(
                build(&service, &snapshot).await?,
                compose(calls::set_service(NET, expected, url.as_bytes().to_vec()))
            );
        }
        assert!(
            any(
                "set_service",
                json!({"netuid": 1, "url": "", "spender_ss58": other})
            )
            .is_err()
        );
    }
    let close = CloseGammaDeposit {
        netuid: NET,
        hotkey_ss58: HOT.into(),
    };
    assert_eq!(
        build(&close, &snapshot).await?,
        compose(calls::close_gamma_deposit(HOT, NET))
    );
    client.close().await;
    Ok(())
}

// pyt: unit/test_gamma.py::TestMinOut::test_quote_less_tolerance
// pyt: unit/test_gamma.py::TestMinOut::test_a_refused_quote_raises_the_chain_error
#[tokio::test]
async fn the_minimum_is_the_quote_less_tolerance_and_a_refusal_is_the_chain_error() -> Result<()> {
    for (tolerance, gamma, minimum) in [
        (
            0.1,
            u128::from(400 * RAO),
            (400.0 * RAO as f64 * 0.9) as u128,
        ),
        (0.0, (1u128 << 53) + 3, (1u128 << 53) + 3),
    ] {
        let mut state = state()?;
        state.seed_runtime(
            "GammaRuntimeApi",
            "sim_mint_gamma",
            json!({"Ok": [RAO, RAO, gamma as u64]}),
        )?;
        let (client, _) = client(state).await?;
        let snapshot = client.at(BlockRef::Best).await?;
        let intent = mint(
            json!({"netuid": 1, "hotkey_ss58": HOT.to_string(), "amount_tao": 1.0, "rate_tolerance": tolerance}),
        );
        let expected = calls::mint_gamma(HOT, NET, TaoBalance(RAO), units(minimum), None)
            .compose(&snapshot.block().runtime)?;
        assert_eq!(build(&intent, &snapshot).await?, expected.as_bytes());
        client.close().await;
    }
    let error = rtao_runtime::errors::MODULE_ERRORS
        .iter()
        .find(|error| error.pallet == "SubtensorModule" && error.name == "GammaDisabled")
        .unwrap();
    let mut state = state()?;
    state.seed_runtime(
        "GammaRuntimeApi",
        "sim_mint_gamma",
        json!({"Err": {"Module": {"index": error.pallet_index, "error": [error.error_index, 0, 0, 0]}}}),
    )?;
    let (client, _) = client(state).await?;
    let snapshot = client.at(BlockRef::Best).await?;
    let refused = build(
        &mint(json!({"netuid": 1, "hotkey_ss58": HOT.to_string(), "amount_tao": 1.0})),
        &snapshot,
    )
    .await;
    assert!(
        matches!(&refused, Err(IntentError::Chain(chain)) if chain.name.as_deref() == Some("GammaDisabled")),
        "{refused:?}"
    );
    client.close().await;
    Ok(())
}

// pyt: unit/test_gamma.py::TestMintWithStake::test_quote_clamped_to_stake_held
// pyt: unit/test_gamma.py::TestMintWithStake::test_no_stake_refuses
#[tokio::test]
async fn a_stake_mint_quotes_at_most_the_stake_held_and_refuses_without_stake() -> Result<()> {
    for (amount, sent) in [(json!(1.0), RAO), (json!("all"), u64::MAX)] {
        let mut state = state()?;
        state.seed_runtime(
            "StakeInfoRuntimeApi",
            "get_stake_info_for_hotkey_coldkey_netuid",
            json!({"hotkey": OTHER_HOT.to_string(), "coldkey": COLD.to_string(), "netuid": 1, "stake": RAO / 4, "locked": 0, "emission": 0, "tao_emission": 0, "drain": 0, "is_registered": true}),
        )?;
        state.seed_runtime(
            "GammaRuntimeApi",
            "sim_mint_gamma_with_stake",
            json!({"Ok": [RAO / 4, RAO / 4, 100 * RAO]}),
        )?;
        let (client, chain) = client(state).await?;
        let snapshot = client.at(BlockRef::Best).await?;
        let AnyIntent::MintGammaWithStake(intent) = any(
            "mint_gamma_with_stake",
            json!({"netuid": 1, "hotkey_ss58": HOT.to_string(), "origin_hotkey_ss58": OTHER_HOT.to_string(), "amount_alpha": amount}),
        )?
        else {
            unreachable!()
        };
        let expected = calls::mint_gamma_with_stake(
            OTHER_HOT,
            HOT,
            NET,
            AlphaBalance(sent),
            units((100.0 * RAO as f64 * 0.95) as u128),
            None,
        )
        .compose(&snapshot.block().runtime)?;
        assert_eq!(build(&intent, &snapshot).await?, expected.as_bytes());
        // The quote asked for the stake held, not the request.
        let mut quoted = 1u16.to_le_bytes().to_vec();
        quoted.extend((RAO / 4).to_le_bytes());
        let quoted = json!(format!("0x{}", hex::encode(quoted)));
        assert!(
            chain
                .requests()
                .iter()
                .any(|request| request.method == "state_call"
                    && request.params[0] == json!("GammaRuntimeApi_sim_mint_gamma_with_stake")
                    && request.params[1] == quoted)
        );
        client.close().await;
    }
    let mut state = state()?;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_info_for_hotkey_coldkey_netuid",
        Value::Null,
    )?;
    let (client, _) = client(state).await?;
    let snapshot = client.at(BlockRef::Best).await?;
    let intent = MintGammaWithStake {
        netuid: NET,
        hotkey_ss58: HOT.into(),
        amount_alpha: rtao_primitives::Amount::parse("1")?,
        origin_hotkey_ss58: OTHER_HOT.into(),
        rate_tolerance: rtao_primitives::Ratio::new(0.05)?,
        daily_spend_cap_gamma: None,
    };
    let refused = build(&intent, &snapshot).await.unwrap_err().to_string();
    assert!(refused.contains("no stake"), "{refused}");
    client.close().await;
    Ok(())
}

// pyt: unit/test_gamma.py::TestSpendContract::test_spend_is_unbounded
#[test]
fn spends_are_bounded_only_for_tao_mints() -> Result<()> {
    let hot = HOT.to_string();
    let other = OTHER_HOT.to_string();
    assert!(matches!(
        mint(json!({"netuid": 1, "hotkey_ss58": hot, "amount_tao": 1.0})).spend(),
        Spend::Bounded(amount) if amount.rao() == RAO
    ));
    for (op, args) in [
        (
            "mint_gamma_with_stake",
            json!({"netuid": 1, "hotkey_ss58": hot, "origin_hotkey_ss58": other, "amount_alpha": 1.0}),
        ),
        (
            "move_gamma",
            json!({"netuid": 1, "origin_hotkey_ss58": other, "destination_hotkey_ss58": hot, "amount_gamma": 1}),
        ),
        (
            "spend_gamma",
            json!({"netuid": 1, "service_hotkey_ss58": other, "amount_gamma": 1}),
        ),
        (
            "deposit_gamma",
            json!({"netuid": 1, "hotkey_ss58": hot, "amount_gamma": "all"}),
        ),
        (
            "transfer_gamma",
            json!({"netuid": 1, "dest_coldkey_ss58": other, "amount_gamma": "0.1"}),
        ),
    ] {
        assert_eq!(
            any(op, args)?.as_dyn().spend_dyn(),
            Spend::Unbounded,
            "{op}"
        );
    }
    let scientific = any(
        "deposit_gamma",
        json!({
            "netuid": NET, "hotkey_ss58": HOT, "amount_gamma": " 1e-1 ",
            "daily_spend_cap_gamma": "0.1000000010",
        }),
    )?;
    assert_eq!(scientific.to_json()["amount_gamma"], "0.1");
    assert_eq!(scientific.to_json()["daily_spend_cap_gamma"], "0.100000001");
    assert_eq!(
        any(
            "withdraw_gamma",
            json!({"netuid": 1, "hotkey_ss58": hot, "amount_gamma": "all"})
        )?
        .as_dyn()
        .spend_dyn(),
        Spend::None,
    );
    Ok(())
}

#[test]
fn inputs_are_checked_as_python_constructs_them() {
    let hot = HOT.to_string();
    let other = OTHER_HOT.to_string();
    for (op, args, needle) in [
        (
            "move_gamma",
            json!({"netuid": 1, "origin_hotkey_ss58": hot, "destination_hotkey_ss58": hot, "amount_gamma": 1}),
            "are the same",
        ),
        (
            "move_gamma",
            json!({"netuid": 1, "origin_hotkey_ss58": other, "destination_hotkey_ss58": hot, "amount_gamma": 0}),
            "above 0",
        ),
        (
            "mint_gamma",
            json!({"netuid": 1, "hotkey_ss58": hot, "amount_tao": 1, "spender_ss58": other, "service_hotkey_ss58": other}),
            "Unknown arguments for mint_gamma: ['service_hotkey_ss58', 'spender_ss58']",
        ),
        (
            "mint_gamma",
            json!({"netuid": 1, "hotkey_ss58": hot, "amount_tao": 1, "rate_tolerance": 1.0}),
            "[0, 1)",
        ),
        (
            "set_gamma_deposit_daily_spend_cap",
            json!({"netuid": 1, "hotkey_ss58": hot}),
            "exactly one",
        ),
        (
            "set_gamma_deposit_daily_spend_cap",
            json!({"netuid": 1, "hotkey_ss58": hot, "daily_spend_cap_gamma": 1, "remove_cap": true}),
            "exactly one",
        ),
        (
            "spend_gamma",
            json!({"netuid":1,"spends":[]}),
            "Unknown arguments for spend_gamma: ['spends']",
        ),
        (
            "spend_gamma",
            json!({"netuid":1,"service_hotkey_ss58":hot,"amount_gamma":0}),
            "above 0",
        ),
        (
            "set_gamma_deposit_daily_spend_cap",
            json!({"netuid":1,"hotkey_ss58":hot,"daily_spend_cap_gamma":"0.099999999"}),
            "at least 0.1 gamma",
        ),
    ] {
        let error = any(op, args).unwrap_err().to_string();
        assert!(error.contains(needle), "{op}: {error}");
    }
}

#[test]
fn summaries_name_the_terms() {
    let hot = HOT.to_string();
    let intent = mint(json!({"netuid": 1, "hotkey_ss58": hot, "amount_tao": 1.0}));
    assert!(
        intent
            .summary()
            .ends_with("(fails if the quote falls >5.00%)"),
        "{}",
        intent.summary()
    );
    let AnyIntent::SpendGamma(spend) = any(
        "spend_gamma",
        json!({"netuid":1,"service_hotkey_ss58":hot,"amount_gamma":"1.5"}),
    )
    .unwrap() else {
        unreachable!()
    };
    assert_eq!(
        spend.summary(),
        format!("spend 1.5 gamma at {hot} on netuid 1")
    );
    let cap = SetGammaDepositDailySpendCap {
        netuid: NET,
        hotkey_ss58: HOT.into(),
        daily_spend_cap_gamma: None,
        remove_cap: true,
    };
    assert_eq!(
        cap.summary(),
        format!("set no cap on the gamma deposit at {hot} on netuid 1")
    );
    let moved = MoveGamma {
        netuid: NET,
        origin_hotkey_ss58: OTHER_HOT.into(),
        destination_hotkey_ss58: HOT.into(),
        amount_gamma: rtao_primitives::Amount::All,
    };
    assert!(moved.summary().starts_with("move all gamma on netuid 1"));
}

struct PublicKeys;

impl KeyView for PublicKeys {
    fn hotkey_address(&self) -> Result<AccountId, SignerError> {
        Ok(HOT)
    }
    fn hotkey_public_key(&self) -> Result<[u8; 32], SignerError> {
        Ok(HOT.0)
    }
    fn coldkey_address(&self) -> Result<AccountId, SignerError> {
        Ok(COLD)
    }
}

impl rtao_signer::DynKeySource for PublicKeys {
    #[allow(clippy::panic)] // Planning must never acquire a private signer.
    fn signer_for<'a>(
        &'a self,
        role: rtao_signer::SignerRole,
    ) -> rtao_signer::BoxFuture<'a, Result<std::sync::Arc<dyn rtao_signer::Signer>, SignerError>>
    {
        panic!("planning attempted to acquire a private {role} signer");
    }
}

fn deposit(coldkey: AccountId, balance: u64, cap: Option<u64>) -> Value {
    json!({
        "coldkey": coldkey.to_string(),
        "balance": balance,
        "daily_spend_cap": cap.map(|cap| json!({"cap": cap, "bucket": [0, 0]})),
    })
}

async fn mint_plan(
    seed: impl FnOnce(&mut FakeState) -> Result<()>,
    args: Value,
) -> Result<rtao_tx::IntentPreflight> {
    let mut state = FakeState::try_default()?;
    state.load_python_defaults()?;
    state.seed_default("System", "Account", json!({"data": {"free": 100 * RAO}}))?;
    seed(&mut state)?;
    let (client, _) = client(state).await?;
    let mut base = json!({"netuid": 1, "hotkey_ss58": HOT.to_string(), "amount_tao": 1.0});
    for (key, value) in args.as_object().into_iter().flatten() {
        base[key] = value.clone();
    }
    let intent = any("mint_gamma", base)?;
    let plan = rtao_tx::Executor::new(client.clone())
        .preflight_dyn(
            intent.as_dyn(),
            &PublicKeys,
            &rtao_tx::PlanOptions::default(),
        )
        .await?;
    client.close().await;
    Ok(plan)
}

fn seed_deposit(state: &mut FakeState, value: Value) -> Result<()> {
    state.seed_python(
        "SubtensorModule",
        "GammaDeposits",
        &[json!(1), json!(HOT.to_string())],
        value,
    )?;
    Ok(())
}

fn fact(plan: &rtao_tx::IntentPreflight, name: &str) -> Option<String> {
    plan.facts
        .iter()
        .find(|(fact, _)| fact == name)
        .map(|(_, value)| value.clone())
}

// pyt: unit/test_gamma.py::TestMintPreview::test_quote_facts
// pyt: unit/test_gamma.py::TestMintPreview::test_another_coldkeys_deposit_blocks
// pyt: unit/test_gamma.py::TestMintPreview::test_a_new_deposit_requires_the_hotkey_owner
#[tokio::test]
async fn a_mint_preview_shows_the_quote_and_the_deposit_it_credits() -> Result<()> {
    let plan = mint_plan(
        |state| {
            state.seed_python(
                "SubtensorModule",
                "Owner",
                &[json!(HOT.to_string())],
                json!(COLD.to_string()),
            )?;
            state.seed_runtime(
                "GammaRuntimeApi",
                "sim_mint_gamma",
                json!({"Ok": [RAO, RAO / 2, 200 * RAO]}),
            )?;
            Ok(())
        },
        json!({}),
    )
    .await?;
    let intent: MintGamma =
        mint(json!({"netuid": 1, "hotkey_ss58": HOT.to_string(), "amount_tao": 1.0}));
    assert_eq!(plan.effects, [intent.summary()]);
    assert!(plan.blocks.is_empty(), "{:?}", plan.blocks);
    assert!(fact(&plan, "gamma").unwrap().contains("200"));
    assert!(fact(&plan, "minimum").unwrap().contains("190"));
    assert_eq!(
        Value::Object(plan.preview.clone()),
        json!({
            "gamma": "200",
            "minimum_gamma": "190",
            "alpha_burned": "1",
            "tao_value": "0.5",
            "deposit_balance_gamma": null,
            "daily_spend_cap_gamma": null,
        })
    );
    // Another coldkey's deposit blocks the mint.
    let plan = mint_plan(
        |state| seed_deposit(state, deposit(HOT, 0, None)),
        json!({}),
    )
    .await?;
    assert!(
        plan.blocks
            .iter()
            .any(|block| block.contains("belongs to another coldkey"))
    );
    // A new deposit at a hotkey another coldkey owns is blocked; an
    // unassociated hotkey (no Owner entry) is allowed (runtime 489).
    // A stored zero account is still an owner (Owner::try_get).
    for (owner, blocked) in [
        (Some(COLD), false),
        (Some(OTHER_HOT), true),
        (Some(rtao_primitives::AccountId::ZERO), true),
        (None, false),
    ] {
        let plan = mint_plan(
            |state| {
                if let Some(owner) = owner {
                    state.seed_python(
                        "SubtensorModule",
                        "Owner",
                        &[json!(HOT.to_string())],
                        json!(owner.to_string()),
                    )?;
                }
                Ok(())
            },
            json!({}),
        )
        .await?;
        assert_eq!(
            plan.blocks
                .iter()
                .any(|block| block.contains("use your own or an unassociated hotkey")),
            blocked,
            "{owner:?}: {:?}",
            plan.blocks
        );
    }
    Ok(())
}

// pyt: unit/test_gamma.py::TestMintTerms::test_a_deposit_with_another_cap_blocks
// pyt: unit/test_gamma.py::TestMintTerms::test_a_new_deposit_shows_the_named_cap
#[tokio::test]
async fn a_mint_must_match_the_deposits_cap() -> Result<()> {
    for (held, named, blocked) in [
        (None, None, false),
        (Some(RAO), None, false),
        (Some(RAO), Some(1), false),
        (Some(RAO), Some(2), true),
        (None, Some(0), true),
    ] {
        let plan = mint_plan(
            |state| seed_deposit(state, deposit(COLD, 0, held)),
            json!({"daily_spend_cap_gamma": named}),
        )
        .await?;
        assert_eq!(
            plan.blocks
                .iter()
                .any(|block| block.contains("daily spend cap")),
            blocked,
            "{held:?} {named:?}"
        );
        assert_eq!(
            fact(&plan, "daily spend cap").unwrap(),
            if held.is_none() { "none" } else { "1 gamma" }
        );
    }
    let plan = mint_plan(|_| Ok(()), json!({"daily_spend_cap_gamma": "2.5"})).await?;
    assert_eq!(fact(&plan, "daily spend cap").unwrap(), "2.5 gamma");
    Ok(())
}

#[tokio::test]
async fn spend_checks_the_service_and_the_signing_hotkeys_spendable_balance() -> Result<()> {
    for (listed, balance, spendable, amount, expected) in [
        (false, Some(RAO), RAO, "1", Some("has no service")),
        (true, None, 0, "1", Some("no gamma deposit")),
        (true, Some(0), 0, "1", Some("holds no gamma")),
        (true, Some(RAO), RAO, "0.05", Some("at least 0.1")),
        (true, Some(RAO / 20), RAO / 20, "0.05", None),
        (
            true,
            Some(2 * RAO),
            RAO / 2,
            "1",
            Some("can spend 0.5 gamma now"),
        ),
        (true, Some(RAO), RAO, "1", None),
    ] {
        let mut state = FakeState::try_default()?;
        if listed {
            state.seed_python(
                "SubtensorModule",
                "Services",
                &[json!(1), json!(OTHER_HOT.to_string())],
                json!({"url":"https://example.org"}),
            )?;
        }
        state.seed_runtime("GammaRuntimeApi", "get_gamma_deposit", json!(balance.map(|balance| json!({
            "netuid": 1, "hotkey": HOT.to_string(), "deposit": deposit(COLD, balance, None), "spendable": spendable
        }))))?;
        let (client, chain) = client(state).await?;
        let snapshot = client.at(BlockRef::Best).await?;
        let AnyIntent::SpendGamma(intent) = any(
            "spend_gamma",
            json!({"netuid":1, "service_hotkey_ss58":OTHER_HOT.to_string(), "amount_gamma":amount}),
        )?
        else {
            unreachable!()
        };
        let runtime = &snapshot.block().runtime;
        let spec = rtao_intents::SpendGamma::SPEC;
        let call = intent
            .build(&BuildCx {
                view: &snapshot,
                origin: OriginView::Keys(&Keys),
                runtime,
                clock: &SystemClock,
                spec,
            })
            .await?
            .call;
        let blocks = intent
            .blocks(&rtao_tx::PreflightCx {
                view: &snapshot,
                runtime,
                clock: &SystemClock,
                spec,
                client: &client,
                dispatch_origin: HOT,
                fee_payer: HOT,
                call: &call,
            })
            .await?;
        match expected {
            Some(expected) => assert!(
                matches!(blocks.as_slice(), [message] if message.contains(expected)),
                "{blocks:?}"
            ),
            None => assert!(blocks.is_empty(), "{blocks:?}"),
        }
        let mut input = NET.0.to_le_bytes().to_vec();
        input.extend(HOT.0);
        let key = json!(format!("0x{}", hex::encode(input)));
        assert!(chain.requests().iter().any(|r| r.method == "state_call"
            && r.params[0] == "GammaRuntimeApi_get_gamma_deposit"
            && r.params[1] == key));
        client.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn missing_service_does_not_hide_a_failed_deposit_lookup() -> Result<()> {
    let mut state = state()?;
    state.set_handler("state_call", |state, request| {
        if request.params[0] == "GammaRuntimeApi_get_gamma_deposit" {
            return rtao_testkit::Reply::error(-32602, "deposit lookup refused", None);
        }
        state.dispatch(request)
    });
    let (client, _) = client(state).await?;
    let intent = any(
        "spend_gamma",
        json!({"netuid":1, "service_hotkey_ss58":OTHER_HOT, "amount_gamma":1}),
    )?;
    let error = rtao_tx::Executor::new(client.clone())
        .preflight_dyn(intent.as_dyn(), &PublicKeys, &Default::default())
        .await
        .unwrap_err();
    client.close().await;
    assert!(
        error.to_string().contains("deposit lookup refused"),
        "{error}"
    );
    Ok(())
}

// pyt: unit/test_gamma.py::TestDepositPreviews::test_move_warns_when_the_destination_has_other_terms
#[tokio::test]
async fn moving_the_whole_deposit_reports_closure_and_the_destination_cap() -> Result<()> {
    let mut state = state()?;
    seed_deposit(&mut state, deposit(COLD, 2 * RAO, None))?;
    state.seed_python(
        "SubtensorModule",
        "GammaDeposits",
        &[json!(NET.0), json!(OTHER_HOT)],
        deposit(COLD, 0, Some(RAO)),
    )?;
    let (client, _) = client(state).await?;
    let executor = rtao_tx::Executor::new(client.clone());
    for (amount, closes) in [("1", false), ("all", true)] {
        let intent = any(
            "move_gamma",
            json!({"netuid":1, "origin_hotkey_ss58":HOT, "destination_hotkey_ss58":OTHER_HOT, "amount_gamma":amount}),
        )?;
        let plan = executor
            .preflight_dyn(intent.as_dyn(), &PublicKeys, &Default::default())
            .await?;
        assert!(plan.blocks.is_empty(), "{:?}", plan.blocks);
        let mut warnings = Vec::new();
        if closes {
            warnings.push("moves the entire balance, which closes the origin deposit");
        }
        warnings.push("the moved gamma falls under the destination deposit's daily spend cap, 1 gamma, instead of none");
        assert_eq!(plan.warnings, warnings);
    }
    client.close().await;
    Ok(())
}

// pyt: unit/test_gamma.py::TestDepositPreviews::test_deposit_takes_up_to_the_balance
// pyt: unit/test_gamma.py::TestDepositPreviews::test_withdraw_takes_up_to_an_own_deposit
#[tokio::test]
async fn deposit_and_withdrawal_clip_to_the_balance_and_refuse_dust() -> Result<()> {
    let mut state = state()?;
    state.seed_python(
        "SubtensorModule",
        "GammaBalances",
        &[json!(NET), json!(COLD)],
        json!(RAO),
    )?;
    seed_deposit(&mut state, deposit(COLD, RAO, Some(RAO)))?;
    let (client, _) = client(state).await?;
    let executor = rtao_tx::Executor::new(client.clone());
    for (op, amount, cap, blocked) in [
        ("deposit_gamma", json!("all"), None, false),
        ("deposit_gamma", json!("2"), None, false),
        ("deposit_gamma", json!("0.95"), None, true),
        ("deposit_gamma", json!("0.5"), Some(2), true),
        ("withdraw_gamma", json!("all"), None, false),
        ("withdraw_gamma", json!("2"), None, false),
        ("withdraw_gamma", json!("0.95"), None, true),
        ("withdraw_gamma", json!("0.9"), None, false),
    ] {
        let mut args = json!({"netuid": NET, "hotkey_ss58": HOT, "amount_gamma": amount});
        if let Some(cap) = cap {
            args["daily_spend_cap_gamma"] = json!(cap);
        }
        let intent = any(op, args)?;
        assert!(matches!(
            (op, &intent),
            ("deposit_gamma", AnyIntent::DepositGamma(_))
                | ("withdraw_gamma", AnyIntent::WithdrawGamma(_))
        ));
        let preview = executor
            .preflight_dyn(intent.as_dyn(), &PublicKeys, &Default::default())
            .await?;
        assert_eq!(
            !preview.blocks.is_empty(),
            blocked,
            "{op} {amount}: {:?}",
            preview.blocks
        );
        if op == "withdraw_gamma" {
            let closes = amount == "all" || amount == "2";
            assert_eq!(preview.warnings.iter().any(|line| line.contains("closes it and drops its daily spend cap of 1 gamma")), closes);
        }
    }
    for op in ["deposit_gamma", "withdraw_gamma"] {
        assert!(
            any(
                op,
                json!({"netuid": NET, "hotkey_ss58": HOT, "amount_gamma": 0})
            )
            .is_err()
        );
    }
    client.close().await;
    Ok(())
}

// pyt: unit/test_gamma.py::TestDepositPreviews::test_transfer_sends_from_own_and_to_the_receivers
#[tokio::test]
async fn transfer_checks_both_owners_and_spends_exactly_the_requested_amount() -> Result<()> {
    let recipient = AccountId([22; 32]);
    let fresh = AccountId([23; 32]);
    let mut state = state()?;
    state.seed_python(
        "SubtensorModule",
        "GammaBalances",
        &[json!(NET), json!(COLD)],
        json!(RAO),
    )?;
    seed_deposit(&mut state, deposit(COLD, RAO, Some(RAO)))?;
    state.seed_python(
        "SubtensorModule",
        "GammaDeposits",
        &[json!(NET), json!(OTHER_HOT)],
        deposit(recipient, RAO, None),
    )?;
    let (client, _) = client(state).await?;
    let executor = rtao_tx::Executor::new(client.clone());
    for (origin, destination, coldkey, amount, blocked, closes) in [
        (None, None, recipient.to_string(), "0.9", false, false),
        (None, None, recipient.to_string(), "0.95", true, false),
        (None, None, recipient.to_string(), "2", true, false),
        (
            None,
            Some(fresh),
            recipient.to_string(),
            "0.5",
            false,
            false,
        ),
        (
            Some(HOT),
            Some(OTHER_HOT),
            recipient.to_string(),
            "1",
            false,
            true,
        ),
        (
            Some(OTHER_HOT),
            None,
            recipient.to_string(),
            "0.5",
            true,
            false,
        ),
        (None, Some(HOT), recipient.to_string(), "0.5", true, false),
        (None, None, COLD.to_ss58(2), "0.5", true, false),
    ] {
        let intent = any(
            "transfer_gamma",
            json!({
                "netuid": NET, "origin_hotkey_ss58": origin, "destination_hotkey_ss58": destination,
                "dest_coldkey_ss58": coldkey, "amount_gamma": amount,
            }),
        )?;
        assert!(matches!(&intent, AnyIntent::TransferGamma(_)));
        let preview = executor
            .preflight_dyn(intent.as_dyn(), &PublicKeys, &Default::default())
            .await?;
        assert_eq!(!preview.blocks.is_empty(), blocked, "{:?}", preview.blocks);
        assert_eq!(
            preview
                .warnings
                .iter()
                .any(|line| line.contains("closes it and drops its daily spend cap of 1 gamma")),
            closes
        );
    }
    for amount in ["0.099999999", "all"] {
        assert!(
            any(
                "transfer_gamma",
                json!({
                   "netuid": NET, "dest_coldkey_ss58": recipient, "amount_gamma": amount,
                })
            )
            .is_err()
        );
    }
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn movement_to_a_looser_deposit_cap_refuses_before_signing() -> Result<()> {
    let mut state = state()?;
    seed_deposit(&mut state, deposit(COLD, RAO, Some(RAO)))?;
    state.seed_python(
        "SubtensorModule",
        "GammaDeposits",
        &[json!(NET), json!(OTHER_HOT)],
        deposit(COLD, RAO, None),
    )?;
    let (client, _) = client(state).await?;
    let intent = any(
        "move_gamma",
        json!({
            "netuid": NET, "origin_hotkey_ss58": HOT, "destination_hotkey_ss58": OTHER_HOT, "amount_gamma": "all",
        }),
    )?;
    let preview = rtao_tx::Executor::new(client.clone())
        .preflight_dyn(intent.as_dyn(), &PublicKeys, &Default::default())
        .await?;
    assert!(
        preview
            .blocks
            .iter()
            .any(|line| line.contains("looser than the origin"))
    );
    client.close().await;
    Ok(())
}
