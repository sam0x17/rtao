// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_cli_stake_remove_all.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/helpers.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/stake.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/stake_exit.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/stake_picker.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! Native-amount stake records and command routes over fake chain transports.

use rtao_cli::{
    application,
    books::Books,
    commands::stake::{self, Request, exit},
    context::AppContext,
    globals::Globals,
    output::{MemorySink, Output, OutputOptions, Stream},
    prompt::{PromptError, PromptHistory, Terminal},
};
use rtao_client::{Client, ClientConfig, Network};
use rtao_primitives::{AccountId, DynBalance, NetUid};
use rtao_reads::reads::{
    m6_locks::ColdkeyLock,
    m6_staking::StakeAvailability,
    owner::{StakePosition, StakeValuation},
};
use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
};

// Public-only owner fixtures use the recorded task root and owned cleanup.
#[path = "../../rtao-wallet/tests/support/mod.rs"]
mod support;
use support::TempRoot;

type TestResult = Result<(), Box<dyn std::error::Error>>;
const OWNER: AccountId = AccountId([7; 32]);
const HOT: AccountId = AccountId([8; 32]);
const OTHER: AccountId = AccountId([9; 32]);
struct NoTerminal;
impl Terminal for NoTerminal {
    fn stdin_is_tty(&self) -> bool {
        false
    }
    fn stderr_is_tty(&self) -> bool {
        false
    }
    fn read_line(&mut self, _: &str) -> Result<String, PromptError> {
        Err(PromptError::Unavailable)
    }
    fn read_secret(&mut self, _: &str) -> Result<rtao_wallet::SecretString, PromptError> {
        Err(PromptError::Unavailable)
    }
    fn message(&mut self, _: &str) -> Result<(), PromptError> {
        Ok(())
    }
}
fn parse(args: &[&str]) -> Result<clap::ArgMatches, Box<dyn std::error::Error>> {
    Ok(application::command_tree([stake::command()?]).try_get_matches_from(args)?)
}
fn context(
    parsed: &clap::ArgMatches,
) -> Result<(AppContext, MemorySink), Box<dyn std::error::Error>> {
    context_with_wallet(parsed, None)
}
fn context_with_wallet(
    parsed: &clap::ArgMatches,
    wallet: Option<&str>,
) -> Result<(AppContext, MemorySink), Box<dyn std::error::Error>> {
    let env = |key: &str| {
        if key == "BT_WALLET" {
            wallet.map(str::to_owned)
        } else {
            None
        }
    };
    let group = parsed.subcommand().ok_or("stake group")?.1;
    let mut leaf = group;
    while let Some((_, child)) = leaf.subcommand() {
        leaf = child;
    }
    let config = serde_json::Map::new();
    let mut globals = Globals::resolve(
        parsed,
        &config,
        Path::new("/isolated/m8-stake-no-home"),
        env,
    )?;
    globals.apply_with_env(leaf, &stake::reserved(group)?, env)?;
    let mut ctx = AppContext::new(
        globals,
        config,
        Books::default(),
        Arc::new(Mutex::new(Box::new(NoTerminal))),
    );
    ctx.books.addresses = vec![
        json!({"name":"Owner","address":OWNER}),
        json!({"name":"Straße","address":HOT}),
        json!({"name":"Other","address":OTHER}),
    ];
    let sink = MemorySink::default();
    ctx.output = Output::new(
        OutputOptions {
            json_mode: ctx.globals.json,
            quiet: ctx.globals.quiet,
            network: None,
        },
        Arc::new(sink.clone()),
    );
    Ok((ctx, sink))
}
fn request(
    ctx: &mut AppContext,
    parsed: &clap::ArgMatches,
) -> Result<Request, rtao_cli::error::CliError> {
    Request::from_matches(
        ctx,
        parsed
            .subcommand()
            .ok_or_else(|| rtao_cli::error::CliError::input("missing stake group"))?
            .1,
        &mut PromptHistory::default(),
    )
}
fn position(hotkey: AccountId, netuid: u16, rao: u64) -> StakePosition {
    StakePosition {
        hotkey,
        coldkey: OWNER,
        netuid: NetUid(netuid),
        stake: DynBalance::from_rao(rao, NetUid(netuid)),
        is_registered: true,
        subnet_state: None,
    }
}
fn valuation(positions: Vec<StakePosition>) -> StakeValuation {
    StakeValuation {
        coldkey: OWNER,
        block: 3,
        positions,
        stake_value: DynBalance::from_rao(99, NetUid::ROOT),
        tao_per_alpha: BTreeMap::from([(NetUid(1), 2.0), (NetUid(2), 0.0)]),
    }
}
async fn client(state: FakeState) -> Result<(Client, FakeChain), Box<dyn std::error::Error>> {
    let chain = FakeChain::from_state(state);
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    let client = Client::from_rpc(RpcClient::new(chain.clone()), config).await?;
    Ok((client, chain))
}

#[test]
fn aliases_routes_and_read_transaction_flag_tiers_are_preserved() -> TestResult {
    for (argv, expected) in [
        (
            vec![
                "rtao",
                "st",
                "unstake_all",
                "--hotkey",
                "Straße",
                "--json",
                "--yes",
            ],
            "unstake-all",
        ),
        (
            vec![
                "rtao",
                "stake",
                "unstake_all_alpha",
                "--all-hotkeys",
                "--proxy-for",
                "Owner",
                "--dry-run",
            ],
            "unstake-all-alpha",
        ),
        (
            vec![
                "rtao", "stake", "set_auto", "--netuid", "1", "--hotkey", "Straße", "--yes",
            ],
            "set-auto",
        ),
        (
            vec![
                "rtao", "stake", "children", "revoke", "--netuid", "1", "--hotkey", "Straße",
                "--yes",
            ],
            "child",
        ),
        (vec!["rtao", "stake", "wizard", "--json"], "wizard"),
    ] {
        let parsed = parse(&argv)?;
        assert_eq!(
            parsed.subcommand().ok_or("group")?.1.subcommand_name(),
            Some(expected)
        );
        let (mut ctx, _) = context(&parsed)?;
        request(&mut ctx, &parsed)?;
    }
    assert!(parse(&["rtao", "stake", "auto", "--coldkey", "Owner", "--yes"]).is_err());
    assert!(
        parse(&[
            "rtao",
            "stake",
            "unstake-all",
            "--hotkey",
            "Straße",
            "--all-hotkeys"
        ])
        .is_err()
    );
    for (verb, args, op) in [
        (
            "add",
            vec![
                "--netuid",
                "1",
                "--hotkey",
                "Straße",
                "--amount",
                "0.000000001",
            ],
            "add_stake",
        ),
        (
            "move_swap",
            vec![
                "--origin-netuid",
                "1",
                "--dest-netuid",
                "2",
                "--origin-hotkey",
                "Straße",
                "--dest-hotkey",
                "Other",
                "--amount-alpha",
                "all",
            ],
            "move_swap_stake",
        ),
    ] {
        let mut argv = vec!["rtao", "st", verb];
        argv.extend(args);
        argv.push("--json");
        let parsed = parse(&argv)?;
        assert_eq!(stake::operation(parsed.subcommand().ok_or("group")?.1)?, op);
    }
    for (name, op, kind) in [
        ("unstake-all", "unstake_all", "live non-zero position"),
        (
            "unstake-all-alpha",
            "unstake_all_alpha",
            "live non-zero alpha position outside root",
        ),
    ] {
        let spec = rtao_catalog::INTENTS
            .iter()
            .find(|spec| spec.name == op)
            .ok_or("exit catalog description")?;
        let mut command = exit::command(name, name == "unstake-all");
        let help = command.render_long_help().to_string();
        // Flatten only wrapping whitespace; require the full pinned intent
        // description, including its slippage/skipped-position caveats.
        let compact = |value: &str| value.split_whitespace().collect::<Vec<_>>().join(" ");
        let help = compact(&help);
        assert!(help.contains(&compact(spec.description)));
        assert!(help.contains(&format!(
            "Docs: {}/tx/{}",
            rtao_catalog::py::DOCS_URL,
            op.replace('_', "-")
        )));
        assert!(help.contains("Utility.batch_all"));
        assert!(help.contains("Staking proxy"));
        assert!(help.contains("NonTransfer"));
        assert!(help.contains(&format!("every hotkey with a {kind}")));
        let all = command
            .get_arguments()
            .find(|argument| argument.get_id() == "all_hotkeys")
            .ok_or("all-hotkeys option")?;
        assert_eq!(
            all.get_help().map(ToString::to_string),
            Some(format!(
                "Sweep every hotkey with a {kind} for this coldkey."
            ))
        );
    }
    Ok(())
}

#[test]
fn child_arguments_use_the_real_constructor_and_revoke_is_an_empty_child_set() -> TestResult {
    let children = format!("[[\"0.5\",\"{OTHER}\"]]");
    for (verb, extra, op) in [
        ("set", vec!["--children", children.as_str()], "set_children"),
        ("revoke", vec![], "set_children"),
        ("take", vec!["--take", "0.09"], "set_childkey_take"),
    ] {
        let mut argv = vec![
            "rtao", "stake", "child", verb, "--netuid", "1", "--hotkey", "Straße", "--json",
        ];
        argv.extend(extra);
        let parsed = parse(&argv)?;
        let (mut ctx, _) = context(&parsed)?;
        let Request::Tx(tx) = request(&mut ctx, &parsed)? else {
            return Err("expected semantic transaction".into());
        };
        assert_eq!(tx.op, op);
        assert_eq!(tx.args["hotkey_ss58"], json!(HOT));
        if verb == "revoke" {
            assert_eq!(tx.args["children"], json!([]));
        }
        if verb == "take" {
            assert_eq!(tx.intent()?.as_dyn().to_json_dyn()["take"], json!(5898));
        }
    }
    for malformed in ["{", "null", "[[2,3,4]]", "[[18446744073709551616,\"x\"]]"] {
        let parsed = parse(&[
            "rtao",
            "stake",
            "child",
            "set",
            "--netuid",
            "1",
            "--hotkey",
            "Straße",
            "--children",
            malformed,
            "--json",
        ])?;
        let (mut ctx, _) = context(&parsed)?;
        assert!(request(&mut ctx, &parsed).is_err());
    }
    Ok(())
}

#[test]
fn exit_discovery_ignores_zero_root_alpha_only_and_preserves_runtime_order() -> TestResult {
    let positions = vec![
        position(OTHER, 0, 3),
        position(HOT, 1, 9_007_199_254_740_993),
        position(OTHER, 2, 1),
        position(HOT, 3, 0),
        position(OWNER, 1, 0),
    ];
    assert_eq!(exit::live_hotkeys(&positions, true), vec![OTHER, HOT]);
    assert_eq!(exit::live_hotkeys(&positions, false), vec![HOT, OTHER]);
    let root_only = vec![position(OTHER, 0, u64::MAX)];
    assert!(exit::live_hotkeys(&root_only, false).is_empty());
    let single = exit::transaction(true, &[OTHER], Some(64))?;
    assert_eq!(single.op, "unstake_all");
    assert_eq!(single.period, Some(64));
    let multiple = exit::transaction(false, &[HOT, OTHER], None)?;
    assert_eq!(multiple.op, "batch");
    assert_eq!(
        multiple.args["intents"],
        json!([{"op":"unstake_all_alpha","hotkey_ss58":HOT},{"op":"unstake_all_alpha","hotkey_ss58":OTHER}])
    );
    assert!(exit::transaction(true, &[], None).is_err());
    assert_eq!(multiple.intent()?.as_dyn().wraps()[0].pallet, "Utility");
    Ok(())
}

#[test]
fn flat_json_keeps_subnet_currency_locks_root_yield_and_all_wallet_context() -> TestResult {
    let positions_value = valuation(vec![
        position(HOT, 0, 2_000_000_000),
        position(OTHER, 1, 1_500_000_000),
        position(HOT, 2, 1),
    ]);
    let locked = DynBalance::from_rao(900_000_000, NetUid(1));
    let locks = vec![ColdkeyLock {
        hotkey: HOT,
        netuid: NetUid(1),
        locked_alpha: locked.clone(),
        is_perpetual: true,
    }];
    let availability = vec![StakeAvailability {
        netuid: NetUid(1),
        total: DynBalance::from_rao(1_500_000_000, NetUid(1)),
        locked,
        available: DynBalance::from_rao(600_000_000, NetUid(1)),
    }];
    let owed = DynBalance::from_rao(500_000_000, NetUid::ROOT);
    let records = stake::position_records(&positions_value, &locks, &availability, &owed, None)?;
    assert_eq!(records.len(), 3); // The zero-valued dust record remains in JSON.
    assert_eq!(records[0]["stake_unit"], "TAO");
    assert_eq!(records[1]["stake_unit"], "alpha (netuid 1)");
    assert_eq!(records[1]["stake_amount"], json!(1.5));
    assert_eq!(records[1]["value_tao"], json!(3.0));
    assert_eq!(records[1]["locked_amount"], json!(0.9));
    assert_eq!(records[1]["available_amount"], json!(0.6));
    assert_eq!(records[1]["lock_hotkey"], json!(HOT));
    assert_eq!(records[1]["is_perpetual"], true);
    for record in &records {
        assert_eq!(record["personal_yield"], json!(0.25));
        assert_eq!(record["root_staked_tao"], json!(2.0));
        assert_eq!(record["accrued_basket_yield_tao"], json!(0.5));
        assert_eq!(record["auto_claim"], false);
        assert!(record.get("coldkey").is_none());
        assert!(record.get("wallet").is_none());
    }
    let all = stake::position_records(
        &positions_value,
        &locks,
        &availability,
        &owed,
        Some("wallet2"),
    )?;
    assert_eq!(all[0]["wallet"], "wallet2");
    assert_eq!(all[0]["coldkey"], json!(OWNER));
    let overflow = valuation(vec![position(HOT, 0, u64::MAX), position(OTHER, 0, 1)]);
    assert!(stake::position_records(&overflow, &[], &[], &owed, None).is_err());
    let boundary = valuation(vec![position(HOT, 0, 1_000_000_000)]);
    let records = stake::position_records(
        &boundary,
        &[],
        &[],
        &DynBalance::from_rao(9_007_199_254_740_995, NetUid::ROOT),
        None,
    )?;
    assert_eq!(
        records[0]["personal_yield"]
            .as_f64()
            .ok_or("yield ratio")?
            .to_bits(),
        0x4161_2e0b_e826_d696
    );
    let no_root = valuation(vec![position(HOT, 1, 1)]);
    assert_eq!(
        stake::position_records(&no_root, &[], &[], &owed, None)?[0]["personal_yield"],
        Value::Null
    );
    Ok(())
}

#[tokio::test]
async fn show_children_and_auto_execute_real_typed_reads_over_fake_rpc() -> TestResult {
    let mut state = FakeState::try_default()?;
    state.seed_runtime("StakeInfoRuntimeApi","get_stake_info_for_hotkey_coldkey_netuid",json!({"hotkey":HOT,"coldkey":OWNER,"netuid":1,"stake":9_007_199_254_740_993u64,"is_registered":true}))?;
    state.seed_python(
        "SubtensorModule",
        "ChildKeys",
        &[json!(HOT), json!(1)],
        json!([[u64::MAX, HOT], [1, OTHER]]),
    )?;
    state.seed_python(
        "SubtensorModule",
        "AutoStakeDestination",
        &[json!(OWNER), json!(1)],
        json!(HOT),
    )?;
    let (client, _) = client(state).await?;
    for (argv, expected) in [
        (
            vec![
                "rtao",
                "stake",
                "show",
                "--coldkey",
                "Owner",
                "--hotkey",
                "Straße",
                "--netuid",
                "1",
                "--json",
            ],
            json!({"coldkey":OWNER,"hotkey":HOT,"netuid":1,"stake":DynBalance::from_rao(9_007_199_254_740_993,NetUid(1)).to_python_string(),"stake_amount":9_007_199.254_740_993,"stake_unit":"alpha (netuid 1)"}),
        ),
        (
            vec![
                "rtao", "stake", "child", "get", "--hotkey", "Straße", "--netuid", "1", "--json",
            ],
            json!({"hotkey":HOT,"netuid":1,"children":[[u64::MAX,HOT],[1,OTHER]]}),
        ),
        (
            vec!["rtao", "stake", "auto", "--coldkey", "Owner", "--json"],
            json!([{"netuid":1,"hotkey":HOT}]),
        ),
    ] {
        let parsed = parse(&argv)?;
        let (mut ctx, sink) = context(&parsed)?;
        let request = request(&mut ctx, &parsed)?;
        stake::execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await?;
        let actual: Value = serde_json::from_slice(&sink.bytes(Stream::Stdout)?)?;
        assert_eq!(actual, expected);
    }
    client.close().await;
    Ok(())
}

#[test]
fn wizard_emits_the_exact_pinned_python_payload_without_a_connection() -> TestResult {
    let parsed = parse(&["rtao", "stake", "wizard", "--json"])?;
    let (mut ctx, sink) = context(&parsed)?;
    let request = request(&mut ctx, &parsed)?;
    assert!(stake::execute_local(&ctx, &request)?);
    let actual: Value = serde_json::from_slice(&sink.bytes(Stream::Stdout)?)?;
    assert_eq!(
        actual["move"],
        "btcli stake move --origin-netuid N --destination-netuid M --all"
    );
    assert_eq!(
        actual["units"],
        "amounts are in the ORIGIN subnet's alpha (TAO when origin netuid is 0); pass `--all` or `--amount all` to move the whole position"
    );
    assert_eq!(actual.as_object().ok_or("wizard object")?.len(), 5);
    Ok(())
}

