// Derived from RaoFoundation/subtensor sdk/python/bittensor/{protected_account.py,cli/protected.py} @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/multisig_helpers.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
//! Inspect a saved controller binding and its finalized on-chain evidence.

use super::{TxRequest, failure, generated, journal, show_detail};
use crate::{
    books::{AccountLookup, FsAccountLookup, account_of},
    context::{AppContext, ExternalSignerFactory, SubmissionHooks, SubmissionOptions},
    error::CliError,
    prompt::PromptHistory,
};
use rtao_client::{
    BlockRef, Client, Inclusion, Snapshot,
    config::{Paths, read_bounded_json_file},
};
use rtao_primitives::{AccountId, json as exact_json};
use rtao_reads::reads::owner::{ProxyAnnouncement, ProxyDelegations, proxies, proxy_announcements};
use rtao_runtime::models::ProxyType;
use rtao_signer::BoxFuture;
use rtao_tx::{BuildCx, ExtrinsicResult, OriginView, Plan, SystemClock};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

pub(super) async fn show(
    ctx: &AppContext,
    client: &Client,
    paths: Paths,
    index: Option<u64>,
) -> Result<(), CliError> {
    let wallet = &ctx.globals.wallet_name;
    let genesis = format!("0x{}", hex::encode(client.genesis().0));
    let path = paths.protected_accounts().to_owned();
    let bindings = rtao_core::offload(move || load_bindings(&path))
        .await
        .map_err(failure)?
        .map_err(failure)?;
    let binding = binding_for(&bindings, wallet, &genesis)?.ok_or_else(|| {
        CliError::failure(format!(
            "no protected account saved for wallet {wallet:?} on this chain"
        ))
    })?;
    let protected = binding_account(binding, "protected_ss58")?;
    let controller = if binding["controller_ss58"].is_null() {
        ctx.resolve_account("coldkey_ss58", None)?
            .ok_or_else(|| CliError::failure("the binding has no saved controller account"))?
    } else {
        binding_account(binding, "controller_ss58")?
    };

    let saved = journal::scoped_rows(paths.proxy_announcements(), wallet, &genesis)
        .await?
        .into_iter()
        .filter(|row| {
            account(row, "real_ss58") == Some(protected)
                && account(row, "delegate_ss58") == Some(controller)
        })
        .collect::<Vec<_>>();
    let state = client.at(BlockRef::Finalized).await?;
    let (grants, announcements) = futures::try_join!(
        proxies(&state, protected),
        proxy_announcements(&state, controller),
    )?;
    let height = state.block().number;
    let delay = grant_delay(&grants, controller, ProxyType::Any);
    let live = announcements_for(&announcements.announcements, protected);
    // Saved execution must be able to select the live call by real account
    // and hash alone. The height and ordinal only identify journal rows.
    let mut commitment_counts = BTreeMap::new();
    for item in &live {
        *commitment_counts
            .entry(item.chain.call_hash.to_ascii_lowercase())
            .or_insert(0usize) += 1;
    }
    let summary = json!({
        "controller_wallet": wallet,
        "controller_ss58": controller,
        "protected_ss58": protected,
        "genesis_hash": genesis,
        "name": binding["name"],
        "saved_delay_blocks": binding["delay_blocks"],
        "live_any_delay_blocks": delay,
        "setup_status": binding["setup"]["status"],
        "coldkey_swap_status": binding["coldkey_swap"]["status"],
    });

    let block_hash = format!("0x{}", hex::encode(state.block().hash.0));
    // A live commitment does not specify the proxy type. Only an unambiguous
    // local match tells us which grant saved execution will request.
    let details = |item: &Announcement<'_>, row: Option<&Value>| {
        let kind = row.and_then(|row| saved_proxy_type(row).ok());
        let delay = kind.and_then(|kind| grant_delay(&grants, controller, kind));
        let mut evidence = item.details(height, kind, delay);
        let count = commitment_counts[&item.chain.call_hash.to_ascii_lowercase()];
        evidence["matching_commitments"] = json!(count);
        if count > 1 {
            evidence["execution_warning"] =
                json!("Duplicate call hash for this account. Saved execution is blocked.");
        }
        evidence
    };
    let mut payload = if let Some(index) = index {
        let mut matches = saved
            .iter()
            .filter(|row| journal::row_index(row) == Some(index));
        let row = matches.next().ok_or_else(|| {
            CliError::failure(format!(
                "no saved announcement #{index} for this protected account"
            ))
        })?;
        if matches.next().is_some() {
            return Err(CliError::failure(format!(
                "multiple saved announcements share index #{index} for this protected account"
            )));
        }
        let evidence = live.iter().find(|item| item.matches(row));
        json!({
            "protected": summary,
            "current_block": height,
            "block_hash": block_hash,
            "saved": row,
            "hash_match": journal::hash_matches(row)?,
            "on_chain": evidence.map(|item| details(item, item.unique_row(&saved))),
        })
    } else {
        let pending = live
            .iter()
            .map(|item| {
                let row = item.unique_row(&saved);
                let mut evidence = details(item, row);
                evidence["index"] = json!(row.and_then(journal::row_index));
                evidence
            })
            .collect::<Vec<_>>();
        let saved_only = saved
            .iter()
            .filter(|row| {
                matches!(
                    row["status"].as_str(),
                    Some("pending" | "submitting" | "awaiting_approval")
                ) && !live.iter().any(|item| item.matches(row))
            })
            .map(|row| {
                json!({
                    "index": journal::row_index(row),
                    "saved_status": row["status"],
                    "call_hash": row["call_hash"],
                })
            })
            .collect::<Vec<_>>();
        json!({
            "protected": summary,
            "current_block": height,
            "block_hash": block_hash,
            "proxy_grants": grants.proxies,
            "pending": pending,
            "saved_only": saved_only,
        })
    };
    // A queued transfer is not spendable until execution. Report it separately
    // from the finalized balance even if the fee quote is unavailable.
    payload["pending_controller_refills"] =
        pending_refills(&state, &live, &saved, controller, ctx.globals.json);
    // A missing quote must never hide a saved announcement or its live status.
    payload["controller_funding"] = super::funding::estimate(
        &state,
        controller,
        protected,
        &announcements,
        ctx.globals.json,
    )
    .await
    .unwrap_or_else(|error| json!({"controller":controller,"available":false,"error":error}));
    show_detail(ctx, &format!("protected account for {wallet}"), payload)
}

