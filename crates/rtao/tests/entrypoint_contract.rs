//! Exercise the real CLI entry point without network or native password access.
#![allow(clippy::unwrap_used)]
use rtao_client::config::ConfigFile;
use std::{
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Root(PathBuf);
impl Root {
    fn new() -> Result<Self, std::io::Error> {
        let base = std::env::var_os("RTAO_TEMP_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/cli-entrypoint-tests")
            });
        let path = base.join("tmp").join(format!(
            "entrypoint-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&path)?;
        Ok(Self(path))
    }
    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_rtao"));
        command.env("HOME", &self.0);
        command.stdin(Stdio::null());
        for (index, file) in ConfigFile::ALL.into_iter().enumerate() {
            command.env(
                file.environment(),
                self.0.join(format!("shared-{index}.json")),
            );
        }
        command
            .env_remove("BT_NETWORK")
            .env_remove("BT_WALLET")
            .env_remove("BT_WALLET_HOTKEY")
            .env_remove("BT_RETRY_FOREVER");
        command
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[test]
fn help_version_and_missing_raw_target_have_real_statuses() -> Result<(), Box<dyn std::error::Error>>
{
    let root = Root::new()?;
    let help = root.command().arg("--help").output()?;
    assert!(help.status.success());
    let text = String::from_utf8(help.stdout)?;
    assert!(text.contains("doctor"));
    assert!(text.contains("call"));
    assert!(text.contains(&format!("Docs: {}", rtao_catalog::py::DOCS_URL)));
    assert!(!text.contains("allow-raw"));
    let version = root.command().arg("--version").output()?;
    assert!(version.status.success());
    assert!(String::from_utf8(version.stdout)?.contains(rtao_core::BITTENSOR_CORE_TAG));
    let help = "pass the options explicitly, or run on a terminal to be prompted";
    for (args, message) in [
        (vec!["call", "--json"], "missing required option: `target`"),
        (vec!["--json", "call"], "missing required option: `target`"),
        (
            vec!["wallet", "decrypt", "--json"],
            "missing required option: `--ciphertext`",
        ),
        (
            vec!["misc", "weights", "reveal", "--json"],
            "missing required options: `--netuid`, `--uids`, `--weights`, `--salt`",
        ),
    ] {
        let missing = root.command().args(args).output()?;
        assert_eq!(missing.status.code(), Some(2));
        assert!(missing.stdout.is_empty());
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&missing.stderr)?,
            serde_json::json!({"error":message,"help":help})
        );
    }
    let missing = root.command().args(["call", "--quiet"]).output()?;
    assert_eq!(missing.status.code(), Some(2));
    assert!(missing.stdout.is_empty());
    let diagnostic = String::from_utf8(missing.stderr)?;
    assert!(diagnostic.contains("error: missing required option: `target`"));
    assert!(diagnostic.contains(help));
    assert!(!diagnostic.contains("skip the prompts"));
    assert!(std::fs::read_dir(&root.0)?.next().is_none());

    // Configured machine output follows the same path without a CLI flag.
    let config = root.0.join("shared-0.json");
    std::fs::write(&config, br#"{"json":true}"#)?;
    let missing = root.command().arg("call").output()?;
    assert_eq!(missing.status.code(), Some(2));
    assert!(missing.stdout.is_empty());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&missing.stderr)?,
        serde_json::json!({"error":"missing required option: `target`","help":help})
    );
    assert_eq!(std::fs::read(&config)?, br#"{"json":true}"#);
    std::fs::remove_file(config)?;
    Ok(())
}

#[test]
fn m5_families_and_hidden_aliases_are_registered_by_the_real_binary()
-> Result<(), Box<dyn std::error::Error>> {
    let root = Root::new()?;
    for (args, expected) in [
        (
            vec!["overview", "--help"],
            vec!["--all", "--netuid", "--wallet"],
        ),
        (
            vec!["stake", "--help"],
            vec!["move-swap", "transfer", "burn"],
        ),
        (
            vec!["st", "add", "--help"],
            vec!["--amount-tao", "--hotkey"],
        ),
        (vec!["proxy", "--help"], vec!["create", "execute", "kill"]),
        (
            vec!["multisig", "--help"],
            vec!["pending", "show", "remove"],
        ),
        (
            vec!["hparams", "set-take", "--help"],
            vec!["--take", "--hotkey"],
        ),
        (
            vec!["hparams", "buyback", "--help"],
            vec!["--limit-price", "--amount"],
        ),
    ] {
        let output = root.command().args(&args).output()?;
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout)?;
        for fragment in expected {
            assert!(text.contains(fragment), "{args:?} lacks {fragment}: {text}");
        }
    }
    assert!(std::fs::read_dir(&root.0)?.next().is_none());
    Ok(())
}

