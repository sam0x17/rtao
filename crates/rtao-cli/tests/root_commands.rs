// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/root.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/root_helpers.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Additional sources at the same commit/license: sdk/python/bittensor/cli/commands/root_move.py, sdk/python/bittensor/cli/commands/root_swap.py, sdk/python/bittensor/cli/root_helpers.py.
// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_redeem_basket.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_cli.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
//! Root commands prepare real intents over metadata-backed fake transports.

use rtao_cli::{
    application,
    books::Books,
    commands::{
        generated,
        root::{self, Request},
    },
    context::{AppContext, SubmissionOptions},
    globals::Globals,
    output::{MemorySink, Output, OutputOptions, Stream},
    prompt::{PromptError, PromptHistory, Terminal},
};
use rtao_client::{Client, ClientConfig, Network};
use rtao_primitives::AccountId;
use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

type TestResult = Result<(), Box<dyn std::error::Error>>;
const HOT: AccountId = AccountId([8; 32]);
const OTHER: AccountId = AccountId([9; 32]);
const OWNER: AccountId = AccountId([7; 32]);
struct WalletRoot(PathBuf);
impl WalletRoot {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let base = std::env::var_os("RTAO_TEMP_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/root-command-tests")
            });
        fs::create_dir_all(&base)?;
        let root = base.join(format!(
            "root-command-wallets-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root)?;
        Ok(Self(root))
    }
    fn add_hotkey(&self, wallet: &str, name: &str, address: AccountId) -> TestResult {
        let directory = self.0.join(wallet).join("hotkeys");
        fs::create_dir_all(&directory)?;
        fs::write(
            directory.join(name),
            serde_json::to_vec(&json!({"ss58Address":address,"cryptoType":1}))?,
        )?;
        Ok(())
    }
    fn add(&self, name: &str, address: AccountId) -> TestResult {
        let directory = self.0.join(name);
        fs::create_dir(&directory)?;
        fs::write(
            directory.join("coldkeypub.txt"),
            serde_json::to_vec(&json!({"ss58Address":address,"cryptoType":1}))?,
        )?;
        Ok(())
    }
}
impl Drop for WalletRoot {
    fn drop(&mut self) {
        // This exact public-only fixture owns no processes, symlinks, private
        // files or services; nothing outside its unique recorded child is removed.
        if self.0.file_name().is_some_and(|name| {
            name.to_string_lossy()
                .starts_with(&format!("root-command-wallets-{}-", std::process::id()))
        }) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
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
struct ScriptTerminal {
    answers: VecDeque<String>,
    messages: Arc<Mutex<Vec<String>>>,
}
impl Terminal for ScriptTerminal {
    fn stdin_is_tty(&self) -> bool {
        true
    }
    fn stderr_is_tty(&self) -> bool {
        true
    }
    fn read_line(&mut self, _: &str) -> Result<String, PromptError> {
        self.answers.pop_front().ok_or(PromptError::Unavailable)
    }
    fn read_secret(&mut self, _: &str) -> Result<rtao_wallet::SecretString, PromptError> {
        Err(PromptError::Unavailable)
    }
    fn message(&mut self, message: &str) -> Result<(), PromptError> {
        self.messages
            .lock()
            .map_err(|_| PromptError::Io)?
            .push(message.into());
        Ok(())
    }
}
fn parse(args: &[&str]) -> Result<clap::ArgMatches, Box<dyn std::error::Error>> {
    Ok(application::command_tree([root::command()?]).try_get_matches_from(args)?)
}
fn context(
    parsed: &clap::ArgMatches,
) -> Result<(AppContext, MemorySink), Box<dyn std::error::Error>> {
    let group = parsed.subcommand().ok_or("root group")?.1;
    let leaf = group.subcommand().ok_or("root leaf")?.1;
    let config = serde_json::Map::new();
    let mut globals = Globals::resolve(
        parsed,
        &config,
        Path::new("/isolated/root-no-user-home"),
        |_| None,
    )?;
    globals.apply_with_env(leaf, &root::reserved(group)?, |_| None)?;
    let mut ctx = AppContext::new(
        globals,
        config,
        Books::default(),
        Arc::new(Mutex::new(Box::new(NoTerminal))),
    );
    // Public contacts avoid every filesystem or private signer dependency.
    ctx.books.addresses = vec![
        json!({"address":HOT,"name":"Straße"}),
        json!({"address":OTHER,"name":"Destination"}),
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
/// Python v488 signs a position only from a context that holds its owner:
/// a local wallet whose public key is `OWNER`.
fn owner_wallets(ctx: &mut AppContext) -> Result<WalletRoot, Box<dyn std::error::Error>> {
    let root = WalletRoot::new()?;
    root.add("owner", OWNER)?;
    ctx.globals.wallet_path = root.0.clone();
    Ok(root)
}
fn parse_request(
    ctx: &mut AppContext,
    parsed: &clap::ArgMatches,
) -> Result<Request, rtao_cli::error::CliError> {
    Request::from_matches(
        ctx,
        parsed
            .subcommand()
            .ok_or_else(|| rtao_cli::error::CliError::input("missing root"))?
            .1,
        &mut PromptHistory::default(),
    )
}
fn summary(hotkey: AccountId, nav: u64) -> Value {
    json!({"hotkey":hotkey,"nav_tao":nav,"spot_nav_tao":nav,"shares":1_000_000_000u64,"deposited_tao":nav,"redeemed_tao":0,"holdings":[{"netuid":0,"alpha":nav,"spot_tao":nav,"realizable_tao":nav}]})
}
fn seed() -> Result<FakeState, Box<dyn std::error::Error>> {
    let mut state = FakeState::try_default()?;
    state.seed_runtime("StakeInfoRuntimeApi","get_stake_info_for_coldkey",json!([
        {"hotkey":HOT,"coldkey":OWNER,"netuid":0,"stake":9_007_199_254_740_993u64,"is_registered":true},
        {"hotkey":OTHER,"coldkey":OWNER,"netuid":1,"stake":99,"is_registered":true}
    ]))?;
    state.seed_runtime(
        "BetaBasketRuntimeApi",
        "get_root_basket_positions",
        json!([[HOT, 2, 123456789], [OTHER, 3, 7]]),
    )?;
    state.seed_runtime(
        "BetaBasketRuntimeApi",
        "get_validator_basket_summary",
        summary(HOT, 2_000_000_000),
    )?;
    state.seed_runtime("BetaBasketRuntimeApi", "get_beta_pricing", Value::Null)?;
    state.seed_runtime(
        "BetaBasketRuntimeApi",
        "get_all_validator_baskets",
        json!([summary(HOT, 2_000_000_000), summary(OTHER, 7)]),
    )?;
    state.seed_runtime(
        "BetaBasketRuntimeApi",
        "get_all_beta_pricing",
        json!({"pricing":[],"next":null}),
    )?;
    state.seed_runtime(
        "BetaBasketRuntimeApi",
        "get_validator_basket",
        json!([[1, 1_000_000_000, 4_000_000_000u64], [0, 123, 123]]),
    )?;
    state.seed_runtime("BetaBasketRuntimeApi","get_basket_trading_status",json!({"enabled":true,"frozen":false,"refill_blocks":7200,"tao_available":20_000_000_000u64,"budget_tao":30_000_000_000u64}))?;
    state.seed_runtime("SwapRuntimeApi","sim_swap_alpha_for_tao",json!({"tao_amount":4_000_000_000u64,"alpha_amount":1_000_000_000,"tao_fee":1,"alpha_fee":2,"tao_slippage":3,"alpha_slippage":4}))?;
    state.seed_runtime("SwapRuntimeApi","sim_swap_tao_for_alpha",json!({"tao_amount":4_000_000_000u64,"alpha_amount":7_000_000_003u64,"tao_fee":5,"alpha_fee":6,"tao_slippage":7,"alpha_slippage":8}))?;
    for (hotkey, stake) in [(HOT, 9_007_199_254_740_993u64), (OTHER, 42)] {
        state.seed_python(
            "SubtensorModule",
            "BasketRate",
            &[json!(hotkey)],
            json!({"bits":0}),
        )?;
        state.seed_python(
            "SubtensorModule",
            "TotalHotkeyAlpha",
            &[json!(hotkey), json!(0)],
            json!(stake),
        )?;
    }
    state.seed_python(
        "SubtensorModule",
        "Keys",
        &[json!(0), json!(12)],
        json!(HOT),
    )?;
    Ok(state)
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
fn root_flags_keep_read_and_transaction_tiers_and_early_noninteractive_errors() -> TestResult {
    let hotkey = HOT.to_string();
    let owner = OWNER.to_string();
    for args in [
        vec!["rtao", "root", "claim", "--coldkey", &owner, "--json"],
        vec!["rtao", "root", "allocate", "--amount", "1", "--json"],
        vec![
            "rtao",
            "root",
            "move",
            "--from",
            &hotkey,
            "--coldkey",
            &owner,
            "--json",
        ],
        vec![
            "rtao",
            "root",
            "list",
            &hotkey,
            "--mine",
            "--coldkey",
            &owner,
            "--json",
        ],
        vec![
            "rtao", "root", "allocate", "--hotkey", &hotkey, "--amount", "1", "--all", "--yes",
        ],
    ] {
        let parsed = parse(&args)?;
        let (mut ctx, _) = context(&parsed)?;
        let error = parse_request(&mut ctx, &parsed)
            .err()
            .ok_or("expected input refusal")?;
        assert_eq!(error.code, 2);
    }
    for invalid in ["NaN", "inf", "-1", "100.1"] {
        assert!(
            parse(&[
                "rtao",
                "root",
                "swap",
                "--hotkey",
                &hotkey,
                "--from",
                "1",
                "--to",
                "2",
                "--amount",
                "1",
                "--max-slippage",
                invalid
            ])
            .is_err()
        );
    }
    assert!(
        parse(&[
            "rtao", "root", "swap", "--hotkey", &hotkey, "--from", "4096", "--to", "0", "--amount",
            "all"
        ])
        .is_err()
    );
    for (origin, dest, amount) in [("1", "1", "all"), ("1", "2", "18446744073.709551616")] {
        let parsed = parse(&[
            "rtao", "root", "swap", "--hotkey", &hotkey, "--from", origin, "--to", dest,
            "--amount", amount, "--json",
        ])?;
        let (mut ctx, _) = context(&parsed)?;
        assert_eq!(
            parse_request(&mut ctx, &parsed)
                .err()
                .ok_or("invalid basket input")?
                .code,
            2
        );
    }
    let parsed = parse(&[
        "rtao", "rt", "register", "--hotkey", &hotkey, "--period", "16", "--yes",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let Request::Transaction(tx) = parse_request(&mut ctx, &parsed)? else {
        return Err("register transaction".into());
    };
    assert_eq!(tx.op, "root_register");
    assert_eq!(tx.period, Some(16));
    assert_eq!(tx.intent()?.to_json()["hotkey_ss58"], hotkey);
    let parsed = parse(&["rtao", "root", "list", "--json"])?;
    let (mut ctx, _) = context(&parsed)?;
    assert!(matches!(
        parse_request(&mut ctx, &parsed)?,
        Request::List {
            mine: false,
            owner: None,
            ..
        }
    ));
    Ok(())
}

#[test]
fn slippage_floor_uses_python_decimal_context_at_native_boundaries() -> TestResult {
    for (expected, percent, floor) in [
        (0, 1.0, 0),
        (101, 1.0, 99),
        (u64::MAX, 1.0, 18_262_276_632_972_456_098),
        (u64::MAX, 0.1, 18_428_297_329_635_842_063),
        (u64::MAX, 100.0, 0),
        (u64::MAX, 0.0, u64::MAX),
        (1, 5e-27, 1),
        (1, 6e-27, 0),
        (u64::MAX, 1e-100, u64::MAX),
        (7_000_000_003, 1.0, 6_930_000_002),
    ] {
        assert_eq!(
            root::minimum_out(expected, percent)?,
            floor,
            "amount={expected}, percentage={percent}"
        );
    }
    for percent in [f64::NAN, f64::INFINITY, -0.1, 100.1] {
        assert!(root::minimum_out(1, percent).is_err());
    }
    Ok(())
}

#[test]
fn interactive_explicit_position_owner_selects_its_local_signing_wallet() -> TestResult {
    let root = WalletRoot::new()?;
    root.add("A", OTHER)?;
    root.add("B", OWNER)?;
    let owner = OWNER.to_string();
    let hotkey = HOT.to_string();
    for argv in [
        vec!["rtao", "root", "claim", "--coldkey", &owner],
        vec![
            "rtao",
            "root",
            "move",
            "--from",
            &hotkey,
            "--coldkey",
            &owner,
        ],
    ] {
        let parsed = parse(&argv)?;
        let (mut ctx, _) = context(&parsed)?;
        ctx.globals.wallet_path = root.0.clone();
        ctx.globals.wallet_name = "A".into();
        ctx.globals.wallet_given = false;
        ctx.terminal = Arc::new(Mutex::new(Box::new(ScriptTerminal {
            answers: VecDeque::new(),
            messages: Arc::new(Mutex::new(Vec::new())),
        })));
        let request = parse_request(&mut ctx, &parsed)?;
        assert!(matches!(
            request,
            Request::Claim {
                owner: OWNER,
                hotkey: None
            } | Request::Move { owner: OWNER, .. }
        ));
        assert_eq!(ctx.globals.wallet_name, "B");
        assert!(ctx.globals.wallet_given);
    }
    Ok(())
}

struct PublicReviewKeys(AtomicU64);
impl rtao_signer::KeyView for PublicReviewKeys {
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
impl rtao_signer::DynKeySource for PublicReviewKeys {
    fn signer_for<'a>(
        &'a self,
        _: rtao_signer::SignerRole,
    ) -> rtao_signer::BoxFuture<'a, Result<Arc<dyn rtao_signer::Signer>, rtao_signer::SignerError>>
    {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async {
            Err(rtao_signer::SignerError::KeyUnavailable(
                rtao_signer::SignerRole::Coldkey,
            ))
        })
    }
}

#[tokio::test]
async fn allocation_actual_preview_route_keeps_fund_context_and_never_acquires_keys() -> TestResult
{
    let mut state = seed()?;
    state.seed_python(
        "System",
        "Account",
        &[json!(OWNER)],
        json!({"data":{"free":u64::MAX}}),
    )?;
    let (client, chain) = client(state).await?;
    let hotkey = HOT.to_string();
    let keys = PublicReviewKeys(AtomicU64::new(0));
    for machine in [false, true] {
        let mut args = vec![
            "rtao",
            "root",
            "allocate",
            "--hotkey",
            &hotkey,
            "--amount",
            "1",
            "--dry-run",
            "--no-mev-shield",
        ];
        if machine {
            args.push("--json");
        }
        let parsed = parse(&args)?;
        let (mut ctx, sink) = context(&parsed)?;
        let request = parse_request(&mut ctx, &parsed)?;
        let mut history = PromptHistory::default();
        let prepared = root::prepare_submission(&mut ctx, &client, &request, &mut history)
            .await?
            .ok_or("prepared root submission")?;
        assert!(
            sink.text(Stream::Stdout)?.is_empty(),
            "actual preparation must leave review rendering to shared submission"
        );
        let replay = history.replay_command(
            &args
                .iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>(),
        );
        let generic = prepared.request.intent()?.as_dyn().summary_dyn();
        assert!(
            generated::execute_tx_with_keys(
                &ctx,
                &client,
                &prepared.request,
                &keys,
                SubmissionOptions {
                    review: prepared.review.as_ref(),
                    replay: Some(&replay),
                    ..Default::default()
                }
            )
            .await?
            .is_none()
        );
        let expected = "allocate τ1.000000000 into Straße's fund at 2.0000 τ/β for ~0.5000 β";
        let stdout = sink.text(Stream::Stdout)?;
        if machine {
            let payload: Value = serde_json::from_str(&stdout)?;
            assert_eq!(payload["op"], "stake_into_basket");
            assert_eq!(payload["summary"], expected);
            assert_eq!(payload["args"]["hotkey_ss58"], json!(HOT));
            assert_eq!(payload["args"]["amount_tao"], "1");
            assert_eq!(payload["command"], replay);
            let effects = payload["effects"].as_array().ok_or("preview effects")?;
            assert!(effects.iter().any(|value| value == expected));
            assert!(
                effects
                    .iter()
                    .all(|value| value != &Value::String(generic.clone()))
            );
        } else {
            assert!(stdout.contains(&format!("dry run: {expected}")));
            assert!(!stdout.lines().any(|line| line == "Allocate"));
        }
        assert_eq!(keys.0.load(Ordering::SeqCst), 0);
        assert!(
            chain
                .requests()
                .iter()
                .all(|request| !request.method.starts_with("author_"))
        );
    }
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn allocation_propagates_unavailable_identity_when_the_fund_has_no_local_name() -> TestResult
{
    let mut state = seed()?;
    let entry = state
        .runtime
        .storage_entry("SubtensorModule", "Owner")
        .ok_or("owner map")?;
    let key = state
        .runtime
        .storage_key(entry, &[rtao_core::codec::Value::Str(HOT.to_string())])?;
    state.seed_encoded(key, Some(Vec::new()));
    let (client, chain) = client(state).await?;
    let hotkey = HOT.to_string();
    let parsed = parse(&[
        "rtao", "root", "allocate", "--hotkey", &hotkey, "--amount", "1", "--json",
    ])?;
    let (mut ctx, sink) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    let mut history = PromptHistory::default();
    assert!(
        root::prepare_submission(&mut ctx, &client, &request, &mut history)
            .await?
            .is_some()
    );

    ctx.books.addresses.clear();
    let error = root::prepare_submission(&mut ctx, &client, &request, &mut history)
        .await
        .err()
        .ok_or("failed identity lookup should refuse direct allocation")?;
    assert_eq!(error.code, 1);
    assert!(sink.text(Stream::Stdout)?.is_empty());
    assert!(
        chain
            .requests()
            .iter()
            .all(|request| !request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn allocation_retains_all_for_fee_and_existential_deposit_planning() -> TestResult {
    let (client, chain) = client(seed()?).await?;
    let hotkey = HOT.to_string();
    let parsed = parse(&[
        "rtao", "root", "allocate", "--hotkey", &hotkey, "--amount", " ALL ", "--all", "--json",
    ])?;
    let (mut ctx, sink) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    let tx = root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
        .await?
        .ok_or("allocation")?;
    assert_eq!(tx.op, "stake_into_basket");
    assert_eq!(tx.args["amount_tao"], "all");
    assert_eq!(tx.intent()?.to_json()["hotkey_ss58"], hotkey);
    assert!(sink.text(Stream::Stdout)?.is_empty());
    assert!(
        !chain
            .requests()
            .iter()
            .any(|request| request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn allocation_picker_keeps_selected_quote_without_an_individual_summary_rpc() -> TestResult {
    let mut state = seed()?;
    // Root baskets remains available, but decoding an individual summary is
    // deliberately unavailable. Python's selected-record path needs no such call.
    state.seed_runtime_encoded(
        "BetaBasketRuntimeApi_get_validator_basket_summary",
        HOT.0.to_vec(),
        vec![],
    );
    let (client, chain) = client(state).await?;
    let args = ["rtao", "root", "allocate", "--amount", "2", "--yes"];
    let parsed = parse(&args)?;
    let (mut ctx, sink) = context(&parsed)?;
    ctx.terminal = Arc::new(Mutex::new(Box::new(ScriptTerminal {
        answers: VecDeque::from(["1".into()]),
        messages: Arc::new(Mutex::new(Vec::new())),
    })));
    let request = parse_request(&mut ctx, &parsed)?;
    let mut history = PromptHistory::default();
    let tx = root::prepare_transaction(&mut ctx, &client, &request, &mut history)
        .await?
        .ok_or("picked allocation")?;
    assert_eq!(tx.op, "stake_into_basket");
    assert_eq!(tx.args["hotkey_ss58"], json!(HOT));
    assert_eq!(tx.args["amount_tao"], "2");
    assert_eq!(
        tx.intent()?.as_dyn().to_json_dyn()["hotkey_ss58"],
        json!(HOT)
    );
    assert_eq!(
        history.replay_command(&args.map(str::to_owned)),
        format!("rtao root allocate --amount 2 --yes --hotkey {HOT}")
    );
    let stdout = sink.text(Stream::Stdout)?;
    assert!(stdout.contains("Straße"));
    assert!(stdout.contains("2.0000 τ/β"));
    assert!(stdout.contains("~1.0000 β"));
    assert!(stdout.contains("entry slippage and swap fees"));
    assert!(
        chain
            .requests()
            .iter()
            .all(|request| request.method != "state_call"
                || request.params[0] != "BetaBasketRuntimeApi_get_validator_basket_summary")
    );
    // An explicit target requires its own fund summary before review.
    let before = chain.requests().len();
    let hotkey = HOT.to_string();
    let parsed = parse(&[
        "rtao", "root", "allocate", "--hotkey", &hotkey, "--amount", "2", "--yes",
    ])?;
    let (mut ctx, sink) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    let error =
        root::prepare_submission(&mut ctx, &client, &request, &mut PromptHistory::default())
            .await
            .err()
            .ok_or("failed summary should refuse direct allocation")?;
    assert_eq!(error.code, 1);
    assert!(sink.text(Stream::Stdout)?.is_empty());
    assert_eq!(
        chain
            .requests()
            .iter()
            .skip(before)
            .filter(|request| request.method == "state_call"
                && request.params[0] == "BetaBasketRuntimeApi_get_validator_basket_summary")
            .count(),
        1
    );
    assert!(
        chain
            .requests()
            .iter()
            .all(|request| !request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn terminal_fund_picker_pages_past_twenty_and_records_the_exact_hotkey() -> TestResult {
    let mut state = seed()?;
    let funds: Vec<_> = (0..21u8)
        .map(|index| {
            summary(
                AccountId([20 + index; 32]),
                u64::from(21 - index) * 1_000_000_000,
            )
        })
        .collect();
    state.seed_runtime(
        "BetaBasketRuntimeApi",
        "get_all_validator_baskets",
        json!(funds),
    )?;
    let (client, chain) = client(state).await?;
    let parsed = parse(&["rtao", "root", "allocate", "--amount", "all", "--yes"])?;
    let (mut ctx, _) = context(&parsed)?;
    ctx.books.addresses = (0..21u8)
        .map(|index| json!({"address":AccountId([20+index;32]),"name":format!("Fund {index}")}))
        .collect();
    let messages = Arc::new(Mutex::new(Vec::new()));
    ctx.terminal = Arc::new(Mutex::new(Box::new(ScriptTerminal {
        answers: VecDeque::from([String::new(), "21".into()]),
        messages: messages.clone(),
    })));
    let request = parse_request(&mut ctx, &parsed)?;
    let mut history = PromptHistory::default();
    let tx = root::prepare_transaction(&mut ctx, &client, &request, &mut history)
        .await?
        .ok_or("selected fund")?;
    let expected = AccountId([40; 32]).to_string();
    assert_eq!(tx.args["hotkey_ss58"], expected);
    assert_eq!(tx.args["amount_tao"], "all");
    let replay = history.replay_command(&[
        "rtao".into(),
        "root".into(),
        "allocate".into(),
        "--amount".into(),
        "all".into(),
    ]);
    assert!(replay.contains("--hotkey"));
    assert!(replay.contains(&expected));
    {
        let messages = messages.lock().map_err(|_| "prompt messages lock")?;
        assert!(
            messages
                .iter()
                .any(|message| message.contains("20 of 21 shown"))
        );
        let identity = format!(
            "21. {}… (Fund 20)",
            expected.chars().take(8).collect::<String>()
        );
        assert!(messages.iter().any(|message| message.starts_with(&identity)
            && message.contains("rate")
            && message.contains("NAV")));
        assert!(
            !messages
                .iter()
                .any(|message| message.starts_with("21. Fund 20"))
        );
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

#[tokio::test]
async fn root_picker_prefers_reserved_numbers_and_exact_hotkeys_over_labels() -> TestResult {
    let other = OTHER.to_string();
    for (answer, first_label, second_label, expected) in [
        (other.as_str(), other.as_str(), "destination", OTHER),
        ("2", "2", "destination", OTHER),
        ("duplicate", "duplicate", "duplicate", HOT),
        ("destination", "source", "destination", OTHER),
    ] {
        let (client, chain) = client(seed()?).await?;
        let argv = ["rtao", "root", "allocate", "--amount", "all", "--yes"];
        let parsed = parse(&argv)?;
        let (mut ctx, _) = context(&parsed)?;
        ctx.books.addresses = vec![
            json!({"address":HOT,"name":first_label}),
            json!({"address":OTHER,"name":second_label}),
        ];
        ctx.terminal = Arc::new(Mutex::new(Box::new(ScriptTerminal {
            answers: VecDeque::from([answer.to_owned()]),
            messages: Arc::new(Mutex::new(Vec::new())),
        })));
        let request = parse_request(&mut ctx, &parsed)?;
        let mut history = PromptHistory::default();
        let tx = root::prepare_transaction(&mut ctx, &client, &request, &mut history)
            .await?
            .ok_or("selected fund")?;
        assert_eq!(tx.op, "stake_into_basket");
        assert_eq!(tx.args["hotkey_ss58"], json!(expected));
        assert_eq!(
            tx.intent()?.as_dyn().to_json_dyn()["hotkey_ss58"],
            json!(expected)
        );
        assert_eq!(tx.args["amount_tao"], "all");
        assert_eq!(
            history.replay_command(&argv.map(str::to_owned)),
            format!("rtao root allocate --amount all --yes --hotkey {expected}"),
        );
        assert!(
            chain
                .requests()
                .iter()
                .all(|request| !request.method.starts_with("author_"))
        );
        client.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn root_move_selector_preserves_contact_and_nav_identity_order() -> TestResult {
    let owner = OWNER.to_string();
    let hotkey = HOT.to_string();
    for chain_names in [false, true] {
        let mut state = seed()?;
        state.seed_runtime(
            "BetaBasketRuntimeApi",
            "get_all_validator_baskets",
            json!([summary(HOT, 2_000_000_000), summary(OTHER, 3_000_000_000)]),
        )?;
        for (key, owner_key, name) in [(HOT, OWNER, "ALIAS"), (OTHER, OTHER, "alias")] {
            state.seed_python("SubtensorModule", "Owner", &[json!(key)], json!(owner_key))?;
            state.seed_python(
                "SubtensorModule",
                "IdentitiesV2",
                &[json!(owner_key)],
                json!({"name":name}),
            )?;
        }
        let (client, chain) = client(state).await?;
        let parsed = parse(&[
            "rtao",
            "root",
            "move",
            "--from",
            "alias",
            "--to",
            &hotkey,
            "--coldkey",
            &owner,
            "--json",
        ])?;
        let (mut ctx, _) = context(&parsed)?;
        let _owner_wallets = owner_wallets(&mut ctx)?;
        ctx.books.addresses = if chain_names {
            vec![]
        } else {
            vec![
                json!({"address":OTHER,"name":"alias"}),
                json!({"address":HOT,"name":"ALIAS"}),
            ]
        };
        let request = parse_request(&mut ctx, &parsed)?;
        let tx =
            root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
                .await?
                .ok_or("ordered selector")?;
        assert_eq!(tx.op, "move_stake");
        assert_eq!(tx.args["origin_hotkey_ss58"], json!(OTHER));
        assert_eq!(tx.args["dest_hotkey_ss58"], json!(HOT));
        assert_eq!(
            tx.intent()?.as_dyn().to_json_dyn()["origin_hotkey_ss58"],
            json!(OTHER)
        );
        assert_eq!(tx.args["amount_alpha"], "all");
        assert!(
            chain
                .requests()
                .iter()
                .all(|request| !request.method.starts_with("author_"))
        );
        client.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn move_picker_retains_selected_name_and_only_reloads_required_identities() -> TestResult {
    struct AfterPick {
        inner: ScriptTerminal,
        chain: FakeChain,
        fail: bool,
        boundary: Arc<Mutex<Option<usize>>>,
    }
    impl Terminal for AfterPick {
        fn stdin_is_tty(&self) -> bool {
            self.inner.stdin_is_tty()
        }
        fn stderr_is_tty(&self) -> bool {
            self.inner.stderr_is_tty()
        }
        fn read_line(&mut self, label: &str) -> Result<String, PromptError> {
            let answer = self.inner.read_line(label)?;
            *self.boundary.lock().map_err(|_| PromptError::Io)? = Some(self.chain.requests().len());
            self.chain
                .mutate_state(|state| {
                    if self.fail {
                        for method in [
                            "state_getStorage",
                            "state_getStorageAt",
                            "state_queryStorageAt",
                        ] {
                            state.set_handler(method, |_, _| {
                                rtao_testkit::Reply::error(
                                    -32602,
                                    "fixture identity unavailable after pick",
                                    None,
                                )
                            });
                        }
                        Ok(())
                    } else {
                        state.seed_python(
                            "SubtensorModule",
                            "IdentitiesV2",
                            &[json!(OTHER)],
                            json!({"name":"Changed Destination"}),
                        )
                    }
                })
                .map_err(|_| PromptError::Io)?;
            Ok(answer)
        }
        fn read_secret(&mut self, label: &str) -> Result<rtao_wallet::SecretString, PromptError> {
            self.inner.read_secret(label)
        }
        fn message(&mut self, message: &str) -> Result<(), PromptError> {
            self.inner.message(message)
        }
    }
    const EXTRA: AccountId = AccountId([10; 32]);
    let owner = OWNER.to_string();
    let hotkey = HOT.to_string();
    let destination = OTHER.to_string();
    // A local source needs no further identity read once the destination was
    // selected. Without that source name, Python still requires a lookup.
    for local_source in [true, false] {
        for fail_after_pick in [true, false] {
            let mut state = seed()?;
            // Keep two eligible destinations so the real picker asks for an
            // answer instead of automatically selecting its only candidate.
            state.seed_runtime(
                "BetaBasketRuntimeApi",
                "get_all_validator_baskets",
                json!([
                    summary(HOT, 2_000_000_000),
                    summary(OTHER, 7),
                    summary(EXTRA, 1)
                ]),
            )?;
            for (key, owner_key, name) in [
                (HOT, OWNER, "Chain Source"),
                (OTHER, OTHER, "Picked Destination"),
            ] {
                state.seed_python("SubtensorModule", "Owner", &[json!(key)], json!(owner_key))?;
                state.seed_python(
                    "SubtensorModule",
                    "IdentitiesV2",
                    &[json!(owner_key)],
                    json!({"name":name}),
                )?;
            }
            let (client, chain) = client(state).await?;
            let args = [
                "rtao",
                "root",
                "move",
                "--from",
                &hotkey,
                "--coldkey",
                &owner,
                "--yes",
            ];
            let parsed = parse(&args)?;
            let (mut ctx, _) = context(&parsed)?;
            let _owner_wallets = owner_wallets(&mut ctx)?;
            ctx.books.addresses = vec![json!({"address":EXTRA,"name":"Extra Fund"})];
            if local_source {
                ctx.books
                    .addresses
                    .push(json!({"address":HOT,"name":"Local Source"}));
            }
            let boundary = Arc::new(Mutex::new(None));
            ctx.terminal = Arc::new(Mutex::new(Box::new(AfterPick {
                inner: ScriptTerminal {
                    answers: VecDeque::from(["1".into()]),
                    messages: Arc::new(Mutex::new(Vec::new())),
                },
                chain: chain.clone(),
                fail: fail_after_pick,
                boundary: boundary.clone(),
            })));
            let request = parse_request(&mut ctx, &parsed)?;
            let mut history = PromptHistory::default();
            let result = root::prepare_submission(&mut ctx, &client, &request, &mut history).await;
            let boundary = boundary
                .lock()
                .map_err(|_| "picker boundary")?
                .ok_or("picker answer")?;
            let requests = chain.requests();
            let later_storage = requests
                .iter()
                .skip(boundary)
                .filter(|request| {
                    matches!(
                        request.method.as_str(),
                        "state_getStorage" | "state_getStorageAt" | "state_queryStorageAt"
                    )
                })
                .count();
            if local_source {
                assert_eq!(
                    later_storage, 0,
                    "selected/local names require no second identity read"
                );
            } else {
                assert!(
                    later_storage > 0,
                    "an unnamed source still requires an identity read"
                );
            }
            if !local_source && fail_after_pick {
                let error = result.err().ok_or("required source identity failure")?;
                assert!(
                    error
                        .message
                        .contains("fixture identity unavailable after pick")
                );
            } else {
                let prepared = result?.ok_or("prepared picked move")?;
                let expected = json!({"origin_hotkey_ss58":HOT,"origin_netuid":0,"dest_hotkey_ss58":OTHER,"dest_netuid":0,"amount_alpha":"all","claim":true});
                assert_eq!(prepared.request.op, "move_stake");
                assert_eq!(
                    prepared.request.args,
                    expected.as_object().ok_or("move arguments")?.clone()
                );
                let intent = prepared.request.intent()?.as_dyn().to_json_dyn();
                for (field, value) in expected.as_object().ok_or("move fields")? {
                    assert_eq!(&intent[field], value);
                }
                assert_eq!(
                    history.replay_command(&args.map(str::to_owned)),
                    format!("rtao root move --from {HOT} --coldkey {OWNER} --yes --to {OTHER}")
                );
                let review = prepared.review.ok_or("bound move review")?;
                let source_name = if local_source {
                    "Local Source"
                } else {
                    "Chain Source"
                };
                assert!(
                    review
                        .summary
                        .contains(&format!("from {source_name} to Picked Destination on root"))
                );
                assert!(!review.summary.contains("Changed Destination"));
                assert_eq!(review.sections.len(), 1);
                assert_eq!(review.sections[0].title, "Move");
                let to = review.sections[0]
                    .rows
                    .iter()
                    .find(|(key, _)| key == "to")
                    .ok_or("destination review row")?;
                assert_eq!(to.1, json!(format!("Picked Destination ({OTHER})")));
            }
            assert!(
                requests
                    .iter()
                    .all(|request| !request.method.starts_with("author_"))
            );
            assert!(chain.mutate_state(|state| state.submissions.is_empty()));
            client.close().await;
        }
    }
    // An explicit nonlocal destination has no selected label to reuse. It
    // must resolve the current identity, preserving the existing direct path.
    let mut state = seed()?;
    state.seed_python("SubtensorModule", "Owner", &[json!(OTHER)], json!(OTHER))?;
    state.seed_python(
        "SubtensorModule",
        "IdentitiesV2",
        &[json!(OTHER)],
        json!({"name":"Current Destination"}),
    )?;
    let (client, chain) = client(state).await?;
    let parsed = parse(&[
        "rtao",
        "root",
        "move",
        "--from",
        &hotkey,
        "--to",
        &destination,
        "--coldkey",
        &owner,
        "--yes",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let _owner_wallets = owner_wallets(&mut ctx)?;
    ctx.books.addresses = vec![json!({"address":HOT,"name":"Local Source"})];
    let request = parse_request(&mut ctx, &parsed)?;
    let prepared =
        root::prepare_submission(&mut ctx, &client, &request, &mut PromptHistory::default())
            .await?
            .ok_or("explicit move")?;
    assert!(
        prepared
            .review
            .ok_or("explicit move review")?
            .summary
            .contains("from Local Source to Current Destination on root")
    );
    assert_eq!(prepared.request.args["dest_hotkey_ss58"], json!(OTHER));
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
async fn root_local_names_follow_natural_wallet_and_hotkey_order_before_contacts() -> TestResult {
    let wallets = WalletRoot::new()?;
    wallets.add("wallet10", OTHER)?;
    wallets.add("wallet2", OWNER)?;
    // Creation order deliberately opposes the expected natural wallet/hotkey order.
    wallets.add_hotkey("wallet10", "alias", HOT)?;
    wallets.add_hotkey("wallet2", "ALIAS", OTHER)?;
    wallets.add_hotkey("wallet2", "hot10", HOT)?;
    wallets.add_hotkey("wallet2", "hot2", HOT)?;
    let owner = OWNER.to_string();
    let hotkey = HOT.to_string();
    {
        let (client, chain) = client(seed()?).await?;
        let parsed = parse(&[
            "rtao",
            "root",
            "move",
            "--from",
            "alias",
            "--to",
            &hotkey,
            "--coldkey",
            &owner,
            "--json",
        ])?;
        let (mut ctx, _) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.0.clone();
        ctx.books.addresses = vec![json!({"address":HOT,"name":"contact must not replace hot2"})];
        let request = parse_request(&mut ctx, &parsed)?;
        let tx =
            root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
                .await?
                .ok_or("local ordered selector")?;
        assert_eq!(tx.op, "move_stake");
        assert_eq!(tx.args["origin_hotkey_ss58"], json!(OTHER));
        assert_eq!(tx.args["dest_hotkey_ss58"], json!(HOT));
        assert_eq!(
            ctx.output.address_names()?.get(&hotkey).map(String::as_str),
            Some("hot2")
        );
        assert_eq!(
            ctx.output
                .address_names()?
                .get(&OTHER.to_string())
                .map(String::as_str),
            Some("ALIAS")
        );
        assert!(
            chain
                .requests()
                .iter()
                .all(|request| !request.method.starts_with("author_"))
        );
        client.close().await;
    }
    // Python's natural key treats wallet2 and wallet02 as equal. Whichever
    // wallet the directory enumerates first must stay a complete group; its
    // hot9 label wins over the second wallet's otherwise earlier hot1 label.
    let tied_wallets = WalletRoot::new()?;
    tied_wallets.add("wallet2", OWNER)?;
    tied_wallets.add("wallet02", OTHER)?;
    let order = fs::read_dir(&tied_wallets.0)?
        .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(order.len(), 2);
    tied_wallets.add_hotkey(&order[0], "hot9", HOT)?;
    tied_wallets.add_hotkey(&order[1], "hot1", HOT)?;
    let (client, chain) = client(seed()?).await?;
    let parsed = parse(&[
        "rtao",
        "root",
        "move",
        "--from",
        &OTHER.to_string(),
        "--to",
        &hotkey,
        "--coldkey",
        &owner,
        "--json",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    ctx.globals.wallet_path = tied_wallets.0.clone();
    ctx.books.addresses.clear();
    let request = parse_request(&mut ctx, &parsed)?;
    root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
        .await?
        .ok_or("natural-equal wallet groups")?;
    assert_eq!(
        ctx.output.address_names()?.get(&hotkey).map(String::as_str),
        Some("hot9")
    );
    assert!(
        chain
            .requests()
            .iter()
            .all(|request| !request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn generated_root_claim_preserves_natural_equal_wallet_groups_and_first_alias_target()
-> TestResult {
    let wallets = WalletRoot::new()?;
    wallets.add("wallet2", OWNER)?;
    wallets.add("wallet02", OWNER)?;
    let order = fs::read_dir(&wallets.0)?
        .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(order.len(), 2);
    // The naturally equal directories stay complete groups in Python. The
    // directory-first label must win for this account, even though hot1 sorts
    // before hot9 when flattened. A second held validator shares hot9, making
    // a changed display label select a different actual generated intent.
    wallets.add_hotkey(&order[0], "hot9", HOT)?;
    wallets.add_hotkey(&order[1], "hot1", HOT)?;
    let mut state = seed()?;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_info_for_coldkey",
        json!([
            {"hotkey":HOT,"coldkey":OWNER,"netuid":0,"stake":3_000_000,"is_registered":true},
            {"hotkey":OTHER,"coldkey":OWNER,"netuid":0,"stake":2_000_000,"is_registered":true}
        ]),
    )?;
    state.seed_runtime(
        "BetaBasketRuntimeApi",
        "get_root_basket_positions",
        json!([]),
    )?;
    let (client, chain) = client(state).await?;
    let other = OTHER.to_string();
    for (answer, expected) in [("hot9", HOT), ("2", OTHER), (other.as_str(), OTHER)] {
        let argv = vec![
            "rtao",
            "tx",
            "claim-root-with-hotkey",
            "--wallet",
            order[0].as_str(),
        ];
        let parsed = application::command_tree([generated::tx_command()?])
            .try_get_matches_from(argv.clone())?;
        let leaf = parsed
            .subcommand()
            .ok_or("generated tx group")?
            .1
            .subcommand()
            .ok_or("generated root claim")?
            .1;
        let config = serde_json::Map::from_iter([("wallet_path".into(), json!(wallets.0))]);
        let mut globals = Globals::resolve(
            &parsed,
            &config,
            Path::new("/isolated/generated-root-claim-no-user-home"),
            |_| None,
        )?;
        globals.apply_with_env(
            leaf,
            &generated::intent_reserved("claim_root_with_hotkey")?,
            |_| None,
        )?;
        let messages = Arc::new(Mutex::new(Vec::new()));
        let mut ctx = AppContext::new(
            globals,
            config,
            Books::default(),
            Arc::new(Mutex::new(Box::new(ScriptTerminal {
                answers: VecDeque::from([answer.to_owned()]),
                messages: messages.clone(),
            }))),
        );
        ctx.output = Output::new(OutputOptions::default(), Arc::new(MemorySink::default()));
        ctx.passwords.native_provider = None;
        ctx.books.addresses = vec![json!({"address":OTHER,"name":"hot9"})];
        let mut history = PromptHistory::default();
        let request = generated::TxRequest::from_matches_with_client(
            &mut ctx,
            &client,
            "claim_root_with_hotkey",
            leaf,
            &mut history,
        )
        .await?;
        assert_eq!(request.op, "claim_root_with_hotkey");
        assert_eq!(request.args["hotkey_ss58"], json!(expected));
        assert_eq!(
            request.intent()?.as_dyn().to_json_dyn()["hotkey_ss58"],
            json!(expected)
        );
        assert_eq!(
            history.replay_command(
                &argv
                    .iter()
                    .map(|word| (*word).to_owned())
                    .collect::<Vec<_>>()
            ),
            format!("{} --hotkey {expected}", argv.join(" "))
        );
        {
            let messages = messages
                .lock()
                .map_err(|_| "generated root claim messages")?;
            assert!(
                messages
                    .iter()
                    .any(|line| line.starts_with("  1  hot9  total "))
            );
            assert!(
                messages
                    .iter()
                    .any(|line| line.starts_with("  2  hot9  total "))
            );
            assert!(!messages.iter().any(|line| line.contains("hot1")));
            assert!(
                !messages
                    .iter()
                    .any(|line| line == "enter a list number or hotkey")
            );
        }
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
async fn root_pickers_count_alias_prefix_keys_and_reprompt_before_recording() -> TestResult {
    let hotkey = HOT.to_string();
    let other = OTHER.to_string();
    let length = (1..hotkey.len() - 1)
        .find(|length| !other.starts_with(&hotkey[..*length]))
        .ok_or("distinct address prefix")?;
    let prefix = &hotkey[..length];
    let alias = &hotkey[..length + 1];
    let owner = OWNER.to_string();
    for position_picker in [false, true] {
        for exact_alias in [false, true] {
            let mut state = seed()?;
            state.seed_runtime(
                "BetaBasketRuntimeApi",
                "get_root_basket_positions",
                json!([[HOT, 2, 123456789], [OTHER, 3, 2_000_000]]),
            )?;
            let (client, chain) = client(state).await?;
            let argv = if position_picker {
                vec!["rtao", "root", "claim", "--coldkey", &owner, "--yes"]
            } else {
                vec!["rtao", "root", "allocate", "--amount", "all", "--yes"]
            };
            let parsed = parse(&argv)?;
            let (mut ctx, _) = context(&parsed)?;
            let _owner_wallets = owner_wallets(&mut ctx)?;
            ctx.books.addresses = vec![
                json!({"address":HOT,"name":alias}),
                json!({"address":OTHER,"name":"Destination"}),
            ];
            let messages = Arc::new(Mutex::new(Vec::new()));
            let answers = if exact_alias {
                VecDeque::from([alias.to_owned()])
            } else {
                VecDeque::from([prefix.to_owned(), "2".into()])
            };
            ctx.terminal = Arc::new(Mutex::new(Box::new(ScriptTerminal {
                answers,
                messages: messages.clone(),
            })));
            let request = parse_request(&mut ctx, &parsed)?;
            let mut history = PromptHistory::default();
            let tx = root::prepare_transaction(&mut ctx, &client, &request, &mut history)
                .await?
                .ok_or("prefix picker")?;
            let expected = if exact_alias { HOT } else { OTHER };
            assert_eq!(
                tx.op,
                if position_picker {
                    "claim_root_with_hotkey"
                } else {
                    "stake_into_basket"
                }
            );
            assert_eq!(tx.args["hotkey_ss58"], json!(expected));
            assert_eq!(
                tx.intent()?.as_dyn().to_json_dyn()["hotkey_ss58"],
                json!(expected)
            );
            assert_eq!(
                history
                    .replay_command(&argv.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>()),
                format!("{} --hotkey {expected}", argv.join(" "))
            );
            {
                let messages = messages.lock().map_err(|_| "prefix messages")?;
                assert_eq!(
                    messages
                        .iter()
                        .filter(|line| *line == "enter a list number, name, or hotkey")
                        .count(),
                    usize::from(!exact_alias)
                );
                if position_picker {
                    assert!(
                        messages
                            .iter()
                            .any(|line| line.starts_with(&format!("1. {alias}  total ")))
                    );
                    assert!(!messages.iter().any(|line| line.starts_with(&format!(
                        "1. {}… (",
                        hotkey.chars().take(8).collect::<String>()
                    ))));
                }
            }
            assert!(
                chain
                    .requests()
                    .iter()
                    .all(|request| !request.method.starts_with("author_"))
            );
            client.close().await;
        }
    }
    Ok(())
}

#[tokio::test]
async fn root_detail_holdings_use_the_chain_unit_after_amounts_and_keep_machine_shape() -> TestResult
{
    let mut state = seed()?;
    state.seed_python("SubtensorModule", "TokenSymbol", &[json!(4)], json!("ש"))?;
    let mut record = summary(HOT, 2_000_000_000);
    record["holdings"] = json!([
        {"netuid":0,"alpha":1_000_000_000,"spot_tao":1_000_000_000,"realizable_tao":1_000_000_000},
        {"netuid":4,"alpha":500_000_000,"spot_tao":1_000_000_000,"realizable_tao":1_000_000_000}
    ]);
    state.seed_runtime(
        "BetaBasketRuntimeApi",
        "get_validator_basket_summary",
        record,
    )?;
    let (client, chain) = client(state).await?;
    let owner = OWNER.to_string();
    let hotkey = HOT.to_string();
    for machine in [false, true] {
        let mut args = vec!["rtao", "root", "list", &hotkey, "--coldkey", &owner];
        if machine {
            args.push("--json");
        }
        let parsed = parse(&args)?;
        let (mut ctx, sink) = context(&parsed)?;
        let _owner_wallets = owner_wallets(&mut ctx)?;
        ctx.output
            .update_subnet_names([(4, "Targon\u{202e}".into())])?;
        ctx.output.update_token_symbols([(4, "γ".into())])?;
        let request = parse_request(&mut ctx, &parsed)?;
        root::execute(
            &mut ctx,
            &client,
            &request,
            SubmissionOptions::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await?;
        let stdout = sink.text(Stream::Stdout)?;
        if machine {
            let json: Value = serde_json::from_str(&stdout)?;
            assert_eq!(json["holdings"][0]["netuid"], 0);
            assert_eq!(json["holdings"][1]["netuid"], 4);
            assert_eq!(json["holdings"][1]["alpha"], "0.500000000ש");
            assert_eq!(
                json["holdings"].as_array().ok_or("holding records")?.len(),
                2
            );
            assert!(json["holdings"][1].get("name").is_none());
            assert!(!stdout.contains("Targon"));
            assert!(sink.text(Stream::Stderr)?.is_empty());
        } else {
            assert!(stdout.contains("0 (root)"));
            assert!(stdout.contains("realizable (τ)"));
            let subnet = stdout
                .lines()
                .find(|line| line.contains(r"4 (Targon\u{202e})"))
                .ok_or("subnet row")?;
            let amount = subnet.find("0.500000000").ok_or("holding")?;
            let last_quote = subnet.rfind("τ1.000000000").ok_or("TAO quote")?;
            let unit = subnet.find("\u{2068}ש\u{2069}").ok_or("isolated symbol")?;
            assert!(amount < last_quote && last_quote < unit, "{subnet}");
            assert!(!subnet.contains('γ'), "{subnet}");
            assert!(!subnet.contains('\u{202e}'), "{subnet}");
        }
    }
    assert!(
        chain
            .requests()
            .iter()
            .all(|request| !request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn root_detail_canonical_hint_survives_quiet_but_stays_off_json_and_exact_address()
-> TestResult {
    let (client, chain) = client(seed()?).await?;
    let owner = OWNER.to_string();
    let hotkey = HOT.to_string();
    for (selector, quiet, machine, hint) in [
        ("12", false, false, true),
        ("12", true, false, true),
        ("STRASSE", true, false, true),
        (hotkey.as_str(), true, false, false),
        ("12", true, true, false),
    ] {
        let mut args = vec!["rtao", "root", "list", selector, "--coldkey", &owner];
        if quiet {
            args.push("--quiet");
        }
        if machine {
            args.push("--json");
        }
        let parsed = parse(&args)?;
        let (mut ctx, sink) = context(&parsed)?;
        let request = parse_request(&mut ctx, &parsed)?;
        root::execute(
            &mut ctx,
            &client,
            &request,
            SubmissionOptions::default(),
            None,
            &mut PromptHistory::default(),
        )
        .await?;
        let stderr = sink.text(Stream::Stderr)?;
        let expected = format!("hint: rtao root list {hotkey}");
        assert_eq!(
            stderr.lines().filter(|line| *line == expected).count(),
            usize::from(hint)
        );
        assert!(!sink.text(Stream::Stdout)?.contains("hint:"));
        if quiet {
            assert_eq!(
                stderr,
                if hint {
                    format!("{expected}\n")
                } else {
                    String::new()
                }
            );
        }
        if machine {
            let _: Value = serde_json::from_str(&sink.text(Stream::Stdout)?)?;
        }
    }
    assert!(
        chain
            .requests()
            .iter()
            .all(|request| !request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn claim_checks_accrued_yield_and_move_claims_then_moves_all_root_stake() -> TestResult {
    let (client, chain) = client(seed()?).await?;
    let owner = OWNER.to_string();
    let hotkey = HOT.to_string();
    let parsed = parse(&[
        "rtao",
        "root",
        "claim",
        "--hotkey",
        &hotkey,
        "--coldkey",
        &owner,
        "--json",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let _owner_wallets = owner_wallets(&mut ctx)?;
    let request = parse_request(&mut ctx, &parsed)?;
    let tx = root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
        .await?
        .ok_or("claim")?;
    assert_eq!(tx.op, "claim_root_with_hotkey");
    assert_eq!(tx.args.len(), 1);
    assert_eq!(tx.args["hotkey_ss58"], hotkey);
    // Name folding matches Python's casefold (ß -> ss), and the destination is
    // independently resolved rather than accidentally reusing the source.
    let parsed = parse(&[
        "rtao",
        "root",
        "move",
        "--from",
        "STRASSE",
        "--to",
        "destination",
        "--coldkey",
        &owner,
        "--json",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let _owner_wallets = owner_wallets(&mut ctx)?;
    let request = parse_request(&mut ctx, &parsed)?;
    let tx = root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
        .await?
        .ok_or("move")?;
    assert_eq!(tx.op, "move_stake");
    assert_eq!(tx.args,json!({"origin_hotkey_ss58":HOT,"origin_netuid":0,"dest_hotkey_ss58":OTHER,"dest_netuid":0,"amount_alpha":"all","claim":true}).as_object().ok_or("move object")?.clone());
    // A separate on-chain name remains a valid selector even when the local
    // display alias for this hotkey is different.
    chain.mutate_state(|state| {
        state.seed_python("SubtensorModule", "Owner", &[json!(HOT)], json!(OWNER))
    })?;
    chain.mutate_state(|state| {
        state.seed_python("SubtensorModule", "Owner", &[json!(OTHER)], json!(OTHER))
    })?;
    chain.mutate_state(|state| {
        state.seed_python(
            "SubtensorModule",
            "IdentitiesV2",
            &[json!(OWNER)],
            json!({"name":"Chain Alias"}),
        )
    })?;
    chain.mutate_state(|state| {
        state.seed_python(
            "SubtensorModule",
            "IdentitiesV2",
            &[json!(OTHER)],
            json!({"name":"Another Validator"}),
        )
    })?;
    let parsed = parse(&[
        "rtao",
        "root",
        "move",
        "--from",
        "CHAIN ALIAS",
        "--to",
        "destination",
        "--coldkey",
        &owner,
        "--json",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let _owner_wallets = owner_wallets(&mut ctx)?;
    let request = parse_request(&mut ctx, &parsed)?;
    let chain_named =
        root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
            .await?
            .ok_or("chain selector")?;
    assert_eq!(chain_named.args["origin_hotkey_ss58"], json!(HOT));
    assert_eq!(chain_named.args["dest_hotkey_ss58"], json!(OTHER));
    assert!(
        !chain
            .requests()
            .iter()
            .any(|request| request.method.starts_with("author_"))
    );
    chain.mutate_state(|state| {
        state.seed_runtime(
            "BetaBasketRuntimeApi",
            "get_root_basket_positions",
            json!([]),
        )
    })?;
    let parsed = parse(&[
        "rtao",
        "root",
        "claim",
        "--hotkey",
        &hotkey,
        "--coldkey",
        &owner,
        "--json",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let _owner_wallets = owner_wallets(&mut ctx)?;
    let request = parse_request(&mut ctx, &parsed)?;
    let error =
        root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
            .await
            .err()
            .ok_or("no accrued yield")?;
    assert_eq!(error.code, 1);
    assert!(error.message.contains("no accrued yield"));
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn swap_confirms_signing_wallet_before_binding_local_hotkey_names() -> TestResult {
    let wallets = WalletRoot::new()?;
    wallets.add("A", OWNER)?;
    wallets.add("B", OTHER)?;
    wallets.add_hotkey("A", "hk", HOT)?;
    wallets.add_hotkey("B", "hk", OTHER)?;
    let hotkey = HOT.to_string();
    let (client, chain) = client(seed()?).await?;
    for (target, answers, flags, expected, signing_wallet) in [
        (Some("hk"), vec!["B"], vec![], OTHER, "B"),
        (Some(hotkey.as_str()), vec!["B"], vec![], HOT, "B"),
        (None, vec!["B", "hk"], vec![], OTHER, "B"),
        (Some("hk"), vec![], vec!["--yes"], HOT, "A"),
        (Some("hk"), vec![], vec!["--json"], HOT, "A"),
        (Some("hk"), vec![], vec!["--wallet", "B"], OTHER, "B"),
    ] {
        let mut argv = vec![
            "rtao", "root", "swap", "--from", "1", "--to", "2", "--amount", "1",
        ];
        if let Some(target) = target {
            argv.extend(["--hotkey", target]);
        }
        argv.extend(flags);
        let parsed = parse(&argv)?;
        let (mut ctx, _) = context(&parsed)?;
        ctx.globals.wallet_path = wallets.0.clone();
        if !ctx.globals.wallet_given {
            ctx.globals.wallet_name = "A".into();
        }
        ctx.globals.hotkey_name = "hk".into();
        ctx.globals.hotkey_given = false;
        let prompted = !answers.is_empty();
        ctx.terminal = Arc::new(Mutex::new(Box::new(ScriptTerminal {
            answers: answers.into_iter().map(str::to_owned).collect(),
            messages: Arc::new(Mutex::new(Vec::new())),
        })));
        let mut history = PromptHistory::default();
        let start = chain.requests().len();
        let request = Request::from_matches(
            &mut ctx,
            parsed.subcommand().ok_or("root group")?.1,
            &mut history,
        )?;
        let Request::Swap {
            hotkey: selected, ..
        } = &request
        else {
            return Err("swap request".into());
        };
        assert_eq!(*selected, expected);
        assert_eq!(ctx.globals.wallet_name, signing_wallet);
        assert!(ctx.globals.wallet_given);
        assert_eq!(chain.requests().len(), start);
        let tx = root::prepare_transaction(&mut ctx, &client, &request, &mut history)
            .await?
            .ok_or("wallet-bound swap")?;
        assert_eq!(tx.op, "swap_basket");
        assert_eq!(tx.args["hotkey_ss58"], json!(expected));
        let intent = tx.intent()?.to_json();
        assert_eq!(intent["hotkey_ss58"], json!(expected));
        assert_eq!(intent["origin_netuid"], 1);
        assert_eq!(intent["dest_netuid"], 2);
        assert_eq!(intent["amount"], "1");
        assert_eq!(intent["min_amount_out"], "6.930000002");
        let holding_calls: Vec<_> = chain
            .requests()
            .into_iter()
            .skip(start)
            .filter(|request| {
                request.method == "state_call"
                    && request.params[0] == "BetaBasketRuntimeApi_get_validator_basket"
            })
            .collect();
        assert_eq!(holding_calls.len(), 1);
        assert_eq!(
            holding_calls[0].params[1],
            format!("0x{}", hex::encode(expected.0))
        );
        if prompted {
            let replay = history
                .replay_command(&argv.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>());
            assert!(replay.contains("--wallet B"));
        }
    }
    assert!(
        chain
            .requests()
            .iter()
            .all(|request| !request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

// pyt: unit/test_cli.py::test_root_trade_aborts_when_its_quote_is_interrupted
#[tokio::test]
async fn interrupted_quote_cannot_produce_a_reviewable_root_trade() -> TestResult {
    use rtao_cli::prompt::TerminalCancel;
    for (operation, method) in [
        (
            "allocate",
            "BetaBasketRuntimeApi_get_validator_basket_summary",
        ),
        ("swap", "SwapRuntimeApi_sim_swap_alpha_for_tao"),
        ("swap", "SwapRuntimeApi_sim_swap_tao_for_alpha"),
    ] {
        let (client, chain) = client(seed()?).await?;
        let hotkey = HOT.to_string();
        let mut argv = vec![
            "rtao", "--yes", "root", operation, "--hotkey", &hotkey, "--amount", "1",
        ];
        if operation == "swap" {
            argv.extend(["--from", "1", "--to", "2"]);
        }
        let parsed = parse(&argv)?;
        let (mut ctx, _) = context(&parsed)?;
        let request = parse_request(&mut ctx, &parsed)?;
        let cancel = TerminalCancel::default();
        let mut ctx = ctx.with_interruption(cancel.clone());
        let signal = cancel.clone();
        chain
            .state()
            .lock()
            .map_err(|_| "state")?
            .set_handler("state_call", move |state, rpc| {
                // The RPC can complete successfully just as the user interrupts.
                let response = state.dispatch(rpc);
                if rpc.params[0] == method {
                    signal.cancel();
                }
                response
            });
        let result =
            root::prepare_submission(&mut ctx, &client, &request, &mut PromptHistory::default())
                .await;
        assert!(cancel.is_cancelled(), "missing quote {method}");
        let err = result.err().ok_or("interrupted quote returned a trade")?;
        assert_eq!(err.code, 130, "{method}: {}", err.message);
        let calls = chain.requests();
        assert!(!calls.iter().any(|r| r.method.starts_with("author_")));
        if method == "SwapRuntimeApi_sim_swap_alpha_for_tao" {
            assert!(
                !calls
                    .iter()
                    .any(|r| r.params[0] == "SwapRuntimeApi_sim_swap_tao_for_alpha")
            );
        }
        client.close().await;
    }
    Ok(())
}

// pyt: unit/test_cli.py::test_root_swap_aborts_on_a_zero_quote
#[tokio::test]
async fn swap_quotes_both_legs_sets_destination_floor_and_keeps_all_sentinel() -> TestResult {
    let (client, chain) = client(seed()?).await?;
    let hotkey = HOT.to_string();
    let parsed = parse(&[
        "rtao", "root", "swap", "--hotkey", &hotkey, "--from", "1", "--to", "2", "--amount", "all",
        "--json",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    let start = chain.requests().len();
    let tx = root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
        .await?
        .ok_or("swap")?;
    assert_eq!(tx.op, "swap_basket");
    assert_eq!(tx.args["amount"], "all");
    assert_eq!(tx.args["min_amount_out"], "6.930000002");
    assert_eq!(tx.intent()?.to_json()["dest_netuid"], 2);
    let calls: Vec<_> = chain
        .requests()
        .into_iter()
        .skip(start)
        .filter(|request| request.method == "state_call")
        .filter_map(|request| {
            request
                .params
                .get(0)
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    assert!(
        calls
            .iter()
            .any(|method| method == "SwapRuntimeApi_sim_swap_alpha_for_tao")
    );
    assert!(
        calls
            .iter()
            .any(|method| method == "SwapRuntimeApi_sim_swap_tao_for_alpha")
    );
    let swap_calls: Vec<_> = chain
        .requests()
        .into_iter()
        .skip(start)
        .filter(|request| request.method == "state_call")
        .filter(|request| {
            request.params[0] == "SwapRuntimeApi_sim_swap_tao_for_alpha"
                || request.params[0] == "SwapRuntimeApi_sim_swap_alpha_for_tao"
        })
        .collect();
    // Independently constructed SCALE parameter bytes prove the all holding
    // supplied the sell amount, and the sell quote's TAO supplied the buy leg.
    let sell_input = [
        1u16.to_le_bytes().as_slice(),
        1_000_000_000u64.to_le_bytes().as_slice(),
    ]
    .concat();
    let buy_input = [
        2u16.to_le_bytes().as_slice(),
        4_000_000_000u64.to_le_bytes().as_slice(),
    ]
    .concat();
    assert_eq!(swap_calls.len(), 2);
    assert_eq!(
        swap_calls[0].params[1],
        format!("0x{}", hex::encode(&sell_input))
    );
    assert_eq!(
        swap_calls[1].params[1],
        format!("0x{}", hex::encode(&buy_input))
    );
    chain.mutate_state(|state| {
        state.seed_runtime_encoded("SwapRuntimeApi_sim_swap_alpha_for_tao", sell_input, vec![])
    });
    let failed_quote =
        root::prepare_submission(&mut ctx, &client, &request, &mut PromptHistory::default())
            .await
            .err()
            .ok_or("failed quote should refuse submission")?;
    assert_eq!(failed_quote.code, 1);
    assert!(!failed_quote.message.contains("no quote for this swap"));
    // Root cash legs are TAO 1:1 and must bypass their AMM simulation.
    for (origin, dest, amount, expected_floor, expected_method, absent_method) in [
        (
            "0",
            "2",
            "1",
            "6.930000002",
            "SwapRuntimeApi_sim_swap_tao_for_alpha",
            "SwapRuntimeApi_sim_swap_alpha_for_tao",
        ),
        (
            "1",
            "0",
            "2",
            "3.96",
            "SwapRuntimeApi_sim_swap_alpha_for_tao",
            "SwapRuntimeApi_sim_swap_tao_for_alpha",
        ),
    ] {
        let parsed = parse(&[
            "rtao", "root", "swap", "--hotkey", &hotkey, "--from", origin, "--to", dest,
            "--amount", amount, "--json",
        ])?;
        let (mut ctx, _) = context(&parsed)?;
        let request = parse_request(&mut ctx, &parsed)?;
        let start = chain.requests().len();
        let tx =
            root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
                .await?
                .ok_or("root cash leg")?;
        assert_eq!(tx.args["min_amount_out"], expected_floor);
        let calls: Vec<_> = chain
            .requests()
            .into_iter()
            .skip(start)
            .filter(|request| request.method == "state_call")
            .map(|request| request.params[0].clone())
            .collect();
        assert!(calls.contains(&json!(expected_method)));
        assert!(!calls.contains(&json!(absent_method)));
    }
    let parsed = parse(&[
        "rtao",
        "root",
        "swap",
        "--hotkey",
        &hotkey,
        "--from",
        "0",
        "--to",
        "2",
        "--amount",
        "4",
        "--max-slippage",
        "100",
        "--json",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    let tx = root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
        .await?
        .ok_or("quote with an explicitly disabled floor")?;
    assert_eq!(tx.args["min_amount_out"], "0");
    chain.mutate_state(|state| {
        state.seed_runtime(
            "SwapRuntimeApi",
            "sim_swap_tao_for_alpha",
            json!({"tao_amount":4_000_000_000u64, "alpha_amount":0}),
        )
    })?;
    let zero_quote =
        root::prepare_submission(&mut ctx, &client, &request, &mut PromptHistory::default())
            .await
            .err()
            .ok_or("zero quote should refuse submission")?;
    let no_quote = "no quote for this swap: nothing to sell, or the pools cannot fill it";
    assert_eq!(zero_quote.code, 1);
    assert_eq!(zero_quote.message, no_quote);

    // A missing holding leaves no sell amount for the all sentinel.
    let parsed = parse(&[
        "rtao", "root", "swap", "--hotkey", &hotkey, "--from", "3", "--to", "2", "--amount", "all",
        "--json",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    let missing_holding =
        root::prepare_submission(&mut ctx, &client, &request, &mut PromptHistory::default())
            .await
            .err()
            .ok_or("missing holding should refuse submission")?;
    assert_eq!(missing_holding.code, 1);
    assert_eq!(missing_holding.message, no_quote);
    assert!(
        !chain
            .requests()
            .iter()
            .any(|request| request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn root_decimal_spellings_prepare_exact_typed_amounts_and_identical_quote_inputs()
-> TestResult {
    use rtao_primitives::{Money, NetUid, ResolvedAmount};
    let (client, chain) = client(seed()?).await?;
    let hotkey = HOT.to_string();
    let mut canonical_quotes = std::collections::BTreeMap::<u64, Vec<Value>>::new();
    // The first case for each rao amount is its strict canonical control.
    let mut cases = vec![
        ("1".to_owned(), 1_000_000_000u64),
        ("1e0".into(), 1_000_000_000),
        ("+1".into(), 1_000_000_000),
        ("1.".into(), 1_000_000_000),
        (" \t1\r\n".into(), 1_000_000_000),
        ("\u{1c}\u{85}\u{a0}1\u{202f}\u{1f}".into(), 1_000_000_000),
        ("1.00000000000000000000000000000".into(), 1_000_000_000),
        ("1_e_+_0".into(), 1_000_000_000),
        ("١e+٠".into(), 1_000_000_000),
        ("１.０".into(), 1_000_000_000),
        ("0.5".into(), 500_000_000),
        (".5".into(), 500_000_000),
        (".٥".into(), 500_000_000),
        ("0.000000001".into(), 1),
        ("1e-9".into(), 1),
        ("10e-10".into(), 1),
        ("18446744073.709551615".into(), u64::MAX),
        ("18446744073709551615e-9".into(), u64::MAX),
        ("0".into(), 0),
        ("-0".into(), 0),
        ("-0.000".into(), 0),
        ("-0e4096".into(), 0),
        ("-0e-4096".into(), 0),
        ("0e-4096".into(), 0),
        ("+0.00000000000000000000000000000".into(), 0),
    ];
    cases.push(("0".repeat(4096), 0));
    for (raw, expected_rao) in cases {
        let canonical = Money::from_rao(expected_rao).to_decimal_string();
        for command in ["allocate", "swap"] {
            let amount_flag = format!("--amount={raw}");
            let mut args = vec![
                "rtao",
                "root",
                command,
                "--hotkey",
                &hotkey,
                &amount_flag,
                "--json",
            ];
            if command == "swap" {
                args.extend(["--from", "1", "--to", "2"]);
            }
            let parsed = parse(&args)?;
            let (mut ctx, sink) = context(&parsed)?;
            let request = parse_request(&mut ctx, &parsed)?;
            match &request {
                Request::Allocate {
                    amount: Some(amount),
                    ..
                }
                | Request::Swap { amount, .. } => assert_eq!(amount, &canonical),
                _ => return Err("unexpected parsed money request".into()),
            }
            let start = chain.requests().len();
            let prepared = root::prepare_submission(
                &mut ctx,
                &client,
                &request,
                &mut PromptHistory::default(),
            )
            .await;
            if command == "swap" && matches!(expected_rao, 0 | u64::MAX) {
                let error = prepared
                    .err()
                    .ok_or("unquotable sell should refuse submission")?;
                assert_eq!(error.code, 1);
                let expected_message = if expected_rao == 0 {
                    "no quote for this swap: nothing to sell, or the pools cannot fill it"
                } else {
                    "invalid amount_alpha: amount exceeds native u64 rao"
                };
                assert_eq!(error.message, expected_message);
                assert!(chain.requests()[start..].iter().all(|request| {
                    request.method != "state_call"
                        || !request.params[0]
                            .as_str()
                            .is_some_and(|method| method.starts_with("SwapRuntimeApi_sim_swap_"))
                }));
                continue;
            }
            let prepared = prepared?.ok_or("prepared money command")?;
            let tx = prepared.request;
            let intent = tx.intent()?;
            let resolved = match &intent {
                rtao_intents::AnyIntent::StakeIntoBasket(value) => {
                    value.amount_tao.resolve(NetUid::ROOT, false)?
                }
                rtao_intents::AnyIntent::SwapBasket(value) => {
                    assert_eq!(value.origin_netuid, NetUid(1));
                    assert_eq!(value.dest_netuid, NetUid(2));
                    value.amount.resolve(NetUid(1), false)?
                }
                _ => return Err("unexpected typed money intent".into()),
            };
            let ResolvedAmount::Exact(balance) = resolved else {
                return Err("exact amount became all".into());
            };
            assert_eq!(balance.rao, expected_rao);
            let field = if command == "allocate" {
                "amount_tao"
            } else {
                "amount"
            };
            assert_eq!(tx.args[field], canonical);
            assert_eq!(intent.to_json()[field], canonical);
            assert!(sink.text(Stream::Stdout)?.is_empty());
            if command == "swap" {
                let quotes = chain
                    .requests()
                    .into_iter()
                    .skip(start)
                    .filter(|request| {
                        request.method == "state_call"
                            && (request.params[0] == "SwapRuntimeApi_sim_swap_alpha_for_tao"
                                || request.params[0] == "SwapRuntimeApi_sim_swap_tao_for_alpha")
                    })
                    .map(|request| request.params)
                    .collect::<Vec<_>>();
                if let Some(expected) = canonical_quotes.get(&expected_rao) {
                    assert_eq!(&quotes, expected);
                } else {
                    canonical_quotes.insert(expected_rao, quotes.clone());
                }
                if matches!(expected_rao, 1 | 500_000_000 | 1_000_000_000) {
                    assert_eq!(quotes.len(), 2);
                    let sell = [
                        1u16.to_le_bytes().as_slice(),
                        expected_rao.to_le_bytes().as_slice(),
                    ]
                    .concat();
                    let buy = [
                        2u16.to_le_bytes().as_slice(),
                        4_000_000_000u64.to_le_bytes().as_slice(),
                    ]
                    .concat();
                    assert_eq!(quotes[0][1], format!("0x{}", hex::encode(sell)));
                    assert_eq!(quotes[1][1], format!("0x{}", hex::encode(buy)));
                    assert_eq!(tx.args["min_amount_out"], "6.930000002");
                }
            }
        }
    }
    assert!(
        chain
            .requests()
            .iter()
            .all(|request| !request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

#[test]
fn root_decimal_boundary_retains_native_refusals_budgets_and_strict_money_constructors()
-> TestResult {
    use rtao_primitives::{Amount, Money};
    let hotkey = HOT.to_string();
    let mut refused = [
        "-1",
        "--0",
        "-+0",
        "-1e0",
        "18446744073.709551616",
        "1e20",
        "1e-10",
        "0.0000000001",
        "1.0000000001",
        "0.00000000101",
        "",
        ".",
        "+",
        "-",
        "1..0",
        "1e",
        "1ee0",
        "1e+-1",
        "1e--1",
        "1e1.0",
        "NaN",
        "sNaN",
        "inf",
        "Infinity",
        "1 0",
        "0x1",
        "+-1",
        "1\u{200b}",
        "all_",
        "_",
        "1e4097",
        "-0e4097",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    refused.extend(["0".repeat(4097), format!("1e{}", "9".repeat(32))]);
    for raw in refused {
        for command in ["allocate", "swap"] {
            let attached = format!("--amount={raw}");
            let mut args = vec![
                "rtao", "root", command, "--hotkey", &hotkey, &attached, "--json",
            ];
            if command == "swap" {
                args.extend(["--from", "1", "--to", "2"]);
            }
            let parsed = parse(&args)?;
            let (mut ctx, sink) = context(&parsed)?;
            let error = parse_request(&mut ctx, &parsed)
                .err()
                .ok_or("native-domain or malformed refusal")?;
            assert_eq!(error.code, 2);
            if raw.len() > 4096
                || matches!(raw.as_str(), "1e4097" | "-0e4097")
                || raw.starts_with("1e999")
            {
                assert!(error.message.contains("budget"));
            }
            assert!(sink.text(Stream::Stdout)?.is_empty());
        }
    }
    // CLI normalization must not broaden the public exact constructors.
    for raw in ["1e0", "+1", ".5", "1.", " 1 ", "-0"] {
        assert!(Money::parse(raw).is_err());
        assert!(Amount::parse(raw).is_err());
    }
    assert_eq!(Money::parse("1")?.rao()?, 1_000_000_000);
    Ok(())
}

#[tokio::test]
async fn prompted_root_amount_retries_native_errors_but_keeps_original_decimal_replay() -> TestResult
{
    let (client, chain) = client(seed()?).await?;
    let hotkey = HOT.to_string();
    let argv = ["rtao", "root", "allocate", "--hotkey", &hotkey, "--yes"];
    for (answer, canonical, replay_suffix) in [
        ("+1e0", "1", "--amount +1e0"),
        ("-0.000", "0", "--amount=-0.000"),
    ] {
        let parsed = parse(&argv)?;
        let (mut ctx, _) = context(&parsed)?;
        let messages = Arc::new(Mutex::new(Vec::new()));
        ctx.terminal = Arc::new(Mutex::new(Box::new(ScriptTerminal {
            answers: ["not-a-number", "1e-10", answer]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            messages: messages.clone(),
        })));
        let request = parse_request(&mut ctx, &parsed)?;
        assert!(matches!(request, Request::Allocate { amount: None, .. }));
        let mut history = PromptHistory::default();
        let prepared = root::prepare_submission(&mut ctx, &client, &request, &mut history)
            .await?
            .ok_or("prompted allocation")?;
        assert_eq!(prepared.request.args["amount_tao"], canonical);
        assert_eq!(
            prepared.request.intent()?.to_json()["amount_tao"],
            canonical
        );
        let replay = history.replay_command(
            &argv
                .iter()
                .map(|word| (*word).to_owned())
                .collect::<Vec<_>>(),
        );
        assert_eq!(
            replay,
            format!("rtao root allocate --hotkey {hotkey} --yes {replay_suffix}")
        );
        // These fixture tokens need no shell quoting. Re-enter the real parser
        // to prove the original decimal spelling is a valid native command.
        let replayed = parse(&replay.split_whitespace().collect::<Vec<_>>())?;
        let (mut replay_ctx, _) = context(&replayed)?;
        let replay_request = parse_request(&mut replay_ctx, &replayed)?;
        assert!(
            matches!(replay_request, Request::Allocate { amount: Some(ref amount), .. } if amount == canonical)
        );
        {
            let messages = messages.lock().map_err(|_| "prompt messages")?;
            assert!(
                messages
                    .iter()
                    .any(|line| line.contains("finite non-negative decimal"))
            );
            assert!(
                messages
                    .iter()
                    .any(|line| line.contains("more than nine fractional digits"))
            );
        }
    }
    assert!(
        chain
            .requests()
            .iter()
            .all(|request| !request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn list_json_keeps_dust_positions_and_native_precision_and_uid_detail_shape() -> TestResult {
    let (client, chain) = client(seed()?).await?;
    let owner = OWNER.to_string();
    let parsed = parse(&[
        "rtao",
        "root",
        "list",
        "--mine",
        "--coldkey",
        &owner,
        "--json",
    ])?;
    let (mut ctx, sink) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    root::execute(
        &mut ctx,
        &client,
        &request,
        SubmissionOptions::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    let records: Value = serde_json::from_str(&sink.text(Stream::Stdout)?)?;
    assert_eq!(records.as_array().ok_or("position rows")?.len(), 2);
    let records = records.as_array().ok_or("position rows")?;
    let main = records
        .iter()
        .find(|record| record["hotkey"] == json!(HOT))
        .ok_or("main position")?;
    assert_eq!(main["staked"], "τ9,007,199.254740993");
    assert_eq!(main["name"], "Straße");
    assert!(
        records
            .iter()
            .any(|record| record["hotkey"] == json!(OTHER) && record["accrued"] == "τ0.000000007")
    );
    // The detail command resolves the source UID through Keys(0,12), then
    // returns the complete summary without adding the user's position to JSON.
    let parsed = parse(&["rtao", "root", "list", "12", "--coldkey", &owner, "--json"])?;
    let (mut ctx, sink) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    root::execute(
        &mut ctx,
        &client,
        &request,
        SubmissionOptions::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    let detail: Value = serde_json::from_str(&sink.text(Stream::Stdout)?)?;
    assert_eq!(detail["hotkey"], json!(HOT));
    assert!(detail.get("holdings").is_some());
    assert!(detail.get("staked").is_none());
    let parsed = parse(&["rtao", "root", "list", "--json"])?;
    let (mut ctx, sink) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    root::execute(
        &mut ctx,
        &client,
        &request,
        SubmissionOptions::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    let board: Value = serde_json::from_str(&sink.text(Stream::Stdout)?)?;
    assert_eq!(board["funds"].as_array().ok_or("funds")?.len(), 2);
    assert_eq!(board["funds"][0]["hotkey"], json!(HOT));
    assert_eq!(board["funds"][0]["stake_tao"], "τ9,007,199.254740993");
    assert_eq!(board["funds"][1]["nav_tao"], "τ0.000000007");
    assert!(board.get("basket_index").is_some());
    // JSON returns individual checked positions before the human aggregate.
    // Two individually valid native balances must not fail because their
    // display-only all-position sum would exceed u64.
    chain.mutate_state(|state| {
        state.seed_runtime(
            "StakeInfoRuntimeApi",
            "get_stake_info_for_coldkey",
            json!([
                {"hotkey":HOT,"coldkey":OWNER,"netuid":0,"stake":u64::MAX,"is_registered":true},
                {"hotkey":OTHER,"coldkey":OWNER,"netuid":0,"stake":1,"is_registered":true}
            ]),
        )
    })?;
    chain.mutate_state(|state| {
        state.seed_runtime(
            "BetaBasketRuntimeApi",
            "get_root_basket_positions",
            json!([]),
        )
    })?;
    let parsed = parse(&[
        "rtao",
        "root",
        "list",
        "--mine",
        "--coldkey",
        &owner,
        "--json",
    ])?;
    let (mut ctx, sink) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    root::execute(
        &mut ctx,
        &client,
        &request,
        SubmissionOptions::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    let records: Value = serde_json::from_str(&sink.text(Stream::Stdout)?)?;
    assert_eq!(records.as_array().ok_or("native positions")?.len(), 2);
    assert!(
        !chain
            .requests()
            .iter()
            .any(|request| request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn human_lists_preserve_percentages_fund_notes_dust_and_detail_returns() -> TestResult {
    let (client, chain) = client(seed()?).await?;
    let owner = OWNER.to_string();
    let hotkey = HOT.to_string();
    let parsed = parse(&["rtao", "root", "list"])?;
    let (mut ctx, sink) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    root::execute(
        &mut ctx,
        &client,
        &request,
        SubmissionOptions::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    let stdout = sink.text(Stream::Stdout)?;
    assert!(stdout.contains("9,007,199.2547"));
    assert!(stdout.contains('%'));
    assert!(stdout.contains("β index"));
    assert!(stdout.contains("1 dust funds hidden"));
    assert!(stdout.contains("full-redemption"));
    assert!(
        sink.text(Stream::Stderr)?
            .contains("not yet in the frozen baseline table")
    );
    let parsed = parse(&["rtao", "root", "list", "--mine", "--coldkey", &owner])?;
    let (mut ctx, sink) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    root::execute(
        &mut ctx,
        &client,
        &request,
        SubmissionOptions::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    assert!(
        sink.text(Stream::Stderr)?
            .contains("1 dust position hidden (each < τ0.001")
    );
    let parsed = parse(&["rtao", "root", "list", &hotkey, "--coldkey", &owner])?;
    let (mut ctx, sink) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    root::execute(
        &mut ctx,
        &client,
        &request,
        SubmissionOptions::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    let stdout = sink.text(Stream::Stdout)?;
    assert!(stdout.contains("lifetime 1.0000x"));
    assert!(stdout.contains("staker yield"));
    let parsed = parse(&[
        "rtao", "root", "allocate", "--hotkey", &hotkey, "--amount", "1", "--yes",
    ])?;
    let (mut ctx, sink) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
        .await?
        .ok_or("allocation review")?;
    let stdout = sink.text(Stream::Stdout)?;
    assert!(stdout.contains("~0.5000 β"));
    assert!(stdout.contains("entry slippage and swap fees"));
    chain.mutate_state(|state| {
        state.seed_runtime(
            "StakeInfoRuntimeApi",
            "get_stake_info_for_coldkey",
            json!([]),
        )
    })?;
    chain.mutate_state(|state| {
        state.seed_runtime(
            "BetaBasketRuntimeApi",
            "get_root_basket_positions",
            json!([]),
        )
    })?;
    let parsed = parse(&["rtao", "root", "list", "--mine", "--coldkey", &owner])?;
    let (mut ctx, sink) = context(&parsed)?;
    let request = parse_request(&mut ctx, &parsed)?;
    root::execute(
        &mut ctx,
        &client,
        &request,
        SubmissionOptions::default(),
        None,
        &mut PromptHistory::default(),
    )
    .await?;
    assert_eq!(
        sink.text(Stream::Stderr)?,
        format!("root positions of {owner}: none\n")
    );
    assert!(
        !chain
            .requests()
            .iter()
            .any(|request| request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

// D-157 (Python v488 root/root_move): validator selectors keep a complete
// receiving address for the move and allocate intents, so execution guards
// the destination; positions, names and the same-validator check compare
// accounts, and a claim's hotkey is an identity.
#[tokio::test]
async fn root_move_and_allocate_keep_receiving_validators_and_claim_reduces_them() -> TestResult {
    use rtao_core::keys::{CRYPTO_HASHED, Keypair, encode_hashed_receiving_address};
    let key = Keypair::from_seed(&[19; 32], CRYPTO_HASHED)?;
    let receiving = encode_hashed_receiving_address(&key.hashed_descriptor()?)?;
    let account = rtao_primitives::receiving::parse_recipient(&receiving)?.account;
    let owner = OWNER.to_string();
    let hotkey = HOT.to_string();
    // Move to a receiving destination.
    let (client, chain) = client(seed()?).await?;
    let parsed = parse(&[
        "rtao",
        "root",
        "move",
        "--from",
        &hotkey,
        "--to",
        &receiving,
        "--coldkey",
        &owner,
        "--json",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let _owner_wallets = owner_wallets(&mut ctx)?;
    let request = parse_request(&mut ctx, &parsed)?;
    let tx = root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
        .await?
        .ok_or("move")?;
    assert_eq!(tx.args["origin_hotkey_ss58"], json!(HOT));
    assert_eq!(tx.args["dest_hotkey_ss58"], json!(receiving));
    // A receiving spelling of the same validator is still the same validator.
    let key_hot = Keypair::from_seed(&[20; 32], CRYPTO_HASHED)?;
    let receiving_hot = encode_hashed_receiving_address(&key_hot.hashed_descriptor()?)?;
    let hot_account = rtao_primitives::receiving::parse_recipient(&receiving_hot)?.account;
    let parsed = parse(&[
        "rtao",
        "root",
        "move",
        "--from",
        &hot_account.to_string(),
        "--to",
        &receiving_hot,
        "--coldkey",
        &owner,
        "--json",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let _owner_wallets = owner_wallets(&mut ctx)?;
    let request = parse_request(&mut ctx, &parsed)?;
    let error =
        root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
            .await
            .err()
            .ok_or("same validator")?;
    assert!(error.message.contains("same validator"), "{error:?}");
    // Allocate keeps the receiving validator too.
    let parsed = parse(&[
        "rtao", "root", "allocate", "--hotkey", &receiving, "--amount", "1", "--yes", "--json",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let _owner_wallets = owner_wallets(&mut ctx)?;
    let request = parse_request(&mut ctx, &parsed)?;
    let tx = root::prepare_transaction(&mut ctx, &client, &request, &mut PromptHistory::default())
        .await?
        .ok_or("allocate")?;
    assert_eq!(tx.op, "stake_into_basket");
    assert_eq!(tx.args["hotkey_ss58"], json!(receiving));
    // A claim's hotkey is an identity lookup.
    let parsed = parse(&[
        "rtao",
        "root",
        "claim",
        "--hotkey",
        &receiving,
        "--coldkey",
        &owner,
        "--json",
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let _owner_wallets = owner_wallets(&mut ctx)?;
    let request = parse_request(&mut ctx, &parsed)?;
    assert!(matches!(
        request,
        Request::Claim { hotkey: Some(hotkey), .. } if hotkey == account
    ));
    assert!(
        chain
            .requests()
            .iter()
            .all(|request| !request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

// Python v488 `resolve_position_wallet`: a position no available signer can
// act on is refused before any chain read.
#[test]
fn position_owner_without_a_local_signing_wallet_is_refused() -> TestResult {
    let owner = OWNER.to_string();
    let parsed = parse(&[
        "rtao",
        "root",
        "claim",
        "--hotkey",
        &HOT.to_string(),
        "--coldkey",
        &owner,
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let error = parse_request(&mut ctx, &parsed)
        .err()
        .ok_or("no local signer")?;
    assert_eq!(error.code, 2);
    assert_eq!(
        error.message,
        "no local signing wallet matches the selected coldkey"
    );
    // A dispatch proxy for another account is refused the same way.
    let parsed = parse(&[
        "rtao",
        "root",
        "claim",
        "--hotkey",
        &HOT.to_string(),
        "--coldkey",
        &owner,
        "--proxy-for",
        &OTHER.to_string(),
    ])?;
    let (mut ctx, _) = context(&parsed)?;
    let error = parse_request(&mut ctx, &parsed)
        .err()
        .ok_or("proxy mismatch")?;
    assert_eq!(
        error.message,
        "the selected coldkey does not match the proxy dispatch account"
    );
    Ok(())
}

fn parse_root_command(
    ctx: &mut AppContext,
    parsed: &clap::ArgMatches,
) -> Result<root::ParsedCommand, rtao_cli::error::CliError> {
    let group = parsed
        .subcommand()
        .ok_or_else(|| rtao_cli::error::CliError::input("missing root"))?
        .1;
    root::ParsedCommand::from_matches(ctx, group, &mut PromptHistory::default())
}

// Python v602 test_redeem_basket.py exercises this quote through root redeem.
fn redemption_state(quote: Value) -> Result<FakeState, Box<dyn std::error::Error>> {
    let mut state = seed()?;
    state.seed_runtime("BetaBasketRuntimeApi", "get_basket_redeem_preview", quote)?;
    Ok(state)
}

fn redemption_quote(shares: u64) -> Value {
    json!({
        "hotkey":HOT, "owed_shares":50_000_000_000u64, "shares":shares,
        "gross_tao":12_500_000_000u64, "redeemable_tao":12_000_000_000u64,
        "forfeited_tao_est":500_000_000, "rows":3, "rows_to_sell":2,
        "dust_rows":1, "swept":0
    })
}

#[tokio::test]
async fn redeem_quotes_owned_shares_and_binds_the_net_payout_floor() -> TestResult {
    let owner = OWNER.to_string();
    for (options, shares, raw, floor) in [
        (
            vec!["--shares", "15", "--max-slippage", "2"],
            "15",
            Some(15_000_000_000u64),
            "11.76",
        ),
        (
            vec!["--shares", "1e-9", "--max-slippage", "0"],
            "0.000000001",
            Some(1),
            "12",
        ),
        (vec!["--all"], "all", None, "11.88"),
        (
            vec!["--shares", " ALL ", "--max-slippage", "100"],
            "all",
            None,
            "0",
        ),
    ] {
        let mut args = vec![
            "rtao",
            "root",
            "redeem",
            "--hotkey",
            "Straße",
            "--coldkey",
            &owner,
            "--json",
        ];
        args.extend(options);
        let parsed = parse(&args)?;
        let (mut ctx, _) = context(&parsed)?;
        let _wallets = owner_wallets(&mut ctx)?;
        let request = parse_root_command(&mut ctx, &parsed)?;
        assert_eq!(ctx.globals.wallet_name, "owner");
        let (client, chain) = client(redemption_state(redemption_quote(
            raw.unwrap_or(50_000_000_000),
        ))?)
        .await?;
        let prepared = request
            .prepare_submission(&mut ctx, &client, &mut PromptHistory::default())
            .await?
            .ok_or("missing redemption")?;
        let tx = prepared.request;
        assert_eq!(tx.op, "redeem_basket");
        assert_eq!(
            json!(tx.args),
            json!({"hotkey_ss58":HOT,"shares":shares,"min_tao_out":floor})
        );
        let intent = tx.intent()?.to_json();
        assert_eq!(intent["shares"], shares);
        assert_eq!(intent["min_tao_out"], floor);
        let review = prepared.review.ok_or("missing review")?;
        assert!(
            review
                .summary
                .contains("from Straße's fund for ~τ12.000000000 to wallet")
        );
        assert_eq!(review.sections.len(), 1);
        let section = &review.sections[0];
        assert_eq!(section.title, "Redeem");
        let rows: serde_json::Map<_, _> = section.rows.iter().cloned().collect();
        assert_eq!(rows["wallet"], owner);
        assert_eq!(rows["validator"], format!("Straße ({HOT})"));
        assert_eq!(rows["expected out"], "~τ12.000000000");
        assert_eq!(rows["destination"], "free balance (wallet)");
        assert_eq!(rows["dust skipped"], "1 row(s), ~τ0.500000000 left in fund");
        assert!(
            rows["note"]
                .as_str()
                .is_some_and(|v| v.contains("rtao root claim"))
        );
        if shares == "15" {
            assert_eq!(rows["redeem"], "15.0000 β (15,000,000,000 raw)");
            assert_eq!(rows["remaining"], "35.0000 β");
            assert!(
                rows["minimum out"]
                    .as_str()
                    .is_some_and(|v| v.starts_with("τ11.760000000 "))
            );
        } else if raw.is_none() {
            assert_eq!(rows["redeem"], "ALL (50.0000 β (50,000,000,000 raw))");
            assert_eq!(rows["remaining"], "0.0000 β");
        }
        let mut bytes = [HOT.0, OWNER.0].concat();
        if let Some(n) = raw {
            bytes.push(1);
            bytes.extend_from_slice(&n.to_le_bytes());
        } else {
            bytes.push(0);
        }
        let calls = chain.requests();
        let quotes: Vec<_> = calls
            .iter()
            .filter(|r| r.params[0] == "BetaBasketRuntimeApi_get_basket_redeem_preview")
            .collect();
        assert_eq!(quotes.len(), 1);
        assert_eq!(quotes[0].params[1], format!("0x{}", hex::encode(bytes)));
        assert!(!calls.iter().any(|r| r.params[0]
            == "BetaBasketRuntimeApi_get_root_basket_positions"
            || r.method.starts_with("author_")));
        client.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn redeem_refuses_missing_or_inconsistent_quotes() -> TestResult {
    let owner = OWNER.to_string();
    let mut wrong = redemption_quote(15_000_000_000);
    wrong["hotkey"] = json!(OTHER);
    for (options, quote, message) in [
        (vec!["--all"], Value::Null, "no redeemable basket shares"),
        (vec!["--shares", "999"], Value::Null, "cannot redeem 999 β"),
        (vec!["--shares", "15"], wrong, "does not match"),
        (
            vec!["--shares", "15"],
            redemption_quote(1),
            "does not match",
        ),
        (
            vec!["--all"],
            redemption_quote(15_000_000_000),
            "does not match",
        ),
    ] {
        let mut args = vec![
            "rtao",
            "root",
            "redeem",
            "--coldkey",
            &owner,
            "--hotkey",
            "Straße",
            "--json",
        ];
        args.extend(options);
        let parsed = parse(&args)?;
        let (mut ctx, _) = context(&parsed)?;
        let _wallets = owner_wallets(&mut ctx)?;
        let request = parse_root_command(&mut ctx, &parsed)?;
        let (client, _) = client(redemption_state(quote)?).await?;
        let error = request
            .prepare_submission(&mut ctx, &client, &mut PromptHistory::default())
            .await
            .err()
            .ok_or("expected refusal")?;
        assert_eq!(error.code, 1);
        assert!(error.message.contains(message), "{}", error.message);
        client.close().await;
    }
    Ok(())
}

#[test]
fn redeem_checks_signer_shares_and_slippage_locally() -> TestResult {
    let owner = OWNER.to_string();
    let hotkey = HOT.to_string();
    let base = ["rtao", "root", "redeem", "--coldkey", &owner, "--json"];
    for bad in ["NaN", "inf", "-1", "101"] {
        assert!(parse(&[&base[..], &["--all", "--max-slippage", bad]].concat()).is_err());
    }
    let parsed = parse(&[&base[..], &["--hotkey", &hotkey, "--all"]].concat())?;
    let (mut ctx, _) = context(&parsed)?;
    assert_eq!(
        parse_root_command(&mut ctx, &parsed)
            .err()
            .ok_or("signer")?
            .message,
        "no local signing wallet matches the selected coldkey"
    );
    for options in [
        vec!["--all"],
        vec!["--hotkey", &hotkey],
        vec!["--hotkey", &hotkey, "--shares", "1", "--all"],
    ] {
        let parsed = parse(&[&base[..], &options].concat())?;
        let (mut ctx, _) = context(&parsed)?;
        let _wallets = owner_wallets(&mut ctx)?;
        assert_eq!(
            parse_root_command(&mut ctx, &parsed)
                .err()
                .ok_or("required or conflicting options")?
                .code,
            2
        );
    }
    for value in [
        "0",
        "-0",
        "-1",
        "NaN",
        "inf",
        "1e-10",
        "18446744073.709551616",
    ] {
        let option = format!("--shares={value}");
        let parsed = parse(&[&base[..], &["--hotkey", &hotkey, &option]].concat())?;
        let (mut ctx, _) = context(&parsed)?;
        let _wallets = owner_wallets(&mut ctx)?;
        assert_eq!(
            parse_root_command(&mut ctx, &parsed)
                .err()
                .ok_or("bad shares")?
                .code,
            2
        );
    }
    Ok(())
}

#[tokio::test]
async fn redeem_picker_and_prompt_replay_only_the_valid_answers() -> TestResult {
    let owner = OWNER.to_string();
    let args = ["rtao", "root", "redeem", "--coldkey", &owner, "--yes"];
    let parsed = parse(&args)?;
    let (mut ctx, _) = context(&parsed)?;
    let _wallets = owner_wallets(&mut ctx)?;
    ctx.terminal = Arc::new(Mutex::new(Box::new(ScriptTerminal {
        answers: ["Straße", "invalid", "15.25e0"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        messages: Default::default(),
    })));
    let request = parse_root_command(&mut ctx, &parsed)?;
    let mut quote = redemption_quote(15_250_000_000);
    quote["dust_rows"] = json!(0);
    quote["forfeited_tao_est"] = json!(0);
    let mut state = redemption_state(quote)?;
    // Two non-dust positions force the picker to consume the validator answer.
    state.seed_runtime(
        "BetaBasketRuntimeApi",
        "get_root_basket_positions",
        json!([[HOT, 2, 123456789], [OTHER, 3, 2_000_000]]),
    )?;
    let (client, _) = client(state).await?;
    let mut history = PromptHistory::default();
    let prepared = request
        .prepare_submission(&mut ctx, &client, &mut history)
        .await?
        .ok_or("picker")?;
    assert_eq!(prepared.request.args["shares"], "15.25");
    assert!(
        !prepared.review.ok_or("review")?.sections[0]
            .rows
            .iter()
            .any(|(k, _)| k == "dust skipped")
    );
    assert_eq!(
        history.replay_command(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>()),
        format!("{} --hotkey {HOT} --shares 15.25e0", args.join(" "))
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn redemption_preview_distinguishes_zero_shares_from_omitted_shares() -> TestResult {
    use rtao_reads::reads::m6_root::basket_redeem_preview;
    let (quoted, _) = client(redemption_state(redemption_quote(15_000_000_000))?).await?;
    let preview = basket_redeem_preview(&quoted, HOT, OWNER, Some(15_000_000_000))
        .await?
        .ok_or("preview")?;
    assert_eq!(preview.owed_shares_raw, 50_000_000_000);
    assert_eq!(preview.shares_raw, 15_000_000_000);
    assert_eq!(preview.remaining_shares_raw, 35_000_000_000);
    assert_eq!(
        (preview.owed_beta, preview.beta, preview.remaining_beta),
        (50., 15., 35.)
    );
    assert_eq!(preview.gross_tao.rao, 12_500_000_000);
    assert_eq!(preview.redeemable_tao.rao, 12_000_000_000);
    assert_eq!(preview.forfeited_tao_est.rao, 500_000_000);
    assert_eq!(preview.dust_rows, 1);
    quoted.close().await;
    let (empty, chain) = client(redemption_state(Value::Null)?).await?;
    for raw in [None, Some(0)] {
        assert!(
            basket_redeem_preview(&empty, HOT, OWNER, raw)
                .await?
                .is_none()
        );
    }
    let prefix = format!("0x{}{}", hex::encode(HOT.0), hex::encode(OWNER.0));
    let args: Vec<_> = chain
        .requests()
        .into_iter()
        .filter(|call| call.params[0] == "BetaBasketRuntimeApi_get_basket_redeem_preview")
        .map(|call| call.params[1].clone())
        .collect();
    assert_eq!(
        args,
        [format!("{prefix}00"), format!("{prefix}010000000000000000")]
    );
    empty.close().await;
    Ok(())
}

#[test]
fn parsed_commands_keep_the_existing_root_request_exhaustive() -> TestResult {
    let parsed = parse(&["rtao", "root", "list", "--json"])?;
    let (mut ctx, _) = context(&parsed)?;
    let root::ParsedCommand::Standard(request) = parse_root_command(&mut ctx, &parsed)? else {
        return Err("expected a standard root request".into());
    };
    // Existing callers can still match the public Request enum without a wildcard.
    match request {
        Request::List { .. } => Ok(()),
        Request::Claim { .. }
        | Request::Allocate { .. }
        | Request::Move { .. }
        | Request::Swap { .. }
        | Request::Transaction(_) => Err("expected the root list command".into()),
    }
}