#[derive(Clone)]
struct PublicKeys(Arc<std::sync::atomic::AtomicUsize>);
impl rtao_signer::KeyView for PublicKeys {
    fn coldkey_address(&self) -> Result<AccountId, rtao_signer::SignerError> {
        Ok(OWNER)
    }
    fn hotkey_address(&self) -> Result<AccountId, rtao_signer::SignerError> {
        Ok(HOT)
    }
    fn hotkey_public_key(&self) -> Result<[u8; 32], rtao_signer::SignerError> {
        Ok(HOT.0)
    }
}
impl rtao_signer::DynKeySource for PublicKeys {
    fn signer_for<'a>(
        &'a self,
        _: rtao_signer::SignerRole,
    ) -> rtao_signer::BoxFuture<'a, Result<Arc<dyn rtao_signer::Signer>, rtao_signer::SignerError>>
    {
        Box::pin(async {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(rtao_signer::SignerError::KeyView(
                "a preview must never acquire a signer".into(),
            ))
        })
    }
}
impl rtao_cli::context::ExternalSignerFactory for PublicKeys {
    fn keys<'a>(
        &'a self,
        _: &'a Globals,
        _: rtao_signer::SignerRole,
    ) -> rtao_signer::BoxFuture<
        'a,
        Result<Arc<dyn rtao_signer::DynKeySource>, rtao_cli::error::CliError>,
    > {
        Box::pin(async { Ok(Arc::new(self.clone()) as Arc<dyn rtao_signer::DynKeySource>) })
    }
}

#[tokio::test]
async fn bulk_exit_uses_atomic_calls_and_child_shield_default_without_acquiring_a_key() -> TestResult
{
    use rtao_client::View;
    let mut state = FakeState::try_default()?;
    state.seed_python(
        "System",
        "Account",
        &[json!(OWNER)],
        json!({"data":{"free":1_000_000_000_000u64}}),
    )?;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_info_for_coldkey",
        json!([
            {"hotkey":HOT,"coldkey":OWNER,"netuid":1,"stake":1,"is_registered":true},
            {"hotkey":OTHER,"coldkey":OWNER,"netuid":2,"stake":1,"is_registered":true}
        ]),
    )?;
    let (client, chain) = client(state).await?;
    let keys = PublicKeys(Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    let runtime = View::runtime(&client).await?;
    let expected = rtao_runtime::calls::utility::batch_all(vec![
        rtao_runtime::calls::subtensor_module::unstake_all_alpha(HOT).compose(&runtime)?,
        rtao_runtime::calls::subtensor_module::unstake_all_alpha(OTHER).compose(&runtime)?,
    ])
    .compose(&runtime)?;
    let tx = exit::transaction(false, &[HOT, OTHER], None)?;
    let intent = tx.intent()?;
    let plan = rtao_intents::executor(client.clone())
        .plan_dyn(intent.as_dyn(), &keys, &Default::default())
        .await?;
    assert_eq!(plan.call().as_bytes(), expected.as_bytes());
    for (shield, period, wants_marker, wants_error) in [
        (None, None, true, false),
        (Some(false), None, false, false),
        (Some(true), None, true, false),
        // NextKey is absent. An era forces the normal availability check:
        // a default can fall back, while an explicit opt-in must refuse.
        (None, Some(4), false, false),
        (Some(true), Some(4), false, true),
    ] {
        let parsed = parse(&[
            "rtao",
            "stake",
            "unstake-all-alpha",
            "--all-hotkeys",
            "--dry-run",
            "--json",
        ])?;
        let (mut ctx, sink) = context(&parsed)?;
        ctx.globals.signer_backend = Some("ledger".into());
        ctx.globals.signer_address = Some(OWNER.to_string());
        ctx.globals.mev_shield = shield;
        let request = Request::Exit(exit::Request {
            include_root: false,
            hotkey: None,
            all_hotkeys: true,
            period,
        });
        let result = stake::execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&keys),
            &mut PromptHistory::default(),
        )
        .await;
        assert_eq!(result.is_err(), wants_error);
        if wants_error {
            assert!(
                result
                    .err()
                    .ok_or("expected explicit shield refusal")?
                    .message
                    .contains("MEV shield is not active")
            );
        } else {
            let payload: Value = serde_json::from_slice(&sink.bytes(Stream::Stdout)?)?;
            assert_eq!(payload["op"], "batch");
            assert_eq!(
                payload["effects"]
                    .as_array()
                    .ok_or("effects")?
                    .iter()
                    .any(|effect| effect
                        .as_str()
                        .is_some_and(|text| text.starts_with("submitted MEV-shielded:"))),
                wants_marker
            );
        }
    }
    assert_eq!(keys.0.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(
        chain
            .state()
            .lock()
            .map_err(|_| "fake state")?
            .submissions
            .is_empty()
    );
    client.close().await;
    Ok(())
}

fn seed_list_availability(state: &mut FakeState, has_root: bool, locked: u64) -> TestResult {
    use rtao_core::{codec::Value as CoreValue, ops::runtime_api, runtime::TypeSpec};
    use rtao_testkit::fakes::json_to_core;
    let api = "StakeInfoRuntimeApi";
    let method = "get_stake_availability_for_coldkeys";
    let signature = runtime_api::runtime_api_method(&state.runtime, api, method)?;
    let netuids = if has_root {
        vec![0, 1, 2, 3]
    } else {
        vec![1, 2, 3]
    };
    let input = runtime_api::encode_params(
        &state.runtime,
        api,
        signature,
        &[
            CoreValue::List(vec![CoreValue::Bytes(OWNER.0.to_vec())]),
            CoreValue::List(netuids.into_iter().map(CoreValue::Int).collect()),
        ],
    )?;
    let output = state.runtime.encode_spec(
        &TypeSpec::Id(signature.output),
        &CoreValue::Dict(vec![(
            CoreValue::Bytes(OWNER.0.to_vec()),
            CoreValue::Dict(vec![(
                CoreValue::Int(1),
                json_to_core(&json!({"total":101_000_000_001u64,"locked":locked,"available":101_000_000_001u64-locked}))?,
            )]),
        )]),
    )?;
    state.seed_runtime_encoded(format!("{api}_{method}"), input, output);
    Ok(())
}

#[tokio::test]
async fn list_keeps_all_json_positions_and_globally_sorts_the_filtered_human_rows() -> TestResult {
    const TINY: AccountId = AccountId([10; 32]);
    const DUST: AccountId = AccountId([11; 32]);
    const LOCK_TARGET: AccountId = AccountId([12; 32]);
    for (locked_rao, principal_rao, accrued_rao) in [
        (0u64, 0u64, 0u64),
        (900_000_000, 0, 0),
        (0, 2_000_000_000, 0),
        (900_000_000, 2_000_000_000, 500_000_000),
    ] {
        let mut state = FakeState::try_default()?;
        state.seed_python(
            "SubtensorModule",
            "SubnetState",
            &[json!(1)],
            json!("PendingDissolution"),
        )?;
        state.seed_python("SubtensorModule", "TokenSymbol", &[json!(2)], json!("ש"))?;
        state.seed_python("SubtensorModule", "TokenSymbol", &[json!(3)], json!("0"))?;
        let mut positions = json!([
            {"hotkey":HOT,"coldkey":OWNER,"netuid":1,"stake":100_000_000_000u64,"is_registered":true},
            {"hotkey":OTHER,"coldkey":OWNER,"netuid":1,"stake":1_000_000_000u64,"is_registered":true},
            {"hotkey":OWNER,"coldkey":OWNER,"netuid":2,"stake":50_000_000_000u64,"is_registered":true},
            {"hotkey":TINY,"coldkey":OWNER,"netuid":1,"stake":1,"is_registered":false},
            {"hotkey":DUST,"coldkey":OWNER,"netuid":3,"stake":1,"is_registered":false}
        ]);
        if principal_rao > 0 {
            positions.as_array_mut().ok_or("positions")?.push(json!(
                {"hotkey":HOT,"coldkey":OWNER,"netuid":0,"stake":principal_rao,"is_registered":true}
            ));
        }
        state.seed_runtime(
            "StakeInfoRuntimeApi",
            "get_stake_info_for_coldkey",
            positions.clone(),
        )?;
        state.seed_runtime(
            "StakeInfoRuntimeApi",
            "get_stake_info_for_coldkeys",
            json!([[OWNER, positions]]),
        )?;
        state.seed_runtime("SwapRuntimeApi","current_alpha_price_all",json!([
            {"netuid":1,"price":1_000_000_000},{"netuid":2,"price":1_000_000_000},{"netuid":3,"price":1_000_000_000}
        ]))?;
        seed_list_availability(&mut state, principal_rao > 0, locked_rao)?;
        if locked_rao > 0 {
            let lock = json!({"locked_mass":locked_rao,"conviction":{"bits":0},"last_update":0});
            state.seed_python(
                "SubtensorModule",
                "Lock",
                &[json!(OWNER), json!(1), json!(LOCK_TARGET)],
                lock.clone(),
            )?;
            state.seed_python(
                "SubtensorModule",
                "DecayingLock",
                &[json!(OWNER), json!(1)],
                json!(false),
            )?;
            state.seed_runtime("StakeInfoRuntimeApi", "get_coldkey_lock", lock)?;
        }
        state.seed_runtime(
            "BetaBasketRuntimeApi",
            "get_root_basket_owed",
            json!(accrued_rao),
        )?;
        let (client, _) = client(state).await?;
        for (json_mode, dust, quiet, all_wallets) in [
            (true, false, false, false),
            (true, false, true, true),
            (false, false, false, false),
            (false, true, false, false),
            (false, false, true, true),
        ] {
            let mut argv = vec!["rtao", "stake", "list", "--coldkey", "Owner"];
            if json_mode {
                argv.push("--json");
            }
            if dust {
                argv.push("--dust");
            }
            if quiet {
                argv.push("--quiet");
            }
            let parsed = parse(&argv)?;
            let (mut ctx, sink) = context(&parsed)?;
            ctx.books.addresses.extend([
                json!({"name":"TinyLeaf","address":TINY}),
                json!({"name":"DustSubnet","address":DUST}),
                json!({"name":"LockTarget","address":LOCK_TARGET}),
            ]);
            let request = if all_wallets {
                Request::List {
                    owners: vec![(Some("wallet10".into()), OWNER)],
                    dust,
                    all_wallets: true,
                }
            } else {
                request(&mut ctx, &parsed)?
            };
            stake::execute(
                &mut ctx,
                &client,
                &request,
                Default::default(),
                None,
                &mut PromptHistory::default(),
            )
            .await?;
            let output = sink.text(Stream::Stdout)?;
            if json_mode {
                let records: Value = serde_json::from_str(&output)?;
                let records = records.as_array().ok_or("records")?;
                assert_eq!(records.len(), 5 + usize::from(principal_rao > 0));
                assert_eq!(records[2]["stake"], "50.000000000ש");
                assert_eq!(records[4]["stake"], "0.0000000010");
                assert_eq!(records[3]["hotkey"], json!(TINY));
                assert_eq!(records[4]["registered"], false);
                assert_eq!(records[0]["locked_amount"], json!(locked_rao as f64 / 1e9));
                assert_eq!(
                    records[0]["available_amount"],
                    json!((101_000_000_001u64 - locked_rao) as f64 / 1e9)
                );
                for record in records {
                    assert_eq!(record["root_staked_tao"], json!(principal_rao as f64 / 1e9));
                    assert_eq!(
                        record["accrued_basket_yield_tao"],
                        json!(accrued_rao as f64 / 1e9)
                    );
                    assert_eq!(
                        record["personal_yield"],
                        if principal_rao > 0 {
                            json!(accrued_rao as f64 / principal_rao as f64)
                        } else {
                            Value::Null
                        }
                    );
                    assert_eq!(record["auto_claim"], false);
                    assert_eq!(
                        record.get("wallet"),
                        all_wallets.then(|| json!("wallet10")).as_ref()
                    );
                    assert_eq!(
                        record.get("coldkey"),
                        all_wallets.then(|| json!(OWNER)).as_ref()
                    );
                    if record["netuid"] == 1 && locked_rao > 0 {
                        assert_eq!(record["lock_hotkey"], json!(LOCK_TARGET));
                        assert_eq!(record["is_perpetual"], true);
                    } else {
                        assert!(record.get("lock_hotkey").is_none());
                        assert!(record.get("is_perpetual").is_none());
                    }
                }
                assert!(sink.bytes(Stream::Stderr)?.is_empty());
            } else {
                assert!(output.contains("pending automatic payout"));
                assert!(output.contains("unavailable for manual unstaking"));
                let large = output.find("Straße").ok_or("large position")?;
                let middle = output.find("Owner").ok_or("middle position")?;
                let small = output.find("Other").ok_or("small position")?;
                assert!(large < middle && middle < small);
                assert_eq!(output.contains("TinyLeaf"), dust);
                assert_eq!(output.contains("DustSubnet"), dust);
                let header = output
                    .lines()
                    .find(|line| line.contains("stake (α)"))
                    .ok_or("stake header")?;
                assert_eq!(header.contains("wallet"), all_wallets);
                assert_eq!(header.contains("locked (α)"), locked_rao > 0);
                assert!(header.contains("value (τ)"));
                let visible = 3 + usize::from(principal_rao > 0) + 2 * usize::from(dust);
                assert_eq!(output.matches('\u{2068}').count(), visible);
                assert_eq!(output.matches('\u{2069}').count(), visible);
                let owner = output
                    .lines()
                    .find(|line| line.contains("Owner"))
                    .ok_or("owner row")?;
                assert!(owner.ends_with("\u{2068}ש\u{2069}"));
                assert_eq!(owner.matches('ש').count(), 1);
                assert_eq!(owner.matches("50.000000000").count(), 2);
                if dust {
                    let tiny = output
                        .lines()
                        .find(|line| line.contains("DustSubnet"))
                        .ok_or("dust row")?;
                    assert!(tiny.ends_with("\u{2068}0\u{2069}"));
                    assert_eq!(tiny.matches("0.000000001").count(), 2);
                }
                if principal_rao > 0 {
                    let root = output
                        .lines()
                        .find(|line| line.contains("0 (root)"))
                        .ok_or("root row")?;
                    assert!(root.ends_with("\u{2068}τ\u{2069}"));
                    assert_eq!(root.matches('τ').count(), 1);
                }
                if locked_rao > 0 {
                    let largest = output
                        .lines()
                        .find(|line| line.contains("Straße"))
                        .ok_or("largest row")?;
                    assert_eq!(output.matches("0.900000000").count(), 1);
                    assert!(largest.contains("0.900000000"));
                    assert!(largest.ends_with("\u{2068}α₁\u{2069}"));
                    assert_eq!(largest.matches("α₁").count(), 1);
                    assert!(largest.contains("lock on LockTarget"));
                }
                let has_yield = principal_rao > 0 || accrued_rao > 0;
                assert_eq!(output.contains("accrued basket yield:"), has_yield);
                assert_eq!(output.contains("root principal:"), has_yield);
                assert_eq!(output.contains("rtao root claim"), has_yield);
                if principal_rao > 0 {
                    let ratio = if accrued_rao > 0 {
                        "25.00% of root stake"
                    } else {
                        "0.00% of root stake"
                    };
                    assert!(output.contains(ratio));
                }
                assert_eq!(output.matches("(spot, excl. slippage/fees)").count(), 1);
                if !dust && !quiet {
                    let diagnostic = sink.text(Stream::Stderr)?;
                    assert!(diagnostic.contains("1 dust subnet and 1 dust position hidden"));
                }
                if quiet {
                    assert!(sink.bytes(Stream::Stderr)?.is_empty());
                }
            }
        }
        client.close().await;
    }
    Ok(())
}

struct ScriptTerminal {
    answers: std::collections::VecDeque<Result<String, PromptError>>,
    prompts: Arc<Mutex<Vec<String>>>,
}
impl Terminal for ScriptTerminal {
    fn stdin_is_tty(&self) -> bool {
        true
    }
    fn stderr_is_tty(&self) -> bool {
        true
    }
    fn read_line(&mut self, label: &str) -> Result<String, PromptError> {
        self.prompts
            .lock()
            .map_err(|_| PromptError::Io)?
            .push(label.into());
        self.answers
            .pop_front()
            .unwrap_or(Err(PromptError::Unavailable))
    }
    fn read_secret(&mut self, _: &str) -> Result<rtao_wallet::SecretString, PromptError> {
        Err(PromptError::Unavailable)
    }
    fn message(&mut self, _: &str) -> Result<(), PromptError> {
        Ok(())
    }
}
fn interactive(ctx: &mut AppContext, answers: &[&str]) -> Arc<Mutex<Vec<String>>> {
    let prompts = Arc::new(Mutex::new(Vec::new()));
    ctx.globals.wallet_given = true;
    ctx.terminal = Arc::new(Mutex::new(Box::new(ScriptTerminal {
        answers: answers.iter().map(|value| Ok((*value).into())).collect(),
        prompts: prompts.clone(),
    })));
    prompts
}