#[test]
fn m6_families_and_historical_aliases_reach_real_leaf_help()
-> Result<(), Box<dyn std::error::Error>> {
    let root = Root::new()?;
    for (args, expected) in [
        (
            vec!["root", "--help"],
            vec!["list", "claim", "allocate", "move", "swap", "register"],
        ),
        (
            vec!["rt", "swap", "--help"],
            vec!["--from", "--to", "--max-slippage", "--dry-run"],
        ),
        (
            vec!["subnet", "hyperparameters", "--help"],
            vec!["[NETUID]", "--netuid", "--name", "--json"],
        ),
        (
            vec!["conviction", "--help"],
            vec!["list", "targeting", "show", "add", "mode", "accept", "move"],
        ),
        (
            vec!["lock", "add", "--help"],
            vec!["--perpetual", "--amount-alpha", "--hotkey"],
        ),
        (
            vec!["misc", "collateral", "show", "--help"],
            vec!["--netuid", "--hotkey", "--coldkey", "--json"],
        ),
        (
            vec!["utils", "collateral", "show", "--help"],
            vec!["--netuid", "--hotkey", "--coldkey", "--json"],
        ),
        (
            vec!["collateral", "set_min", "--help"],
            vec!["--netuid", "--min-alpha", "--hotkey"],
        ),
        (
            vec!["query", "--help"],
            vec![
                "subnet-convictions",
                "root-baskets",
                "leases",
                "stake-availability",
            ],
        ),
    ] {
        let output = root.command().args(&args).output()?;
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8(output.stdout)?;
        for fragment in expected {
            assert!(text.contains(fragment), "{args:?} lacks {fragment}: {text}");
        }
    }
    let output = root.command().args(["--help"]).output()?;
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout)?;
    // Historical group clones remain callable without appearing beside the
    // canonical misc group in the public command list.
    assert!(
        !help
            .lines()
            .any(|line| line.trim_start().starts_with("collateral "))
    );
    assert!(std::fs::read_dir(&root.0)?.next().is_none());
    Ok(())
}

#[test]
fn historical_misc_alias_dispatches_and_rejects_bad_accounts_before_connection()
-> Result<(), Box<dyn std::error::Error>> {
    let root = Root::new()?;
    let output = root
        .command()
        .args([
            "utils",
            "collateral",
            "show",
            "--netuid",
            "1",
            "--hotkey",
            "missing-hotkey",
            "--json",
            "--wallet-path",
        ])
        .arg(&root.0)
        .output()?;
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let error = String::from_utf8(output.stderr)?;
    assert!(!error.contains("unknown command"), "{error}");
    assert!(
        error.contains("missing-hotkey") && error.contains("rtao wallet create"),
        "{error}"
    );
    assert!(std::fs::read_dir(&root.0)?.next().is_none());
    Ok(())
}
#[test]
fn invalid_raw_role_is_a_framework_diagnostic_and_never_connects()
-> Result<(), Box<dyn std::error::Error>> {
    let root = Root::new()?;
    let result = root
        .command()
        .args([
            "call",
            "System.remark",
            "--signer",
            "invalid-role",
            "--json",
        ])
        .output()?;
    assert_eq!(result.status.code(), Some(2));
    assert!(result.stdout.is_empty());
    let diagnostic = String::from_utf8(result.stderr)?;
    assert!(diagnostic.contains("invalid value"));
    assert!(diagnostic.contains("--signer"));
    assert!(std::fs::read_dir(&root.0)?.next().is_none());
    Ok(())
}

#[test]
fn doctor_verifies_the_canonical_workspace_through_the_binary()
-> Result<(), Box<dyn std::error::Error>> {
    let root = Root::new()?;
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../Cargo.toml")
        .canonicalize()?;
    let output = root
        .command()
        .current_dir(&root.0)
        .env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_TERM_COLOR", "always")
        .args(["doctor", "--manifest-path"])
        .arg(&manifest)
        .output()?;
    assert!(
        output.status.success(),
        "doctor failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout)?,
        format!(
            "Republished core and BLS lock verified for {}\n",
            manifest.display()
        )
    );
    assert!(output.stderr.is_empty());
    assert!(std::fs::read_dir(&root.0)?.next().is_none());
    Ok(())
}

