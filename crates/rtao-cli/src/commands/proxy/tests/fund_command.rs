use super::*;

#[tokio::test]
async fn controller_funding_uses_a_separate_wallet_and_finalized_deficit() -> TestResult {
    let parsed = parse(&[
        "rtao",
        "proxy",
        "fund",
        "--wallet",
        "owner",
        "--from-wallet",
        "payer",
        "--dry-run",
        "--json",
    ])?;
    let files = Files::new()?;
    let (mut ctx, sink, reads) = context(&parsed, Books::default(), false, &[])?;
    ctx.config_store = Some(rtao_client::config::Store::new(files.paths.clone()));
    ctx.globals.wallet_path = files.root.join("wallets");
    let payer = AccountId([22; 32]);
    for (name, id) in [("owner", SPAWNER), ("payer", payer)] {
        let dir = ctx.globals.wallet_path.join(name);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(
            dir.join("coldkeypub.txt"),
            serde_json::to_vec(&json!({"ss58Address":id,"cryptoType":1}))?,
        )?;
    }
    let mut state = FakeState::try_default()?;
    state.seed_python(
        "Proxy",
        "Proxies",
        &[json!(PURE)],
        json!([[{"delegate":SPAWNER,"proxy_type":"Any","delay":4}],0]),
    )?;
    state.seed_python(
        "System",
        "Account",
        &[json!(payer)],
        json!({"data":{"free":100_000_000_000_u64}}),
    )?;
    let chain = FakeChain::from_state(state);
    let client = client(chain.clone()).await?;
    let genesis = format!("0x{}", hex::encode(client.genesis().0));
    let binding = json!({"controller_wallet":"owner","controller_ss58":SPAWNER,"protected_ss58":PURE,
        "genesis_hash":genesis,"setup":{"status":"ready"},"coldkey_swap":{"status":"swapped"}});
    let path = files.paths.protected_accounts();
    std::fs::create_dir_all(path.parent().ok_or("binding directory")?)?;
    std::fs::write(path, serde_json::to_vec(&json!([binding]))?)?;
    let mut history = PromptHistory::default();
    let request = Request::from_matches(
        &mut ctx,
        parsed.subcommand().ok_or("proxy")?.1,
        &mut history,
    )?;
    let view = client.at(rtao_client::BlockRef::Finalized).await?;
    let queue = rtao_reads::reads::owner::proxy_announcements(&view, SPAWNER).await?;
    let expected = funding::estimate(&view, SPAWNER, PURE, &queue, true).await?["top_up_rao"]
        .as_u64()
        .ok_or("missing top up")?;
    assert!(expected > 0);
    assert!(
        execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            None,
            &mut history
        )
        .await?
        .is_none()
    );
    let preview: Value = serde_json::from_str(&sink.text(Stream::Stdout)?)?;
    assert_eq!(preview["signer_address"], json!(payer));
    assert_eq!(preview["op"], "transfer");
    let decimal = format!(
        "{}.{:09}",
        expected / 1_000_000_000,
        expected % 1_000_000_000
    );
    assert_eq!(preview["args"]["dest_ss58"], json!(SPAWNER));
    assert_eq!(preview["args"]["keep_alive"], true);
    assert_eq!(
        preview["args"]["amount_tao"],
        decimal.trim_end_matches('0').trim_end_matches('.')
    );
    assert_eq!(preview["ok"], true);
    let summary = preview["summary"].as_str().ok_or("summary")?;
    assert!(
        summary.contains(&decimal)
            && summary.contains(&payer.to_string())
            && summary.contains(&SPAWNER.to_string())
    );
    assert_eq!(ctx.globals.wallet_name, "owner");
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    assert!(
        chain
            .requests()
            .iter()
            .all(|r| !r.method.starts_with("author_submit"))
    );
    Ok(())
}

#[test]
fn funding_requires_two_explicit_wallets() -> TestResult {
    assert!(parse(&["rtao", "proxy", "fund", "--wallet", "owner"]).is_err());
    for args in [
        vec!["--from-wallet", "payer"],
        vec!["--wallet", "owner", "--from-wallet", "owner"],
    ] {
        let parsed = parse(&[&["rtao", "proxy", "fund"][..], args.as_slice()].concat())?;
        let (mut ctx, _, reads) = context(&parsed, Books::default(), false, &[])?;
        assert!(
            Request::from_matches(
                &mut ctx,
                parsed.subcommand().ok_or("proxy")?.1,
                &mut PromptHistory::default()
            )
            .is_err()
        );
        assert_eq!(reads.load(Ordering::SeqCst), 0);
    }
    Ok(())
}

