// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_mldsa_messages.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/wallet.py @ b6a81d144078eac18bd25c3af7cb31579bb670f3 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/helpers.py @ b6a81d144078eac18bd25c3af7cb31579bb670f3 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_subnet_lifecycle.py @ b6a81d144078eac18bd25c3af7cb31579bb670f3 (Apache-2.0); modified by rtao.
//! Wallet parity exercises actual command dispatch, keyfile policy and fake RPC.

use rtao_cli::{
    application,
    books::Books,
    commands::wallet,
    context::AppContext,
    globals::Globals,
    output::{MemorySink, Output, OutputOptions, Stream},
    prompt::{PromptError, PromptHistory, Terminal},
};
use rtao_client::{Client, ClientConfig, Network};
use rtao_core::keys::Keypair;
use rtao_primitives::{AccountId, CryptoType};
use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};
use rtao_wallet::{
    ExposeSecret, PasswordSources, RegenerateFrom, SecretString, Wallet, WriteOptions,
};
use serde_json::{Value, json};
use std::{
    error::Error,
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

type TestResult = Result<(), Box<dyn Error>>;

#[tokio::test]
async fn nonpositive_history_limit_returns_exact_empty_json_without_chain_or_http() -> TestResult {
    let root = Root::new()?;
    root.public("alice", COLD)?;
    for limit in ["0", "-1"] {
        let (parsed, mut ctx, sink) = context(
            &root,
            &["wallet", "history", "--network", "finney", "--limit", limit],
        )?;
        local(&mut ctx, &parsed).await?;
        assert_eq!(value(&sink)?, json!([]));
    }
    let (parsed, mut ctx, sink) = context(
        &root,
        &["wallet", "history", "--network", "test", "--limit", "0"],
    )?;
    let error = wallet::run(&mut ctx, group(&parsed)?, &mut PromptHistory::default())
        .await
        .err()
        .ok_or("history must refuse non-mainnet")?;
    assert_eq!(error.code, 1);
    assert!(error.message.contains("not indexed for network"));
    assert!(sink.text(Stream::Stdout)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn encrypted_hotkey_decrypt_uses_prompt_after_other_sources_are_absent() -> TestResult {
    use rtao_wallet::{PasswordPrompt, PromptPolicy, WalletError};
    use std::sync::atomic::AtomicUsize;
    struct Password {
        calls: AtomicUsize,
    }
    impl PasswordPrompt for Password {
        fn is_terminal(&self) -> bool {
            true
        }
        fn prompt(&self, _: &str) -> Result<SecretString, WalletError> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            Ok(SecretString::new("hotkey-fixture-password".into()))
        }
    }
    let root = Root::new()?;
    let wallet = Wallet::new("alice", "default", &root.0)?;
    let account = wallet
        .regenerate_hotkey(
            RegenerateFrom::Seed(zeroize::Zeroizing::new(vec![44; 32])),
            CryptoType::Ed25519,
            WriteOptions {
                encrypt: true,
                password: Some(SecretString::new("hotkey-fixture-password".into())),
                overwrite: rtao_wallet::Overwrite::No,
            },
        )
        .await?;
    let encrypted =
        rtao_wallet::encrypt_message("hotkey private message", &account.to_string()).await?;
    let (parsed, mut ctx, sink) = context(
        &root,
        &[
            "wallet",
            "decrypt",
            "--ciphertext",
            &encrypted.ciphertext,
            "--use-hotkey",
        ],
    )?;
    let password = Arc::new(Password {
        calls: AtomicUsize::new(0),
    });
    ctx.passwords = PasswordSources {
        prompt: PromptPolicy::Always,
        prompt_callback: Some(password.clone()),
        ..Default::default()
    };
    local(&mut ctx, &parsed).await?;
    assert_eq!(password.calls.load(Ordering::Relaxed), 1);
    assert_eq!(value(&sink)?, json!({"message":"hotkey private message"}));
    Ok(())
}

#[tokio::test]
async fn encrypted_hotkey_sign_and_decrypt_use_the_wallet_password_file() -> TestResult {
    let root = Root::new()?;
    let wallet = Wallet::new("alice", "default", &root.0)?;
    let account = wallet
        .regenerate_hotkey(
            RegenerateFrom::Seed(zeroize::Zeroizing::new(vec![44; 32])),
            CryptoType::Ed25519,
            WriteOptions {
                encrypt: true,
                password: Some(SecretString::new("hotkey-fixture-password".into())),
                overwrite: rtao_wallet::Overwrite::No,
            },
        )
        .await?;
    let encrypted =
        rtao_wallet::encrypt_message("hotkey private message", &account.to_string()).await?;
    let password_file = root.0.join("unlock");
    fs::write(&password_file, "hotkey-fixture-password\n")?;
    let path = password_file.to_str().ok_or("password file path")?;
    let (parsed, mut ctx, sink) = context(
        &root,
        &[
            "wallet",
            "sign",
            "--use-hotkey",
            "--message",
            "hello",
            "--wallet-password-file",
            path,
        ],
    )?;
    local(&mut ctx, &parsed).await?;
    let signed = value(&sink)?;
    assert_eq!(signed["signer_address"], account.to_string());
    assert!(rtao_wallet::verify_message_as(
        "hello",
        signed["signed_message"].as_str().ok_or("signature")?,
        &account.to_string(),
        Some(0),
    )?);
    let (parsed, mut ctx, sink) = context(
        &root,
        &[
            "wallet",
            "decrypt",
            "--ciphertext",
            &encrypted.ciphertext,
            "--use-hotkey",
            "--wallet-password-file",
            path,
        ],
    )?;
    local(&mut ctx, &parsed).await?;
    assert_eq!(value(&sink)?, json!({"message":"hotkey private message"}));
    Ok(())
}

#[tokio::test]
async fn identity_edit_preserves_omitted_current_fields_and_validates_before_secret_acquisition()
-> TestResult {
    let root = Root::new()?;
    root.public("alice", COLD)?;
    let mut state = FakeState::default();
    state.seed_python(
        "System",
        "Account",
        &[json!(COLD)],
        json!({"data":{"free":10_000_000_000u64}}),
    )?;
    state.seed_python(
        "SubtensorModule",
        "IdentitiesV2",
        &[json!(COLD)],
        json!({"name":"Before","url":"https://existing.example","description":"keep me"}),
    )?;
    let (client, chain) = client(state).await?;
    let (parsed, mut ctx, sink) = context(
        &root,
        &[
            "wallet",
            "set-identity",
            "--name",
            "After",
            "--dry-run",
            "--yes",
        ],
    )?;
    wallet::run_with_client(
        &mut ctx,
        &client,
        group(&parsed)?,
        &mut PromptHistory::default(),
    )
    .await?;
    let plan = value(&sink)?;
    assert_eq!(plan["args"]["name"], "After");
    assert_eq!(plan["args"]["url"], "https://existing.example");
    assert_eq!(plan["args"]["description"], "keep me");
    assert_eq!(plan["args"]["additional"], "");
    assert!(
        chain
            .state()
            .lock()
            .map_err(|_| "state poisoned")?
            .submissions
            .is_empty()
    );
    assert_eq!(
        fs::read(root.0.join("alice/coldkey"))?,
        b"private-key sentinel must not be opened by reads or plans"
    );
    client.close().await;
    Ok(())
}
const COLD: AccountId = AccountId([7; 32]);
const HOT: AccountId = AccountId([8; 32]);
const OWNED: AccountId = AccountId([9; 32]);

struct Root(PathBuf);
impl Root {
    fn new() -> Result<Self, Box<dyn Error>> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = PathBuf::from(
            std::env::var_os("RTAO_TEMP_ROOT").ok_or("hosted tests require RTAO_TEMP_ROOT")?,
        );
        let parent = root.join("tmp/m8-wallet");
        fs::create_dir_all(&parent)?;
        let path = parent.join(format!(
            "run-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
    fn public(&self, name: &str, account: AccountId) -> TestResult {
        let dir = self.0.join(name);
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("coldkeypub.txt"),
            serde_json::to_vec(&json!({"ss58Address":account,"cryptoType":1}))?,
        )?;
        fs::write(
            dir.join("coldkey"),
            b"private-key sentinel must not be opened by reads or plans",
        )?;
        Ok(())
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        // These fixtures spawn no children and install no persistent state.
        // Only this exact task-owned child is removed after all async work.
        if self.0.file_name().is_some_and(|n| {
            n.to_string_lossy()
                .starts_with(&format!("run-{}-", std::process::id()))
        }) && !self.0.is_symlink()
        {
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
    fn read_secret(&mut self, _: &str) -> Result<SecretString, PromptError> {
        Err(PromptError::Unavailable)
    }
    fn message(&mut self, _: &str) -> Result<(), PromptError> {
        Ok(())
    }
}
fn context(
    root: &Root,
    args: &[&str],
) -> Result<(clap::ArgMatches, AppContext, MemorySink), Box<dyn Error>> {
    let mut argv = vec![
        "rtao".to_owned(),
        "--json".into(),
        "--wallet-path".into(),
        root.0.to_string_lossy().into_owned(),
    ];
    if args.first() != Some(&"overview") {
        argv.extend(["--wallet".into(), "alice".into()]);
    }
    argv.extend(args.iter().map(|s| s.to_string()));
    let parsed = application::command_tree([wallet::command(), wallet::neuron_overview_command()])
        .try_get_matches_from(argv)?;
    let (name, command) = parsed.subcommand().ok_or("wallet or overview command")?;
    let leaf = if name == "wallet" {
        command.subcommand().ok_or("wallet leaf")?.1
    } else {
        command
    };
    let mut globals = Globals::resolve(&parsed, &Default::default(), &root.0, |_| None)?;
    globals.apply_with_env(leaf, &[], |_| None)?;
    let mut ctx = AppContext::new(
        globals,
        Default::default(),
        Books::default(),
        Arc::new(Mutex::new(Box::new(NoTerminal))),
    );
    let sink = MemorySink::default();
    ctx.output = Output::with_sink(
        OutputOptions {
            json_mode: true,
            quiet: false,
            network: None,
        },
        Arc::new(sink.clone()),
    );
    ctx.passwords.prompt = rtao_wallet::PromptPolicy::Never;
    Ok((parsed, ctx, sink))
}
fn group(parsed: &clap::ArgMatches) -> Result<&clap::ArgMatches, Box<dyn Error>> {
    Ok(parsed.subcommand().ok_or("wallet group")?.1)
}
fn value(sink: &MemorySink) -> Result<Value, Box<dyn Error>> {
    Ok(serde_json::from_str(&sink.text(Stream::Stdout)?)?)
}
async fn client(state: FakeState) -> Result<(Client, FakeChain), Box<dyn Error>> {
    let chain = FakeChain::from_state(state);
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    Ok((
        Client::from_rpc(RpcClient::new(chain.clone()), config).await?,
        chain,
    ))
}
async fn local(ctx: &mut AppContext, parsed: &clap::ArgMatches) -> TestResult {
    wallet::run(ctx, group(parsed)?, &mut PromptHistory::default()).await?;
    Ok(())
}

#[test]
fn all_sixteen_routes_and_hidden_group_command_aliases_parse() -> TestResult {
    let address = COLD.to_string();
    let tree = application::command_tree([wallet::command()]);
    for argv in [
        vec!["sign", "--message", "hello"],
        vec![
            "verify",
            "--message",
            "hello",
            "--signature",
            "00",
            "--ss58",
            &address,
        ],
        vec!["encrypt", "--message", "secret", "--recipient", &address],
        vec!["decrypt", "--ciphertext", "00", "--use-hotkey"],
        vec!["unlock"],
        vec!["overview", "--all", "--netuid", "7", "--dust"],
        vec!["registrations", "--netuid", "0"],
        vec!["history", "--limit", "-1"],
        vec![
            "transfer",
            "--dest-ss58",
            &address,
            "--amount",
            "0.000000001",
        ],
        vec!["set_identity", "--name", "Alice"],
        vec!["get-identity", "--coldkey-ss58", &address],
        vec!["associate-hotkey", "--hotkey-ss58", &address],
        vec![
            "swap_hotkey",
            "--new-hotkey-ss58",
            &address,
            "--netuid",
            "3",
        ],
        vec!["swap-coldkey", "--new-coldkey", &address],
        vec!["swap-check"],
        vec!["announce-coldkey-swap", "--new-coldkey-ss58", &address],
    ] {
        tree.clone()
            .try_get_matches_from(["rtao", "w"].into_iter().chain(argv))?;
    }
    assert!(
        tree.clone()
            .try_get_matches_from(["rtao", "wallet", "overview", "--netuid", "65536"])
            .is_err()
    );
    let wallet = tree.find_subcommand("wallet").ok_or("wallet command")?;
    for alias in ["w", "wallets"] {
        assert!(wallet.get_all_aliases().any(|name| name == alias));
        assert!(!wallet.get_visible_aliases().any(|name| name == alias));
        tree.clone()
            .try_get_matches_from(["rtao", alias, "sign", "--message", "hello"])?;
    }
    let mut tree = tree;
    let help = tree.render_long_help().to_string();
    assert!(
        !help
            .lines()
            .any(|line| matches!(line.split_whitespace().next(), Some("w" | "wallets")))
    );
    Ok(())
}

#[tokio::test]
async fn sign_verify_uses_exact_utf8_bare_hex_and_false_exit_contract() -> TestResult {
    let root = Root::new()?;
    let wallet = Wallet::new("alice", "default", &root.0)?;
    let account = wallet
        .regenerate_coldkey(
            RegenerateFrom::Uri(SecretString::new("//Alice".into())),
            CryptoType::Sr25519,
            WriteOptions::hotkey(),
        )
        .await?;
    let (parsed, mut ctx, sink) = context(&root, &["wallet", "sign", "--message", "π\nhello"])?;
    local(&mut ctx, &parsed).await?;
    let signed = value(&sink)?;
    let signature = signed["signed_message"].as_str().ok_or("signature")?;
    assert_eq!(signature.len(), 128);
    assert!(!signature.starts_with("0x"));
    assert_eq!(signed["signer_address"], account.to_string());
    let spaced = signature
        .as_bytes()
        .chunks(2)
        .map(std::str::from_utf8)
        .collect::<Result<Vec<_>, _>>()?
        .join(" \t");
    assert!(rtao_wallet::verify_message_as(
        "π\nhello",
        &spaced,
        &account.to_string(),
        Some(1)
    )?);
    // Without a trusted scheme a bare SS58 address never verifies (D-173).
    #[allow(deprecated)]
    let assumed = rtao_wallet::verify_message("π\nhello", &spaced, &account.to_string());
    assert!(!assumed);
    for (signature, message, expected) in [
        (signature, "π\nhello", true),
        (signature, "π\nhello!", false),
        ("not-hex", "π\nhello", false),
    ] {
        let (parsed, mut ctx, sink) = context(
            &root,
            &[
                "wallet",
                "verify",
                "--message",
                message,
                "--signature",
                signature,
                "--ss58",
                &account.to_string(),
                "--crypto-type",
                "sr25519",
            ],
        )?;
        let result = wallet::run(&mut ctx, group(&parsed)?, &mut PromptHistory::default()).await;
        assert_eq!(result.is_ok(), expected);
        assert_eq!(value(&sink)?, json!({"valid":expected,"ss58":account}));
        if let Err(error) = result {
            assert_eq!(error.code, 1);
            assert!(error.message.is_empty());
        }
    }
    // Python v488: a bare ss58 address names no scheme; verification needs a
    // trusted --crypto-type rather than assuming one.
    let (parsed, mut ctx, _sink) = context(
        &root,
        &[
            "wallet",
            "verify",
            "--message",
            "π\nhello",
            "--signature",
            signature,
            "--ss58",
            &account.to_string(),
        ],
    )?;
    let error = wallet::run(&mut ctx, group(&parsed)?, &mut PromptHistory::default())
        .await
        .err()
        .ok_or("bare ss58 without a scheme")?;
    assert!(
        error.message.contains("requires a trusted crypto_type"),
        "{}",
        error.message
    );
    Ok(())
}

#[tokio::test]
async fn verify_rejects_post_quantum_schemes_without_a_validity_verdict() -> TestResult {
    let root = Root::new()?;
    let key = Keypair::from_seed(&[82; 32], 7)?;
    let receiving =
        rtao_core::keys::encode_hashed_receiving_address(&key.authorization_descriptor()?)?;
    let standard = Keypair::from_seed(&[82; 32], 9)?;
    let address = standard.ss58_address();
    let proof = hex::encode(standard.sign_authorization(b"hello")?);
    for (recipient, signature, scheme) in [
        (&receiving, "not-hex", None),
        (&receiving, "0x123", None),
        (&address, proof.as_str(), Some("falcon512")),
    ] {
        let mut args = vec![
            "wallet",
            "verify",
            "--message",
            "hello",
            "--signature",
            signature,
            "--ss58",
            recipient,
        ];
        if let Some(name) = scheme {
            args.extend(["--crypto-type", name]);
        }
        let (parsed, mut ctx, sink) = context(&root, &args)?;
        let error = wallet::run(&mut ctx, group(&parsed)?, &mut PromptHistory::default())
            .await
            .err()
            .ok_or("unsupported verification must refuse")?;
        assert_eq!(error.code, 1);
        assert!(
            error
                .message
                .contains("post-quantum message verification is not supported"),
            "{}",
            error.message
        );
        assert!(sink.text(Stream::Stdout)?.is_empty());
    }
    Ok(())
}

#[tokio::test]
async fn encrypt_decrypt_preserves_utf8_and_copy_json_refuses_before_wallet_access() -> TestResult {
    let root = Root::new()?;
    let wallet = Wallet::new("alice", "default", &root.0)?;
    let account = wallet
        .regenerate_coldkey(
            RegenerateFrom::Seed(zeroize::Zeroizing::new(vec![42; 32])),
            CryptoType::Ed25519,
            WriteOptions::hotkey(),
        )
        .await?;
    let plaintext = "private message π\n\u{0}done";
    let (parsed, mut ctx, sink) = context(
        &root,
        &[
            "wallet",
            "encrypt",
            "--message",
            plaintext,
            "--recipient",
            &account.to_string(),
        ],
    )?;
    local(&mut ctx, &parsed).await?;
    let encrypted = value(&sink)?;
    assert_eq!(encrypted["recipient"], account.to_string());
    let ciphertext = encrypted["ciphertext"].as_str().ok_or("ciphertext")?;
    let spaced = ciphertext
        .trim_start_matches("0x")
        .as_bytes()
        .chunks(2)
        .map(std::str::from_utf8)
        .collect::<Result<Vec<_>, _>>()?
        .join(" \n");
    let (parsed, mut ctx, sink) = context(&root, &["wallet", "decrypt", "--ciphertext", &spaced])?;
    local(&mut ctx, &parsed).await?;
    assert_eq!(value(&sink)?, json!({"message":plaintext}));
    for quiet in [false, true] {
        let (parsed, mut ctx, sink) =
            context(&root, &["wallet", "decrypt", "--ciphertext", ciphertext])?;
        ctx.globals.json = false;
        ctx.globals.quiet = quiet;
        ctx.output = Output::with_sink(
            OutputOptions {
                json_mode: false,
                quiet,
                network: None,
            },
            Arc::new(sink.clone()),
        );
        local(&mut ctx, &parsed).await?;
        assert_eq!(
            sink.text(Stream::Stdout)?,
            "decrypted\n  message: private message π\\n\\x00done\n"
        );
        assert!(sink.bytes(Stream::Stderr)?.is_empty());
    }
    let (parsed, mut ctx, sink) = context(
        &root,
        &["wallet", "decrypt", "--ciphertext", "bad", "--copy"],
    )?;
    fs::remove_file(wallet.reference().coldkey_path())?;
    let error = wallet::run(&mut ctx, group(&parsed)?, &mut PromptHistory::default())
        .await
        .err()
        .ok_or("copy/json must refuse")?;
    assert_eq!(error.code, 2);
    assert_eq!(error.message, "`--copy` does not apply in --json mode");
    assert!(sink.text(Stream::Stdout)?.is_empty());
    Ok(())
}

#[tokio::test]
async fn sdk_decrypt_reuses_authenticated_password_policy_and_refuses_non_utf8() -> TestResult {
    let root = Root::new()?;
    let wallet = Wallet::new("alice", "default", &root.0)?.with_password_sources(PasswordSources {
        password: Some(SecretString::new("fixture-password".into())),
        ..Default::default()
    });
    let account = wallet
        .regenerate_coldkey(
            RegenerateFrom::Seed(zeroize::Zeroizing::new(vec![43; 32])),
            CryptoType::Ed25519,
            WriteOptions::coldkey(),
        )
        .await?;
    let cipher = rtao_wallet::encrypt_message("hello", &account.to_string()).await?;
    assert_eq!(
        wallet
            .decrypt_message(&cipher.ciphertext, false)
            .await?
            .expose_secret(),
        "hello"
    );
    let wrong = Wallet::new("alice", "default", &root.0)?.with_password_sources(PasswordSources {
        password: Some(SecretString::new("wrong-fixture-password".into())),
        ..Default::default()
    });
    let error = wrong
        .decrypt_message(&cipher.ciphertext, false)
        .await
        .err()
        .ok_or("wrong password must fail")?;
    assert!(matches!(
        error,
        rtao_wallet::WalletError::WrongPassword { .. }
    ));
    assert!(!error.to_string().contains("wrong-fixture-password"));
    let invalid = Keypair::encrypt_for(&account.to_string(), &[0xff], 0)?;
    let error = wallet
        .decrypt_message(&hex::encode(invalid), false)
        .await
        .err()
        .ok_or("invalid UTF8 must fail")?;
    assert_eq!(
        error.to_string(),
        "crypto error: decrypted message is not valid UTF-8"
    );
    Ok(())
}

#[tokio::test]
async fn neuron_overview_reads_matched_zero_and_missing_metrics_at_one_hash() -> TestResult {
    let root = Root::new()?;
    let other_coldkey = AccountId([10; 32]);
    let wrong_hotkey = AccountId([11; 32]);
    let absent_hotkey = AccountId([12; 32]);
    root.public("alice", COLD)?;
    root.public("bob", other_coldkey)?;

    let mut state = FakeState::default();
    for (coldkey, hotkeys) in [
        (COLD, vec![HOT, OWNED]),
        (other_coldkey, vec![wrong_hotkey, absent_hotkey]),
    ] {
        state.seed_python(
            "SubtensorModule",
            "OwnedHotkeys",
            &[json!(coldkey)],
            json!(hotkeys),
        )?;
        for hotkey in hotkeys {
            state.seed_python(
                "SubtensorModule",
                "IsNetworkMember",
                &[json!(hotkey), json!(2)],
                json!(true),
            )?;
        }
    }
    for (uid, hotkey) in [HOT, OWNED, wrong_hotkey, absent_hotkey]
        .into_iter()
        .enumerate()
    {
        state.seed_python(
            "SubtensorModule",
            "Uids",
            &[json!(2), json!(hotkey)],
            json!(uid),
        )?;
    }
    state.seed_runtime(
        "NeuronInfoRuntimeApi",
        "get_neurons_lite",
        json!([
            {"uid":0, "netuid":2, "hotkey":HOT, "coldkey":COLD,
             "active":true, "validator_permit":true, "last_update":1,
             "stake":[[COLD,2_000_000_000u64]], "emission":500_000_000u64,
             "incentive":65535, "dividends":32768},
            {"uid":1, "netuid":2, "hotkey":OWNED, "coldkey":COLD,
             "active":false, "validator_permit":false, "last_update":0, "stake":[]},
            {"uid":2, "netuid":2, "hotkey":HOT, "coldkey":COLD,
             "active":true, "validator_permit":true, "last_update":1, "stake":[]}
        ]),
    )?;
    let (client, chain) = client(state).await?;
    for (args, count) in [
        (vec!["overview"], 2),
        (vec!["overview", "--wallet", "alice", "--netuid", "2"], 1),
        (
            vec!["overview", "--wallet", "bob", "--netuid", "2", "-a"],
            2,
        ),
    ] {
        let (parsed, mut ctx, sink) = context(&root, &args)?;
        let before = chain.requests().len();
        wallet::neuron_overview(
            &mut ctx,
            &client,
            group(&parsed)?,
            &mut PromptHistory::default(),
        )
        .await?;
        let output = value(&sink)?;
        let rows = output.as_array().ok_or("wallet array")?;
        assert_eq!(rows.len(), count);
        let hotkeys = rows[0]["hotkeys"].as_array().ok_or("hotkeys array")?;
        let registration = |hotkey: AccountId| -> Result<&Value, Box<dyn Error>> {
            hotkeys
                .iter()
                .find(|row| row["hotkey"] == json!(hotkey))
                .and_then(|row| row["registrations"].get(0))
                .ok_or_else(|| "missing registration".into())
        };
        let matched = registration(HOT)?;
        assert_eq!(matched["active"], true);
        assert_eq!(matched["validator_permit"], true);
        assert_eq!(matched["stake_alpha"], 2.0);
        assert_eq!(matched["emission_alpha"], 0.5);
        assert_eq!(matched["incentive"], 1.0);
        assert_eq!(matched["dividends"], 32768.0 / 65535.0);
        assert_eq!(matched["last_update"], 1);
        assert_eq!(matched["blocks_since_update"], 99);
        let zero = registration(OWNED)?;
        assert_eq!(zero["stake_alpha"], 0.0);
        assert_eq!(zero["active"], false);
        assert_eq!(zero["last_update"], 0);
        assert_eq!(zero["blocks_since_update"], Value::Null);
        if count == 2 {
            for hotkey in rows[1]["hotkeys"].as_array().ok_or("bob's hotkeys")? {
                let slot = hotkey["registrations"].get(0).ok_or("bob's registration")?;
                assert_eq!(slot["netuid"], 2);
                let uid = if hotkey["hotkey"] == json!(wrong_hotkey) {
                    2
                } else {
                    3
                };
                assert_eq!(slot["uid"], uid);
                for key in [
                    "active",
                    "validator_permit",
                    "stake",
                    "stake_alpha",
                    "emission",
                    "emission_alpha",
                    "incentive",
                    "dividends",
                    "last_update",
                    "blocks_since_update",
                ] {
                    assert_eq!(slot.get(key), Some(&Value::Null));
                }
            }
        }
        let mut hashes = std::collections::BTreeSet::new();
        let mut runtime_calls = 0;
        for request in &chain.requests()[before..] {
            assert!(!request.method.starts_with("author_"));
            let index = match request.method.as_str() {
                "state_getStorage" | "state_getStorageAt" | "state_queryStorageAt" => 1,
                "state_getKeysPaged" => 3,
                "state_call" if request.params[0] == "NeuronInfoRuntimeApi_get_neurons_lite" => {
                    runtime_calls += 1;
                    2
                }
                _ => continue,
            };
            hashes.insert(
                request
                    .params
                    .get(index)
                    .and_then(Value::as_str)
                    .ok_or("read lacks pinned hash")?
                    .to_owned(),
            );
        }
        assert_eq!(hashes.len(), 1);
        assert_eq!(runtime_calls, 1);
    }
    let (parsed, mut ctx, sink) = context(&root, &["overview", "--netuid", "2"])?;
    ctx.output = Output::with_sink(
        OutputOptions {
            json_mode: false,
            quiet: false,
            network: None,
        },
        Arc::new(sink.clone()),
    );
    ctx.output.update_token_symbols([(2, "ת".into())])?;
    wallet::neuron_overview(
        &mut ctx,
        &client,
        group(&parsed)?,
        &mut PromptHistory::default(),
    )
    .await?;
    let table = sink.text(Stream::Stdout)?;
    assert!(table.contains("overview — netuid 2"));
    assert!(table.contains("never"));
    assert!(table.contains("4 neurons  ·  1 subnet"));
    let rows = table
        .lines()
        .filter(|line| line.contains('ת'))
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 4);
    assert!(rows[0].contains("2.0000"));
    assert!(rows[0].contains("20m ago"));
    assert!(rows[1].contains("0.0000"));
    assert!(rows[2].contains("—"));
    assert!(rows[3].contains("—"));
    assert!(rows.iter().all(|row| row.ends_with('│')));
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn registrations_include_local_empty_and_chain_only_hotkeys_at_one_hash() -> TestResult {
    let root = Root::new()?;
    root.public("alice", COLD)?;
    let hotkeys = root.0.join("alice/hotkeys");
    fs::create_dir(&hotkeys)?;
    fs::write(
        hotkeys.join("worker10"),
        serde_json::to_vec(&json!({"ss58Address":HOT,"cryptoType":1}))?,
    )?;
    let mut state = FakeState::default();
    state.seed_python(
        "SubtensorModule",
        "OwnedHotkeys",
        &[json!(COLD)],
        json!([OWNED, HOT]),
    )?;
    state.seed_python(
        "SubtensorModule",
        "IsNetworkMember",
        &[json!(OWNED), json!(2)],
        json!(true),
    )?;
    state.seed_python(
        "SubtensorModule",
        "Uids",
        &[json!(2), json!(OWNED)],
        json!(0),
    )?;
    let (client, chain) = client(state).await?;
    let (parsed, mut ctx, sink) = context(&root, &["wallet", "registrations"])?;
    let before = chain.requests().len();
    wallet::run_with_client(
        &mut ctx,
        &client,
        group(&parsed)?,
        &mut PromptHistory::default(),
    )
    .await?;
    assert_eq!(
        value(&sink)?,
        json!([{"wallet":"alice","coldkey":COLD,"hotkeys":[
            {"name":"worker10","hotkey":HOT,"local":true,"registrations":[]},
            {"name":null,"hotkey":OWNED,"local":false,"registrations":[{"netuid":2,"uid":0}]}
        ]}])
    );
    let mut hashes = std::collections::BTreeSet::new();
    for request in &chain.requests()[before..] {
        assert!(!request.method.starts_with("author_"));
        if matches!(
            request.method.as_str(),
            "state_getStorage"
                | "state_getStorageAt"
                | "state_queryStorageAt"
                | "state_getKeysPaged"
        ) {
            let index = if request.method == "state_getKeysPaged" {
                3
            } else {
                1
            };
            hashes.insert(
                request
                    .params
                    .get(index)
                    .and_then(Value::as_str)
                    .ok_or("read lacks pinned hash")?
                    .to_owned(),
            );
        }
    }
    assert_eq!(hashes.len(), 1);
    assert_eq!(
        fs::read(root.0.join("alice/coldkey"))?,
        b"private-key sentinel must not be opened by reads or plans"
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn identity_and_empty_swap_check_use_public_reads_only() -> TestResult {
    let root = Root::new()?;
    root.public("alice", COLD)?;
    let mut state = FakeState::default();
    state.seed_python(
        "SubtensorModule",
        "IdentitiesV2",
        &[json!(COLD)],
        json!({"name":"Alice","url":"https://example.com"}),
    )?;
    let (client, chain) = client(state).await?;
    for (command, expected) in [
        (
            "get-identity",
            json!({"name":"Alice","url":"https://example.com","github_repo":"","image":"","discord":"","description":"","additional":""}),
        ),
        ("swap-check", json!({"status":"none"})),
    ] {
        let (parsed, mut ctx, sink) = context(&root, &["wallet", command])?;
        wallet::run_with_client(
            &mut ctx,
            &client,
            group(&parsed)?,
            &mut PromptHistory::default(),
        )
        .await?;
        assert_eq!(value(&sink)?, expected);
    }
    assert!(
        !chain
            .requests()
            .iter()
            .any(|r| r.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn swap_check_reports_the_recovery_lock_with_or_without_an_announcement() -> TestResult {
    let root = Root::new()?;
    root.public("alice", COLD)?;
    for announced in [false, true] {
        let mut state = FakeState::default();
        state.seed_python(
            "SubtensorModule",
            "ColdkeySwapDisputes",
            &[json!(COLD)],
            json!(0),
        )?;
        if announced {
            state.seed_python(
                "SubtensorModule",
                "ColdkeySwapAnnouncements",
                &[json!(COLD)],
                json!([0, format!("0x{}", "cd".repeat(32))]),
            )?;
        }
        let (client, chain) = client(state).await?;
        let (parsed, mut ctx, sink) = context(&root, &["wallet", "swap-check"])?;
        wallet::run_with_client(
            &mut ctx,
            &client,
            group(&parsed)?,
            &mut PromptHistory::default(),
        )
        .await?;
        let output = value(&sink)?;
        if announced {
            assert_eq!(output["execute_block"], 0);
            assert_eq!(output["blocks_remaining"], 0);
            assert_eq!(output["executable"], "now (waiting period elapsed)");
            assert_eq!(output["new_coldkey_hash"], format!("0x{}", "cd".repeat(32)));
            assert_eq!(output["disputed"], false);
            assert_eq!(output["dispute_block"], Value::Null);
            assert_eq!(output["recovery_locked"], true);
        } else {
            assert_eq!(
                output,
                json!({
                    "status": "recovery locked (no announcement)",
                    "recovery_locked": true,
                    "allowed": "announce, execute, or dispute a coldkey swap; shielded submission",
                })
            );
        }
        assert!(
            !chain
                .requests()
                .iter()
                .any(|r| r.method.starts_with("author_"))
        );
        client.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn transfer_preview_retains_native_exact_amount_and_never_reads_private_material()
-> TestResult {
    let root = Root::new()?;
    root.public("alice", COLD)?;
    let mut state = FakeState::default();
    state.seed_python(
        "System",
        "Account",
        &[json!(COLD)],
        json!({"data":{"free":10_000_000_000u64}}),
    )?;
    let (client, chain) = client(state).await?;
    let (parsed, mut ctx, sink) = context(
        &root,
        &[
            "wallet",
            "transfer",
            "--dest",
            &OWNED.to_string(),
            "--amount",
            "1.000000001",
            "--period",
            "64",
            "--dry-run",
            "--yes",
        ],
    )?;
    wallet::run_with_client(
        &mut ctx,
        &client,
        group(&parsed)?,
        &mut PromptHistory::default(),
    )
    .await?;
    let plan = value(&sink)?;
    assert_eq!(plan["args"]["amount_tao"], "1.000000001");
    assert_eq!(plan["args"]["dest_ss58"], OWNED.to_string());
    assert_eq!(
        fs::read(root.0.join("alice/coldkey"))?,
        b"private-key sentinel must not be opened by reads or plans"
    );
    assert!(
        chain
            .state()
            .lock()
            .map_err(|_| "state poisoned")?
            .submissions
            .is_empty()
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

fn seed_overview_availability(
    state: &mut FakeState,
    coldkey: AccountId,
    rows: &[(u16, u64, u64, u64)],
) -> TestResult {
    use rtao_core::{codec::Value as CoreValue, ops::runtime_api, runtime::TypeSpec};
    use rtao_testkit::fakes::json_to_core;
    let api = "StakeInfoRuntimeApi";
    let method = "get_stake_availability_for_coldkeys";
    let signature = runtime_api::runtime_api_method(&state.runtime, api, method)?;
    let input = runtime_api::encode_params(
        &state.runtime,
        api,
        signature,
        &[
            CoreValue::List(vec![CoreValue::Bytes(coldkey.0.to_vec())]),
            CoreValue::List(
                rows.iter()
                    .map(|(netuid, ..)| CoreValue::Int(i128::from(*netuid)))
                    .collect(),
            ),
        ],
    )?;
    let availability = rows
        .iter()
        .map(|(netuid, total, locked, available)| {
            Ok((
                CoreValue::Int(i128::from(*netuid)),
                json_to_core(&json!({"total":total,"locked":locked,"available":available}))?,
            ))
        })
        .collect::<Result<Vec<_>, Box<dyn Error>>>()?;
    let output = state.runtime.encode_spec(
        &TypeSpec::Id(signature.output),
        &CoreValue::Dict(vec![(
            CoreValue::Bytes(coldkey.0.to_vec()),
            CoreValue::Dict(availability),
        )]),
    )?;
    state.seed_runtime_encoded(format!("{api}_{method}"), input, output);
    Ok(())
}

#[tokio::test]
async fn overview_json_preserves_dust_positions_locks_root_yield_and_registered_uid() -> TestResult
{
    let root = Root::new()?;
    root.public("alice", COLD)?;
    let mut state = FakeState::default();
    state.seed_python(
        "SubtensorModule",
        "SubnetState",
        &[json!(1)],
        json!("Started"),
    )?;
    state.seed_python(
        "System",
        "Account",
        &[json!(COLD)],
        json!({"data":{"free":1_250_000_000u64}}),
    )?;
    state.seed_python("SubtensorModule", "Owner", &[json!(HOT)], json!(COLD))?;
    state.seed_python("SubtensorModule", "Owner", &[json!(OWNED)], json!(COLD))?;
    state.seed_python(
        "SubtensorModule",
        "Uids",
        &[json!(1), json!(HOT)],
        json!(17),
    )?;
    state.seed_python("SubtensorModule", "TokenSymbol", &[json!(1)], json!("Ω"))?;
    state.seed_runtime("StakeInfoRuntimeApi","get_stake_info_for_coldkeys",json!([[COLD,[
        {"hotkey":HOT,"coldkey":COLD,"netuid":1,"stake":3_000_000_000u64,"is_registered":true},
        {"hotkey":OWNED,"coldkey":COLD,"netuid":0,"stake":2_000_000_000u64,"is_registered":false},
        {"hotkey":OWNED,"coldkey":COLD,"netuid":1,"stake":2u64,"is_registered":false},
    ]]]))?;
    state.seed_runtime(
        "SwapRuntimeApi",
        "current_alpha_price_all",
        json!([{"netuid":1,"price":500_000_000}]),
    )?;
    state.seed_runtime(
        "BetaBasketRuntimeApi",
        "get_root_basket_owed",
        json!(250_000_000),
    )?;
    seed_overview_availability(
        &mut state,
        COLD,
        &[
            (0, 2_000_000_000, 0, 2_000_000_000),
            (1, 3_000_000_000, 2_000_000_000, 1_000_000_000),
        ],
    )?;
    let (client, chain) = client(state).await?;
    let (parsed, mut ctx, sink) = context(&root, &["wallet", "overview", "--netuid", "1"])?;
    wallet::run_with_client(
        &mut ctx,
        &client,
        group(&parsed)?,
        &mut PromptHistory::default(),
    )
    .await?;
    let rows = value(&sink)?;
    // The machine formatter uses Python's two-digit exponents. With
    // arbitrary_precision, serde_json Number equality retains that spelling.
    let dust_amount: Value = serde_json::from_str("2e-09")?;
    let dust_value: Value = serde_json::from_str("1e-09")?;
    let yields = json!({
        "accrued_basket_yield":"τ0.250000000", "accrued_basket_yield_tao":0.25,
        "root_staked":"τ2.000000000", "root_staked_tao":2.0,
        "personal_yield":0.125, "auto_claim":false,
    });
    let mut expected = json!({
        "wallet":"alice", "coldkey":COLD,
        "free":"τ1.250000000", "free_tao":1.25,
        "stake_value":"τ3.500000001", "stake_value_tao":3.500000001,
        "stake_value_basis":"spot price; excludes slippage/fees of an actual unstake",
        "locked_value":"τ1.000000000", "locked_value_tao":1.0,
        "locked_subnets":1, "positions":2,
        "stakes":[
            {
                "netuid":1, "hotkey":HOT, "stake":"3.000000000Ω", "stake_amount":3.0,
                "stake_unit":"alpha (netuid 1)", "value":"τ1.500000000", "value_tao":1.5,
                "registered":true, "uid":17, "subnet_state":"started",
                "locked":"2.000000000Ω", "locked_amount":2.0,
                "available":"1.000000000Ω", "available_amount":1.0,
            },
            {
                "netuid":1, "hotkey":OWNED, "stake":"0.000000002Ω", "stake_amount":dust_amount,
                "stake_unit":"alpha (netuid 1)", "value":"τ0.000000001", "value_tao":dust_value,
                "registered":false, "uid":null, "subnet_state":"started",
                "locked":"2.000000000Ω", "locked_amount":2.0,
                "available":"1.000000000Ω", "available_amount":1.0,
            },
        ],
    });
    let yield_fields = yields.as_object().ok_or("yield fields")?;
    for record in expected["stakes"].as_array_mut().ok_or("expected stakes")? {
        record
            .as_object_mut()
            .ok_or("expected position")?
            .extend(yield_fields.clone());
    }
    expected
        .as_object_mut()
        .ok_or("expected overview")?
        .extend(yield_fields.clone());
    assert_eq!(rows, json!([expected]));
    assert!(sink.text(Stream::Stderr)?.is_empty());
    assert!(
        !chain
            .requests()
            .iter()
            .any(|r| r.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn overview_human_groups_wallet_subtotals_and_lock_targets_without_repeating_availability()
-> TestResult {
    const BOB: AccountId = AccountId([10; 32]);
    const LOCK_TARGET: AccountId = AccountId([11; 32]);
    const DUST: AccountId = AccountId([12; 32]);
    let root = Root::new()?;
    root.public("alice", COLD)?;
    root.public("bob", BOB)?;
    let hotkeys = root.0.join("alice/hotkeys");
    fs::create_dir(&hotkeys)?;
    fs::write(
        hotkeys.join("local-worker"),
        serde_json::to_vec(&json!({"ss58Address":HOT,"cryptoType":1}))?,
    )?;
    let mut state = FakeState::default();
    state.seed_python(
        "SubtensorModule",
        "SubnetState",
        &[json!(1)],
        json!("PendingDissolution"),
    )?;
    state.seed_python(
        "SubtensorModule",
        "SubnetState",
        &[json!(2)],
        json!("Dissolving"),
    )?;
    for hotkey in [HOT, OWNED, DUST, LOCK_TARGET] {
        state.seed_python("SubtensorModule", "Owner", &[json!(hotkey)], json!(COLD))?;
    }
    state.seed_python(
        "SubtensorModule",
        "IdentitiesV2",
        &[json!(COLD)],
        json!({"name":"chain-validator"}),
    )?;
    state.seed_python("SubtensorModule", "TokenSymbol", &[json!(1)], json!("Ω"))?;
    state.seed_python("SubtensorModule", "TokenSymbol", &[json!(2)], json!("ש"))?;
    state.seed_python(
        "SubtensorModule",
        "Uids",
        &[json!(1), json!(HOT)],
        json!(17),
    )?;
    state.seed_python(
        "SubtensorModule",
        "Lock",
        &[json!(COLD), json!(1), json!(LOCK_TARGET)],
        json!({"locked_mass":2_000_000_000u64,"conviction":{"bits":0},"last_update":0}),
    )?;
    state.seed_python(
        "SubtensorModule",
        "DecayingLock",
        &[json!(COLD), json!(1)],
        json!(false),
    )?;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_coldkey_lock",
        json!({"locked_mass":2_000_000_000u64,"conviction":{"bits":0},"last_update":0}),
    )?;
    // Runtime order is deliberately different from subnet/stake display order.
    state.seed_runtime("StakeInfoRuntimeApi", "get_stake_info_for_coldkeys", json!([
        [COLD,[
            {"hotkey":OWNED,"coldkey":COLD,"netuid":2,"stake":7_000_000_000u64,"is_registered":false},
            {"hotkey":OWNED,"coldkey":COLD,"netuid":1,"stake":2_000_000_000u64,"is_registered":false},
            {"hotkey":HOT,"coldkey":COLD,"netuid":1,"stake":3_000_000_000u64,"is_registered":true},
            {"hotkey":DUST,"coldkey":COLD,"netuid":1,"stake":1u64,"is_registered":false},
            {"hotkey":HOT,"coldkey":COLD,"netuid":3,"stake":300_000u64,"is_registered":false},
            {"hotkey":DUST,"coldkey":COLD,"netuid":3,"stake":300_000u64,"is_registered":false},
        ]],
        [BOB,[{"hotkey":HOT,"coldkey":BOB,"netuid":1,"stake":4_000_000_000u64,"is_registered":false}]],
    ]))?;
    state.seed_runtime(
        "SwapRuntimeApi",
        "current_alpha_price_all",
        json!([
            {"netuid":1,"price":500_000_000}, {"netuid":2,"price":250_000_000},
            {"netuid":3,"price":1_000_000_000},
        ]),
    )?;
    state.seed_runtime("BetaBasketRuntimeApi", "get_root_basket_owed", json!(0))?;
    seed_overview_availability(
        &mut state,
        COLD,
        &[
            (1, 5_000_000_001, 2_000_000_000, 3_000_000_001),
            (2, 7_000_000_000, 0, 7_000_000_000),
            (3, 600_000, 0, 600_000),
        ],
    )?;
    seed_overview_availability(&mut state, BOB, &[(1, 4_000_000_000, 0, 4_000_000_000)])?;
    let (client, chain) = client(state).await?;
    for (quiet, dust) in [(false, false), (true, false), (false, true)] {
        let mut args = vec!["wallet", "overview", "--all"];
        if dust {
            args.push("--dust");
        }
        let (parsed, mut ctx, _) = context(&root, &args)?;
        ctx.globals.json = false;
        ctx.globals.quiet = quiet;
        ctx.books.addresses.extend([
            json!({"name":"contact-must-not-replace-local","address":HOT}),
            json!({"name":"lock\u{1b}[31mtarget","address":LOCK_TARGET}),
        ]);
        let sink = MemorySink::default();
        ctx.output = Output::with_sink(
            OutputOptions {
                json_mode: false,
                quiet,
                network: None,
            },
            Arc::new(sink.clone()),
        );
        // run_with_client bypasses AppContext::run_with's output setup.
        // Install the same client-loaded symbols on this replacement renderer.
        ctx.output.update_token_symbols(
            client
                .token_symbols()
                .await
                .into_iter()
                .map(|(netuid, symbol)| (netuid.get(), rtao_primitives::Symbol::new(symbol))),
        )?;
        // A stale presentation cache must not override the balance's own unit.
        ctx.output.update_token_symbols([(2, "Ψ".into())])?;
        wallet::run_with_client(
            &mut ctx,
            &client,
            group(&parsed)?,
            &mut PromptHistory::default(),
        )
        .await?;
        let text = sink.text(Stream::Stdout)?;
        let alice_one = text.find("alice · netuid 1 Ω").ok_or("alice subnet 1")?;
        let alice_two = text.find("alice · netuid 2 ש").ok_or("alice subnet 2")?;
        let bob_one = text.find("bob · netuid 1 Ω").ok_or("bob subnet 1")?;
        assert!(alice_one < alice_two && alice_two < bob_one);
        let first = &text[alice_one..alice_two];
        let second = &text[alice_two..bob_one];
        let bob = &text[bob_one..];
        assert!(first.contains("pending automatic payout"));
        assert!(first.contains("unavailable for manual unstaking"));
        assert!(second.contains("automatic payout in progress"));
        assert!(second.contains("unavailable for manual unstaking"));
        assert!(first.contains("5.000000001Ω"));
        assert!(first.contains("τ2.500000000"));
        assert!(second.contains("7.000000000ש"));
        assert!(second.contains("τ1.750000000"));
        assert!(!second.contains('Ψ'));
        let position = second
            .lines()
            .find(|s| s.contains(&OWNED.to_string()))
            .ok_or("position")?;
        assert!(position.contains("7.000000000") && position.contains("τ1.750000000"));
        assert!(position.ends_with("\u{2068}ש\u{2069}"), "{position:?}");
        assert_eq!(position.matches('ש').count(), 1);
        assert!(bob.contains("4.000000000Ω"));
        assert!(bob.contains("τ2.000000000"));
        assert_eq!(
            text.matches("2.000000000 locked · 3.000000001 free")
                .count(),
            1
        );
        assert!(first.contains("lock → lock\\x1b[31mtarget"));
        assert_eq!(
            first.matches("lock on lock\\x1b[31mtarget").count(),
            if dust { 3 } else { 2 }
        );
        assert!(!text.contains('\u{1b}'));
        assert!(
            first.find("local-worker").ok_or("local name")?
                < first.find("chain-validator").ok_or("chain name")?
        );
        assert!(!text.contains("contact-must-not-replace-local"));
        assert_eq!(
            first.lines().any(|line| line.contains("0.000000001")
                && line.contains(&DUST.to_string())
                && line.ends_with("\u{2068}Ω\u{2069}")),
            dust
        );
        assert_eq!(text.contains("alice · netuid 3"), dust);
        assert!(!text.contains("dust subnet"));
        assert!(!text.contains("dust position"));
        assert!(text.contains("total τ6.250600000  (spot, excl. slippage/fees)"));
        assert_eq!(
            sink.text(Stream::Stderr)?,
            if !quiet && !dust {
                "1 dust subnet and 1 dust position hidden (each < τ0.001, ≈ τ0.000600 total) — pass --dust to show\n"
            } else {
                ""
            }
        );
    }
    assert!(
        !chain
            .requests()
            .iter()
            .any(|request| request.method.starts_with("author_"))
    );
    assert_eq!(
        fs::read(root.0.join("alice/coldkey"))?,
        b"private-key sentinel must not be opened by reads or plans"
    );
    client.close().await;
    Ok(())
}

#[tokio::test]
async fn overview_human_subnet_stake_overflow_refuses_before_output_while_json_keeps_positions()
-> TestResult {
    let root = Root::new()?;
    root.public("alice", COLD)?;
    let mut state = FakeState::default();
    for hotkey in [HOT, OWNED] {
        state.seed_python("SubtensorModule", "Owner", &[json!(hotkey)], json!(COLD))?;
    }
    let amount = (u64::MAX / 2) + 1;
    state.seed_runtime(
        "StakeInfoRuntimeApi",
        "get_stake_info_for_coldkeys",
        json!([[COLD,[
            {"hotkey":HOT,"coldkey":COLD,"netuid":1,"stake":amount,"is_registered":false},
            {"hotkey":OWNED,"coldkey":COLD,"netuid":1,"stake":amount,"is_registered":false},
        ]]]),
    )?;
    state.seed_runtime(
        "SwapRuntimeApi",
        "current_alpha_price_all",
        json!([{ "netuid":1,"price":250_000_000 }]),
    )?;
    state.seed_runtime("BetaBasketRuntimeApi", "get_root_basket_owed", json!(0))?;
    seed_overview_availability(&mut state, COLD, &[(1, u64::MAX, 0, u64::MAX)])?;
    let (client, chain) = client(state).await?;
    let (parsed, mut ctx, sink) = context(&root, &["wallet", "overview"])?;
    wallet::run_with_client(
        &mut ctx,
        &client,
        group(&parsed)?,
        &mut PromptHistory::default(),
    )
    .await?;
    assert_eq!(
        value(&sink)?[0]["stakes"]
            .as_array()
            .ok_or("positions")?
            .len(),
        2
    );
    let (parsed, mut ctx, _) = context(&root, &["wallet", "overview"])?;
    ctx.globals.json = false;
    let sink = MemorySink::default();
    ctx.output = Output::with_sink(OutputOptions::default(), Arc::new(sink.clone()));
    let error = wallet::run_with_client(
        &mut ctx,
        &client,
        group(&parsed)?,
        &mut PromptHistory::default(),
    )
    .await
    .err()
    .ok_or("subnet sum must overflow")?;
    assert_eq!(error.code, 2);
    assert_eq!(error.message, "subnet stake exceeds native u64 rao");
    assert!(sink.text(Stream::Stdout)?.is_empty());
    assert!(sink.text(Stream::Stderr)?.is_empty());
    assert!(
        !chain
            .requests()
            .iter()
            .any(|request| request.method.starts_with("author_"))
    );
    client.close().await;
    Ok(())
}

fn unencrypted(options: WriteOptions) -> WriteOptions {
    WriteOptions {
        encrypt: false,
        password: None,
        ..options
    }
}

// D-156 (Python v488 wallet show/list --offline, wallet sign, transfer
// --hashed-descriptor and receiving destinations).
#[tokio::test]
async fn hashed_wallets_show_and_list_receiving_addresses_and_sign_messages_only_classically()
-> TestResult {
    use rtao_primitives::AuthorityType;
    use rtao_wallet::KeyScheme;
    let root = Root::new()?;
    let wallet = Wallet::new("alice", "default", &root.0)?;
    let cold = wallet
        .create_new_coldkey_as(
            None,
            KeyScheme::Authority(AuthorityType::HashedSr25519),
            unencrypted(WriteOptions::coldkey()),
        )
        .await?;
    wallet
        .create_new_hotkey_as(
            None,
            KeyScheme::Authority(AuthorityType::MlDsa65Fixed),
            unencrypted(WriteOptions::hotkey()),
        )
        .await?;
    let (parsed, mut ctx, sink) = context(&root, &["wallet", "show", "--offline"])?;
    local(&mut ctx, &parsed).await?;
    let shown = value(&sink)?;
    assert_eq!(shown["coldkey_ss58"], cold.account.to_string());
    assert_eq!(shown["coldkey_account_type"], "hashed");
    assert_eq!(shown["coldkey_signing_scheme"], "sr25519");
    assert_eq!(shown["coldkey_registration"], "not_checked");
    let receiving = shown["coldkey_receiving_address"]
        .as_str()
        .ok_or("receiving address")?
        .to_owned();
    assert_eq!(shown["coldkey_primary_address"], receiving);
    assert_eq!(shown["hotkey_account_type"], "standard");
    assert_eq!(shown["hotkey_signing_scheme"], "mldsa65");
    assert!(shown.get("hotkey_receiving_address").is_none());
    let (parsed, mut ctx, sink) = context(&root, &["wallet", "list", "--offline"])?;
    local(&mut ctx, &parsed).await?;
    let listed = value(&sink)?;
    let alice = &listed["coldkeys"][0];
    assert_eq!(alice["receiving_address"], receiving);
    assert_eq!(alice["registration"], "not_checked");
    assert_eq!(alice["account_type"], "hashed");
    // A standard post-quantum key never signs arbitrary messages, and that
    // refusal needs no chain.
    let (parsed, mut ctx, _) = context(
        &root,
        &["wallet", "sign", "--message", "hello", "--use-hotkey"],
    )?;
    let error = local(&mut ctx, &parsed)
        .await
        .err()
        .ok_or("post-quantum signing must refuse")?;
    assert!(error.to_string().contains("post-quantum"), "{error}");
    assert!(error.to_string().contains("rtao tx remark"));
    Ok(())
}

#[tokio::test]
async fn wallet_list_shares_finalized_registration_reads_and_preserves_public_addresses()
-> TestResult {
    use rtao_core::codec::{Value as ScaleValue, storage::storage_prefix};
    use rtao_primitives::{AuthorityType, receiving::descriptor_value};
    use rtao_testkit::FakeNode;
    use rtao_wallet::KeyScheme;

    let root = Root::new()?;
    let mut identities = Vec::new();
    for (name, seed) in [("alice", 72_u8), ("carol", 73), ("dave", 74), ("erin", 75)] {
        let wallet = Wallet::new(name, "default", &root.0)?;
        let account = wallet
            .regenerate_coldkey_as(
                RegenerateFrom::Seed(zeroize::Zeroizing::new(vec![seed; 32])),
                KeyScheme::Authority(AuthorityType::HashedSr25519),
                unencrypted(WriteOptions::coldkey()),
            )
            .await?;
        let descriptor = rtao_wallet::public_descriptor(&root.0.join(name).join("coldkeypub.txt"))?
            .ok_or("missing public descriptor")?;
        identities.push((account, descriptor));
    }
    fs::create_dir(root.0.join("bob"))?;
    let mut duplicate: Value =
        serde_json::from_slice(&fs::read(root.0.join("alice/coldkeypub.txt"))?)?;
    // Legacy public companions can contain recovery fields. The display
    // command must ignore them and use the validated public descriptor.
    duplicate["secretPhrase"] = json!("invalid fixture text");
    fs::write(
        root.0.join("bob/coldkeypub.txt"),
        serde_json::to_vec(&duplicate)?,
    )?;

    let mut state = FakeState::try_default()?;
    let entry = state
        .runtime
        .storage_entry("HashedAccounts", "Accounts")
        .ok_or("missing registry metadata")?;
    let prefix = format!("0x{}", hex::encode(storage_prefix(entry)));
    let malformed = state
        .runtime
        .storage_key(entry, &[ScaleValue::Str(identities[3].0.to_string())])?;
    let record = |descriptor: &[u8]| -> Result<Value, Box<dyn Error>> {
        Ok(
            json!({"descriptor": descriptor_value(descriptor)?, "generation": 0,
            "commitment": format!("0x{:064x}", 1)}),
        )
    };
    for index in [0, 2] {
        state.seed_python(
            "HashedAccounts",
            "Accounts",
            &[json!(identities[index].0)],
            record(&identities[0].1)?,
        )?;
    }
    state.seed_encoded(malformed, Some(vec![0xff]));
    let finalized = state.block;
    let hash = state
        .block_hash(finalized)
        .ok_or("missing finalized hash")?;
    state.advance(1);
    state.set_finalized(finalized)?;
    // Carol's registry entry is visible at best, but absent at finality.
    state.seed_python(
        "HashedAccounts",
        "Accounts",
        &[json!(identities[1].0)],
        record(&identities[1].1)?,
    )?;
    let node = FakeNode::with_state(Arc::new(Mutex::new(state))).await?;
    let (parsed, mut ctx, sink) = context(
        &root,
        &[
            "wallet",
            "list",
            "--network",
            node.url(),
            "--fallback-endpoints",
            "none",
            "--archive-endpoints",
            "none",
        ],
    )?;
    local(&mut ctx, &parsed).await?;
    let listed = value(&sink)?;
    let wallets = listed["coldkeys"].as_array().ok_or("missing coldkeys")?;
    assert_eq!(wallets.len(), 5);
    for (index, name, status) in [
        (0, "alice", "registered"),
        (0, "bob", "registered"),
        (1, "carol", "unregistered"),
        (2, "dave", "mismatch"),
        (3, "erin", "unavailable"),
    ] {
        let wallet = wallets
            .iter()
            .find(|wallet| wallet["coldkey"] == name)
            .ok_or(name)?;
        let (account, descriptor) = &identities[index];
        assert_eq!(wallet["ss58"], account.to_string());
        let receiving = rtao_core::keys::encode_hashed_receiving_address(descriptor)?;
        assert_eq!(wallet["primary_address"], receiving);
        assert_eq!(wallet["registration"], status);
        assert_eq!(
            wallet["registration_block_hash"],
            if status == "unavailable" {
                Value::Null
            } else {
                json!(hash)
            }
        );
    }
    let mut reads = std::collections::BTreeSet::new();
    for request in node.requests() {
        let keys = match request.method.as_str() {
            "state_getStorage" => std::slice::from_ref(&request.params[0]),
            "state_queryStorageAt" => request.params[0].as_array().ok_or("storage batch keys")?,
            _ => continue,
        };
        for key in keys
            .iter()
            .filter_map(Value::as_str)
            .filter(|key| key.starts_with(&prefix))
        {
            assert_eq!(request.params[1], hash);
            assert!(
                reads.insert(key.to_owned()),
                "duplicate registry read for {key}"
            );
        }
    }
    assert_eq!(reads.len(), 4);
    assert!(node.mutate_state(|state| state.submissions.is_empty()));
    tokio::time::timeout(std::time::Duration::from_secs(2), node.wait_for_closed(1)).await?;
    Ok(())
}

#[tokio::test]
async fn transfers_keep_receiving_destinations_and_accept_the_compatibility_descriptor()
-> TestResult {
    let root = Root::new()?;
    root.public("alice", COLD)?;
    let key = Keypair::from_seed(&[9; 32], rtao_core::keys::CRYPTO_HASHED)?;
    let receiving = rtao_core::keys::encode_hashed_receiving_address(&key.hashed_descriptor()?)?;
    let mut state = FakeState::default();
    state.seed_python(
        "System",
        "Account",
        &[json!(COLD)],
        json!({"data":{"free":10_000_000_000u64}}),
    )?;
    state.seed_python("AdminUtils", "HashedAccountsEnabled", &[], json!(true))?;
    let (client, chain) = client(state).await?;
    let (parsed, mut ctx, sink) = context(
        &root,
        &[
            "wallet",
            "transfer",
            "--dest",
            &receiving,
            "--amount",
            "1",
            "--dry-run",
            "--yes",
        ],
    )?;
    wallet::run_with_client(
        &mut ctx,
        &client,
        group(&parsed)?,
        &mut PromptHistory::default(),
    )
    .await?;
    let plan = value(&sink)?;
    assert_eq!(plan["args"]["dest_ss58"], receiving);
    // The compatibility option parses into the intent's field.
    let (parsed, _, _) = context(
        &root,
        &[
            "wallet",
            "announce-coldkey-swap",
            "--new-coldkey",
            &OWNED.to_string(),
            "--hashed-descriptor",
            "0x00",
        ],
    )?;
    let leaf = group(&parsed)?.subcommand().ok_or("leaf")?.1;
    assert_eq!(
        leaf.get_one::<String>("hashed_descriptor")
            .map(String::as_str),
        Some("0x00")
    );
    assert!(
        chain
            .state()
            .lock()
            .map_err(|_| "poisoned")?
            .submissions
            .is_empty()
    );
    client.close().await;
    Ok(())
}

// D-157 (Python v488 `AppContext.wallet_address`, `resolve_account` and
// `_resolve_stored_signatories`): a local key that needs registration resolves
// to its receiving address for intent fields and to its account for
// identities; saved multisig members are identities.
#[tokio::test]
async fn local_hashed_wallets_resolve_to_receiving_addresses_and_identities_to_accounts()
-> TestResult {
    use rtao_primitives::AuthorityType;
    use rtao_wallet::KeyScheme;
    let root = Root::new()?;
    let wallet = Wallet::new("alice", "default", &root.0)?;
    let cold = wallet
        .create_new_coldkey_as(
            None,
            KeyScheme::Authority(AuthorityType::HashedSr25519),
            unencrypted(WriteOptions::coldkey()),
        )
        .await?;
    wallet
        .create_new_hotkey_as(
            None,
            KeyScheme::Authority(AuthorityType::HashedEd25519),
            unencrypted(WriteOptions::hotkey()),
        )
        .await?;
    root.public("bob", COLD)?;
    let (_, mut ctx, _) = context(&root, &["wallet", "show", "--offline"])?;
    ctx.globals.wallet_name = "alice".into();
    let receiving = ctx
        .resolve_address_text("dest_ss58", Some("alice"))?
        .ok_or("receiving")?;
    assert!(rtao_primitives::receiving::is_receiving_address(&receiving));
    assert_eq!(
        rtao_primitives::receiving::parse_recipient(&receiving)?.account,
        cold.account
    );
    // The omitted own coldkey and hotkey default the same way.
    assert_eq!(
        ctx.resolve_address_text("coldkey_ss58", None)?,
        Some(receiving.clone())
    );
    let hotkey = ctx
        .resolve_address_text("hotkey_ss58", None)?
        .ok_or("hotkey")?;
    assert!(rtao_primitives::receiving::is_receiving_address(&hotkey));
    // Identity consumers take the account, from a name or the address itself.
    for value in [Some("alice"), Some(receiving.as_str()), None] {
        assert_eq!(
            ctx.resolve_account("coldkey_ss58", value)?,
            Some(cold.account)
        );
    }
    let mut history = PromptHistory::default();
    assert_eq!(
        ctx.resolve_target("coldkey_ss58", Some(&receiving), &mut history)?,
        Some(cold.account)
    );
    assert_eq!(
        ctx.resolve_target_text("coldkey_ss58", Some(&receiving), &mut history)?,
        Some(receiving.clone())
    );
    // A classical wallet keeps its SS58 account in both forms.
    assert_eq!(
        ctx.resolve_address_text("dest_ss58", Some("bob"))?,
        Some(COLD.to_string())
    );
    // A saved multisig naming a member by receiving address and another by
    // a hashed wallet name derives from the members' accounts.
    ctx.books.addresses = vec![json!({"name":"alice-contact","address":receiving})];
    ctx.books.multisigs = vec![
        json!({"name":"team","threshold":2,"signatories":[receiving, "bob"],"account_mode":"legacy"}),
        json!({"name":"named","threshold":2,"signatories":["alice", "bob"]}),
        json!({"name":"booked","threshold":2,"signatories":["alice-contact", "bob"]}),
    ];
    let (expected, _) = rtao_primitives::multisig_account_id(
        &[cold.account, COLD],
        2,
        rtao_primitives::AccountMode::Legacy,
    )?;
    for name in ["team", "named", "booked"] {
        assert_eq!(
            ctx.resolve_account("coldkey_ss58", Some(name))?,
            Some(expected),
            "{name}"
        );
    }
    // The wallet list derives the same group with member accounts.
    let (parsed, mut ctx, sink) = context(&root, &["wallet", "list", "--offline"])?;
    ctx.books.multisigs = vec![
        json!({"name":"team","threshold":2,"signatories":[receiving, "bob"],"account_mode":"legacy"}),
    ];
    local(&mut ctx, &parsed).await?;
    let listed = value(&sink)?;
    let team = &listed["multisigs"][0];
    assert_eq!(team["ss58"], json!(expected));
    assert_eq!(team["account_mode"], "legacy");
    assert_eq!(team["signatories"][0]["ss58"], json!(cold.account));
    Ok(())
}

// D-160 (Python v488 `wallet sign` with a hashed key): against chain state
// served by the fake node, a hashed SR25519 coldkey signs at the generation
// its finalized registration records and the signature verifies against its
// receiving address; an unregistered or mismatched registration refuses.
#[tokio::test]
async fn hashed_wallet_sign_reads_its_finalized_generation_from_chain_state() -> TestResult {
    use rtao_core::keys::{CRYPTO_HASHED, Keypair, encode_hashed_receiving_address};
    use rtao_primitives::{AuthorityType, receiving::descriptor_value};
    use rtao_signer::{AuthoritySigner, KeypairAuthoritySigner};
    use rtao_wallet::{KeyScheme, RegenerateFrom};
    let seed = [61u8; 32];
    let root = Root::new()?;
    let wallet = Wallet::new("alice", "default", &root.0)?;
    let account = wallet
        .regenerate_coldkey_as(
            RegenerateFrom::Seed(zeroize::Zeroizing::new(seed.to_vec())),
            KeyScheme::Authority(AuthorityType::HashedSr25519),
            unencrypted(WriteOptions::coldkey()),
        )
        .await?;
    let authority = KeypairAuthoritySigner::new(Keypair::from_seed(&seed, CRYPTO_HASHED)?)?;
    assert_eq!(authority.account(), account);
    let receiving = encode_hashed_receiving_address(authority.descriptor())?;
    let record = |descriptor: &[u8], generation: u64| -> Result<Value, Box<dyn Error>> {
        Ok(json!({
            "descriptor": descriptor_value(descriptor)?,
            "generation": generation,
            "commitment": format!("0x{}", hex::encode(authority.commitment(generation)?)),
        }))
    };
    let root = &root;
    let sign = |state: FakeState| async move {
        let (client, _chain) = client(state).await?;
        let (parsed, mut ctx, sink) =
            context(root, &["wallet", "sign", "--message", "hello hashed"])?;
        let result = wallet::run_with_client(
            &mut ctx,
            &client,
            group(&parsed)?,
            &mut PromptHistory::default(),
        )
        .await;
        client.close().await;
        Ok::<_, Box<dyn Error>>((result, sink))
    };
    // Registered at generation 2: the signature verifies for the address.
    let mut state = FakeState::default();
    state.seed_python("AdminUtils", "HashedAccountsEnabled", &[], json!(true))?;
    state.seed_python(
        "HashedAccounts",
        "Accounts",
        &[json!(account)],
        record(authority.descriptor(), 2)?,
    )?;
    let (result, sink) = sign(state).await?;
    result?;
    let signed = value(&sink)?;
    assert_eq!(signed["signer_address"], json!(account));
    let signature = signed["signed_message"].as_str().ok_or("signature")?;
    assert!(rtao_wallet::verify_message_as(
        "hello hashed",
        signature,
        &receiving,
        None
    )?);
    assert!(!rtao_wallet::verify_message_as(
        "another message",
        signature,
        &receiving,
        None
    )?);
    // Unregistered, or registered under another descriptor: refused.
    let other = KeypairAuthoritySigner::new(Keypair::from_seed(&[62; 32], CRYPTO_HASHED)?)?;
    for state in [FakeState::default(), {
        let mut state = FakeState::default();
        state.seed_python(
            "HashedAccounts",
            "Accounts",
            &[json!(account)],
            record(other.descriptor(), 2)?,
        )?;
        state
    }] {
        let (result, _) = sign(state).await?;
        let error = result.err().ok_or("unregistered key must refuse")?;
        assert!(error.message.contains("not registered"), "{error:?}");
    }
    Ok(())
}

// D-159 (Python v488 `output.wallet_detail` and `_wallet_node`): human wallet
// show and list put a key's receiving address first, its explorer account and
// what its registration status means for sharing, with one Type row per key.
#[tokio::test]
async fn hashed_wallet_human_views_label_both_address_forms_and_their_status() -> TestResult {
    use rtao_primitives::AuthorityType;
    use rtao_wallet::KeyScheme;
    let root = Root::new()?;
    let wallet = Wallet::new("alice", "default", &root.0)?;
    let cold = wallet
        .create_new_coldkey_as(
            None,
            KeyScheme::Authority(AuthorityType::HashedSr25519),
            unencrypted(WriteOptions::coldkey()),
        )
        .await?;
    for command in ["show", "list"] {
        let (parsed, mut ctx, sink) = context(&root, &["wallet", command, "--offline"])?;
        ctx.globals.json = false;
        ctx.output = Output::with_sink(
            OutputOptions {
                json_mode: false,
                quiet: false,
                network: Some("finney".into()),
            },
            Arc::new(sink.clone()),
        );
        local(&mut ctx, &parsed).await?;
        let text = sink.text(Stream::Stdout)?;
        let (receiving, account, info) = if command == "show" {
            (
                "coldkey Receiving address",
                "coldkey Account ID (SS58)",
                "coldkey Address info",
            )
        } else {
            (
                "Receiving address: ",
                "Account ID (SS58): ",
                "Address info: ",
            )
        };
        for expected in [
            receiving,
            account,
            info,
            "Registration not checked on finney",
        ] {
            assert!(text.contains(expected), "{command}: {expected}\n{text}");
        }
        assert!(text.contains(&cold.account.to_string()), "{text}");
        assert!(text.contains("sr25519, hashed"), "{text}");
        // The receiving address precedes the explorer account.
        assert!(text.find(receiving) < text.find(account), "{text}");
    }
    Ok(())
}

// D-159 (Python v488 `_resolve_signer_account_ref` and `_vault_account_address`):
// an external signer cannot be named by a receiving address, Polkadot Vault
// signs only standard Sr25519/Ed25519 wallets, and an Ed25519 wallet keeps its
// scheme for the Vault signer.
#[tokio::test]
async fn external_signers_refuse_receiving_addresses_and_vault_keeps_standard_schemes() -> TestResult
{
    use rtao_primitives::AuthorityType;
    use rtao_wallet::{KeyScheme, RegenerateFrom};
    let root = Root::new()?;
    let ed = Wallet::new("ed", "default", &root.0)?
        .regenerate_coldkey(
            RegenerateFrom::Seed(zeroize::Zeroizing::new(vec![5; 32])),
            CryptoType::Ed25519,
            unencrypted(WriteOptions::coldkey()),
        )
        .await?;
    Wallet::new("alice", "default", &root.0)?
        .create_new_coldkey_as(
            None,
            KeyScheme::Authority(AuthorityType::HashedSr25519),
            unencrypted(WriteOptions::coldkey()),
        )
        .await?;
    let key = Keypair::from_seed(&[9; 32], rtao_core::keys::CRYPTO_HASHED)?;
    let receiving = rtao_core::keys::encode_hashed_receiving_address(&key.hashed_descriptor()?)?;
    let (_, mut ctx, _) = context(&root, &["wallet", "show", "--offline"])?;
    ctx.globals.signer_backend = Some("vault".into());
    ctx.globals.wallet_name = "ed".into();
    assert_eq!(
        ctx.external_signer_account()?,
        Some((ed, CryptoType::Ed25519))
    );
    for (wallet, signer) in [("alice", None), ("ed", Some(receiving.clone()))] {
        ctx.globals.wallet_name = wallet.into();
        ctx.globals.signer_address = signer;
        let error = ctx
            .external_signer_account()
            .err()
            .ok_or("vault must refuse a hashed key")?;
        assert!(
            error.message.starts_with(
                "Polkadot Vault signing supports standard sr25519/ed25519 accounts only"
            ),
            "{error:?}"
        );
    }
    ctx.globals.signer_backend = Some("ledger".into());
    ctx.globals.signer_address = Some(receiving);
    let error = ctx
        .external_signer_address()
        .err()
        .ok_or("an external signer cannot be a receiving address")?;
    assert_eq!(
        error.message,
        "hashed receiving addresses cannot use an external signer backend"
    );
    Ok(())
}
