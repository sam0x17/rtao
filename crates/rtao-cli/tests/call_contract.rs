// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/call.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/tests/unit/test_cli_commands.py @ e51a5410a594c9e9db91ea3cac66c093e0c832ce (Apache-2.0); modified by rtao.
//! Raw-call shield availability through parsed requests and fake transport.

use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use rtao_cli::{
    application::command_tree,
    books::Books,
    call::{self, RawCallRequest},
    context::AppContext,
    globals::Globals,
    output::{MemorySink, Output, OutputOptions, Stream},
    prompt::{PromptError, Terminal},
};
use rtao_client::{Client, ClientConfig, Network, View};
use rtao_primitives::{AccountId, CryptoType};
use rtao_signer::{
    BoxFuture, DynKeySource, KeyView, KeypairSigner, Signer, SignerError, SignerRole,
};
use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};
use serde_json::{Map, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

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

struct Keys {
    signer: KeypairSigner,
    unlocks: AtomicUsize,
}
impl KeyView for Keys {
    fn coldkey_address(&self) -> Result<AccountId, SignerError> {
        Ok(self.signer.account())
    }
    fn hotkey_address(&self) -> Result<AccountId, SignerError> {
        Ok(self.signer.account())
    }
    fn hotkey_public_key(&self) -> Result<[u8; 32], SignerError> {
        Ok(self.signer.account().0)
    }
}
impl DynKeySource for Keys {
    fn signer_for<'a>(
        &'a self,
        _: SignerRole,
    ) -> BoxFuture<'a, Result<Arc<dyn Signer>, SignerError>> {
        Box::pin(async {
            self.unlocks.fetch_add(1, Ordering::SeqCst);
            Ok(Arc::new(self.signer.clone()) as Arc<dyn Signer>)
        })
    }
}

fn request(
    target: &str,
    args: &str,
    forced: bool,
    extra: &[&str],
) -> Result<(AppContext, RawCallRequest, MemorySink), Box<dyn std::error::Error>> {
    request_with_root(target, args, forced, &[], extra)
}

fn request_with_root(
    target: &str,
    args: &str,
    forced: bool,
    root: &[&str],
    extra: &[&str],
) -> Result<(AppContext, RawCallRequest, MemorySink), Box<dyn std::error::Error>> {
    let mut argv = vec!["rtao"];
    argv.extend_from_slice(root);
    argv.extend(["call", target, "--args", args, "--yes"]);
    if forced {
        argv.push("--mev-shield");
    }
    argv.extend_from_slice(extra);
    let parsed = command_tree([call::command()]).try_get_matches_from(argv)?;
    let leaf = parsed.subcommand().ok_or("call command")?.1;
    let config = Map::new();
    let mut globals = Globals::resolve(
        &parsed,
        &config,
        Path::new("/isolated/raw-call-contract-no-user-home"),
        |_| None,
    )?;
    globals.apply_with_env(leaf, &["signer_backend"], |_| None)?;
    let mut ctx = AppContext::new(
        globals,
        config,
        Books::default(),
        Arc::new(Mutex::new(Box::new(NoTerminal))),
    );
    let sink = MemorySink::default();
    ctx.output = Output::new(OutputOptions::default(), Arc::new(sink.clone()));
    let request = RawCallRequest::from_matches(&ctx, leaf)?;
    Ok((ctx, request, sink))
}