#[tokio::test]
async fn funding_refuses_wrong_accounts_missing_grants_and_unfinished_swaps() -> TestResult {
    let parsed = parse(&[
        "rtao",
        "proxy",
        "fund",
        "--wallet",
        "owner",
        "--from-wallet",
        "payer",
        "--yes",
        "--json",
    ])?;
    for (case, reason) in [
        ("pending", "complete the coldkey migration"),
        ("unknown", "complete the coldkey migration"),
        ("redirected", "saved migration destination"),
        ("changed", "controller funding changed during review"),
        ("same-account", "separate funding account"),
        ("wrong-controller", "saved controller"),
        ("wrong-chain", "protected account"),
        ("missing-grant", "live Any grant"),
        ("swap", "resolve the controller"),
        ("locked", "resolve the controller"),
        ("funded", ""),
    ] {
        let files = Files::new()?;
        let (mut ctx, sink, reads) = context(&parsed, Books::default(), false, &[])?;
        ctx.config_store = Some(rtao_client::config::Store::new(files.paths.clone()));
        ctx.globals.wallet_path = files.root.join("wallets");
        let payer = if case == "same-account" {
            SPAWNER
        } else {
            AccountId([22; 32])
        };
        for (name, id) in [("owner", SPAWNER), ("payer", payer)] {
            let dir = ctx.globals.wallet_path.join(name);
            std::fs::create_dir_all(&dir)?;
            std::fs::write(
                dir.join("coldkeypub.txt"),
                serde_json::to_vec(&json!({"ss58Address":id,"cryptoType":1}))?,
            )?;
        }
        let mut state = FakeState::try_default()?;
        let kind = if case == "missing-grant" {
            "Staking"
        } else {
            "Any"
        };
        state.seed_python(
            "Proxy",
            "Proxies",
            &[json!(PURE)],
            json!([[{"delegate":SPAWNER,"proxy_type":kind,"delay":4}],0]),
        )?;
        if case == "swap" {
            state.seed_python(
                "SubtensorModule",
                "ColdkeySwapAnnouncements",
                &[json!(SPAWNER)],
                json!([100, format!("0x{}", "ab".repeat(32))]),
            )?;
        }
        if case == "locked" {
            state.seed_python(
                "SubtensorModule",
                "ColdkeySwapDisputes",
                &[json!(SPAWNER)],
                json!(0),
            )?;
        }
        if case == "funded" {
            state.seed_python(
                "System",
                "Account",
                &[json!(SPAWNER)],
                json!({"data":{"free":100_000_000_000_u64}}),
            )?;
        }
        let chain = FakeChain::from_state(state);
        let client = client(chain.clone()).await?;
        let genesis = if case == "wrong-chain" {
            format!("0x{}", "cd".repeat(32))
        } else {
            format!("0x{}", hex::encode(client.genesis().0))
        };
        let controller = if case == "wrong-controller" {
            payer
        } else {
            SPAWNER
        };
        let status = if case == "pending" {
            "submitted"
        } else {
            "swapped"
        };
        let swap = match case {
            "unknown" => Value::Null,
            "redirected" => json!({"status":status,"new_coldkey_ss58":payer}),
            _ => json!({"status":status}),
        };
        let path = files.paths.protected_accounts();
        std::fs::create_dir_all(path.parent().ok_or("binding directory")?)?;
        std::fs::write(
            path,
            serde_json::to_vec(
                &json!([{"controller_wallet":"owner","controller_ss58":controller,"protected_ss58":PURE,"genesis_hash":genesis,"coldkey_swap":swap}]),
            )?,
        )?;
        let mut history = PromptHistory::default();
        let request = Request::from_matches(
            &mut ctx,
            parsed.subcommand().ok_or("proxy")?.1,
            &mut history,
        )?;
        let change = ChangeBalance(chain.clone());
        let options = SubmissionOptions {
            hooks: if case == "changed" {
                Some(&change)
            } else {
                None
            },
            ..Default::default()
        };
        let result = execute(&mut ctx, &client, &request, options, None, &mut history).await;
        if case == "funded" {
            assert!(result?.is_none());
            let output: Value = serde_json::from_str(&sink.text(Stream::Stdout)?)?;
            assert_eq!(output["top_up_rao"], 0);
        } else {
            let err = result.err().ok_or("unsafe transfer")?;
            assert!(err.message.contains(reason), "{case}: {}", err.message);
        }
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        assert!(
            chain
                .requests()
                .iter()
                .all(|r| !r.method.starts_with("author_submit"))
        );
    }
    Ok(())
}

// Simulate a deposit after the preview was built, before key acquisition.
struct ChangeBalance(FakeChain);

impl crate::context::SubmissionHooks for ChangeBalance {
    fn review_plan<'a>(
        &'a self,
        _: &'a rtao_tx::Plan,
    ) -> rtao_signer::BoxFuture<'a, Result<Option<crate::context::PlanCheck>, CliError>> {
        Box::pin(async move {
            self.0
                .mutate_state(|state| {
                    state.seed_python(
                        "System",
                        "Account",
                        &[json!(SPAWNER)],
                        json!({"data":{"free":100_000_000_000_u64}}),
                    )
                })
                .map_err(failure)?;
            self.0.advance(4).map_err(failure)?;
            Ok(None)
        })
    }
    fn before_submit(&self) -> rtao_signer::BoxFuture<'_, Result<(), CliError>> {
        Box::pin(async { Err(CliError::failure("unexpected submission")) })
    }
    fn on_result<'a>(
        &'a self,
        _: &'a ExtrinsicResult,
    ) -> rtao_signer::BoxFuture<'a, Result<(), CliError>> {
        Box::pin(async { Err(CliError::failure("unexpected receipt")) })
    }
}