fn binding_for<'a>(
    bindings: &'a [Value],
    wallet: &str,
    genesis: &str,
) -> Result<Option<&'a Value>, CliError> {
    let mut scoped = bindings
        .iter()
        .filter(|row| journal::belongs_to(row, wallet, genesis));
    let binding = scoped.next();
    if scoped.next().is_some() {
        return Err(CliError::failure(format!(
            "multiple protected accounts saved for wallet {wallet:?} on this chain"
        )));
    }
    if binding.is_none()
        && bindings.iter().any(|row| {
            row["controller_wallet"].as_str() == Some(wallet)
                && !row["genesis_hash"].as_str().is_some_and(|hash| {
                    hash.len() == 66
                        && (hash.starts_with("0x") || hash.starts_with("0X"))
                        && hash[2..].bytes().all(|b| b.is_ascii_hexdigit())
                })
        })
    {
        return Err(CliError::failure(
            "the saved protected-account binding has no chain genesis or an invalid one",
        ));
    }
    Ok(binding)
}

// Preparation may read the protected origin. It must never install that
// origin as an immediate dispatch proxy, which would skip announcement policy.
async fn automatic_binding(ctx: &AppContext, client: &Client) -> Result<Option<Value>, CliError> {
    if ctx.globals.wallet_name.is_empty() || ctx.has_dispatch_proxy_override() {
        return Ok(None);
    }
    let Some(store) = &ctx.config_store else {
        return Ok(None);
    };
    let genesis = format!("0x{}", hex::encode(client.genesis().0));
    let path = store.paths().protected_accounts().to_owned();
    let bindings = rtao_core::offload(move || load_bindings(&path))
        .await
        .map_err(failure)?
        .map_err(failure)?;
    let Some(binding) = binding_for(&bindings, &ctx.globals.wallet_name, &genesis)? else {
        return Ok(None);
    };
    let setup_pending = if binding["setup"].is_null() {
        binding["coldkey_swap"]["status"] == "pending"
    } else {
        binding["setup"]["status"] != "ready"
    };
    if setup_pending {
        return Err(CliError::input(
            "protected-account setup is incomplete; complete it before preparing a transaction",
        ));
    }
    Ok(Some(binding.clone()))
}

pub(crate) async fn protected_owner(
    ctx: &AppContext,
    client: &Client,
) -> Result<Option<AccountId>, CliError> {
    automatic_binding(ctx, client)
        .await?
        .as_ref()
        .map(|binding| binding_account(binding, "protected_ss58"))
        .transpose()
}

// Keep controller-only plumbing direct (cli/protected.py PROTECTED_BYPASS_OPS).
// Until automatic instant grant selection and delayed announcement are
// supported, never let an implicit protected call spend from its controller.
pub(crate) async fn check_controller_dispatch(
    ctx: &AppContext,
    client: &Client,
    role: rtao_signer::SignerRole,
    op: &str,
) -> Result<(), CliError> {
    if role == rtao_signer::SignerRole::Hotkey
        || matches!(
            op,
            "announce_proxy_call"
                | "remove_proxy_announcement"
                | "reject_proxy_announcement"
                | "execute_proxy_announced"
                | "create_pure_proxy"
                | "swap_coldkey"
                | "swap_coldkey_announced"
                | "clear_coldkey_swap_announcement"
                | "dispute_coldkey_swap"
                | "release_own_coldkey_swap_destination_reservation"
        )
    {
        return Ok(());
    }
    if let Some(account) = protected_owner(ctx, client).await? {
        return Err(CliError::input(format!(
            "wallet {:?} controls protected account {account}; automatic protected routing is unavailable for {op}",
            ctx.globals.wallet_name,
        )).with_help("use the protected account's approved proxy or announcement flow. Use --proxy-for self only to act as the controller itself"));
    }
    Ok(())
}

/// Use the same protected dispatch for the public proof and its submission.
/// A delayed controller cannot carry this short-lived registration.
pub(crate) async fn pow_registration_context(
    ctx: &AppContext,
    client: &Client,
) -> Result<Option<AppContext>, CliError> {
    let Some(binding) = automatic_binding(ctx, client).await? else {
        return Ok(None);
    };
    let binding = &binding;
    if ctx
        .globals
        .force_proxy_type
        .as_deref()
        .is_some_and(|kind| kind != "Registration")
    {
        return Err(CliError::input(
            "protected PoW registration uses a zero-delay Registration proxy",
        ));
    }

    let protected = binding_account(binding, "protected_ss58")?;
    let controller = if ctx.globals.uses_external_signer()
        && ctx.books.multisig(&ctx.globals.wallet_name).is_none()
    {
        ctx.external_signer_public_account().await?
    } else {
        ctx.resolve_account("coldkey_ss58", None)?
    }
    .ok_or_else(|| {
        CliError::input("protected PoW registration requires a public controller account")
    })?;
    for field in ["controller_ss58", "allow_key_ss58"] {
        if !binding[field].is_null() && binding_account(binding, field)? != controller {
            return Err(CliError::input(
                "the selected signing account does not match the saved protected registration controller",
            ));
        }
    }
    let state = client.at(BlockRef::Finalized).await?;
    let grants = proxies(&state, protected).await?;
    if !grants.proxies.iter().any(|grant| {
        grant.delegate == controller
            && grant.proxy_type == ProxyType::Registration
            && grant.delay == 0
    }) {
        return Err(CliError::input(
            "PoW registration cannot wait behind this protected account's controller delay",
        )
        .with_help(
            "use burn registration or an explicitly installed zero-delay Registration proxy",
        ));
    }

    let mut routed = ctx.clone();
    routed.globals.proxy_for = Some(protected.to_string());
    routed.globals.force_proxy_type = Some("Registration".into());
    Ok(Some(routed))
}

pub(super) struct SavedExecution {
    request: TxRequest,
    announcement: journal::AnnouncementId,
    journal: PathBuf,
    force_proxy_type: ProxyType,
    bulk_row: Option<Value>,
}

pub(super) enum Ready {
    One(Box<SavedExecution>),
    Bulk(Vec<SavedExecution>),
}