// py: sdk/python/bittensor/cli/call.py::_honor_shield
#[tokio::test]
async fn absent_raw_shield_key_allows_only_the_unforced_default_to_submit() -> TestResult {
    for (target, forced, required) in [
        ("SubtensorModule.add_stake", false, false),
        ("SubtensorModule.add_stake", true, false),
        ("SubtensorModule.register_limit", false, true),
    ] {
        // Public deterministic fixture seed, never a wallet or private file.
        let keys = Keys {
            signer: KeypairSigner::from_seed(&[7; 32], CryptoType::Ed25519)?,
            unlocks: AtomicUsize::new(0),
        };
        let mut params = json!({"netuid":1,"hotkey":keys.signer.account()});
        if required {
            params["limit_price"] = json!(1);
        } else {
            params["amount_staked"] = json!(1);
        }
        let (ctx, request, sink) = request(target, &params.to_string(), forced, &[])?;
        assert_eq!(call::shield_policy_for_target(target), (true, required));
        let mut state = FakeState::try_default()?;
        let next_key = state
            .runtime
            .storage_entry("MevShield", "NextKey")
            .ok_or("NextKey metadata")?;
        let next_key = state.runtime.storage_key(next_key, &[])?;
        // This storage item is Optional<BoundedVec>; missing storage, rather
        // than an encoded empty vector, represents an inactive shield key.
        state.seed_encoded(next_key, None::<Vec<u8>>);
        state.seed_python(
            "System",
            "Account",
            &[json!(keys.signer.account())],
            json!({"data":{"free":10_000_000_000_u64}}),
        )?;
        let fake = FakeChain::from_state(state);
        let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
        config.track_heads = false;
        config.runtime_cache_dir = None;
        config.config_store = None;
        let client = Client::from_rpc(RpcClient::new(fake.clone()), config).await?;
        let checked: TestResult = async {
            let runtime = View::runtime(&client).await?;
            let result = call::execute_with(&ctx, &client, &keys, &request, "rtao call").await;
            let submissions = fake
                .state()
                .lock()
                .map_err(|_| "fixture state")?
                .submissions
                .clone();
            if forced || required {
                let error = result.err().ok_or("inactive shield must refuse")?;
                assert_eq!(error.code, 2);
                assert_eq!(
                    error.message,
                    "MEV shield is not active on this network (MevShield.NextKey is unset)"
                );
                let expected_help = if required {
                    format!("{target} cannot submit unshielded")
                } else {
                    "pass --no-mev-shield to submit unshielded".into()
                };
                assert_eq!(error.help.as_deref(), Some(expected_help.as_str()));
                assert_eq!(keys.unlocks.load(Ordering::SeqCst), 0);
                assert!(submissions.is_empty());
                assert!(
                    fake.requests()
                        .iter()
                        .all(|request| !request.method.starts_with("author_"))
                );
                assert!(!sink.text(Stream::Stderr)?.contains("submitting unshielded"));
            } else {
                assert!(result?.ok_or("raw receipt")?.success);
                assert_eq!(keys.unlocks.load(Ordering::SeqCst), 1);
                assert_eq!(submissions.len(), 1);
                let decoded = rtao_core::DynValue::new(
                    runtime.core().decode_extrinsic(&submissions[0], true)?,
                )
                .to_json();
                assert_eq!(decoded["call"]["call_module"], "SubtensorModule");
                assert_eq!(decoded["call"]["call_function"], "add_stake");
                assert!(submissions[0].ends_with(call::compose(&runtime, &request)?.as_bytes()));
                assert!(
                    sink.text(Stream::Stderr)?.contains(
                        "MEV shield is not active on this network — submitting unshielded"
                    )
                );
                let output = sink.text(Stream::Stdout)?;
                assert!(output.contains("submitted SubtensorModule.add_stake"));
                assert!(!output.contains("submitted SubtensorModule.add_stake [MEV-shielded]"));
            }
            Ok(())
        }
        .await;
        client.close().await;
        checked?;
    }
    Ok(())
}