#[test]
fn doctor_without_the_republished_core_fails_through_the_binary()
-> Result<(), Box<dyn std::error::Error>> {
    let root = Root::new()?;
    let manifest = root.0.join("Cargo.toml");
    std::fs::write(
        &manifest,
        "[workspace]\nmembers = [\"consumer\"]\nresolver = \"3\"\n",
    )?;
    // The workspace's own record names the republished core it must lock.
    std::fs::write(
        root.0.join("upstream.toml"),
        "[publish.core]\npackage = \"rtao-upstream-core\"\nversion = \"0.490.0\"\n[publish.w3f-bls]\npackage = \"rtao-upstream-w3f-bls\"\nversion = \"0.490.0\"\n",
    )?;
    std::fs::create_dir_all(root.0.join("consumer/src"))?;
    std::fs::write(
        root.0.join("consumer/Cargo.toml"),
        "[package]\nname = \"doctor-consumer\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
    )?;
    std::fs::write(root.0.join("consumer/src/lib.rs"), "")?;
    std::fs::write(
        root.0.join("Cargo.lock"),
        "version = 4\n[[package]]\nname = \"doctor-consumer\"\nversion = \"0.0.0\"\n",
    )?;
    let output = root
        .command()
        .current_dir(&root.0)
        .env("CARGO_NET_OFFLINE", "true")
        .args(["doctor", "--manifest-path"])
        .arg(&manifest)
        .output()?;
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let diagnostic = String::from_utf8(output.stderr)?;
    assert!(
        diagnostic.contains("Cargo.lock must contain exactly one rtao-upstream-core"),
        "{diagnostic}"
    );
    Ok(())
}