pub(super) async fn prepare_saved_executions(
    ctx: &AppContext,
    client: &Client,
    paths: &Paths,
    index: Option<u64>,
    period: Option<u32>,
) -> Result<Ready, CliError> {
    if let Some(index) = index {
        let (row, announcement) = saved_announcement(ctx, client, paths, index).await?;
        let saved = saved_execution(&row, announcement, period, paths.proxy_announcements())?;
        saved
            .check_ready(&client.at(BlockRef::Finalized).await?)
            .await?;
        return Ok(Ready::One(Box::new(saved)));
    }
    let wallet = &ctx.globals.wallet_name;
    let genesis = format!("0x{}", hex::encode(client.genesis().0));
    let binding = saved_binding(paths, wallet, &genesis).await?;
    let protected = binding_account(&binding, "protected_ss58")?;
    let controller = binding_account(&binding, "controller_ss58")?;
    let rows = journal::scoped_rows(paths.proxy_announcements(), wallet, &genesis).await?;
    let state = client.at(BlockRef::Finalized).await?;
    let (grants, queue) = futures::try_join!(
        proxies(&state, protected),
        proxy_announcements(&state, controller),
    )?;
    let mut ready = Vec::new();
    let message = |text: &str| ctx.output.message(text).map_err(failure);
    let in_scope = |row: &Value| {
        account(row, "real_ss58") == Some(protected)
            && account(row, "delegate_ss58") == Some(controller)
    };
    let scoped: Vec<_> = rows.iter().filter(|row| in_scope(row)).collect();
    for row in &scoped {
        if row["status"] == "awaiting_approval"
            && let Some(index) = journal::row_index(row)
        {
            message(&format!("skipping #{index}: awaiting multisig approval"))?;
        }
    }
    for entry in announcements_for(&queue.announcements, protected) {
        let mut matches = scoped.iter().copied().filter(|row| entry.matches(row));
        let Some(row) = matches.next() else {
            message(&format!(
                "skipping unsaved announcement at block {}: no local plaintext",
                entry.chain.height
            ))?;
            continue;
        };
        let index = journal::row_index(row)
            .ok_or_else(|| CliError::input("a live announcement has no valid saved index"))?;
        if matches.next().is_some()
            || rows
                .iter()
                .filter(|item| journal::row_index(item) == Some(index))
                .count()
                != 1
        {
            return Err(CliError::input(format!(
                "multiple saved announcements match commitment or index #{index}"
            )));
        }
        if row["status"] == "awaiting_approval" {
            continue;
        }
        if row["status"] != "pending" || row["on_chain"] == false {
            message(&format!("skipping #{index}: no confirmed pending status"))?;
            continue;
        }
        if row["plaintext_missing"] == true || row["call_data"].is_null() {
            message(&format!("skipping #{index}: missing local plaintext"))?;
            continue;
        }
        let announcement = pending_announcement(row, index)?;
        check_live_commitment(&queue.announcements, &announcement)?;
        if possible_repeat(&rows, &announcement) {
            message(&format!(
                "skipping #{index}: possible repeat execution, review before using --index {index}"
            ))?;
            continue;
        }
        let mut saved = saved_execution(row, announcement, period, paths.proxy_announcements())?;
        let at = saved.executable_at(&grants)?;
        if state.block().number < at {
            message(&format!(
                "skipping #{index}: ready at finalized block {at} ({} blocks left)",
                at - state.block().number
            ))?;
            continue;
        }
        check_ordinary_call(&state, &row["call_data"])?;
        // Verify every ready declaration before the first signer is opened.
        // The proxy builder dispatches the inner call as the protected account.
        // Execution will repeat this check against the signing runtime.
        let intent = saved.request.intent()?;
        intent
            .as_dyn()
            .build_dyn(&BuildCx {
                view: &state,
                origin: OriginView::Account(controller),
                runtime: &state.block().runtime,
                clock: &SystemClock,
                spec: intent.spec(),
            })
            .await
            .map_err(|error| CliError::input(format!("announcement #{index}: {error}")))?;
        saved.bulk_row = Some(row.clone());
        ready.push(saved);
    }
    ready.sort_by_key(|saved| saved.announcement.index);
    Ok(Ready::Bulk(ready))
}

// The caller has already limited these rows to the wallet and genesis.
fn possible_repeat(rows: &[Value], announcement: &journal::AnnouncementId) -> bool {
    rows.iter().any(|row| {
        repeat_requires_review(row)
            && row["call_hash"]
                .as_str()
                .is_some_and(|hash| hash.eq_ignore_ascii_case(&announcement.hash))
            && account(row, "real_ss58") == Some(announcement.real)
            && account(row, "delegate_ss58") == Some(announcement.delegate)
    })
}

// Earlier journals could retire an announcement without ruling out an
// execution by another payer. An identical payload needs explicit selection.
fn repeat_requires_review(row: &Value) -> bool {
    row["status"] == "executed"
        || row["execution_uncertain"] == true
        || (row["execution_uncertain"] != false
            && (matches!(
                row["status"].as_str(),
                Some("gone" | "cancelled" | "execution_failed")
            ) || (row["status"] == "failed" && !row["action_receipt"].is_null())))
}

async fn saved_announcement(
    ctx: &AppContext,
    client: &Client,
    paths: &Paths,
    index: u64,
) -> Result<(Value, journal::AnnouncementId), CliError> {
    let wallet = &ctx.globals.wallet_name;
    let genesis = format!("0x{}", hex::encode(client.genesis().0));
    let binding = saved_binding(paths, wallet, &genesis).await?;
    let rows = journal::scoped_rows(paths.proxy_announcements(), wallet, &genesis).await?;
    let mut matching = rows
        .into_iter()
        .filter(|row| journal::row_index(row) == Some(index));
    let row = matching.next().ok_or_else(|| {
        CliError::input(format!(
            "no saved announcement #{index} for this wallet and chain"
        ))
    })?;
    if matching.next().is_some() {
        return Err(CliError::input(format!(
            "multiple saved announcements share index #{index}"
        )));
    }
    let announcement = pending_announcement(&row, index)?;
    if announcement.real != binding_account(&binding, "protected_ss58")?
        || (!binding["controller_ss58"].is_null()
            && announcement.delegate != binding_account(&binding, "controller_ss58")?)
    {
        return Err(CliError::input(format!(
            "announcement #{index} does not match the saved protected account and controller"
        )));
    }
    Ok((row, announcement))
}