#[tokio::test]
async fn coldkey_swap_checks_the_composed_destination_before_signing() -> TestResult {
    let keys = Keys {
        signer: KeypairSigner::from_seed(&[7; 32], CryptoType::Ed25519)?,
        unlocks: AtomicUsize::new(0),
    };
    let destination = AccountId([11; 32]);
    let other = AccountId([12; 32]);
    let alternate_prefix = destination.to_ss58(2);
    let wrong_address = other.to_string();
    let direct = json!({"destination_coldkey": destination}).to_string();
    let nested = json!({"calls": [{
        "module": "SubtensorModule",
        "function": "swap_coldkey",
        "params": {"destination_coldkey": destination}
    }]})
    .to_string();
    let intent = rtao_intents::SwapColdkey {
        new_coldkey_ss58: destination.to_string().parse()?,
        hashed_descriptor: None,
    };
    let mut state = FakeState::try_default()?;
    state.seed_python(
        "System",
        "Account",
        &[json!(keys.signer.account())],
        json!({"data":{"free":10_000_000_000_u64}}),
    )?;
    let fake = FakeChain::from_state(state);
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    let client = Client::from_rpc(RpcClient::new(fake.clone()), config).await?;

    let checked: TestResult = async {
        for (target, params) in [
            ("SubtensorModule.swap_coldkey", direct.as_str()),
            ("Utility.batch_all", nested.as_str()),
        ] {
            for (root, extra) in [
                (&[][..], &["--no-mev-shield"][..]),
                (
                    &[][..],
                    &["--no-mev-shield", "--confirm-destination", &wrong_address][..],
                ),
                (
                    &["--confirm-destination", alternate_prefix.as_str()][..],
                    &["--no-mev-shield", "--confirm-destination", ""][..],
                ),
            ] {
                let (ctx, request, _) = request_with_root(target, params, false, root, extra)?;
                let error = call::execute_with(&ctx, &client, &keys, &request, "rtao call")
                    .await
                    .err()
                    .ok_or("unconfirmed swap must refuse")?;
                assert_eq!(error.code, 2);
                assert!(error.message.contains("--confirm-destination"));
                if target == "SubtensorModule.swap_coldkey" {
                    let error = ctx
                        .submit_with(&client, &intent, &keys, false, None)
                        .await
                        .err()
                        .ok_or("unconfirmed intent must refuse")?;
                    assert!(error.message.contains("--confirm-destination"));
                }
            }
            let (ctx, request, _) =
                request(target, params, false, &["--no-mev-shield", "--dry-run"])?;
            assert!(
                call::execute_with(&ctx, &client, &keys, &request, "rtao call")
                    .await?
                    .is_none()
            );
            if target == "SubtensorModule.swap_coldkey" {
                assert!(
                    ctx.submit_with(&client, &intent, &keys, false, None)
                        .await?
                        .is_none()
                );
            }
        }
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 0);
        assert!(fake.mutate_state(|state| state.submissions.is_empty()));

        let (ctx, request, _) = request(
            "Utility.batch_all",
            &nested,
            false,
            &[
                "--no-mev-shield",
                "--confirm-destination",
                &alternate_prefix,
            ],
        )?;
        assert!(
            call::execute_with(&ctx, &client, &keys, &request, "rtao call")
                .await?
                .ok_or("confirmed raw receipt")?
                .success
        );
        assert!(
            ctx.submit_with(&client, &intent, &keys, false, None)
                .await?
                .ok_or("confirmed intent receipt")?
                .success
        );
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 2);
        assert_eq!(fake.mutate_state(|state| state.submissions.len()), 2);
        Ok(())
    }
    .await;
    client.close().await;
    checked
}

#[tokio::test]
async fn raw_registration_enforces_the_cap_and_shield_through_nested_calls() -> TestResult {
    let keys = Keys {
        signer: KeypairSigner::from_seed(&[7; 32], CryptoType::Ed25519)?,
        unlocks: AtomicUsize::new(0),
    };
    let mut state = FakeState::try_default()?;
    let next_key = state
        .runtime
        .storage_entry("MevShield", "NextKey")
        .ok_or("NextKey metadata")?;
    let next_key = state.runtime.storage_key(next_key, &[])?;
    state.seed_encoded(next_key, None::<Vec<u8>>);
    let fake = FakeChain::from_state(state);
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    let client = Client::from_rpc(RpcClient::new(fake.clone()), config).await?;

    let checked: TestResult = async {
        let hotkey = keys.signer.account();
        let uncapped = json!({"netuid": 1, "hotkey": hotkey});
        let legacy_pow = json!({
            "netuid": 1,
            "block_number": 1,
            "nonce": 0,
            "work": "0x",
            "hotkey": hotkey,
            "coldkey": hotkey
        });
        let nested_uncapped = json!({"calls": [{
            "module": "SubtensorModule",
            "function": "burned_register",
            "params": uncapped
        }]});
        let nested_capped = json!({"calls": [{
            "module": "SubtensorModule",
            "function": "register_limit",
            "params": {"netuid": 1, "hotkey": hotkey, "limit_price": 10}
        }]});
        let deferred = json!({
            "deposit": 1,
            "min_contribution": 1,
            "cap": 10,
            "end": 1000,
            "call": {"module": "Utility", "function": "batch_all", "params": nested_capped},
            "target_address": null
        });
        for (target, params, extra, expected) in [
            (
                "SubtensorModule.burned_register",
                uncapped,
                &[][..],
                "use SubtensorModule.register_limit",
            ),
            (
                "SubtensorModule.register",
                legacy_pow,
                &[][..],
                "use SubtensorModule.pow_register",
            ),
            (
                "Utility.batch_all",
                nested_uncapped,
                &[][..],
                "use SubtensorModule.register_limit",
            ),
            (
                "Utility.batch_all",
                nested_capped.clone(),
                &[][..],
                "MEV shield is not active",
            ),
            (
                "Utility.batch_all",
                nested_capped,
                &["--no-mev-shield"][..],
                "must be submitted MEV-shielded",
            ),
            (
                "Crowdloan.create",
                deferred,
                &[][..],
                "Crowdloan finalization cannot include burned registration",
            ),
        ] {
            let (ctx, raw, _) = request(target, &params.to_string(), false, extra)?;
            let error = call::execute_with(&ctx, &client, &keys, &raw, "rtao call")
                .await
                .err()
                .ok_or("registration must refuse before signing")?;
            assert_eq!(error.code, 2, "{target}");
            assert!(
                error.message.contains(expected),
                "{target}: {}",
                error.message
            );
        }
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 0);
        assert!(fake.mutate_state(|state| state.submissions.is_empty()));
        Ok(())
    }
    .await;
    client.close().await;
    checked
}