#[tokio::test]
async fn generated_source_picker_fills_hotkey_and_netuid_once_and_preserves_replay() -> TestResult {
    use rtao_cli::commands::generated::TxRequest;
    let mut state = FakeState::try_default()?;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_info_for_coldkey",
        json!([
            {"hotkey":HOT,"coldkey":OWNER,"netuid":19,"stake":1_000_000_000u64,"is_registered":true}
        ]),
    )?;
    state.seed_runtime(
        "SwapRuntimeApi",
        "current_alpha_price_all",
        json!([{"netuid":19,"price":1_000_000_000}]),
    )?;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_availability_for_coldkeys",
        json!({}),
    )?;
    let (client, _) = client(state).await?;
    let parsed = parse(&[
        "rtao",
        "stake",
        "remove",
        "--amount-alpha",
        "all",
        "--proxy-for",
        "Owner",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let prompts = interactive(&mut ctx, &[]);
    let mut history = PromptHistory::default();
    let leaf = parsed
        .subcommand()
        .ok_or("group")?
        .1
        .subcommand()
        .ok_or("leaf")?
        .1;
    let tx =
        TxRequest::from_matches_with_client(&mut ctx, &client, "remove_stake", leaf, &mut history)
            .await?;
    assert_eq!(tx.args["hotkey_ss58"], json!(HOT));
    assert_eq!(tx.args["netuid"], 19);
    assert!(prompts.lock().map_err(|_| "prompts")?.is_empty());
    let replay = history.replay_command(&["rtao".into(), "stake".into(), "remove".into()]);
    assert!(replay.contains("--netuid 19"));
    assert!(replay.contains(&format!("--hotkey {HOT}")));
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn generated_target_and_destination_pickers_record_only_public_selected_accounts()
-> TestResult {
    use rtao_cli::commands::generated::TxRequest;
    let (client, _) = client(FakeState::try_default()?).await?;
    let destination = OWNER.to_string();
    for (argv, op, answer, field, expected) in [
        (
            vec!["rtao", "stake", "add", "--netuid", "1", "--amount", "1"],
            "add_stake",
            "Other",
            "hotkey_ss58",
            OTHER,
        ),
        (
            vec![
                "rtao",
                "stake",
                "transfer",
                "--origin-netuid",
                "1",
                "--dest-netuid",
                "2",
                "--hotkey",
                "Straße",
                "--amount-alpha",
                "all",
            ],
            "transfer_stake",
            destination.as_str(),
            "dest_coldkey_ss58",
            OWNER,
        ),
    ] {
        let parsed = parse(&argv)?;
        let (mut ctx, _) = context(&parsed)?;
        let prompts = interactive(&mut ctx, &[answer]);
        let mut history = PromptHistory::default();
        let leaf = parsed
            .subcommand()
            .ok_or("group")?
            .1
            .subcommand()
            .ok_or("leaf")?
            .1;
        let tx =
            TxRequest::from_matches_with_client(&mut ctx, &client, op, leaf, &mut history).await?;
        assert_eq!(tx.args[field], json!(expected));
        assert_eq!(prompts.lock().map_err(|_| "prompts")?.len(), 1);
        let replay = history.replay_command(&["rtao".into(), "stake".into()]);
        assert!(replay.contains(&expected.to_string()));
    }
    client.close().await;
    Ok(())
}

// D-085: a named wallet hotkey is the add-stake target on a terminal too.
#[tokio::test]
async fn connected_add_stake_targets_a_named_wallet_hotkey_without_the_picker() -> TestResult {
    use rtao_cli::commands::generated::TxRequest;
    let root = TempRoot::new();
    let hotkeys = root.path().join("chosen").join("hotkeys");
    std::fs::create_dir_all(&hotkeys)?;
    std::fs::write(
        root.path().join("chosen").join("coldkeypub.txt"),
        serde_json::to_vec(&json!({"ss58Address":OWNER,"cryptoType":1}))?,
    )?;
    let public = serde_json::to_vec(&json!({"ss58Address":OTHER,"cryptoType":1}))?;
    std::fs::write(hotkeys.join("workerpub.txt"), &public)?;
    std::fs::write(hotkeys.join("worker"), public)?;
    let (client, _) = client(FakeState::try_default()?).await?;
    let parsed = parse(&[
        "rtao",
        "stake",
        "add",
        "--netuid",
        "1",
        "--amount",
        "1",
        "--wallet",
        "chosen",
        "--wallet-hotkey",
        "worker",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    ctx.globals.wallet_path = root.path().to_owned();
    assert!(ctx.globals.hotkey_given);
    let prompts = interactive(&mut ctx, &[]);
    let leaf = parsed
        .subcommand()
        .ok_or("group")?
        .1
        .subcommand()
        .ok_or("leaf")?
        .1;
    let tx = TxRequest::from_matches_with_client(
        &mut ctx,
        &client,
        "add_stake",
        leaf,
        &mut PromptHistory::default(),
    )
    .await?;
    assert_eq!(tx.args["hotkey_ss58"], json!(OTHER));
    assert!(prompts.lock().map_err(|_| "prompts")?.is_empty());

    // A missing named hotkey stays an input error and never opens the picker.
    let parsed = parse(&[
        "rtao",
        "stake",
        "add",
        "--netuid",
        "1",
        "--amount",
        "1",
        "--wallet",
        "chosen",
        "--wallet-hotkey",
        "absent",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    ctx.globals.wallet_path = root.path().to_owned();
    assert!(ctx.globals.hotkey_given);
    let prompts = interactive(&mut ctx, &["Other"]);
    let leaf = parsed
        .subcommand()
        .ok_or("group")?
        .1
        .subcommand()
        .ok_or("leaf")?
        .1;
    let error = TxRequest::from_matches_with_client(
        &mut ctx,
        &client,
        "add_stake",
        leaf,
        &mut PromptHistory::default(),
    )
    .await
    .err()
    .ok_or("a missing named hotkey must refuse")?;
    assert_eq!(error.code, 2, "{}", error.message);
    assert!(error.message.contains("absent"), "{}", error.message);
    assert!(prompts.lock().map_err(|_| "prompts")?.is_empty());
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn empty_human_positions_still_show_accrued_yield_and_claim_guidance() -> TestResult {
    for accrued_rao in [0u64, 500_000_000] {
        let mut state = FakeState::try_default()?;
        state.seed_runtime(
            "StakeInfoRuntimeApi",
            "get_stake_info_for_coldkey",
            json!([]),
        )?;
        state.seed_runtime("SwapRuntimeApi", "current_alpha_price_all", json!([]))?;
        state.seed_runtime(
            "BetaBasketRuntimeApi",
            "get_root_basket_owed",
            json!(accrued_rao),
        )?;
        let (client, _) = client(state).await?;
        for (json_mode, quiet) in [(false, false), (false, true), (true, false)] {
            let mut argv = vec!["rtao", "stake", "list", "--coldkey", "Owner"];
            if json_mode {
                argv.push("--json");
            }
            if quiet {
                argv.push("--quiet");
            }
            let parsed = parse(&argv)?;
            let (mut ctx, sink) = context(&parsed)?;
            let request = request(&mut ctx, &parsed)?;
            stake::execute(
                &mut ctx,
                &client,
                &request,
                Default::default(),
                None,
                &mut PromptHistory::default(),
            )
            .await?;
            let output = sink.text(Stream::Stdout)?;
            if json_mode {
                assert_eq!(serde_json::from_str::<Value>(&output)?, json!([]));
            } else {
                assert!(output.contains("none"));
                assert_eq!(
                    output.contains("accrued basket yield: τ0.500000000"),
                    accrued_rao > 0
                );
                assert_eq!(output.contains("rtao root claim"), accrued_rao > 0);
                assert_eq!(output.contains("root principal:"), accrued_rao > 0);
                assert!(!output.contains("% of root stake"));
                assert_eq!(output.matches("(spot, excl. slippage/fees)").count(), 1);
                if accrued_rao == 0 {
                    assert!(!output.contains("yield"));
                }
            }
            assert!(sink.bytes(Stream::Stderr)?.is_empty());
        }
        client.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn source_owner_labels_keep_account_reads_and_explicit_show_context() -> TestResult {
    use rtao_cli::commands::generated::TxRequest;
    let root = TempRoot::new();
    let wallet = root.path().join("chosen");
    std::fs::create_dir(&wallet)?;
    std::fs::write(
        wallet.join("coldkeypub.txt"),
        serde_json::to_vec(&json!({"ss58Address":HOT,"cryptoType":1}))?,
    )?;
    let mut state = FakeState::try_default()?;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_info_for_coldkey",
        json!([]),
    )?;
    state.seed_runtime("SwapRuntimeApi", "current_alpha_price_all", json!([]))?;
    let (client, chain) = client(state).await?;
    for mode in [
        "wallet",
        "proxy",
        "configured proxy",
        "self",
        "multisig",
        "external",
    ] {
        let parsed = parse(&[
            "rtao",
            "stake",
            "remove",
            "--amount-alpha",
            "all",
            "--netuid",
            "19",
            "--wallet",
            "chosen",
        ])?;
        let (mut ctx, _) = context(&parsed)?;
        ctx.globals.wallet_path = root.path().to_owned();
        ctx.passwords.native_provider = None;
        interactive(&mut ctx, &[]);
        let (expected_owner, expected_label) = match mode {
            "proxy" => {
                ctx.globals.proxy_for = Some("Owner".into());
                (OWNER, "Owner".to_owned())
            }
            "configured proxy" => {
                ctx.config.insert("proxy_for".into(), json!("Owner"));
                (OWNER, "Owner".to_owned())
            }
            "self" => {
                ctx.config.insert("proxy_for".into(), json!("Owner"));
                ctx.globals.proxy_for = Some("self".into());
                (HOT, "wallet 'chosen'".to_owned())
            }
            "multisig" => {
                ctx.books.multisigs =
                    vec![json!({"name":"chosen","threshold":2,"signatories":[HOT,OTHER]})];
                let account = ctx
                    .resolve_address("coldkey_ss58", None)?
                    .ok_or("multisig owner")?;
                assert_ne!(account, HOT);
                (account, "multisig 'chosen'".to_owned())
            }
            "external" => {
                ctx.globals.signer_backend = Some("ledger".into());
                ctx.globals.signer_address = Some(OTHER.to_string());
                (OTHER, format!("signer {OTHER}"))
            }
            _ => (HOT, "wallet 'chosen'".to_owned()),
        };
        let start = chain.requests().len();
        let group = parsed.subcommand().ok_or("stake group")?.1;
        let leaf = group.subcommand().ok_or("remove leaf")?.1;
        let error = TxRequest::from_matches_with_client(
            &mut ctx,
            &client,
            "remove_stake",
            leaf,
            &mut PromptHistory::default(),
        )
        .await
        .err()
        .ok_or("empty source must refuse")?;
        assert_eq!(error.code, 1);
        assert_eq!(
            error.message,
            format!("{expected_label} has no stake on netuid 19")
        );
        assert_eq!(
            error.help.as_deref(),
            Some("`rtao stake list` shows every position")
        );
        let reads = chain
            .requests()
            .into_iter()
            .skip(start)
            .filter(|request| {
                request.method == "state_call"
                    && request.params[0] == "StakeInfoRuntimeApi_get_stake_info_for_coldkey"
            })
            .collect::<Vec<_>>();
        assert_eq!(reads.len(), 1);
        assert_eq!(
            reads[0].params[1],
            format!("0x{}", hex::encode(expected_owner.0))
        );
    }
    let owner_address = OWNER.to_string();
    for (raw, expected_owner, expected_label) in [
        (Some("Owner"), OWNER, "Owner"),
        (Some(owner_address.as_str()), OWNER, owner_address.as_str()),
        (None, HOT, "wallet 'chosen'"),
    ] {
        let mut argv = vec![
            "rtao", "stake", "show", "--netuid", "19", "--wallet", "chosen",
        ];
        if let Some(raw) = raw {
            argv.extend(["--coldkey", raw]);
        }
        let parsed = parse(&argv)?;
        let (mut ctx, _) = context(&parsed)?;
        ctx.globals.wallet_path = root.path().to_owned();
        ctx.passwords.native_provider = None;
        interactive(&mut ctx, &[]);
        let request = request(&mut ctx, &parsed)?;
        let start = chain.requests().len();
        let error = stake::execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await
        .err()
        .ok_or("empty show source must refuse")?;
        assert_eq!(error.code, 1);
        assert_eq!(
            error.message,
            format!("{expected_label} has no stake on netuid 19")
        );
        let reads = chain
            .requests()
            .into_iter()
            .skip(start)
            .filter(|request| {
                request.method == "state_call"
                    && request.params[0] == "StakeInfoRuntimeApi_get_stake_info_for_coldkey"
            })
            .collect::<Vec<_>>();
        assert_eq!(reads.len(), 1);
        assert_eq!(
            reads[0].params[1],
            format!("0x{}", hex::encode(expected_owner.0))
        );
    }
    assert!(
        chain
            .requests()
            .iter()
            .all(|request| !request.method.starts_with("author_"))
    );
    assert!(chain.mutate_state(|state| state.submissions.is_empty()));
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn stake_list_uses_natural_local_aliases_and_empty_contacts_allow_chain_names() -> TestResult
{
    let wallets = TempRoot::new();
    // File creation order opposes natural wallet and hotkey ordering.
    for (wallet, hotkey) in [
        ("wallet10", "wrong-wallet"),
        ("wallet2", "hot10"),
        ("wallet2", "hot2"),
    ] {
        let directory = wallets.path().join(wallet);
        std::fs::create_dir_all(directory.join("hotkeys"))?;
        std::fs::write(
            directory.join("coldkeypub.txt"),
            serde_json::to_vec(&json!({"ss58Address":OWNER,"cryptoType":1}))?,
        )?;
        std::fs::write(
            directory.join("hotkeys").join(hotkey),
            serde_json::to_vec(&json!({"ss58Address":HOT,"cryptoType":1}))?,
        )?;
    }
    let mut state = FakeState::try_default()?;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_info_for_coldkey",
        json!([
            {"hotkey":HOT,"coldkey":OWNER,"netuid":1,"stake":1_000_000_000u64,"is_registered":true},
            {"hotkey":OTHER,"coldkey":OWNER,"netuid":1,"stake":500_000_000u64,"is_registered":true}
        ]),
    )?;
    state.seed_runtime(
        "SwapRuntimeApi",
        "current_alpha_price_all",
        json!([
            {"netuid":1,"price":1_000_000_000}
        ]),
    )?;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_availability_for_coldkeys",
        json!({}),
    )?;
    state.seed_runtime("BetaBasketRuntimeApi", "get_root_basket_owed", json!(0))?;
    state.seed_python("SubtensorModule", "Owner", &[json!(OTHER)], json!(OWNER))?;
    state.seed_python(
        "SubtensorModule",
        "IdentitiesV2",
        &[json!(OWNER)],
        json!({"name":"chain-only"}),
    )?;
    let (client, chain) = client(state).await?;
    let parsed = parse(&["rtao", "stake", "list", "--coldkey", &OWNER.to_string()])?;
    let (mut ctx, sink) = context(&parsed)?;
    ctx.globals.wallet_path = wallets.path().to_owned();
    ctx.books.addresses = vec![
        json!({"name":"contact-must-not-replace-hot2","address":HOT}),
        json!({"name":"","address":OTHER}),
    ];
    let request = request(&mut ctx, &parsed)?;
    let outcome = stake::execute(
        &mut ctx,
        &client,
        &request,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await;
    client.close().await;
    outcome?;
    let text = sink.text(Stream::Stdout)?;
    assert!(text.contains("hot2"), "{text}");
    assert!(text.contains("chain-only"), "{text}");
    assert!(!text.contains("hot10"));
    assert!(!text.contains("wrong-wallet"));
    assert!(!text.contains("contact-must-not-replace-hot2"));
    assert!(sink.text(Stream::Stderr)?.is_empty());
    assert!(chain.mutate_state(|state| state.submissions.is_empty()));
    assert!(
        chain
            .requests()
            .iter()
            .all(|request| !request.method.starts_with("author_"))
    );
    Ok(())
}

// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_subnet_lifecycle.py @ 5749dbfbe4a78ccd3938d46ffae45e059488feb7 (Apache-2.0); modified by rtao.
#[test]
fn lifecycle_stake_records_preserve_state_and_explain_automatic_payout() -> TestResult {
    use rtao_reads::SubnetLifecycleState as State;
    for (state, note) in [
        (State::PendingDissolution, "pending automatic payout"),
        (State::Dissolving, "automatic payout in progress"),
    ] {
        let mut position = position(HOT, 9, 2_000_000_000);
        position.subnet_state = Some(state);
        let rows = stake::position_records(
            &valuation(vec![position]),
            &[],
            &[],
            &DynBalance::from_rao(0, NetUid::ROOT),
            None,
        )?;
        assert_eq!(rows[0]["subnet_state"], json!(state));
        assert_eq!(stake::automatic_payout_note(Some(state)), Some(note));
    }
    assert_eq!(stake::automatic_payout_note(Some(State::Started)), None);
    assert_eq!(stake::automatic_payout_note(None), None);
    Ok(())
}

#[tokio::test]
async fn single_and_all_wallet_stake_lists_explain_payout_without_availability() -> TestResult {
    let mut state = FakeState::try_default()?;
    for (netuid, status) in [(9, "PendingDissolution"), (10, "Dissolving")] {
        state.seed_python(
            "SubtensorModule",
            "SubnetState",
            &[json!(netuid)],
            json!(status),
        )?;
    }
    let positions = json!([
        {"hotkey":HOT,"coldkey":OWNER,"netuid":9,"stake":2_000_000_000u64,"is_registered":false},
        {"hotkey":OTHER,"coldkey":OWNER,"netuid":10,"stake":3_000_000_000u64,"is_registered":false}
    ]);
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_info_for_coldkey",
        positions.clone(),
    )?;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_info_for_coldkeys",
        json!([[OWNER, positions]]),
    )?;
    state.seed_runtime(
        "SwapRuntimeApi",
        "current_alpha_price_all",
        json!([{"netuid":9,"price":1_000_000_000u64},{"netuid":10,"price":1_000_000_000u64}]),
    )?;
    state.seed_runtime("BetaBasketRuntimeApi", "get_root_basket_owed", json!(0))?;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_availability_for_coldkeys",
        json!({}),
    )?;
    let (client, chain) = client(state).await?;
    for all_wallets in [false, true] {
        for json_mode in [false, true] {
            let mut args = vec!["rtao", "stake", "list", "--coldkey", "Owner"];
            if json_mode {
                args.push("--json");
            }
            let parsed = parse(&args)?;
            let (mut ctx, sink) = context(&parsed)?;
            let request = Request::List {
                owners: vec![(Some("wallet".into()), OWNER)],
                dust: false,
                all_wallets,
            };
            stake::execute(
                &mut ctx,
                &client,
                &request,
                Default::default(),
                None,
                &mut PromptHistory::default(),
            )
            .await?;
            let text = sink.text(Stream::Stdout)?;
            if json_mode {
                let rows: Value = serde_json::from_str(&text)?;
                assert_eq!(rows[0]["subnet_state"], "pending_dissolution");
                assert_eq!(rows[1]["subnet_state"], "dissolving");
                // The availability read projects missing runtime rows to zero values.
                assert_eq!(rows[0]["locked_amount"], 0.0);
                assert_eq!(rows[1]["available_amount"], 0.0);
            } else {
                assert!(text.contains("pending automatic payout"));
                assert!(text.contains("automatic payout in progress"));
                assert_eq!(text.matches("unavailable for manual unstaking").count(), 2);
            }
        }
    }
    assert!(
        !chain
            .requests()
            .iter()
            .any(|request| request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_bulk_scope_flags_require_all
// pyt: unit/test_cli_stake_remove_all.py::test_conflicting_bulk_scope_flags_are_rejected
// pyt: unit/test_cli_stake_remove_all.py::test_single_position_form_is_unchanged
// pyt: unit/test_cli_stake_remove_all.py::test_tx_remove_stake_has_no_sweep_flags
#[test]
fn sweep_scopes_require_explicit_full_exit_and_keep_single_remove() -> TestResult {
    for (arguments, expected) in [
        (&["--all-positions", "-w", "chosen"][..], "requires --all"),
        (&["--all-wallets"][..], "requires --all"),
        (
            &["--all", "--all-positions", "--all-wallets"][..],
            "mutually exclusive",
        ),
        (
            &["--all", "--all-wallets", "--amount-alpha", "2"][..],
            "not both",
        ),
    ] {
        let mut argv = vec!["rtao", "stake", "remove", "--dry-run"];
        argv.extend_from_slice(arguments);
        let parsed = parse(&argv)?;
        let (mut ctx, _) = context(&parsed)?;
        let error = request(&mut ctx, &parsed).err().ok_or("expected refusal")?;
        assert_eq!(error.code, 2);
        assert!(error.message.contains(expected), "{error}");
    }
    let address = HOT.to_string();
    let parsed = parse(&[
        "rtao", "stake", "remove", "--all", "--hotkey", &address, "--netuid", "1",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let Request::Tx(tx) = request(&mut ctx, &parsed)? else {
        return Err("expected the generated single-position path".into());
    };
    assert_eq!(tx.op, "remove_stake");
    assert_eq!(tx.args["amount_alpha"], "all");
    // A sweep must never fall back to another wallet's Shield carrier.
    assert!(
        parse(&[
            "rtao",
            "stake",
            "remove",
            "--all",
            "--all-wallets",
            "--proxied-carrier"
        ])
        .is_err()
    );
    let tree = rtao_cli::commands::command_tree()?;
    assert!(
        tree.try_get_matches_from(["rtao", "tx", "remove-stake", "--all-wallets"])
            .is_err()
    );
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_bare_all_without_bulk_scope_flag_preserves_missing_selector_error
// pyt: unit/test_cli_stake_remove_all.py::test_all_positions_requires_an_explicit_wallet
// pyt: unit/test_cli_stake_remove_all.py::test_all_wallets_rejects_explicit_wallet_flag
// pyt: unit/test_cli_stake_remove_all.py::test_bulk_scope_flags_cannot_combine_with_position_selectors
// pyt: unit/test_cli_stake_remove_all.py::test_exclude_requires_all_wallets
// pyt: unit/test_cli_stake_remove_all.py::test_amount_and_sweep_are_exclusive
// pyt: unit/test_cli_stake_remove_all.py::test_an_invalid_option_is_a_usage_error
// pyt: unit/test_cli_stake_remove_all.py::test_other_signers_are_refused_up_front
#[test]
fn sweep_rejects_ambiguous_scope_and_invalid_options_before_wallet_discovery() -> TestResult {
    let address = HOT.to_string();
    let refused = |root: &[&str], flags: &[&str], env, expected: &str| -> TestResult {
        let mut args = vec!["rtao", "--yes"];
        args.extend_from_slice(root);
        args.extend(["stake", "remove", "--all"]);
        args.extend_from_slice(flags);
        let parsed = parse(&args)?;
        let (mut ctx, _) = context_with_wallet(&parsed, env)?;
        let error = request(&mut ctx, &parsed)
            .err()
            .ok_or("expected usage error")?;
        assert_eq!(error.code, 2, "{args:?}: {error}");
        assert!(error.message.contains(expected), "{args:?}: {error}");
        Ok(())
    };
    let wallet = &["-w", "chosen"][..];
    for (root, leaf) in [(&[][..], &[][..]), (wallet, &[][..]), (&[][..], wallet)] {
        refused(root, leaf, None, "--netuid")?;
    }
    refused(&[], &["--all-positions"], None, "named wallet")?;
    refused(wallet, &["--all-wallets"], None, "without -w")?;
    refused(&[], &["--all-wallets", "-w", "chosen"], None, "without -w")?;
    // An empty shell variable must not restore the environment wallet or widen scope.
    for scope in ["--all-wallets", "--all-positions"] {
        refused(&[], &[scope, "-w", ""], Some("chosen"), "wallet name")?;
        refused(&["-w", ""], &[scope], Some("chosen"), "wallet name")?;
    }
    refused(
        &[],
        &["--all-positions", "-w", "  "],
        Some("chosen"),
        "wallet name",
    )?;
    refused(
        &[],
        &["--all-positions", "--all-wallets"],
        Some("chosen"),
        "mutually exclusive",
    )?;
    for scope in ["--all-positions", "--all-wallets"] {
        for (flag, value) in [("--netuid", "1"), ("--hotkey", address.as_str())] {
            refused(&[], &[scope, flag, value], Some("chosen"), "cannot select")?;
        }
    }
    refused(
        &[],
        &["--all-positions", "--exclude", "other"],
        Some("chosen"),
        "only to --all-wallets",
    )?;
    refused(&[], &["--all-wallets", "--amount", "5"], None, "not both")?;
    for flags in [
        &["--proxy-for", address.as_str()][..],
        &["--force-proxy-type", "Staking"],
        &["--signatory", "other"],
        &["--signatory", "other", "--signatory", "third"],
        &["--signer", "ledger"],
    ] {
        refused(
            &[],
            &[&["--all-wallets"][..], flags].concat(),
            None,
            "own coldkey",
        )?;
    }
    refused(
        &[],
        &["--all-wallets", "--rate-tolerance", "2"],
        None,
        "rate_tolerance must be a fraction",
    )?;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_empty_or_blank_exclude_is_rejected
// pyt: unit/test_cli_stake_remove_all.py::test_empty_exclude_honours_trailing_json
// pyt: unit/test_cli_stake_remove_all.py::test_sweep_flags_need_the_sweep
// pyt: unit/test_cli_stake_remove_all.py::test_misplaced_sweep_flags_honour_a_trailing_json
#[test]
fn sweep_rejects_empty_exclusions_and_misplaced_flags_in_json() -> TestResult {
    let address = HOT.to_string();
    let refused = |flags: &[&str], expected: &str| -> TestResult {
        let mut args = vec!["rtao", "--yes", "stake", "remove", "--all"];
        args.extend_from_slice(flags);
        args.push("--json");
        let parsed = parse(&args)?;
        let (mut ctx, sink) = context(&parsed)?;
        let error = request(&mut ctx, &parsed)
            .err()
            .ok_or("expected usage error")?;
        assert_eq!(error.code, 2, "{args:?}: {error}");
        ctx.output.error(&error.message, Default::default())?;
        assert!(sink.bytes(Stream::Stdout)?.is_empty());
        let report: Value = serde_json::from_slice(&sink.bytes(Stream::Stderr)?)?;
        assert!(
            report["error"]
                .as_str()
                .is_some_and(|s| s.contains(expected)),
            "{args:?}: {report}"
        );
        Ok(())
    };
    for value in ["", "   ", ",", " , , ", "one,", ",one", "one,,two"] {
        refused(&["--all-wallets", "--exclude", value], "non-empty")?;
    }
    refused(
        &["--all-wallets", "--exclude", "one", "--exclude", ""],
        "non-empty",
    )?;
    for flags in [
        &["--exclude", "one"][..],
        &["--exclude", ""],
        &["--include-small"],
    ] {
        let mut args = vec!["--hotkey", address.as_str(), "--netuid", "1"];
        args.extend_from_slice(flags);
        refused(&args, "explicit bulk scope")?;
    }
    Ok(())
}

async fn sweep_fixture()
-> Result<(TempRoot, Vec<AccountId>, Client, FakeChain), Box<dyn std::error::Error>> {
    let wallets = TempRoot::new();
    let mut accounts = Vec::new();
    for (name, seed) in [("first", 21), ("second", 22), ("watch", 23)] {
        let wallet = rtao_wallet::Wallet::new(name, "default", wallets.path())?;
        accounts.push(
            wallet
                .regenerate_coldkey(
                    rtao_wallet::RegenerateFrom::Seed(zeroize::Zeroizing::new(vec![seed; 32])),
                    rtao_primitives::CryptoType::Sr25519,
                    rtao_wallet::WriteOptions {
                        encrypt: false,
                        ..rtao_wallet::WriteOptions::coldkey()
                    },
                )
                .await?,
        );
        if name == "watch" {
            std::fs::remove_file(wallet.reference().coldkey_path())?;
        }
    }
    let alias = rtao_wallet::WalletRef::new("alias", "default", wallets.path())?;
    std::fs::create_dir(wallets.path().join("alias"))?;
    std::fs::copy(
        wallets.path().join("first/coldkeypub.txt"),
        alias.coldkeypub_path(),
    )?;

    let mut state = FakeState::try_default()?;
    let api = "StakeInfoRuntimeApi";
    let records = accounts
        .iter()
        .map(|coldkey| {
            json!([coldkey, [{
                "hotkey":HOT,"coldkey":coldkey,"netuid":1,"stake":1_000_000_000,"is_registered":true
            }]])
        })
        .collect::<Vec<_>>();
    state.seed_runtime(api, "get_stake_info_for_coldkeys", json!(records))?;
    state.seed_runtime(
        api,
        "get_stake_info_for_hotkey_coldkey_netuid",
        json!({"stake":1_000_000_000}),
    )?;
    state.seed_runtime(
        "SwapRuntimeApi",
        "current_alpha_price_all",
        json!([{"netuid":1,"price":1_000_000_000}]),
    )?;
    state.seed_python(
        "SubtensorModule",
        "SubtokenEnabled",
        &[json!(1)],
        json!(true),
    )?;
    for account in &accounts {
        state.seed_python(
            "System",
            "Account",
            &[json!(account)],
            json!({"data":{"free":1_000_000_000_000u64}}),
        )?;
        seed_sweep_availability(
            &mut state,
            *account,
            &[1],
            &[(1, 1_000_000_000, 1_000_000_000)],
        )?;
    }
    let (client, chain) = client(state).await?;
    Ok((wallets, accounts, client, chain))
}

// pyt: unit/test_cli_stake_remove_all.py::test_all_wallets_overrides_bt_wallet_env
// pyt: unit/test_cli_stake_remove_all.py::test_wallet_flag_sweeps_only_that_wallet
// pyt: unit/test_cli_stake_remove_all.py::test_an_all_wallets_sweep_warns_all_wallets_and_all_subnets
// pyt: unit/test_cli_stake_remove_all.py::test_a_named_wallet_warns_all_subnets_only
// pyt: unit/test_cli_stake_remove_all.py::test_a_shared_coldkey_is_swept_once
// pyt: unit/test_cli_stake_remove_all.py::test_a_shared_coldkey_is_swept_through_the_directory_that_can_sign
// pyt: unit/test_cli_stake_remove_all.py::test_exclude_keeps_wallets_out_by_coldkey
// pyt: unit/test_cli_stake_remove_all.py::test_the_scope_warning_names_what_is_excluded
// pyt: unit/test_cli_stake_remove_all.py::test_unknown_exclude_name_is_an_error
// pyt: unit/test_cli_stake_remove_all.py::test_interactive_per_wallet_confirmation_on_real_submit
#[tokio::test]
async fn sweep_only_submits_for_selected_and_confirmed_coldkeys() -> TestResult {
    use rtao_core::value_ext::ValueExt;
    let (wallets, accounts, client, chain) = sweep_fixture().await?;
    let args = |flags: &[&str]| {
        let mut argv = vec![
            "rtao",
            "stake",
            "remove",
            "--all",
            "--no-slippage-protection",
            "--no-mev-shield",
        ];
        argv.extend_from_slice(flags);
        parse(&argv)
    };
    let invalid = args(&["--all-wallets", "--exclude", "unknown", "--yes"])?;
    let (mut ctx, _) = context(&invalid)?;
    ctx.globals.wallet_path = wallets.path().to_owned();
    let error = request(&mut ctx, &invalid)
        .err()
        .ok_or("unknown exclusion")?;
    assert_eq!(error.code, 2);
    assert!(error.message.contains("unknown"), "{error}");
    let [first, second, _watch] = accounts[..] else {
        return Err("wallet count".into());
    };
    // The environment selects second. An explicit name takes precedence, and
    // an explicit all-wallet scope ignores that default. "alias" sorts before
    // first and has its public key only.
    for (flags, expected) in [
        (&["--all-positions", "--yes"][..], vec![second]),
        (&["--all-positions", "-w", "first", "--yes"], vec![first]),
        (&["--all-wallets", "--yes"], vec![first, second]),
        (
            &["--all-wallets", "--exclude", "alias", "--yes"],
            vec![second],
        ),
        (
            &["--all-wallets", "--exclude", " second, watch ", "--yes"],
            vec![first],
        ),
        (&["--all-wallets"], vec![second]),
    ] {
        let parsed = args(flags)?;
        let (mut ctx, sink) = context_with_wallet(&parsed, Some("second"))?;
        ctx.globals.wallet_path = wallets.path().to_owned();
        let prompts = (!flags.contains(&"--yes")).then(|| interactive(&mut ctx, &["no", "yes"]));
        let plan = request(&mut ctx, &parsed)?;
        let result = stake::execute(
            &mut ctx,
            &client,
            &plan,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await;
        let text = sink.text(Stream::Stderr)?;
        assert!(text.contains("WARNING: ALL SUBNETS"), "{text}");
        let warning = text
            .lines()
            .find(|line| line.contains("WARNING: ALL WALLETS"));
        assert_eq!(
            warning.is_some(),
            flags.contains(&"--all-wallets"),
            "{text}"
        );
        if flags.contains(&"--exclude") {
            let omitted = if expected == [second] {
                "first"
            } else {
                "second"
            };
            assert!(warning.is_some_and(|line| line.contains(omitted)), "{text}");
            assert!(
                text.contains(&format!("excluded wallet {omitted:?}")),
                "{text}"
            );
        }
        if let Some(prompts) = prompts {
            assert_eq!(prompts.lock().map_err(|_| "prompt log")?.len(), 2);
            assert_eq!(
                result.err().ok_or("partial exit")?.message,
                "sweep incomplete for first"
            );
            assert!(text.contains("Nothing submitted for \"first\""), "{text}");
        } else {
            result?;
        }
        assert!(!text.contains("Unstaked \"alias\""), "{text}");
        for (name, account) in [("first", first), ("second", second)] {
            assert_eq!(
                text.contains(&format!("Unstaked {name:?}")),
                expected.contains(&account),
                "{text}"
            );
        }
        chain.mutate_state(|state| -> TestResult {
            let submissions = std::mem::take(&mut state.submissions);
            assert_eq!(submissions.len(), expected.len(), "{flags:?}");
            for (bytes, owner) in submissions.iter().zip(&expected) {
                let signed = state.runtime.decode_extrinsic(bytes, true)?;
                let address = signed
                    .field("address")
                    .and_then(ValueExt::as_str)
                    .ok_or("signed address")?;
                assert_eq!(&address.parse::<AccountId>()?, owner, "{flags:?}");
            }
            Ok(())
        })?;
    }
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_a_wallet_named_like_a_saved_multisig_is_refused
// pyt: unit/test_cli_stake_remove_all.py::test_a_sweep_never_signs_for_a_multisig
#[tokio::test]
async fn sweep_refuses_multisig_name_collisions_before_and_after_planning() -> TestResult {
    let (wallets, _, client, chain) = sweep_fixture().await?;
    for scope in [&["--all-wallets"][..], &["--all-positions", "-w", "first"]] {
        let mut argv = vec![
            "rtao",
            "stake",
            "remove",
            "--yes",
            "--all",
            "--no-mev-shield",
            "--no-slippage-protection",
        ];
        argv.extend_from_slice(scope);
        let parsed = parse(&argv)?;
        let (mut ctx, sink) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.path().to_owned();
        let plan = request(&mut ctx, &parsed)?;
        ctx.books.multisigs.push(json!({"name":"first"}));
        let e = request(&mut ctx, &parsed)
            .err()
            .ok_or("multisig collision")?;
        assert_eq!(e.code, 2);
        assert!(e.message.contains("saved multisig"), "{e}");
        assert_eq!(
            e.help.as_deref().is_some_and(|h| h.contains("--exclude")),
            scope.contains(&"--all-wallets")
        );
        if scope.contains(&"--all-wallets") {
            argv.extend(["--exclude", "first"]);
            let excluded = parse(&argv)?;
            request(&mut ctx, &excluded)?;
        } else {
            let result = stake::execute(
                &mut ctx,
                &client,
                &plan,
                Default::default(),
                None,
                &mut PromptHistory::default(),
            )
            .await;
            let err = result.err().ok_or("late multisig collision")?;
            assert!(err.help.is_none());
            let text = sink.text(Stream::Stderr)?;
            assert!(
                text.contains("saved multisig") && text.contains("Nothing submitted"),
                "{text}"
            );
        }
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
    }
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_a_session_that_cannot_confirm_is_refused_up_front
// pyt: unit/test_cli_stake_remove_all.py::test_a_declined_wallet_is_not_reported_as_possibly_landed
// pyt: unit/test_cli_stake_remove_all.py::test_a_failed_wallet_does_not_stop_the_others
// pyt: unit/test_cli_stake_remove_all.py::test_a_watch_only_wallet_is_previewed_but_never_submitted
// pyt: unit/test_cli_stake_remove_all.py::test_the_signer_must_be_the_planned_coldkey
// pyt: unit/test_cli_stake_remove_all.py::test_json_takes_one_wallet_at_a_time
// pyt: unit/test_cli_stake_remove_all.py::test_dry_run_previews_every_wallet
#[tokio::test]
async fn sweep_keeps_wallet_submissions_independent_and_reports_unknown_fate() -> TestResult {
    let (wallets, accounts, client, chain) = sweep_fixture().await?;
    let mut argv = vec![
        "rtao",
        "stake",
        "remove",
        "--all",
        "--all-wallets",
        "--no-slippage-protection",
        "--no-mev-shield",
        "--dry-run",
    ];
    let parsed = parse(&argv)?;
    let (mut ctx, sink) = context(&parsed)?;
    ctx.globals.wallet_path = wallets.path().to_owned();
    let sweep = request(&mut ctx, &parsed)?;
    stake::execute(
        &mut ctx,
        &client,
        &sweep,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    let terminal = sink.text(Stream::Stderr)?;
    for wallet in ["first", "second", "watch"] {
        assert!(
            terminal.contains(&format!("Previewed {wallet:?}")),
            "{terminal}"
        );
    }
    assert!(chain.mutate_state(|state| state.submissions.is_empty()));

    let mut json_argv = argv.clone();
    json_argv.push("--json");
    let json_args = parse(&json_argv)?;
    let (mut json_ctx, _) = context(&json_args)?;
    json_ctx.globals.wallet_path = wallets.path().to_owned();
    let err = request(&mut json_ctx, &json_args)
        .err()
        .ok_or("multi-wallet JSON")?;
    assert!(err.message.contains("one wallet per sweep"));
    assert_eq!(err.code, 2);
    let named = parse(&[
        "rtao",
        "stake",
        "remove",
        "--all",
        "--all-positions",
        "-w",
        "first",
        "--json",
        "--yes",
        "--no-mev-shield",
        "--no-slippage-protection",
    ])?;
    let (mut direct, output) = context(&named)?;
    direct.globals.wallet_path = wallets.path().to_owned();
    let sweep = request(&mut direct, &named)?;
    stake::execute(
        &mut direct,
        &client,
        &sweep,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    let receipt: Value = serde_json::from_str(&output.text(Stream::Stdout)?)?;
    assert!(receipt.is_object());
    assert!(!output.text(Stream::Stderr)?.contains("WARNING"));
    chain.mutate_state(|state| -> TestResult {
        use rtao_core::value_ext::ValueExt;
        let submissions = std::mem::take(&mut state.submissions);
        assert_eq!(submissions.len(), 1);
        let signed = state.runtime.decode_extrinsic(&submissions[0], true)?;
        let address = signed
            .field("address")
            .and_then(ValueExt::as_str)
            .ok_or("signer")?;
        assert_eq!(address.parse::<AccountId>()?, accounts[0]);
        Ok(())
    })?;
    let live = parse(&argv[..argv.len() - 1])?;
    let (mut declined, sink) = context(&live)?;
    declined.globals.wallet_path = wallets.path().to_owned();
    let err = request(&mut declined, &live)
        .err()
        .ok_or("noninteractive submission")?;
    assert_eq!(err.code, 1);
    assert!(err.message.contains("without confirmation"));
    let prompts = interactive(&mut declined, &["no", "no"]);
    let plan = request(&mut declined, &live)?;
    let err = stake::execute(
        &mut declined,
        &client,
        &plan,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await
    .err()
    .ok_or("declined")?;
    assert_eq!(err.message, "sweep incomplete for first, second");
    assert!(err.help.is_none());
    assert_eq!(prompts.lock().map_err(|_| "prompt log")?.len(), 2);
    let text = sink.text(Stream::Stderr)?;
    assert_eq!(text.matches("Nothing submitted for").count(), 2);
    assert!(!text.contains("inspect transaction"));
    assert!(chain.mutate_state(|state| state.submissions.is_empty()));

    // Changing the selected wallet after discovery cannot redirect the exit.
    let single = parse(&[
        "rtao",
        "stake",
        "remove",
        "--all",
        "--all-positions",
        "-w",
        "first",
        "--yes",
        "--no-mev-shield",
        "--no-slippage-protection",
    ])?;
    let (mut changed, sink) = context(&single)?;
    changed.globals.wallet_path = wallets.path().to_owned();
    let planned = request(&mut changed, &single)?;
    let first = wallets.path().join("first");
    let second = wallets.path().join("second");
    let saved = wallets.path().join("saved");
    std::fs::rename(&first, &saved)?;
    std::fs::rename(&second, &first)?;
    let result = stake::execute(
        &mut changed,
        &client,
        &planned,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await;
    std::fs::rename(&first, &second)?;
    std::fs::rename(&saved, &first)?;
    let error = result.err().ok_or("a replaced wallet must fail")?;
    assert!(error.help.is_none());
    let terminal = sink.text(Stream::Stderr)?;
    assert!(terminal.contains("wallet coldkey changed"), "{terminal}");
    assert!(terminal.contains("Nothing submitted"), "{terminal}");
    assert!(chain.mutate_state(|state| state.submissions.is_empty()));

    let hash = rtao_jsonrpc::H256::from([29; 32]);
    chain.queue_transport_error(
        "author_submitAndWatchExtrinsic",
        rtao_testkit::rpc::Error::Client(Box::new(rtao_jsonrpc::SubmitError::FateUnknown { hash })),
    );
    argv.pop();
    argv.push("--yes");
    let parsed = parse(&argv)?;
    let (mut ctx, sink) = context(&parsed)?;
    ctx.globals.wallet_path = wallets.path().to_owned();
    let sweep = request(&mut ctx, &parsed)?;
    let error = stake::execute(
        &mut ctx,
        &client,
        &sweep,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await
    .err()
    .ok_or("expected the unresolved wallet to fail the sweep")?;
    assert_eq!(error.message, "sweep incomplete for first");
    assert!(
        error
            .help
            .as_deref()
            .is_some_and(|help| help.contains("outcomes for first") && !help.contains("second"))
    );
    let terminal = sink.text(Stream::Stderr)?;
    assert!(
        terminal.contains("watch-only wallet \"watch\""),
        "{terminal}"
    );
    assert!(terminal.contains("Unstaked \"second\""), "{terminal}");
    assert!(
        terminal.contains("do not resubmit until its outcome is known"),
        "{terminal}"
    );
    assert!(terminal.contains("inspect transaction 0x"), "{terminal}");
    assert!(!terminal.contains("\"first\":"), "{terminal}");
    chain.mutate_state(|state| -> TestResult {
        use rtao_core::value_ext::ValueExt;

        assert_eq!(state.submissions.len(), 1);
        let signed = state
            .runtime
            .decode_extrinsic(&state.submissions[0], true)?;
        let address = signed
            .field("address")
            .and_then(ValueExt::as_str)
            .ok_or("signed address")?;
        assert_eq!(address.parse::<AccountId>()?, accounts[1]);
        Ok(())
    })?;
    let parsed = parse(&[
        "rtao",
        "stake",
        "remove",
        "--all",
        "--all-positions",
        "-w",
        "watch",
        "--yes",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    ctx.globals.wallet_path = wallets.path().to_owned();
    let error = request(&mut ctx, &parsed)
        .err()
        .ok_or("watch-only submit")?;
    assert_eq!(error.code, 2);
    assert!(error.message.contains("no local coldkey"), "{error}");
    client.close().await;
    Ok(())
}

fn seed_sweep_positions(
    state: &mut FakeState,
    coldkey: AccountId,
    positions: &[(AccountId, u16, u64)],
) -> Result<Vec<Value>, Box<dyn std::error::Error>> {
    use rtao_core::{codec::Value as CoreValue, ops::runtime_api, runtime::TypeSpec};
    let api = "StakeInfoRuntimeApi";
    let method = "get_stake_info_for_hotkey_coldkey_netuid";
    let mut records = Vec::new();
    for &(hotkey, netuid, stake) in positions {
        let row = json!({"hotkey":hotkey,"netuid":netuid,"coldkey":coldkey,"stake":stake,"is_registered":true});
        let sig = runtime_api::runtime_api_method(&state.runtime, api, method)?;
        let input = runtime_api::encode_params(
            &state.runtime,
            api,
            sig,
            &[
                CoreValue::Bytes(hotkey.0.to_vec()),
                CoreValue::Bytes(coldkey.0.to_vec()),
                CoreValue::Int(netuid.into()),
            ],
        )?;
        let value = rtao_testkit::fakes::fill_defaults(&state.runtime, sig.output, row.clone())?;
        let output = state
            .runtime
            .encode_spec(&TypeSpec::Id(sig.output), &value)?;
        state.seed_runtime_encoded(format!("{api}_{method}"), input, output);
        records.push(row);
    }
    Ok(records)
}

fn seed_sweep_availability(
    state: &mut FakeState,
    coldkey: AccountId,
    requested: &[u16],
    // The runtime can omit a requested subnet from the response.
    balances: &[(u16, u64, u64)],
) -> TestResult {
    use rtao_core::{codec::Value as CoreValue, ops::runtime_api, runtime::TypeSpec};
    use rtao_testkit::fakes::json_to_core;
    let api = "StakeInfoRuntimeApi";
    let method = "get_stake_availability_for_coldkeys";
    let sig = runtime_api::runtime_api_method(&state.runtime, api, method)?;
    let account = CoreValue::Bytes(coldkey.0.to_vec());
    let input = runtime_api::encode_params(
        &state.runtime,
        api,
        sig,
        &[
            CoreValue::List(vec![account.clone()]),
            CoreValue::List(
                requested
                    .iter()
                    .map(|&n| CoreValue::Int(n.into()))
                    .collect(),
            ),
        ],
    )?;
    let mut rows = Vec::new();
    for &(netuid, total, available) in balances {
        let row =
            json_to_core(&json!({"total":total,"available":available,"locked":total-available}))?;
        rows.push((CoreValue::Int(netuid.into()), row));
    }
    let output = state.runtime.encode_spec(
        &TypeSpec::Id(sig.output),
        &CoreValue::Dict(vec![(account, CoreValue::Dict(rows))]),
    )?;
    state.seed_runtime_encoded(format!("{api}_{method}"), input, output);
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_locked_stake_stays_put_and_the_rest_of_the_wallet_exits
// pyt: unit/test_cli_stake_remove_all.py::test_a_lock_only_keeps_as_many_positions_as_it_needs
// pyt: unit/test_cli_stake_remove_all.py::test_each_wallet_signs_its_own_exits_on_chain
#[tokio::test]
async fn sweep_applies_the_free_balance_per_coldkey_and_signs_each_exit_in_full() -> TestResult {
    use rtao_core::value_ext::ValueExt;
    let (wallets, accounts, client, chain) = sweep_fixture().await?;
    let [first, second, watch] = accounts[..] else {
        return Err("wallet count".into());
    };
    chain.mutate_state(|state| -> TestResult {
        // Only exact (hotkey, coldkey, subnet) reads can fund a removal.
        state.seed_runtime(
            "StakeInfoRuntimeApi",
            "get_stake_info_for_hotkey_coldkey_netuid",
            json!({"stake":0}),
        )?;
        let a = seed_sweep_positions(
            state,
            first,
            &[
                (OTHER, 1, 30_000_000_000),
                (HOT, 1, 50_000_000_000),
                (OTHER, 2, 100_000_000_000),
            ],
        )?;
        let b = seed_sweep_positions(state, second, &[(HOT, 1, 12_500_000_000)])?;
        state.seed_runtime(
            "StakeInfoRuntimeApi",
            "get_stake_info_for_coldkeys",
            json!([[first, a], [second, b], [watch, []]]),
        )?;
        state.seed_runtime(
            "SwapRuntimeApi",
            "current_alpha_price_all",
            json!([{"netuid":1,"price":1_000_000_000},{"netuid":2,"price":1_000_000_000}]),
        )?;
        state.seed_python(
            "SubtensorModule",
            "SubtokenEnabled",
            &[json!(2)],
            json!(true),
        )?;
        seed_sweep_availability(
            state,
            first,
            &[1, 2],
            &[
                (1, 80_000_000_000, 70_000_000_000),
                (2, 100_000_000_000, 100_000_000_000),
            ],
        )?;
        seed_sweep_availability(state, second, &[1], &[(1, 12_500_000_000, 12_500_000_000)])
    })?;
    let parsed = parse(&[
        "rtao",
        "stake",
        "remove",
        "--all",
        "--all-wallets",
        "--yes",
        "--no-slippage-protection",
        "--no-mev-shield",
    ])?;
    let (mut ctx, sink) = context(&parsed)?;
    ctx.globals.wallet_path = wallets.path().to_owned();
    ctx.config.insert("proxy_for".into(), json!(watch));
    let plan = request(&mut ctx, &parsed)?;
    stake::execute(
        &mut ctx,
        &client,
        &plan,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    let text = sink.text(Stream::Stderr)?;
    assert!(
        text.contains("Leaving 1 position in \"first\" on subnet 1"),
        "{text}"
    );
    assert!(!text.contains("Leaving 1 position in \"second\""), "{text}");
    chain.mutate_state(|state| -> TestResult {
        assert_eq!(state.submissions.len(), 2);
        for (bytes, owner) in state.submissions.iter().zip([first, second]) {
            let signed = state.runtime.decode_extrinsic(bytes, true)?;
            let address = signed
                .field("address")
                .and_then(ValueExt::as_str)
                .ok_or("signed address")?;
            assert_eq!(address.parse::<AccountId>()?, owner);
            let call =
                rtao_core::DynValue::new(signed.field("call").ok_or("call")?.clone()).to_json();
            let check = |child: &Value, hot: AccountId, netuid: u16, amount: u64| {
                assert_eq!(child["call_function"], "remove_stake", "{child}");
                let args = &child["call_args"];
                assert_eq!(args[0]["value"], json!(hot));
                assert_eq!(args[1]["value"], netuid);
                assert_eq!(args[2]["value"], amount);
            };
            if owner == first {
                assert_eq!(call["call_function"], "batch_all");
                let children = call["call_args"][0]["value"].as_array().ok_or("children")?;
                assert_eq!(children.len(), 2);
                check(&children[0], OTHER, 2, 100_000_000_000);
                check(&children[1], HOT, 1, 50_000_000_000);
            } else {
                check(&call, HOT, 1, 12_500_000_000);
            }
        }
        Ok(())
    })?;
    assert_eq!(text.matches("--amount-alpha").count(), 1, "{text}");

    // If the larger exit no longer fits, the smaller one can use up the
    // remaining allowance. Do not suggest an additional partial exit.
    chain.mutate_state(|state| {
        seed_sweep_availability(
            state,
            first,
            &[1, 2],
            &[
                (1, 80_000_000_000, 30_000_000_000),
                (2, 100_000_000_000, 100_000_000_000),
            ],
        )
    })?;
    let (mut ctx, sink) = context(&parsed)?;
    ctx.globals.dry_run = true;
    ctx.globals.wallet_path = wallets.path().to_owned();
    let plan = request(&mut ctx, &parsed)?;
    stake::execute(
        &mut ctx,
        &client,
        &plan,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    let text = sink.text(Stream::Stderr)?;
    assert!(text.contains("Leaving 1 position"), "{text}");
    assert!(!text.contains("--amount-alpha"), "{text}");
    assert_eq!(chain.mutate_state(|s| s.submissions.len()), 2);
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_a_dissolving_subnet_releases_nothing
// pyt: unit/test_cli_stake_remove_all.py::test_absent_availability_and_disabled_subtoken_stay_locked
#[tokio::test]
async fn sweep_never_submits_for_missing_disabled_or_dissolving_stake() -> TestResult {
    let (wallets, accounts, client, chain) = sweep_fixture().await?;
    let parsed = parse(&[
        "rtao",
        "stake",
        "remove",
        "--all",
        "--all-positions",
        "-w",
        "first",
        "--yes",
    ])?;
    for (availability, enabled, dissolving, reason) in [
        (None, true, false, "available balance"),
        (Some(1_000_000_000), false, false, "subtoken is disabled"),
        (Some(0), true, false, "available balance"),
        // The lifecycle guard also applies if the runtime still reports free stake.
        (Some(1_000_000_000), true, true, "subnet is dissolving"),
    ] {
        chain.mutate_state(|state| -> TestResult {
            state.seed_python(
                "SubtensorModule",
                "SubtokenEnabled",
                &[json!(1)],
                json!(enabled),
            )?;
            if dissolving {
                state.seed_python(
                    "SubtensorModule",
                    "SubnetState",
                    &[json!(1)],
                    json!("Dissolving"),
                )?;
            }
            let rows = availability.map(|free| (1, 1_000_000_000, free));
            seed_sweep_availability(state, accounts[0], &[1], rows.as_slice())
        })?;
        let (mut ctx, sink) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.path().to_owned();
        let plan = request(&mut ctx, &parsed)?;
        stake::execute(
            &mut ctx,
            &client,
            &plan,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await?;
        let text = sink.text(Stream::Stderr)?;
        assert!(
            text.contains(reason) && text.contains("No eligible positions"),
            "{text}"
        );
        assert!(!text.contains("--amount-alpha"), "{text}");
        assert!(chain.mutate_state(|s| s.submissions.is_empty()));
    }
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_all_with_a_netuid_still_means_one_position
// pyt: unit/test_cli_stake_remove_all.py::test_all_with_a_hotkey_without_netuid_stays_single_position
// pyt: unit/test_cli_stake_remove_all.py::test_a_single_position_exit_has_no_scope_warning
#[tokio::test]
async fn single_exit_requires_a_subnet_and_never_warns_about_a_wallet_sweep() -> TestResult {
    let (wallets, accounts, client, chain) = sweep_fixture().await?;
    let hotkeys = wallets.path().join("first/hotkeys");
    std::fs::create_dir_all(&hotkeys)?;
    let public = serde_json::to_vec(&json!({"ss58Address":HOT,"cryptoType":1}))?;
    std::fs::write(hotkeys.join("defaultpub.txt"), &public)?;
    std::fs::write(hotkeys.join("default"), public)?;
    let hot = OTHER.to_string();
    let args = |flags: &[&str]| {
        let mut argv = vec![
            "rtao",
            "stake",
            "remove",
            "--all",
            "-w",
            "first",
            "--yes",
            "--no-mev-shield",
            "--no-slippage-protection",
        ];
        argv.extend_from_slice(flags);
        parse(&argv)
    };
    let parsed = args(&["--hotkey", &hot])?;
    let (mut ctx, _) = context(&parsed)?;
    ctx.globals.wallet_path = wallets.path().to_owned();
    let err = request(&mut ctx, &parsed)
        .err()
        .ok_or("missing netuid accepted")?;
    assert_eq!(err.code, 2);
    assert!(err.message.contains("--netuid"), "{err}");
    for (flags, expected) in [
        (&["--netuid", "1", "--hotkey", hot.as_str()][..], OTHER),
        (&["--netuid", "1"], HOT),
    ] {
        let parsed = args(flags)?;
        let (mut ctx, sink) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.path().to_owned();
        let plan = request(&mut ctx, &parsed)?;
        let Request::Tx(tx) = &plan else {
            return Err("expected single removal".into());
        };
        assert_eq!(tx.args["hotkey_ss58"], json!(expected));
        assert_eq!(tx.args["netuid"], 1);
        stake::execute(
            &mut ctx,
            &client,
            &plan,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await?;
        let text = sink.text(Stream::Stderr)?;
        assert!(!text.contains("WARNING: ALL"), "{text}");
        chain.mutate_state(|state| -> TestResult {
            use rtao_core::value_ext::ValueExt;
            assert_eq!(state.submissions.len(), 1);
            let signed = state
                .runtime
                .decode_extrinsic(&state.submissions[0], true)?;
            let owner = signed
                .field("address")
                .and_then(ValueExt::as_str)
                .ok_or("signer")?;
            assert_eq!(owner.parse::<AccountId>()?, accounts[0]);
            let call =
                rtao_core::DynValue::new(signed.field("call").ok_or("call")?.clone()).to_json();
            assert_eq!(call["call_function"], "remove_stake");
            assert_eq!(call["call_args"][0]["value"], json!(expected));
            assert_eq!(call["call_args"][1]["value"], 1);
            assert_eq!(call["call_args"][2]["value"], 1_000_000_000u64);
            state.submissions.clear();
            Ok(())
        })?;
    }
    client.close().await;
    Ok(())
}

// The upstream stakes fixture exercises a bonded large position without
// consuming the shared allowance, a root unlock hold, a disabled subnet,
// absent availability and the exact spot dust thresholds in one sweep.
// pyt: unit/test_cli_stake_remove_all.py::test_locks_are_read_at_the_block_the_positions_were
// pyt: unit/test_cli_stake_remove_all.py::test_miner_collateral_pins_its_own_hotkey
// pyt: unit/test_cli_stake_remove_all.py::test_exits_sharing_a_subnet_are_flagged
// pyt: unit/test_cli_stake_remove_all.py::test_overweight_proof_size_is_also_refused
// pyt: unit/test_cli_stake_remove_all.py::test_batch_at_exact_max_extrinsic_weight_is_allowed
// pyt: unit/test_cli_stake_remove_all.py::test_quiet_keeps_the_scope_warning
#[tokio::test]
async fn sweep_preserves_protected_positions_and_submits_one_atomic_batch() -> TestResult {
    const BONDED: AccountId = AccountId([11; 32]);
    const SMALL: AccountId = AccountId([12; 32]);
    const EXCLUDED: AccountId = AccountId([13; 32]);
    let wallets = TempRoot::new();
    let wallet = rtao_wallet::Wallet::new("sweep", "default", wallets.path())?;
    let coldkey = wallet
        .regenerate_coldkey(
            rtao_wallet::RegenerateFrom::Seed(zeroize::Zeroizing::new(vec![45; 32])),
            rtao_primitives::CryptoType::Sr25519,
            rtao_wallet::WriteOptions {
                encrypt: false,
                ..rtao_wallet::WriteOptions::coldkey()
            },
        )
        .await?;
    let private = wallet.reference().coldkey_path();
    let parked = wallets.path().join("fixture-coldkey");
    std::fs::rename(&private, &parked)?;
    for (name, account) in [("excluded", EXCLUDED), ("excluded-alias", EXCLUDED)] {
        let directory = wallets.path().join(name);
        std::fs::create_dir(&directory)?;
        std::fs::write(
            directory.join("coldkeypub.txt"),
            serde_json::to_vec(&json!({"ss58Address":account,"cryptoType":1}))?,
        )?;
    }
    let mut state = FakeState::try_default()?;
    // The bonded position fits in the free balance. Only the per-hotkey
    // collateral check keeps it from consuming its siblings' allowance.
    let records = seed_sweep_positions(
        &mut state,
        coldkey,
        &[
            (BONDED, 1, 4_000_000_000),
            (HOT, 1, 3_000_000_000),
            (OTHER, 1, 2_000_000_000),
            (SMALL, 1, 125_000),
            (HOT, 0, 4_000_000_000),
            (HOT, 2, 4_000_000_000),
            (HOT, 3, 4_000_000_000),
        ],
    )?;
    state.seed_runtime("StakeInfoRuntimeApi", "get_stake_info_for_coldkeys", json!([
        [coldkey, records], [EXCLUDED, [{"hotkey":HOT,"coldkey":EXCLUDED,"netuid":1,"stake":1_000_000_000,"is_registered":true}]]
    ]))?;
    state.seed_runtime(
        "SwapRuntimeApi",
        "current_alpha_price",
        json!(1_000_000_000u64),
    )?;
    state.seed_runtime("SwapRuntimeApi", "current_alpha_price_all",
        json!([{"netuid":1,"price":1_000_000_000},{"netuid":2,"price":1_000_000_000},{"netuid":3,"price":1_000_000_000}]))?;
    state.seed_python(
        "SubtensorModule",
        "SubtokenEnabled",
        &[json!(1)],
        json!(true),
    )?;
    state.seed_python(
        "SubtensorModule",
        "SubtokenEnabled",
        &[json!(3)],
        json!(true),
    )?;
    state.seed_python(
        "SubtensorModule",
        "RootStakeUnlockInterval",
        &[],
        json!(10_000),
    )?;
    state.seed_python(
        "SubtensorModule",
        "MinerCollateral",
        &[json!(1), json!(BONDED), json!(coldkey)],
        json!({"locked":4_000_000_000u64}),
    )?;
    state.seed_python(
        "System",
        "Account",
        &[json!(coldkey)],
        json!({"data":{"free":1_000_000_000_000u64}}),
    )?;
    seed_sweep_availability(
        &mut state,
        coldkey,
        &[0, 1, 2, 3],
        &[
            (0, 4_000_000_000, 4_000_000_000),
            (1, 9_000_125_000, 5_000_125_000),
            (2, 4_000_000_000, 4_000_000_000),
        ],
    )?;
    let (client, chain) = client(state).await?;
    use rtao_client::ViewExt;
    use rtao_core::value_ext::ValueExt;
    let weights = client
        .constant(&rtao_runtime::constants::system::BLOCK_WEIGHTS)
        .await?;
    let limit = weights
        .as_core()
        .field("per_class")
        .and_then(|c| c.field("normal"))
        .and_then(|n| n.field("max_extrinsic"))
        .ok_or("normal dispatch limit")?;
    let max = |key: &str| -> Result<u64, Box<dyn std::error::Error>> {
        Ok(limit
            .field(key)
            .and_then(ValueExt::as_u128)
            .ok_or("weight field")?
            .try_into()?)
    };
    let time = max("ref_time")?;
    let proof = max("proof_size")?;
    for (include_small, ref_time, proof_size, overweight) in [
        (false, time, proof, false),
        (true, time, proof, false),
        (false, time + 1, proof, true),
        (false, time, proof + 1, true),
    ] {
        chain.mutate_state(|state| {
            state.weight = json!({"ref_time":ref_time,"proof_size":proof_size});
        });
        let mut argv = vec![
            "rtao",
            "stake",
            "remove",
            "--all",
            "--all-wallets",
            "--exclude",
            "excluded-alias",
            "--dry-run",
            "--json",
            "--no-slippage-protection",
            "--no-mev-shield",
        ];
        if include_small {
            argv.push("--include-small");
        }
        let parsed = parse(&argv)?;
        let (mut ctx, sink) = context(&parsed)?;
        ctx.config.insert("proxy_for".into(), json!(EXCLUDED));
        ctx.globals.wallet_path = wallets.path().to_owned();
        let sweep = request(&mut ctx, &parsed)?;
        let start = chain.requests().len();
        let outcome = stake::execute(
            &mut ctx,
            &client,
            &sweep,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await;
        let preview: Value = serde_json::from_slice(&sink.bytes(Stream::Stdout)?)?;
        assert_eq!(preview["op"], "batch", "{preview}");
        assert_eq!(preview["signer_address"], json!(coldkey));
        assert_eq!(preview["ok"], !overweight, "{preview}");
        if overweight {
            assert!(outcome.is_err());
            assert!(
                preview["violations"]
                    .to_string()
                    .contains("per-extrinsic limit")
            );
        } else {
            outcome?;
        }
        assert!(
            !preview["warnings"]
                .as_array()
                .ok_or("preview warnings")?
                .iter()
                .any(|warning| warning
                    .as_str()
                    .is_some_and(|text| text.contains("could not verify per-extrinsic weight"))),
            "{preview}"
        );
        let children = preview["args"]["intents"]
            .as_array()
            .ok_or("batch children")?;
        let mut expected = vec![HOT, OTHER];
        if include_small {
            expected.push(SMALL);
        }
        let actual = children
            .iter()
            .map(|child| {
                assert_eq!(child["netuid"], 1);
                assert_eq!(child["amount_alpha"], "all");
                assert_eq!(child["slippage_protection"], false);
                child["hotkey_ss58"].clone()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            actual,
            expected
                .into_iter()
                .map(|account| json!(account))
                .collect::<Vec<_>>()
        );
        let requests = chain.requests();
        let reads = &requests[start..];
        let pin = reads
            .iter()
            .find(|r| {
                r.method == "state_call"
                    && r.params[0] == "StakeInfoRuntimeApi_get_stake_info_for_coldkeys"
            })
            .ok_or("pinned stake read")?
            .params[2]
            .clone();
        assert!(pin.is_string());
        let availability = reads
            .iter()
            .filter(|r| {
                r.method == "state_call"
                    && r.params[0] == "StakeInfoRuntimeApi_get_stake_availability_for_coldkeys"
            })
            .collect::<Vec<_>>();
        assert!(!availability.is_empty());
        assert!(availability.iter().all(|r| r.params[2] == pin));
        assert!(reads.iter().all(|r| !r.method.starts_with("author_")));
    }
    for (limits, warning) in [
        (
            &["--rate-tolerance", "0.02"][..],
            "combined price impact exceeds 2.00%",
        ),
        (&["--no-slippage-protection"][..], "with no price limit"),
    ] {
        let mut args = vec![
            "rtao",
            "stake",
            "remove",
            "--all",
            "--all-positions",
            "-w",
            "sweep",
            "--dry-run",
            "--no-mev-shield",
        ];
        args.extend_from_slice(limits);
        let parsed = parse(&args)?;
        let (mut ctx, sink) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.path().to_owned();
        let sweep = request(&mut ctx, &parsed)?;
        let error = stake::execute(
            &mut ctx,
            &client,
            &sweep,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await
        .err()
        .ok_or("overweight preview")?;
        assert_eq!(error.message, "sweep preview failed for sweep");
        assert!(error.help.is_none());
        let reasons = sink.text(Stream::Stderr)?;
        for explanation in [
            "2 exits for \"sweep\" share the same pool on subnet 1",
            warning,
            "on subnet 0 because root unlock hold is still active",
            "on subnet 1 because the hotkey has locked miner collateral",
            "on subnet 2 because subtoken is disabled",
            "on subnet 3 because the reported available balance",
        ] {
            assert!(reasons.contains(explanation), "{reasons}");
        }
        let preview = sink.text(Stream::Stdout)?;
        assert!(preview.contains("per-extrinsic limit"), "{preview}");
    }
    // A live request must stop before either confirmation or submission.
    std::fs::rename(&parked, &private)?;
    let live = parse(&[
        "rtao",
        "stake",
        "remove",
        "--all",
        "--all-positions",
        "-w",
        "sweep",
        "--no-slippage-protection",
        "--no-mev-shield",
    ])?;
    let (mut blocked, _) = context(&live)?;
    blocked.globals.wallet_path = wallets.path().to_owned();
    let prompts = interactive(&mut blocked, &["yes"]);
    let plan = request(&mut blocked, &live)?;
    let error = stake::execute(
        &mut blocked,
        &client,
        &plan,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await
    .err()
    .ok_or("expected weight refusal")?;
    assert!(error.help.is_none());
    assert!(prompts.lock().map_err(|_| "prompt log")?.is_empty());
    assert!(chain.mutate_state(|state| state.submissions.is_empty()));
    chain.mutate_state(|state| {
        state.weight = json!({"ref_time":1_000_000,"proof_size":3_593});
    });
    let parsed = parse(&[
        "rtao",
        "stake",
        "remove",
        "--all",
        "--all-wallets",
        "--exclude",
        "excluded-alias",
        "--quiet",
        "--dry-run",
        "--no-slippage-protection",
        "--no-mev-shield",
    ])?;
    let (mut ctx, sink) = context(&parsed)?;
    ctx.globals.wallet_path = wallets.path().to_owned();
    let sweep = request(&mut ctx, &parsed)?;
    stake::execute(
        &mut ctx,
        &client,
        &sweep,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    let warnings = sink.text(Stream::Stderr)?;
    assert!(warnings.contains("WARNING: ALL WALLETS"));
    assert!(warnings.contains("Leaving out \"excluded\""), "{warnings}");
    assert!(warnings.contains("WARNING: ALL SUBNETS"));
    assert!(chain.mutate_state(|state| state.submissions.is_empty()));
    let parsed = parse(&[
        "rtao",
        "stake",
        "remove",
        "--wallet",
        "sweep",
        "--all",
        "--all-positions",
        "--yes",
        "--json",
        "--no-slippage-protection",
        "--no-mev-shield",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    ctx.globals.wallet_path = wallets.path().to_owned();
    ctx.config.insert("proxy_for".into(), json!(EXCLUDED));
    let sweep = request(&mut ctx, &parsed)?;
    stake::execute(
        &mut ctx,
        &client,
        &sweep,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    chain.mutate_state(|state| -> TestResult {
        use rtao_core::value_ext::ValueExt;
        assert_eq!(state.submissions.len(), 1);
        let signed = state
            .runtime
            .decode_extrinsic(&state.submissions[0], true)?;
        let call = signed.field("call").ok_or("submitted call")?;
        let details = rtao_core::DynValue::new(call.clone()).to_json();
        let caller = signed
            .field("address")
            .and_then(ValueExt::as_str)
            .ok_or("signed address")?;
        assert_eq!(caller.parse::<AccountId>()?, coldkey);
        assert_eq!(details["call_module"], "Utility", "{details}");
        assert_eq!(details["call_function"], "batch_all", "{details}");
        let calls = details["call_args"][0]["value"]
            .as_array()
            .ok_or("submitted children")?;
        assert_eq!(calls.len(), 2);
        for (call, (hotkey, amount)) in calls
            .iter()
            .zip([(HOT, 3_000_000_000u64), (OTHER, 2_000_000_000)])
        {
            assert_eq!(call["call_function"], "remove_stake");
            assert_eq!(call["call_args"][0]["value"], json!(hotkey));
            assert_eq!(call["call_args"][1]["value"], 1);
            assert_eq!(call["call_args"][2]["value"], amount);
        }
        Ok(())
    })?;
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_root_claim_flag_only_applies_on_root
// pyt: unit/test_cli_stake_remove_all.py::test_a_claim_is_never_a_batch_inside_the_wallets_batch
// pyt: unit/test_cli_stake_remove_all.py::test_a_claiming_sweep_submits_no_nested_batch
// pyt: unit/test_cli_stake_remove_all.py::test_root_unlock_hold_leaves_root_out_when_claiming
// pyt: unit/test_cli_stake_remove_all.py::test_root_unlock_hold_keeps_immature_root_and_exits_other_positions
// pyt: unit/test_cli_stake_remove_all.py::test_json_reports_stake_it_left_locked
#[tokio::test]
async fn sweep_root_claims_are_flat_and_respect_the_unlock_interval() -> TestResult {
    const SUBNET_HOT: AccountId = AccountId([14; 32]);
    let wallets = TempRoot::new();
    let wallet = rtao_wallet::Wallet::new("mixed", "default", wallets.path())?;
    let coldkey = wallet
        .regenerate_coldkey(
            rtao_wallet::RegenerateFrom::Seed(zeroize::Zeroizing::new(vec![47; 32])),
            rtao_primitives::CryptoType::Sr25519,
            rtao_wallet::WriteOptions {
                encrypt: false,
                ..rtao_wallet::WriteOptions::coldkey()
            },
        )
        .await?;
    for (interval, claim, enabled) in [
        (0, true, true),
        (50, true, true),
        (50, false, true),
        (50, true, false),
    ] {
        let mut state = FakeState::try_default()?;
        let api = "StakeInfoRuntimeApi";
        let positions = [
            (HOT, 0, 2_000_000_000u64),
            (OTHER, 0, 1_000_000_000),
            (SUBNET_HOT, 1, 3_000_000_000),
        ];
        let records = seed_sweep_positions(&mut state, coldkey, &positions)?;
        state.seed_runtime(
            api,
            "get_stake_info_for_coldkeys",
            json!([[coldkey, records]]),
        )?;
        seed_sweep_availability(
            &mut state,
            coldkey,
            &[0, 1],
            &[
                (0, 3_000_000_000, 3_000_000_000),
                (1, 3_000_000_000, 3_000_000_000),
            ],
        )?;
        state.seed_runtime(
            "SwapRuntimeApi",
            "current_alpha_price_all",
            json!([{"netuid":1,"price":1_000_000_000}]),
        )?;
        state.seed_runtime(
            "SwapRuntimeApi",
            "current_alpha_price",
            json!(1_000_000_000u64),
        )?;
        state.seed_runtime("BetaBasketRuntimeApi", "get_validator_basket", json!([]))?;
        state.seed_runtime("BetaBasketRuntimeApi", "get_basket_payout", json!(0u64))?;
        state.seed_python(
            "System",
            "Account",
            &[json!(coldkey)],
            json!({"data":{"free":1_000_000_000_000u64}}),
        )?;
        state.seed_python("SubtensorModule", "NetworksAdded", &[json!(0)], json!(true))?;
        state.seed_python(
            "SubtensorModule",
            "SubtokenEnabled",
            &[json!(1)],
            json!(enabled),
        )?;
        state.seed_python(
            "SubtensorModule",
            "RootStakeUnlockInterval",
            &[],
            json!(interval),
        )?;
        // One validator is one block short, the other exactly at maturity.
        for (hotkey, age) in [(HOT, 49), (OTHER, 50)] {
            state.seed_python(
                "SubtensorModule",
                "LastColdkeyHotkeyStakeBlock",
                &[json!(coldkey), json!(hotkey)],
                json!(state.finalized - age),
            )?;
        }
        let (client, chain) = client(state).await?;
        let mut args = vec![
            "rtao",
            "stake",
            "remove",
            "--all",
            "--all-positions",
            "-w",
            "mixed",
            "--yes",
            "--no-mev-shield",
        ];
        if claim {
            args.push("--claim");
        }
        if !enabled {
            args.push("--json");
        }
        let parsed = parse(&args)?;
        let (mut ctx, sink) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.path().to_owned();
        let req = request(&mut ctx, &parsed)?;
        let outcome = stake::execute(
            &mut ctx,
            &client,
            &req,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await;
        let text = sink.text(Stream::Stderr)?;
        assert!(outcome.is_ok(), "{outcome:?} {text}");
        client.close().await;
        if !enabled {
            assert!(chain.mutate_state(|state| state.submissions.is_empty()));
            let data: Value = serde_json::from_slice(&sink.bytes(Stream::Stdout)?)?;
            assert_eq!(
                data,
                json!({"unstaked_positions":0,"minimum_value_tao":0.05,"locked_positions":3})
            );
            continue;
        }
        assert!(
            text.contains("WARNING: ALL SUBNETS") && !text.contains("ALL WALLETS"),
            "{text}"
        );
        assert!(!text.contains("share the same pool"), "{text}");
        if interval == 0 {
            assert!(!text.contains("root unlock hold"), "{text}");
        } else if claim {
            assert!(text.contains("Leaving 2 positions in \"mixed\" on subnet 0 because --claim would renew the root unlock hold"), "{text}");
        } else {
            assert!(text.contains("Leaving 1 position in \"mixed\" on subnet 0 because root unlock hold is still active"), "{text}");
        }
        let call = chain.mutate_state(|state| -> Result<Value, Box<dyn std::error::Error>> {
            assert_eq!(state.submissions.len(), 1);
            let signed = rtao_core::DynValue::new(
                state
                    .runtime
                    .decode_extrinsic(&state.submissions[0], true)?,
            )
            .to_json();
            assert_eq!(signed["address"], json!(coldkey));
            Ok(signed["call"].clone())
        })?;
        let calls = if claim && interval > 0 {
            // Claiming would renew both holds. Only the non-root exit can run.
            std::slice::from_ref(&call)
        } else {
            assert_eq!(call["call_module"], "Utility");
            assert_eq!(call["call_function"], "batch_all");
            call["call_args"][0]["value"]
                .as_array()
                .ok_or("batch children")?
                .as_slice()
        };
        let mut expected = vec![(
            "remove_stake_limit",
            SUBNET_HOT,
            Some((1, 3_000_000_000u64)),
        )];
        if interval == 0 {
            for hotkey in [HOT, OTHER] {
                expected.push(("claim_root_with_hotkey", hotkey, None));
                expected.push(("remove_stake", hotkey, Some((0, u64::MAX))));
            }
        } else if !claim {
            expected.push(("remove_stake_limit", OTHER, Some((0, 1_000_000_000))));
        }
        assert_eq!(calls.len(), expected.len(), "{calls:?}");
        for (child, (method, hotkey, amount)) in calls.iter().zip(expected) {
            assert_eq!(child["call_module"], "SubtensorModule");
            assert_eq!(child["call_function"], method);
            if method == "remove_stake_limit" {
                assert_eq!(child["call_args"][4]["value"], false);
            }
            assert_eq!(child["call_args"][0]["value"], json!(hotkey));
            if let Some((netuid, rao)) = amount {
                assert_eq!(child["call_args"][1]["value"], netuid);
                assert_eq!(child["call_args"][2]["value"], rao);
            }
        }
    }
    Ok(())
}

fn seed_two_exit_wallet(state: &mut FakeState, accounts: &[AccountId]) -> TestResult {
    let mut rows = Vec::new();
    for (index, &owner) in accounts.iter().enumerate() {
        let mut positions = vec![(HOT, 1, 1_000_000_000)];
        if index == 0 {
            positions.push((OTHER, 1, 1_000_000_000));
        }
        let amount = positions.len() as u64 * 1_000_000_000;
        let records = seed_sweep_positions(state, owner, &positions)?;
        seed_sweep_availability(state, owner, &[1], &[(1, amount, amount)])?;
        rows.push(json!([owner, records]));
    }
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_info_for_coldkeys",
        json!(rows),
    )?;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_zero_tao_batch_does_not_downgrade_mev_shield_as_alpha_fee
#[tokio::test]
async fn sweep_never_downgrades_a_batch_to_pay_fees_in_alpha() -> TestResult {
    let (wallets, accounts, client, chain) = sweep_fixture().await?;
    chain.mutate_state(|state| -> TestResult {
        seed_two_exit_wallet(state, &accounts)?;
        state.seed_shield_key(vec![171; 1184])?;
        state.fee = 100_000;
        for owner in &accounts {
            state.seed_python(
                "System",
                "Account",
                &[json!(owner)],
                json!({"data":{"free":0}}),
            )?;
        }
        Ok(())
    })?;
    for (name, flags, allowed) in [
        ("first", &[][..], false),
        ("first", &["--mev-shield"], false),
        ("second", &["--mev-shield"], false),
        ("second", &[], true),
    ] {
        let mut args = vec![
            "rtao",
            "stake",
            "remove",
            "--all",
            "--all-positions",
            "-w",
            name,
            "--no-slippage-protection",
            "--yes",
        ];
        args.extend_from_slice(flags);
        let parsed = parse(&args)?;
        let (mut ctx, sink) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.path().to_owned();
        let sweep = request(&mut ctx, &parsed)?;
        let result = stake::execute(
            &mut ctx,
            &client,
            &sweep,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await;
        let text = sink.text(Stream::Stderr)?;
        let sent = chain.mutate_state(|state| std::mem::take(&mut state.submissions));
        assert_eq!(sent.len(), usize::from(allowed), "{name} {flags:?} {text}");
        if allowed {
            result?;
            assert!(
                text.contains("alpha fees only work on the unshielded call"),
                "{text}"
            );
        } else {
            let error = result.err().ok_or("expected refusal")?;
            assert!(error.help.is_none(), "{error}");
            assert!(text.contains("Nothing submitted"), "{text}");
            if name == "first" {
                assert!(
                    text.contains("cannot pay transaction fees in alpha"),
                    "{text}"
                );
                assert!(!text.contains("--no-mev-shield"), "{text}");
            }
        }
    }
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_overweight_wallet_does_not_block_other_wallets_in_all_wallets_sweep
#[tokio::test]
async fn sweep_overweight_batch_leaves_the_next_wallet_independent() -> TestResult {
    use rtao_core::value_ext::ValueExt;
    let (wallets, accounts, client, chain) = sweep_fixture().await?;
    chain.mutate_state(|state| -> TestResult {
        seed_two_exit_wallet(state, &accounts)?;
        state.weight = json!({"ref_time":10_000_000_000_000u64, "proof_size":0});
        Ok(())
    })?;
    let parsed = parse(&[
        "rtao",
        "stake",
        "remove",
        "--all",
        "--all-wallets",
        "--no-slippage-protection",
        "--no-mev-shield",
        "--yes",
    ])?;
    let (mut ctx, sink) = context(&parsed)?;
    ctx.globals.wallet_path = wallets.path().to_owned();
    let sweep = request(&mut ctx, &parsed)?;
    let result = stake::execute(
        &mut ctx,
        &client,
        &sweep,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await;
    let text = sink.text(Stream::Stderr)?;
    let error = result.err().ok_or("expected partial sweep")?;
    assert_eq!(error.message, "sweep incomplete for first", "{text}");
    assert!(error.help.is_none());
    for part in [
        "ref_time 10000000000000 >",
        "Nothing submitted for \"first\"",
        "Unstaked \"second\"",
    ] {
        assert!(text.contains(part), "{text}");
    }
    chain.mutate_state(|state| -> TestResult {
        assert_eq!(state.submissions.len(), 1);
        let signed = state
            .runtime
            .decode_extrinsic(&state.submissions[0], true)?;
        let address = signed
            .field("address")
            .and_then(ValueExt::as_str)
            .ok_or("address")?;
        assert_eq!(address.parse::<AccountId>()?, accounts[1]);
        Ok(())
    })?;
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_ctrl_c_stops_the_sweep
#[tokio::test]
async fn sweep_interrupt_accounts_for_current_and_remaining_wallets() -> TestResult {
    let (wallets, _, client, chain) = sweep_fixture().await?;
    let parsed = parse(&[
        "rtao",
        "stake",
        "remove",
        "--all",
        "--all-wallets",
        "--no-slippage-protection",
        "--no-mev-shield",
    ])?;
    for (answers, submitted, uncertain) in [
        (vec![], false, false),
        (vec![Err(PromptError::Aborted)], false, false),
        (
            vec![Ok("yes".to_owned()), Err(PromptError::Aborted)],
            true,
            false,
        ),
        (
            vec![Ok("yes".to_owned()), Err(PromptError::Aborted)],
            false,
            true,
        ),
    ] {
        let (mut ctx, sink) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.path().to_owned();
        let prompts = Arc::new(Mutex::new(Vec::new()));
        let count = answers.len();
        ctx.terminal = Arc::new(Mutex::new(Box::new(ScriptTerminal {
            answers: answers.into(),
            prompts: prompts.clone(),
        })));
        let sweep = request(&mut ctx, &parsed)?;
        if count == 0 {
            let cancel = rtao_cli::prompt::TerminalCancel::default();
            cancel.cancel();
            ctx = ctx.with_interruption(cancel);
        }
        if uncertain {
            let hash = rtao_jsonrpc::H256::from([37; 32]);
            chain.queue_transport_error(
                "author_submitAndWatchExtrinsic",
                rtao_testkit::rpc::Error::Client(Box::new(
                    rtao_jsonrpc::SubmitError::FateUnknown { hash },
                )),
            );
        }
        let error = stake::execute(
            &mut ctx,
            &client,
            &sweep,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await
        .err()
        .ok_or("expected cancellation")?;
        assert_eq!(error.code, 130);
        assert_eq!(prompts.lock().map_err(|_| "prompt log")?.len(), count);
        let text = sink.text(Stream::Stderr)?;
        assert_eq!(text.contains("Unstaked \"first\""), submitted, "{text}");
        assert_eq!(
            text.contains("Nothing submitted for \"first\""),
            count <= 1,
            "{text}"
        );
        assert!(text.contains("Nothing submitted for \"second\""), "{text}");
        assert!(!text.contains("Nothing submitted for \"watch\""), "{text}");
        assert!(!text.contains("Nothing submitted for \"alias\""), "{text}");
        assert_eq!(
            text.contains("Check transaction outcomes for \"first\""),
            uncertain,
            "{text}"
        );
        assert_eq!(
            chain.mutate_state(|state| std::mem::take(&mut state.submissions).len()),
            usize::from(submitted),
        );
    }
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_json_dry_run_emits_plan_json
// pyt: unit/test_cli_stake_remove_all.py::test_json_reports_nothing_to_unstake
// pyt: unit/test_cli_stake_remove_all.py::test_nothing_to_unstake
#[tokio::test]
async fn sweep_preview_keeps_machine_plans_and_empty_results_distinct() -> TestResult {
    let (wallets, accounts, client, chain) = sweep_fixture().await?;
    for (empty, machine) in [(false, true), (true, true), (true, false)] {
        if empty {
            chain.mutate_state(|state| -> TestResult {
                state.seed_runtime(
                    "StakeInfoRuntimeApi",
                    "get_stake_info_for_coldkeys",
                    json!([[accounts[0], []]]),
                )?;
                Ok(())
            })?;
        }
        let mut argv = vec![
            "rtao",
            "stake",
            "remove",
            "--all",
            "--all-positions",
            "-w",
            "first",
            "--dry-run",
            "--no-mev-shield",
            "--no-slippage-protection",
        ];
        if machine {
            argv.push("--json");
        }
        let parsed = parse(&argv)?;
        let (mut ctx, sink) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.path().to_owned();
        let sweep = request(&mut ctx, &parsed)?;
        stake::execute(
            &mut ctx,
            &client,
            &sweep,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await?;
        let text = sink.text(Stream::Stderr)?;
        assert!(!text.contains("WARNING"), "{text}");
        if machine {
            let value: Value = serde_json::from_str(&sink.text(Stream::Stdout)?)?;
            if empty {
                assert_eq!(
                    value,
                    json!({"unstaked_positions":0,"minimum_value_tao":0.05,"locked_positions":0})
                );
            } else {
                assert_eq!(value["op"], "remove_stake");
                assert_eq!(value["ok"], true);
            }
        } else {
            assert!(
                text.contains("No eligible positions worth 0.05 TAO"),
                "{text}"
            );
        }
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
    }
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_a_dry_run_reports_what_would_not_go_through
// pyt: unit/test_cli_stake_remove_all.py::test_overweight_batch_shows_violation_in_dry_run
#[tokio::test]
async fn sweep_failed_preview_keeps_reviewing_without_suggesting_submission() -> TestResult {
    let (wallets, accounts, client, chain) = sweep_fixture().await?;
    chain.mutate_state(|state| -> TestResult {
        seed_two_exit_wallet(state, &accounts)?;
        state.weight = json!({"ref_time":10_000_000_000_000u64,"proof_size":0});
        Ok(())
    })?;
    let parsed = parse(&[
        "rtao",
        "stake",
        "remove",
        "--all",
        "--all-wallets",
        "--dry-run",
        "--no-mev-shield",
        "--no-slippage-protection",
    ])?;
    let (mut ctx, sink) = context(&parsed)?;
    ctx.globals.wallet_path = wallets.path().to_owned();
    let sweep = request(&mut ctx, &parsed)?;
    let error = stake::execute(
        &mut ctx,
        &client,
        &sweep,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await
    .err()
    .ok_or("bad preview accepted")?;
    assert_eq!(error.code, 1);
    assert_eq!(error.message, "sweep preview failed for first");
    assert!(error.help.is_none());
    let text = sink.text(Stream::Stderr)?;
    assert!(text.contains("Previewed \"second\""), "{text}");
    assert!(text.contains("Previewed \"watch\""), "{text}");
    assert!(!text.contains("Previewed \"first\""), "{text}");
    assert!(
        !text.contains("submitted") && !text.contains("retrying"),
        "{text}"
    );
    assert!(sink.text(Stream::Stdout)?.contains("per-extrinsic limit"));
    assert!(chain.mutate_state(|state| state.submissions.is_empty()));
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_plan_lists_each_position_with_its_symbol_last
// pyt: unit/test_cli_stake_remove_all.py::test_plan_isolates_a_right_to_left_symbol
// pyt: unit/test_cli_stake_remove_all.py::test_plan_sanitizes_bidi_controls_in_subnet_names
// pyt: unit/test_cli_stake_remove_all.py::test_plan_does_not_linkify_urls_in_untrusted_subnet_names
// pyt: unit/test_cli_stake_remove_all.py::test_small_positions_need_include_small
#[tokio::test]
async fn sweep_review_keeps_exact_stake_and_isolates_only_the_final_unit() -> TestResult {
    let (wallets, accounts, client, chain) = sweep_fixture().await?;
    let owner = accounts[0];
    chain.mutate_state(|state| -> TestResult {
        let positions = [
            (HOT, 1, 9_007_199_254_740_995),
            (OTHER, 1, 1_234_567_890_000),
            (AccountId([12; 32]), 1, 100_000),
            (AccountId([13; 32]), 1, 99_999),
        ];
        let total = positions.iter().map(|(_, _, rao)| *rao).sum();
        let records = seed_sweep_positions(state, owner, &positions)?;
        seed_sweep_availability(state, owner, &[1], &[(1, total, total)])?;
        state.seed_runtime(
            "StakeInfoRuntimeApi",
            "get_stake_info_for_coldkeys",
            json!([[owner, records]]),
        )?;
        Ok(())
    })?;
    for include in [false, true] {
        let mut argv = vec![
            "rtao",
            "stake",
            "remove",
            "--all",
            "--all-positions",
            "-w",
            "first",
            "--dry-run",
            "--no-mev-shield",
            "--no-slippage-protection",
        ];
        if include {
            argv.push("--include-small");
        }
        let parsed = parse(&argv)?;
        let (mut ctx, sink) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.path().to_owned();
        ctx.output.update_token_symbols([(1, "ש".into())])?;
        if include {
            ctx.output.update_subnet_names([(
                1,
                "bad\u{202e}name https://example.invalid/name".into(),
            )])?;
        }
        let plan = request(&mut ctx, &parsed)?;
        stake::execute(
            &mut ctx,
            &client,
            &plan,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await?;
        let out = sink.text(Stream::Stdout)?;
        let (review, footer) = out.split_once("at spot").ok_or("plan footer")?;
        let (summary, minimum) = if include {
            ("3 positions in 1 wallet · τ9,008,433.8227 ", "0.0001")
        } else {
            ("2 positions in 1 wallet · τ9,008,433.8226 ", "0.05")
        };
        assert!(review.ends_with(summary), "{review}");
        assert!(
            footer.contains(&format!("minimum {minimum} TAO")),
            "{footer}"
        );
        let rows = review
            .lines()
            .filter(|line| line.contains("first"))
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), if include { 3 } else { 2 }, "{review}");
        // The stake is exact even when the chain's spot estimate rounds up.
        assert!(rows[0].contains("9,007,199.254740995"), "{review}");
        assert!(rows[0].contains("9,007,199.254740996"), "{review}");
        assert_eq!(rows[1].matches("1,234.567890000").count(), 2, "{review}");
        for row in &rows {
            assert_eq!(row.matches('ש').count(), 1, "{row}");
            assert!(row.ends_with("\u{2068}ש\u{2069}"), "{row}");
            if include {
                assert!(
                    row.contains("bad\\u{202e}name https://example.invalid/name"),
                    "{row}"
                );
                assert!(!row.contains(['\u{202e}', '\x1b']), "{row}");
            }
        }
        assert!(!review.contains("0.000099999"), "{review}");
        let text = sink.text(Stream::Stderr)?;
        if include {
            assert!(rows[2].contains("0.000100000"), "{review}");
            assert!(
                text.contains("1 position worth under 0.0001 TAO") && text.contains("fee"),
                "{text}"
            );
        } else {
            assert!(
                text.contains("2 positions worth under 0.05 TAO")
                    && text.contains("--include-small"),
                "{text}"
            );
        }
    }
    assert!(chain.mutate_state(|state| state.submissions.is_empty()));
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_help_documents_the_sweep
#[test]
fn sweep_help_explains_the_scope_and_does_not_extend_tx() -> TestResult {
    for color in [clap::ColorChoice::Never, clap::ColorChoice::Always] {
        for (group, action) in [("stake", "remove"), ("tx", "remove-stake")] {
            let error = rtao_cli::commands::command_tree()?
                .color(color)
                .try_get_matches_from(["rtao", group, action, "--help"])
                .err()
                .ok_or("expected help")?;
            assert_eq!(error.kind(), clap::error::ErrorKind::DisplayHelp);
            let help = error
                .to_string()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            for flag in [
                "--all-positions",
                "--all-wallets",
                "--exclude",
                "--include-small",
            ] {
                assert_eq!(help.contains(flag), group == "stake", "{flag}");
            }
            if group == "stake" {
                assert!(help.contains("every local wallet on disk"), "{help}");
            }
        }
    }
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_the_scope_warning_is_bold_red
// pyt: unit/test_cli_stake_remove_all.py::test_the_scope_warning_comes_before_the_first_confirmation
#[tokio::test]
async fn sweep_warns_about_both_scopes_before_prompting_even_in_quiet_mode() -> TestResult {
    use rtao_cli::output::OutputSink;
    struct WarningRecorder(Arc<Mutex<Vec<String>>>);
    impl OutputSink for WarningRecorder {
        fn is_terminal(&self, _: Stream) -> bool {
            true
        }
        fn write(&self, stream: Stream, bytes: &[u8]) -> std::io::Result<()> {
            let text = String::from_utf8_lossy(bytes);
            if stream == Stream::Stderr && text.contains("WARNING: ALL") {
                self.0
                    .lock()
                    .map_err(|_| std::io::Error::other("warning log"))?
                    .push(text.into_owned());
            }
            Ok(())
        }
    }
    let (wallets, _, client, chain) = sweep_fixture().await?;
    let parsed = parse(&[
        "rtao",
        "stake",
        "remove",
        "--all",
        "--all-wallets",
        "--quiet",
        "--no-mev-shield",
        "--no-slippage-protection",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    ctx.globals.wallet_path = wallets.path().to_owned();
    let events = interactive(&mut ctx, &["no", "no"]);
    ctx.output = Output::new(
        OutputOptions {
            json_mode: false,
            quiet: true,
            network: None,
        },
        Arc::new(WarningRecorder(events.clone())),
    );
    let sweep = request(&mut ctx, &parsed)?;
    let result = stake::execute(
        &mut ctx,
        &client,
        &sweep,
        Default::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await;
    assert!(result.is_err());
    let events = events.lock().map_err(|_| "event log")?.clone();
    assert_eq!(events.len(), 4, "{events:?}");
    for (line, scope) in events.iter().zip(["WALLETS", "SUBNETS"]) {
        assert!(
            line.starts_with(&format!("\x1b[1;31mWARNING: ALL {scope}"))
                && line.ends_with("\x1b[0m\n"),
            "{line:?}"
        );
    }
    assert!(chain.mutate_state(|state| state.submissions.is_empty()));
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_overweight_batch_is_refused_before_signing_or_shielding
// pyt: unit/test_cli_stake_remove_all.py::test_weight_check_tolerates_estimate_weight_failure
#[tokio::test]
async fn sweep_distinguishes_an_overweight_shielded_call_from_a_missing_estimate() -> TestResult {
    use rtao_testkit::Reply;
    for shielded in [true, false] {
        let (wallets, accounts, client, chain) = sweep_fixture().await?;
        chain.mutate_state(|state| -> TestResult {
            seed_two_exit_wallet(state, &accounts)?;
            if shielded {
                state.seed_shield_key(vec![171; 1184])?;
                state.weight = json!({"ref_time": 10_000_000_000_000u64, "proof_size": 0});
            } else {
                // Only the batch weight probe fails after the normal fee quote.
                let mut quotes = 0;
                state.set_handler("state_call", move |state, request| {
                    if request.params[0] == "TransactionPaymentApi_query_info" {
                        quotes += 1;
                        if quotes == 2 {
                            return Reply::error(-32000, "weight unavailable", None);
                        }
                    }
                    state.dispatch(request)
                });
            }
            Ok(())
        })?;
        let mode = if shielded {
            "--mev-shield"
        } else {
            "--no-mev-shield"
        };
        let parsed = parse(&[
            "rtao",
            "stake",
            "remove",
            "--all",
            "--all-positions",
            "-w",
            "first",
            "--no-slippage-protection",
            mode,
        ])?;
        let (mut ctx, sink) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.path().to_owned();
        let prompts = interactive(&mut ctx, &["yes"]);
        let plan = request(&mut ctx, &parsed)?;
        let result = stake::execute(
            &mut ctx,
            &client,
            &plan,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await;
        let text = sink.text(Stream::Stderr)?;
        let submitted = chain.mutate_state(|s| s.submissions.len());
        let asked = prompts.lock().map_err(|_| "prompts")?.len();
        if shielded {
            let error = result.err().ok_or("overweight batch allowed")?;
            assert!(error.help.is_none());
            assert_eq!((asked, submitted), (0, 0), "{text}");
            for line in [
                "ref_time 10000000000000 >",
                "--proxy-for self",
                "Nothing submitted for \"first\"",
            ] {
                assert!(text.contains(line), "{text}");
            }
        } else {
            assert!(result.is_ok(), "{text}");
            assert!(
                text.contains("could not verify per-extrinsic weight limit")
                    && text.contains("weight unavailable"),
                "{text}"
            );
            assert_eq!((asked, submitted), (1, 1), "{text}");
        }
        client.close().await;
    }
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_the_resolved_signer_handle_is_validated_not_reopened
// pyt: unit/test_cli_stake_remove_all.py::test_a_failed_follow_up_does_not_hide_a_landed_exit
// pyt: unit/test_cli_stake_remove_all.py::test_root_claim_followup_forwards_validate_signer
#[tokio::test]
async fn sweep_rechecks_the_unlocked_signer_and_keeps_the_confirmed_root_exit() -> TestResult {
    // Replace both companions together after review. The replacement wallet
    // is internally consistent, but it is not the reviewed coldkey.
    struct ReplaceOnApproval {
        root: std::path::PathBuf,
        prompts: Arc<Mutex<Vec<String>>>,
        replace_at: usize,
    }
    impl Terminal for ReplaceOnApproval {
        fn stdin_is_tty(&self) -> bool {
            true
        }
        fn stderr_is_tty(&self) -> bool {
            true
        }
        fn read_secret(&mut self, _: &str) -> Result<rtao_wallet::SecretString, PromptError> {
            Err(PromptError::Unavailable)
        }
        fn message(&mut self, _: &str) -> Result<(), PromptError> {
            Ok(())
        }
        fn read_line(&mut self, label: &str) -> Result<String, PromptError> {
            let mut prompts = self.prompts.lock().map_err(|_| PromptError::Io)?;
            prompts.push(label.into());
            if prompts.len() == self.replace_at {
                std::fs::rename(self.root.join("first"), self.root.join("saved"))
                    .map_err(|_| PromptError::Io)?;
                std::fs::rename(self.root.join("second"), self.root.join("first"))
                    .map_err(|_| PromptError::Io)?;
            }
            Ok("yes".into())
        }
    }
    for (replace_at, expected) in [(1, 0), (3, 1), (usize::MAX, 2)] {
        let (wallets, accounts, client, chain) = sweep_fixture().await?;
        let owner = accounts[0];
        chain.mutate_state(|state| -> TestResult {
            let amount = 1_000_000_000;
            let records = seed_sweep_positions(state, owner, &[(HOT, 0, amount)])?;
            state.seed_runtime(
                "StakeInfoRuntimeApi",
                "get_stake_info_for_coldkeys",
                json!([[owner, records]]),
            )?;
            seed_sweep_availability(state, owner, &[0], &[(0, amount, amount)])?;
            state.seed_runtime("BetaBasketRuntimeApi", "get_validator_basket", json!([]))?;
            state.seed_runtime("BetaBasketRuntimeApi", "get_basket_payout", json!(0u64))?;
            state.seed_runtime_encoded(
                "BetaBasketRuntimeApi_get_basket_payout",
                [HOT.0, owner.0].concat(),
                900_000u64.to_le_bytes().to_vec(),
            );
            state.seed_python("SubtensorModule", "NetworksAdded", &[json!(0)], json!(true))?;
            state.seed_python(
                "SubtensorModule",
                "RootStakeUnlockInterval",
                &[],
                json!(0u64),
            )?;
            Ok(())
        })?;
        let parsed = parse(&[
            "rtao",
            "stake",
            "remove",
            "--all",
            "--all-positions",
            "-w",
            "first",
            "--no-mev-shield",
            "--no-slippage-protection",
        ])?;
        let (mut ctx, sink) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.path().to_owned();
        ctx.config.insert("proxy_for".into(), json!(accounts[1]));
        let prompts = Arc::new(Mutex::new(Vec::new()));
        ctx.terminal = Arc::new(Mutex::new(Box::new(ReplaceOnApproval {
            root: wallets.path().into(),
            prompts: prompts.clone(),
            replace_at,
        })));
        let plan = request(&mut ctx, &parsed)?;
        let result = stake::execute(
            &mut ctx,
            &client,
            &plan,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await;
        let text = sink.text(Stream::Stderr)?;
        let submissions = chain.mutate_state(|s| std::mem::take(&mut s.submissions));
        let questions = prompts.lock().map_err(|_| "prompts")?.clone();
        assert_eq!(submissions.len(), expected, "{questions:?} {text}");
        assert_eq!(
            questions.len(),
            if expected == 0 { 1 } else { 3 },
            "{questions:?} {text}"
        );
        assert_eq!(result.is_ok(), expected != 0, "{text}");
        assert_eq!(text.contains("Unstaked \"first\""), expected != 0, "{text}");
        assert_eq!(text.contains("Nothing submitted"), expected == 0, "{text}");
        assert_eq!(text.contains("exit succeeded"), expected == 1, "{text}");
        assert_eq!(
            text.contains("wallet coldkey changed") || text.contains("unlocked coldkey differs"),
            expected < 2,
            "{text}"
        );
        let runtime = client.refresh_runtime().await?;
        for (bytes, method) in submissions
            .iter()
            .zip(["remove_stake", "claim_root_with_hotkey"])
        {
            let signed =
                rtao_core::DynValue::new(runtime.core().decode_extrinsic(bytes, true)?).to_json();
            assert_eq!(signed["address"], json!(owner));
            assert_eq!(signed["call"]["call_function"], method);
            assert_eq!(signed["call"]["call_args"][0]["value"], json!(HOT));
        }
        client.close().await;
    }
    Ok(())
}

// pyt: unit/test_cli_stake_remove_all.py::test_every_wallet_exits_in_its_own_transaction
// pyt: unit/test_cli_stake_remove_all.py::test_exclude_and_dedup_match_coldkey_across_ss58_prefix_and_receiving_format
#[tokio::test]
async fn sweep_uses_one_protected_transaction_per_owner_across_address_formats() -> TestResult {
    let (wallets, accounts, client, chain) = sweep_fixture().await?;
    let [first, second, watch] = accounts[..] else {
        return Err("accounts".into());
    };
    // A classical key receives at its standard SS58 address. "alias" has
    // that spelling. Add another signing directory using a different prefix.
    let alternate = wallets.path().join("prefix0");
    std::fs::create_dir(&alternate)?;
    std::fs::copy(
        wallets.path().join("first/coldkey"),
        alternate.join("coldkey"),
    )?;
    let mut public: Value =
        serde_json::from_slice(&std::fs::read(wallets.path().join("first/coldkeypub.txt"))?)?;
    assert_ne!(public["ss58Address"], json!(first.to_ss58(0)));
    public["ss58Address"] = json!(first.to_ss58(0));
    std::fs::write(
        alternate.join("coldkeypub.txt"),
        serde_json::to_vec(&public)?,
    )?;
    chain.mutate_state(|state| -> TestResult {
        seed_two_exit_wallet(state, &accounts)?;
        state.seed_runtime(
            "SwapRuntimeApi",
            "current_alpha_price",
            json!(1_000_000_000u64),
        )?;
        Ok(())
    })?;
    for (extra, expected) in [
        (&["--exclude", "prefix0"][..], vec![second]),
        (&["--exclude", "first"], vec![second]),
        (&[], vec![first, second]),
    ] {
        let mut args = vec![
            "rtao",
            "stake",
            "remove",
            "--all",
            "--all-wallets",
            "--yes",
            "--no-mev-shield",
        ];
        args.extend_from_slice(extra);
        let parsed = parse(&args)?;
        let (mut ctx, sink) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.path().to_owned();
        ctx.config.insert("proxy_for".into(), json!(watch));
        let plan = request(&mut ctx, &parsed)?;
        let result = stake::execute(
            &mut ctx,
            &client,
            &plan,
            Default::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await;
        let text = sink.text(Stream::Stderr)?;
        assert!(result.is_ok(), "{text}");
        let runtime = client.refresh_runtime().await?;
        let calls = chain.mutate_state(|s| std::mem::take(&mut s.submissions));
        assert_eq!(calls.len(), expected.len(), "{text}");
        for (bytes, owner) in calls.iter().zip(expected) {
            let signed =
                rtao_core::DynValue::new(runtime.core().decode_extrinsic(bytes, true)?).to_json();
            assert_eq!(signed["address"], json!(owner));
            let call = &signed["call"];
            let children = if owner == first {
                assert_eq!(call["call_function"], "batch_all");
                call["call_args"][0]["value"]
                    .as_array()
                    .ok_or("batch")?
                    .as_slice()
            } else {
                std::slice::from_ref(call)
            };
            let hotkeys = if owner == first {
                &[HOT, OTHER][..]
            } else {
                &[HOT][..]
            };
            assert_eq!(children.len(), hotkeys.len());
            for (child, hotkey) in children.iter().zip(hotkeys) {
                assert_eq!(child["call_function"], "remove_stake_limit", "{child}");
                let args = &child["call_args"];
                assert_eq!(args[0]["value"], json!(hotkey));
                assert_eq!(args[1]["value"], 1);
                assert_eq!(args[2]["value"], 1_000_000_000u64);
                assert_eq!(args[3]["value"], 950_000_000u64, "{child}");
            }
        }
    }
    client.close().await;
    Ok(())
}