pub(super) async fn saved_binding(
    paths: &Paths,
    wallet: &str,
    genesis: &str,
) -> Result<Value, CliError> {
    let path = paths.protected_accounts().to_owned();
    let bindings = rtao_core::offload(move || load_bindings(&path))
        .await
        .map_err(failure)?
        .map_err(failure)?;
    binding_for(&bindings, wallet, genesis)?
        .cloned()
        .ok_or_else(|| {
            CliError::input("the selected wallet has no protected account on this chain")
        })
}

fn pending_announcement(row: &Value, index: u64) -> Result<journal::AnnouncementId, CliError> {
    if !matches!(
        row["status"].as_str(),
        Some("pending" | "submitting" | "awaiting_approval")
    ) {
        return Err(CliError::input(format!(
            "announcement #{index} is no longer pending"
        )));
    }
    let announcement = journal::AnnouncementId::from_row(row).ok_or_else(|| {
        CliError::input("saved announcement has an incomplete chain or call identity")
    })?;
    if announcement.ordinal != 0 {
        return Err(CliError::input(
            "saved announcement selects a duplicate call hash",
        ));
    }
    Ok(announcement)
}

fn check_saved_call(row: &Value, index: u64) -> Result<(), CliError> {
    if journal::hash_matches(row)? != Some(true) {
        return Err(CliError::input(format!(
            "announcement #{index} has no valid saved call bytes matching its hash"
        )));
    }
    if let Some(category) = row["category"].as_str()
        && (matches!(category, "rotate-controller" | "delay-change")
            || category.starts_with("allow:")
            || category.starts_with("disallow:"))
    {
        return Err(CliError::input(
            "this announcement requires the protected account's lifecycle command",
        ));
    }
    Ok(())
}

fn saved_proxy_type(row: &Value) -> Result<ProxyType, CliError> {
    if row["force_proxy_type"].is_null() {
        Ok(ProxyType::Any)
    } else {
        serde_json::from_value(row["force_proxy_type"].clone())
            .map_err(|error| CliError::input(error.to_string()))
    }
}

pub(super) fn grant_delay(
    grants: &ProxyDelegations,
    delegate: AccountId,
    kind: ProxyType,
) -> Option<u32> {
    grants
        .proxies
        .iter()
        .filter(|grant| grant.delegate == delegate && grant.proxy_type == kind)
        .map(|grant| grant.delay)
        .min()
}

fn saved_execution(
    row: &Value,
    announcement: journal::AnnouncementId,
    period: Option<u32>,
    journal: &Path,
) -> Result<SavedExecution, CliError> {
    let force_proxy_type = saved_proxy_type(row)?;
    check_saved_call(row, announcement.index)?;
    let inner_args = if row["inner_args"].is_null() {
        json!({})
    } else {
        row["inner_args"].clone()
    };
    let request = TxRequest {
        op: "execute_proxy_announced",
        args: serde_json::Map::from_iter([
            ("real_ss58".into(), json!(announcement.real)),
            ("delegate_ss58".into(), json!(announcement.delegate)),
            ("inner_op".into(), row["inner_op"].clone()),
            ("inner_args".into(), inner_args),
            ("force_proxy_type".into(), json!(force_proxy_type)),
            ("announced_call_data".into(), row["call_data"].clone()),
            ("expected_call_hash".into(), json!(announcement.hash)),
            (
                "announced_spec_version".into(),
                row["runtime_spec_version"].clone(),
            ),
            (
                "announced_call_semantics".into(),
                row["call_semantics"].clone(),
            ),
        ]),
        period,
    };
    request.intent()?;
    Ok(SavedExecution {
        request,
        announcement,
        journal: journal.to_owned(),
        force_proxy_type,
        bulk_row: None,
    })
}

impl SavedExecution {
    // Another process can reconcile the journal while the user reviews an
    // earlier item. Never replace a reviewed row or expand the original batch.
    async fn check_bulk_row(&self) -> Result<(), CliError> {
        let Some(row) = &self.bulk_row else {
            return Ok(());
        };
        let rows = journal::scoped_rows(
            &self.journal,
            row["controller_wallet"]
                .as_str()
                .ok_or_else(|| CliError::input("missing controller wallet"))?,
            row["genesis_hash"]
                .as_str()
                .ok_or_else(|| CliError::input("missing genesis hash"))?,
        )
        .await?;
        let mut matches = rows
            .iter()
            .filter(|item| journal::row_index(item) == Some(self.announcement.index));
        if matches.next() != Some(row)
            || matches.next().is_some()
            || possible_repeat(&rows, &self.announcement)
        {
            return Err(CliError::input(
                "announcement journal changed during bulk execution. Review before executing again",
            ));
        }
        Ok(())
    }

    fn executable_at(&self, grants: &ProxyDelegations) -> Result<u64, CliError> {
        let live_delay = grant_delay(grants, self.announcement.delegate, self.force_proxy_type)
            .map(u64::from)
            .ok_or_else(|| CliError::input("the delegate no longer has the saved proxy grant"))?;
        self.announcement
            .announced_at
            .checked_add(live_delay)
            .ok_or_else(|| CliError::input("announcement delay exceeds the block number range"))
    }

    async fn check_ready(&self, state: &Snapshot) -> Result<(), CliError> {
        check_ordinary_call(state, &self.request.args["announced_call_data"])?;
        let (grants, queue) = futures::try_join!(
            proxies(state, self.announcement.real),
            proxy_announcements(state, self.announcement.delegate),
        )?;
        check_live_commitment(&queue.announcements, &self.announcement)?;
        let executable_at = self.executable_at(&grants)?;
        if state.block().number < executable_at {
            return Err(CliError::input(format!(
                "announcement #{} is ready at finalized block {executable_at}",
                self.announcement.index
            )));
        }
        Ok(())
    }
}

fn decode_saved_call(state: &Snapshot, call_data: &Value) -> Result<Value, CliError> {
    let data = call_data
        .as_str()
        .and_then(|data| data.strip_prefix("0x"))
        .ok_or_else(|| CliError::input("missing saved call bytes"))?;
    let bytes = hex::decode(data).map_err(failure)?;
    let decoded = state
        .block()
        .runtime
        .core()
        .decode_spec(&rtao_core::runtime::TypeSpec::Call, &bytes, true)
        .map_err(failure)?;
    Ok(rtao_core::codec::value::to_corpus_json(&decoded))
}