#[tokio::test]
async fn lending_reads_and_nested_intents_reach_the_installed_cli()
-> Result<(), Box<dyn std::error::Error>> {
    use rtao_primitives::{AccountId, DynBalance, NetUid};
    use rtao_testkit::{FakeNode, FakeState};
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};

    let root = Root::new()?;
    let owner = AccountId([1; 32]).to_string();
    let mut state = FakeState::try_default()?;
    let short = json!({
        "netuid": 7,
        "position": {"kind": "Lift", "q": 31, "proceeds": 13, "lifted_tao": 11, "collateral": 29,
                     "opened_at": 100, "charge_by": 107},
        "notional": 17, "rate_bps": 400, "ends_from": 110, "ends_by": 125,
        "custody": AccountId([2; 32]),
    });
    let api = "LendingRuntimeApi";
    state.seed_runtime(api, "market_v2", json!({
        "netuid": 7, "in_emission_set": true, "is_dissolving": false,
        "pool_tao": 11, "pool_alpha": 22, "spot_price": {"bits": 3u128 << 63},
        "staker_yield_bps": 30, "long_staker_yield_bps": 31, "base_rate_bps": 40,
        "synthetic_outstanding": 50, "short_proceeds_total": 60, "cap_room": 70,
        "residual_alpha": 80, "long_base_rate_bps": 90, "long_lift_total": 100, "long_cap_room": 110,
    }))?;
    state.seed_runtime(api, "position", short.clone())?;
    state.seed_runtime(api, "positions_of", json!([short]))?;
    for method in ["long_position", "buy_long_position"] {
        state.seed_runtime(api, method, Value::Null)?;
    }
    for method in ["longs_of", "buy_longs_of"] {
        state.seed_runtime(api, method, json!([]))?;
    }
    // Finney 600 Lending.CloseInsolvent in the pinned fixture metadata.
    state.seed_runtime(
        api,
        "quote_close_short",
        json!({"Err":{"Module":{"index":35,"error":[13,0,0,0]}}}),
    )?;
    let node = FakeNode::with_state(Arc::new(Mutex::new(state))).await?;
    let run = |args: &[&str]| {
        let mut cmd = root.command();
        cmd.args(["lending"]).args(args).args([
            "--network",
            node.url(),
            "--fallback-endpoints",
            "none",
            "--archive-endpoints",
            "none",
        ]);
        tokio::task::spawn_blocking(move || cmd.output())
    };
    let json_result = |result: std::process::Output| -> Result<Value, Box<dyn std::error::Error>> {
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        Ok(serde_json::from_slice(&result.stdout)?)
    };
    let params = json_result(run(&["params", "--json"]).await??)?;
    assert_eq!(params["short_funding"], "lift");
    assert_eq!(params["lending"]["apr_bps"], 1_800);
    let market = json_result(run(&["market", "--netuid", "7", "--json"]).await??)?;
    assert_eq!(market["spot_price"], 1.5);
    assert_eq!(market["shorting_enabled"], params["shorting_enabled"]);
    assert_eq!(
        market["pool_tao"],
        json!(DynBalance::from_rao(11, NetUid::ROOT))
    );
    let positions = json_result(run(&["positions", "--coldkey", &owner, "--json"]).await??)?;
    assert_eq!(positions.as_array().map(Vec::len), Some(1));
    assert_eq!(positions[0]["side"], "short");
    assert_eq!(positions[0]["kind"], "lift");
    let shown =
        json_result(run(&["show", "--netuid", "7", "--coldkey", &owner, "--json"]).await??)?;
    assert_eq!(shown["short"]["close"], json!({"error":"CloseInsolvent"}));
    assert_eq!(shown["borrow"], Value::Null);
    assert_eq!(shown["long"], Value::Null);
    let human = run(&["show", "--netuid", "7", "--coldkey", &owner]).await??;
    assert!(human.status.success());
    let human = String::from_utf8(human.stdout)?;
    assert!(human.contains("short on netuid 7"));
    assert!(human.contains("not possible (LEND-E013 CloseInsolvent)"));
    for (pallet, variant, has_lending_guide) in [(35, 12, true), (5, 2, false)] {
        node.mutate_state(|state| {
            state.seed_runtime(
                api,
                "quote_close_short",
                json!({"Err":{"Module":{"index":pallet,"error":[variant,0,0,0]}}}),
            )
        })?;
        let shown =
            json_result(run(&["show", "--netuid", "7", "--coldkey", &owner, "--json"]).await??)?;
        assert_eq!(
            shown["short"]["close"],
            json!({"error":"InsufficientBalance"})
        );
        let human = run(&["show", "--netuid", "7", "--coldkey", &owner]).await??;
        assert!(human.status.success());
        let human = String::from_utf8(human.stdout)?;
        assert!(human.contains("InsufficientBalance"), "{human}");
        assert_eq!(human.contains("LEND-E012"), has_lending_guide, "{human}");

        let mut query = root.command();
        query.args([
            "query",
            "quote-close-short",
            "--netuid",
            "7",
            "--coldkey",
            &owner,
            "--json",
            "--network",
            node.url(),
            "--fallback-endpoints",
            "none",
            "--archive-endpoints",
            "none",
        ]);
        let refused = tokio::task::spawn_blocking(move || query.output()).await??;
        assert_eq!(
            refused.status.code(),
            Some(1),
            "{}",
            String::from_utf8_lossy(&refused.stderr)
        );
        assert!(refused.stdout.is_empty());
        let stderr = String::from_utf8(refused.stderr)?;
        let diagnostic = stderr
            .find("\n{\n")
            .map_or(stderr.as_str(), |start| &stderr[start + 1..]);
        let error: Value = serde_json::from_str(diagnostic)
            .map_err(|error| format!("invalid quote diagnostic: {error}\n{stderr}"))?;
        assert_eq!(error["name"], "InsufficientBalance");
        assert_eq!(
            error["guide"]["code"].as_str(),
            has_lending_guide.then_some("LEND-E012")
        );
    }
    let requests = node.requests();
    assert!(
        requests
            .iter()
            .any(|request| request.params[0] == "LendingRuntimeApi_quote_close_short")
    );
    assert!(!requests.iter().any(|request| request.params[0]
        == "LendingRuntimeApi_quote_close_long"
        || request.params[0] == "LendingRuntimeApi_quote_close_buy_long"));
    assert!(node.mutate_state(|state| state.submissions.is_empty()));
    for (command, flag) in [
        (["short", "open"], "--alpha"),
        (["short", "open-with-root-stake"], "--hotkey"),
        (["borrow", "open"], "--tao"),
        (["long", "close"], "--netuid"),
    ] {
        let help = root
            .command()
            .arg("lending")
            .args(command)
            .arg("--help")
            .output()?;
        assert!(help.status.success(), "{command:?}");
        assert!(
            String::from_utf8(help.stdout)?.contains(flag),
            "{command:?}"
        );
    }
    Ok(())
}