#[tokio::test]
async fn scheduled_pq_aura_refuses_implicit_clear_registration_in_cli_and_sdk() -> TestResult {
    let keys = Keys {
        signer: KeypairSigner::from_seed(&[7; 32], CryptoType::Ed25519)?,
        unlocks: AtomicUsize::new(0),
    };
    let mut state = FakeState::try_default()?;
    let next_key = state
        .runtime
        .storage_entry("MevShield", "NextKey")
        .ok_or("NextKey metadata")?;
    state.seed_encoded(state.runtime.storage_key(next_key, &[])?, None::<Vec<u8>>);
    state.seed_python("AdminUtils", "PqAuraFromSlot", &[], json!(0))?;
    state.seed_python(
        "System",
        "Account",
        &[json!(keys.signer.account())],
        json!({"data":{"free":10_000_000_000_u64}}),
    )?;
    let fake = FakeChain::from_state(state);
    let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
    config.track_heads = false;
    config.runtime_cache_dir = None;
    config.config_store = None;
    let client = Client::from_rpc(RpcClient::new(fake.clone()), config).await?;
    let checked: TestResult = async {
        let params = json!({"calls":[{
            "module":"Proxy",
            "function":"create_protected_pure",
            "params":{"proxy_type":"Any","delay":0,"index":0}
        }]})
        .to_string();
        let (ctx, raw, sink) = request("Utility.batch_all", &params, false, &[])?;
        let error = call::execute_with(&ctx, &client, &keys, &raw, "rtao call")
            .await
            .err()
            .ok_or("implicit clear registration must refuse")?;
        assert!(error.message.contains("scheduled PQ Aura rotation"));
        assert!(!sink.text(Stream::Stderr)?.contains("submitting unshielded"));
        let runtime = View::runtime(&client).await?;
        let composed = call::compose(&runtime, &raw)?;
        let executor = rtao_intents::executor(client.clone());
        let error = executor
            .submit_call_dyn(
                composed,
                &keys,
                SignerRole::Coldkey,
                &rtao_tx::ExecuteOptions::default(),
            )
            .await
            .err()
            .ok_or("implicit SDK routing must refuse")?;
        assert!(error.to_string().contains("scheduled PQ Aura rotation"));
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 0);
        assert!(fake.mutate_state(|state| state.submissions.is_empty()));

        let (ctx, clear, _) = request("Utility.batch_all", &params, false, &["--no-mev-shield"])?;
        let receipt = call::execute_with(&ctx, &client, &keys, &clear, "rtao call")
            .await?
            .ok_or("explicit clear receipt")?;
        assert!(receipt.success);
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 1);
        Ok(())
    }
    .await;
    client.close().await;
    checked
}