fn check_ordinary_call(state: &Snapshot, call_data: &Value) -> Result<(), CliError> {
    // Account management needs the lifecycle command's queue and record updates.
    if changes_proxy_grants(&decode_saved_call(state, call_data)?) {
        return Err(CliError::input(
            "a proxy grant change requires the protected account's lifecycle command",
        ));
    }
    Ok(())
}

fn same_commitment(item: &ProxyAnnouncement, announcement: &journal::AnnouncementId) -> bool {
    item.real == announcement.real && item.call_hash.eq_ignore_ascii_case(&announcement.hash)
}

fn check_live_commitment(
    queue: &[ProxyAnnouncement],
    announcement: &journal::AnnouncementId,
) -> Result<(), CliError> {
    let mut matching = queue
        .iter()
        .filter(|item| same_commitment(item, announcement));
    let live = matching.next().ok_or_else(|| {
        CliError::input(format!(
            "announcement #{} is absent from the proxy queue",
            announcement.index
        ))
    })?;
    if matching.next().is_some() || u64::from(live.height) != announcement.announced_at {
        return Err(CliError::input(format!(
            "announcement #{} is ambiguous or its inclusion block changed",
            announcement.index
        )));
    }
    Ok(())
}

fn changes_proxy_grants(call: &Value) -> bool {
    let mut pending = vec![call];
    while let Some(value) = pending.pop() {
        match value {
            Value::Object(fields) => {
                if fields.get("call_module").and_then(Value::as_str) == Some("Proxy")
                    && matches!(
                        fields.get("call_function").and_then(Value::as_str),
                        Some(
                            "add_proxy"
                                | "remove_proxy"
                                | "remove_proxies"
                                | "kill_pure"
                                | "kill_safe_pure"
                        )
                    )
                {
                    return true;
                }
                pending.extend(fields.values());
            }
            Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    false
}

pub(super) fn execution_context(
    ctx: &AppContext,
    fee_payer: Option<&str>,
) -> Result<AppContext, CliError> {
    payer_context(ctx, fee_payer, "--fee-payer")
}

pub(super) fn payer_context(
    ctx: &AppContext,
    fee_payer: Option<&str>,
    flag: &str,
) -> Result<AppContext, CliError> {
    let mut payer = ctx.clone();
    payer.globals.proxy_for = Some("self".into());
    payer.globals.force_proxy_type = None;
    if let Some(name) = fee_payer {
        let wallets = FsAccountLookup::new(payer.globals.wallet_path.clone()).map_err(failure)?;
        wallets.coldkey(name).map_err(failure)?;
        payer.globals.wallet_name = name.into();
        payer.globals.wallet_given = true;
        payer.globals.signer_backend = Some("wallet".into());
        payer.globals.signer_address = None;
        payer.globals.signatories.clear();
        if payer.books.multisig(name).is_some() {
            return Err(CliError::input(format!(
                "choose a single-key execution wallet with {flag}"
            )));
        }
    }
    Ok(payer)
}

pub(super) async fn execute_ready(
    ctx: &AppContext,
    client: &Client,
    ready: &Ready,
    fee_payer: Option<&str>,
    options: SubmissionOptions<'_>,
    external: Option<&dyn ExternalSignerFactory>,
    history: &mut PromptHistory,
) -> Result<Option<ExtrinsicResult>, CliError> {
    let saved = match ready {
        Ready::One(item) => {
            return execute_saved(ctx, client, item, fee_payer, options, external, history).await;
        }
        Ready::Bulk(items) => items,
    };
    if saved.is_empty() {
        if ctx.globals.json {
            ctx.output.value(&json!([])).map_err(failure)?;
        } else {
            ctx.output
                .message("no ready announcements")
                .map_err(failure)?;
        }
        return Ok(None);
    }
    for (completed, item) in saved.iter().enumerate() {
        let mut error =
            match execute_saved(ctx, client, item, fee_payer, options, external, history).await {
                Ok(_) if ctx.globals.dry_run => continue,
                Ok(Some(result))
                    if result.success
                        && result.inclusion == Inclusion::Finalized
                        && result
                            .events
                            .iter()
                            .any(|event| event.matches("Proxy", "ProxyExecuted")) =>
                {
                    continue;
                }
                Ok(_) => {
                    CliError::failure("execution has no verified successful finalized proxy result")
                }
                Err(error) => error,
            };
        error.message = format!(
            "bulk execution stopped at #{} after {completed} of {}. {}",
            item.announcement.index,
            saved.len(),
            error.message
        );
        return Err(error);
    }
    Ok(None)
}

async fn execute_saved(
    ctx: &AppContext,
    client: &Client,
    saved: &SavedExecution,
    fee_payer: Option<&str>,
    options: SubmissionOptions<'_>,
    external: Option<&dyn ExternalSignerFactory>,
    history: &mut PromptHistory,
) -> Result<Option<ExtrinsicResult>, CliError> {
    saved.check_bulk_row().await?;
    let mut payer = execution_context(ctx, fee_payer)?;
    let hook = AnnouncementGuard {
        action: Action::Execute(saved),
        client,
        forwarded: options.hooks,
    };
    generated::execute_tx(
        &mut payer,
        client,
        &saved.request,
        SubmissionOptions {
            hooks: Some(&hook),
            wait_for_finalization: true,
            bind_reviewed_call: true,
            ..options
        },
        external,
        history,
    )
    .await
}

pub(super) async fn cancel_saved(
    ctx: &AppContext,
    client: &Client,
    paths: &Paths,
    index: Option<u64>,
    options: SubmissionOptions<'_>,
    external: Option<&dyn ExternalSignerFactory>,
    history: &mut PromptHistory,
) -> Result<Option<ExtrinsicResult>, CliError> {
    if let Some(index) = index {
        let (row, announcement) = saved_announcement(ctx, client, paths, index).await?;
        check_saved_call(&row, index)?;
        let threshold = cancellation_threshold(multisig_controller(ctx)?, announcement.delegate)?;
        let state = client.at(BlockRef::Finalized).await?;
        check_ordinary_call(&state, &row["call_data"])?;
        let queue = proxy_announcements(&state, announcement.delegate).await?;
        check_live_commitment(&queue.announcements, &announcement)?;
        let saved = SavedCancellation {
            announcement,
            call_data: row["call_data"].clone(),
            threshold,
        };
        return submit_cancellation(ctx, client, paths, &saved, options, external, history).await;
    }

    let saved = prepare_bulk_cancellation(ctx, client, paths).await?;
    if saved.is_empty() {
        if ctx.globals.json {
            ctx.output.value(&json!([])).map_err(failure)?;
        } else {
            ctx.output
                .message("no pending announcements to cancel")
                .map_err(failure)?;
        }
        return Ok(None);
    }
    if !ctx.globals.dry_run {
        let indices = saved
            .iter()
            .map(|item| format!("#{}", item.announcement.index))
            .collect::<Vec<_>>()
            .join(", ");
        ctx.confirm(&format!(
            "Cancel all {} pending announcements ({indices})?",
            saved.len()
        ))?;
    }

    for (completed, item) in saved.iter().enumerate() {
        let mut error =
            match submit_cancellation(ctx, client, paths, item, options, external, history).await {
                Ok(_) if ctx.globals.dry_run => continue,
                Ok(Some(receipt)) if finalized_cancellation(&receipt, item.threshold) => continue,
                Ok(Some(receipt))
                    if receipt.success
                        && item.threshold.is_some_and(|threshold| threshold > 1)
                        && !crate::call::multisig_executed(&receipt) =>
                {
                    CliError::failure("cancellation is awaiting further multisig approvals")
                }
                Ok(_) => CliError::failure("cancellation has no verified finalized result"),
                Err(error) => error,
            };
        let message = format!(
            "bulk cancellation stopped at #{} after {completed} of {}",
            item.announcement.index,
            saved.len()
        );
        error.message = if error.message.is_empty() {
            message
        } else {
            format!("{message}. {}", error.message)
        };
        return Err(error);
    }
    Ok(None)
}

struct SavedCancellation {
    announcement: journal::AnnouncementId,
    call_data: Value,
    threshold: Option<u16>,
}

async fn prepare_bulk_cancellation(
    ctx: &AppContext,
    client: &Client,
    paths: &Paths,
) -> Result<Vec<SavedCancellation>, CliError> {
    let wallet = &ctx.globals.wallet_name;
    let genesis = format!("0x{}", hex::encode(client.genesis().0));
    let binding = saved_binding(paths, wallet, &genesis).await?;
    let protected = binding_account(&binding, "protected_ss58")?;
    let multisig = multisig_controller(ctx)?;
    let controller = if !binding["controller_ss58"].is_null() {
        binding_account(&binding, "controller_ss58")?
    } else if let Some((account, _)) = multisig {
        account
    } else {
        ctx.resolve_account("coldkey_ss58", None)?
            .ok_or_else(|| CliError::input("the binding has no saved controller account"))?
    };
    let threshold = cancellation_threshold(multisig, controller)?;
    let rows = journal::scoped_rows(paths.proxy_announcements(), wallet, &genesis).await?;
    let state = client.at(BlockRef::Finalized).await?;
    let queue = proxy_announcements(&state, controller).await?;
    let mut indices = BTreeMap::new();
    for index in rows.iter().filter_map(journal::row_index) {
        *indices.entry(index).or_insert(0usize) += 1;
    }
    let mut saved = Vec::new();
    for entry in announcements_for(&queue.announcements, protected) {
        let mut matching = rows.iter().filter(|row| {
            account(row, "real_ss58") == Some(protected)
                && account(row, "delegate_ss58") == Some(controller)
                && entry.matches(row)
        });
        let row = matching.next().ok_or_else(|| {
            CliError::input(format!(
                "unsaved announcement {} at block {} in the finalized proxy queue",
                entry.chain.call_hash, entry.chain.height
            ))
        })?;
        let index = journal::row_index(row)
            .ok_or_else(|| CliError::input("a live announcement has no valid saved index"))?;
        if matching.next().is_some() || indices.get(&index) != Some(&1) {
            return Err(CliError::input(format!(
                "multiple saved announcements match commitment or index #{index}"
            )));
        }
        let announcement = pending_announcement(row, index)?;
        check_live_commitment(&queue.announcements, &announcement)?;
        check_saved_call(row, index)?;
        check_ordinary_call(&state, &row["call_data"])?;
        saved.push(SavedCancellation {
            announcement,
            call_data: row["call_data"].clone(),
            threshold,
        });
    }
    saved.sort_by_key(|item| item.announcement.index);
    Ok(saved)
}

pub(super) fn multisig_controller(ctx: &AppContext) -> Result<Option<(AccountId, u16)>, CliError> {
    if ctx.books.multisig(&ctx.globals.wallet_name).is_none() {
        return Ok(None);
    }
    let group = crate::call::resolve_preset(ctx, &ctx.globals.wallet_name)?;
    let (account, _) = rtao_primitives::multisig_account_id(
        &group.signatories,
        group.threshold,
        group.account_mode,
    )
    .map_err(failure)?;
    Ok(Some((account, group.threshold)))
}

fn cancellation_threshold(
    multisig: Option<(AccountId, u16)>,
    controller: AccountId,
) -> Result<Option<u16>, CliError> {
    let Some((account, threshold)) = multisig else {
        return Ok(None);
    };
    ensure_cancel_account(account, controller)?;
    Ok(Some(threshold))
}

async fn submit_cancellation(
    ctx: &AppContext,
    client: &Client,
    paths: &Paths,
    saved: &SavedCancellation,
    options: SubmissionOptions<'_>,
    external: Option<&dyn ExternalSignerFactory>,
    history: &mut PromptHistory,
) -> Result<Option<ExtrinsicResult>, CliError> {
    let announcement = &saved.announcement;
    let request = TxRequest {
        op: "remove_proxy_announcement",
        args: serde_json::Map::from_iter([
            ("real_ss58".into(), json!(announcement.real)),
            ("call_hash".into(), json!(announcement.hash)),
        ]),
        period: None,
    };
    let hook = AnnouncementGuard {
        action: Action::Cancel {
            announcement,
            journal: paths.proxy_announcements(),
            call_data: &saved.call_data,
            threshold: saved.threshold,
        },
        client,
        forwarded: options.hooks,
    };
    let mut controller = ctx.clone();
    // The saved row identifies this wallet before the signing flow begins.
    controller.globals.wallet_given = true;
    controller.globals.proxy_for = Some("self".into());
    controller.globals.force_proxy_type = None;
    generated::execute_tx(
        &mut controller,
        client,
        &request,
        SubmissionOptions {
            hooks: Some(&hook),
            wait_for_finalization: true,
            bind_reviewed_call: true,
            ..options
        },
        external,
        history,
    )
    .await
}

fn finalized_cancellation(result: &ExtrinsicResult, threshold: Option<u16>) -> bool {
    result.success
        && result.inclusion == Inclusion::Finalized
        && cancellation_dispatched(
            threshold,
            result
                .events
                .iter()
                .map(|event| (event.module_id.as_str(), event.event_id.as_str())),
        )
}

// Threshold one dispatches immediately without MultisigExecuted. An
// approval alone never establishes cancellation, even if the queue later
// changes independently or the local controller settings have changed.
fn cancellation_dispatched<'a>(
    threshold: Option<u16>,
    events: impl Iterator<Item = (&'a str, &'a str)>,
) -> bool {
    let mut approval = false;
    for event in events {
        match event {
            ("Multisig", "MultisigExecuted") => return true,
            ("Multisig", "NewMultisig" | "MultisigApproval") => approval = true,
            _ => {}
        }
    }
    !approval && threshold.is_none_or(|threshold| threshold <= 1)
}

fn ensure_cancel_account(actual: AccountId, delegate: AccountId) -> Result<(), CliError> {
    if actual != delegate {
        return Err(CliError::input(
            "cancel the announcement with the account that announced it",
        ));
    }
    Ok(())
}

enum Action<'a> {
    Execute(&'a SavedExecution),
    Cancel {
        announcement: &'a journal::AnnouncementId,
        journal: &'a Path,
        call_data: &'a Value,
        threshold: Option<u16>,
    },
}

struct AnnouncementGuard<'a> {
    action: Action<'a>,
    client: &'a Client,
    forwarded: Option<&'a dyn SubmissionHooks>,
}

impl AnnouncementGuard<'_> {
    async fn persist(&self, result: &ExtrinsicResult) -> Result<(), CliError> {
        match self.action {
            Action::Execute(saved) => {
                journal::record_execution(&saved.journal, &saved.announcement, result).await
            }
            Action::Cancel {
                announcement,
                journal,
                threshold,
                ..
            } => {
                if !finalized_cancellation(result, threshold) {
                    return Ok(());
                }
                let hash = result.block_hash.ok_or_else(|| {
                    CliError::failure("finalized cancellation has no inclusion block")
                })?;
                let included = self.client.at_receipt(hash).await?;
                let parent_height = included.block().number.checked_sub(1).ok_or_else(|| {
                    CliError::failure("cancellation receipt unexpectedly points to genesis")
                })?;
                let parent = included
                    .client()
                    .at(BlockRef::Number(parent_height))
                    .await?;
                let (before, after) = futures::try_join!(
                    proxy_announcements(&parent, announcement.delegate),
                    proxy_announcements(&included, announcement.delegate),
                )?;
                check_live_commitment(&before.announcements, announcement)?;
                if after
                    .announcements
                    .iter()
                    .any(|item| same_commitment(item, announcement))
                {
                    return Err(CliError::failure(format!(
                        "announcement #{} remains in the finalized proxy queue",
                        announcement.index
                    )));
                }
                journal::record_cancellation(journal, announcement, result).await
            }
        }
    }
}

impl SubmissionHooks for AnnouncementGuard<'_> {
    fn before_submit(&self) -> BoxFuture<'_, Result<(), CliError>> {
        Box::pin(async {
            Err(CliError::failure(
                "saved announcement operation requires a reviewed call",
            ))
        })
    }

    fn before_submit_with_plan<'a>(
        &'a self,
        plan: &'a Plan,
    ) -> BoxFuture<'a, Result<(), CliError>> {
        Box::pin(async move {
            let finalized = self.client.at(BlockRef::Finalized).await?;
            match self.action {
                Action::Execute(saved) => {
                    saved.check_bulk_row().await?;
                    saved.check_ready(&finalized).await?;
                }
                Action::Cancel {
                    announcement,
                    call_data,
                    threshold,
                    ..
                } => {
                    if threshold.is_none() {
                        ensure_cancel_account(plan.signer_address, announcement.delegate)?;
                    }
                    check_ordinary_call(&finalized, call_data)?;
                    let queue = proxy_announcements(&finalized, announcement.delegate).await?;
                    check_live_commitment(&queue.announcements, announcement)?;
                    let best = self.client.at(BlockRef::Best).await?;
                    if best.block().hash != finalized.block().hash {
                        let queue = proxy_announcements(&best, announcement.delegate).await?;
                        check_live_commitment(&queue.announcements, announcement)?;
                    }
                }
            }
            if let Some(hooks) = self.forwarded {
                hooks.before_submit_with_plan(plan).await?;
            }
            Ok(())
        })
    }

    fn on_result<'a>(&'a self, result: &'a ExtrinsicResult) -> BoxFuture<'a, Result<(), CliError>> {
        Box::pin(async move {
            let persisted = self.persist(result).await;
            let forwarded = match self.forwarded {
                Some(hooks) => hooks.on_result(result).await,
                None => Ok(()),
            };
            persisted.and(forwarded)
        })
    }

    fn after_followup<'a>(
        &'a self,
        result: &'a ExtrinsicResult,
    ) -> BoxFuture<'a, Result<(), CliError>> {
        match self.forwarded {
            Some(hooks) => hooks.after_followup(result),
            None => Box::pin(async { Ok(()) }),
        }
    }
}

fn load_bindings(path: &Path) -> io::Result<Vec<Value>> {
    match read_bounded_json_file(path) {
        Ok(bytes) => exact_json::from_slice(&bytes).map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn account(row: &Value, field: &str) -> Option<AccountId> {
    account_of(row[field].as_str()?).ok()
}

pub(super) fn binding_account(row: &Value, field: &str) -> Result<AccountId, CliError> {
    account(row, field).ok_or_else(|| {
        CliError::failure(format!("the saved protected account has invalid {field}"))
    })
}

struct Announcement<'a> {
    chain: &'a ProxyAnnouncement,
    ordinal: u64,
}

impl Announcement<'_> {
    fn matches(&self, row: &Value) -> bool {
        row["call_hash"]
            .as_str()
            .is_some_and(|hash| hash.eq_ignore_ascii_case(&self.chain.call_hash))
            && row["announced_at_block"].as_u64() == Some(u64::from(self.chain.height))
            && match &row["announcement_ordinal"] {
                Value::Null => self.ordinal == 0,
                ordinal => ordinal.as_u64() == Some(self.ordinal),
            }
    }

    fn unique_row<'a>(&self, saved: &'a [Value]) -> Option<&'a Value> {
        let mut matches = saved.iter().filter(|row| self.matches(row));
        let row = matches.next()?;
        matches.next().is_none().then_some(row)
    }

    fn verified_data<'a>(&self, saved: &'a [Value]) -> Option<&'a Value> {
        let row = self.unique_row(saved)?;
        if row["plaintext_missing"] == true || journal::hash_matches(row).ok()? != Some(true) {
            return None;
        }
        row.get("call_data")
    }

    fn details(&self, height: u64, kind: Option<ProxyType>, delay: Option<u32>) -> Value {
        let executable_at = delay.map(|delay| u64::from(self.chain.height) + u64::from(delay));
        json!({
            "call_hash": self.chain.call_hash,
            "announced_at_block": self.chain.height,
            "announcement_ordinal": self.ordinal,
            "force_proxy_type": kind,
            "live_delay_blocks": delay,
            "executable_at_block": executable_at,
            "blocks_remaining": executable_at.map(|at| at.saturating_sub(height)),
            "delay_elapsed": executable_at.map(|at| height >= at),
        })
    }
}

/// Only count the exact live commitment. Local intent descriptions can be
/// stale or edited independently of the committed SCALE bytes.
fn pending_refills(
    state: &Snapshot,
    live: &[Announcement<'_>],
    saved: &[Value],
    controller: AccountId,
    json_mode: bool,
) -> Value {
    let mut total = super::funding::PendingRefills::default();
    for item in live {
        let call = item
            .verified_data(saved)
            .and_then(|data| decode_saved_call(state, data).ok());
        total.observe(call.as_ref(), controller);
    }
    total.report(json_mode)
}

fn announcements_for(rows: &[ProxyAnnouncement], protected: AccountId) -> Vec<Announcement<'_>> {
    let mut occurrences = BTreeMap::new();
    let mut matching = Vec::new();
    for chain in rows.iter().filter(|row| row.real == protected) {
        let ordinal = occurrences
            .entry((chain.height, chain.call_hash.as_str()))
            .or_insert(0);
        matching.push(Announcement {
            chain,
            ordinal: *ordinal,
        });
        *ordinal += 1;
    }
    matching.sort_by_key(|item| {
        (
            item.chain.height,
            item.chain.call_hash.as_str(),
            item.ordinal,
        )
    });
    matching
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_refill_requires_one_matching_preimage() {
        let chain = ProxyAnnouncement {
            real: AccountId([1; 32]),
            height: 7,
            call_hash: "0x01cf79da4945c370c68b265ef70641aaa65eaa8f5953e3900d97724c2c5aa095".into(),
        };
        let item = Announcement {
            chain: &chain,
            ordinal: 0,
        };
        let row = json!({"call_hash":chain.call_hash,"announced_at_block":7,"call_data":"0x0001"});
        assert_eq!(
            item.verified_data(std::slice::from_ref(&row)),
            Some(&row["call_data"])
        );
        assert!(item.verified_data(&[row.clone(), row.clone()]).is_none());
        for (key, value) in [
            ("call_data", Value::Null),
            ("call_data", json!("0x0002")),
            ("call_data", json!("0xzz")),
            ("plaintext_missing", json!(true)),
            ("announcement_ordinal", json!(1)),
            ("announced_at_block", json!(8)),
        ] {
            let mut altered = row.clone();
            altered[key] = value;
            assert!(item.verified_data(&[altered]).is_none());
        }
    }

    #[test]
    fn bulk_execution_skips_uncertain_and_legacy_repeats() {
        for status in [
            "gone",
            "cancelled",
            "failed",
            "execution_failed",
            "pending",
            "executed",
        ] {
            for receipt in [Value::Null, json!({"id":"previous"})] {
                for uncertain in [Value::Null, json!(false), json!(true)] {
                    let row = json!({"status":status,"action_receipt":receipt,"execution_uncertain":uncertain});
                    let legacy = match status {
                        "gone" | "cancelled" | "execution_failed" => true,
                        "failed" => !receipt.is_null(),
                        _ => false,
                    };
                    assert_eq!(
                        repeat_requires_review(&row),
                        status == "executed" || uncertain.as_bool().unwrap_or(legacy),
                        "{row}"
                    );
                }
            }
        }
    }

    #[test]
    fn cancellation_distinguishes_approval_only_from_execution() {
        let executed = ("Multisig", "MultisigExecuted");
        for threshold in [None, Some(1), Some(2)] {
            for name in ["NewMultisig", "MultisigApproval"] {
                let approved = ("Multisig", name);
                assert!(!cancellation_dispatched(
                    threshold,
                    [approved, ("Other", "MultisigExecuted")].into_iter()
                ));
                for events in [[approved, executed], [executed, approved]] {
                    assert!(cancellation_dispatched(threshold, events.into_iter()));
                }
            }
            assert_eq!(
                cancellation_dispatched(threshold, std::iter::empty()),
                threshold != Some(2)
            );
        }
    }

    #[test]
    fn saved_execution_detects_proxy_management_inside_committed_wrappers() {
        let inner = json!({"call_module":"Proxy","call_function":"remove_proxy","call_args":[]});
        let wrapped = json!({
            "call_module":"Utility","call_function":"batch_all",
            "call_args":[{"name":"calls","value":[inner]}]
        });
        assert!(changes_proxy_grants(&wrapped));
        assert!(!changes_proxy_grants(&json!({
            "call_module":"System","call_function":"remark_with_event","call_args":[]
        })));
    }
}
