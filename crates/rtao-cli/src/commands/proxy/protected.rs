// Derived from RaoFoundation/subtensor sdk/python/bittensor/{protected_account.py,cli/protected.py} @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
//! Inspect a saved controller binding and its finalized on-chain evidence.

use super::{TxRequest, failure, generated, journal, show_detail};
use crate::{
    books::{AccountLookup, FsAccountLookup, account_of},
    context::{AppContext, ExternalSignerFactory, SubmissionHooks, SubmissionOptions},
    error::CliError,
    prompt::PromptHistory,
};
use rtao_client::{
    BlockRef, Client, Snapshot,
    config::{Paths, read_bounded_json_file},
};
use rtao_primitives::{AccountId, json as exact_json};
use rtao_reads::reads::owner::{ProxyAnnouncement, proxies, proxy_announcements};
use rtao_runtime::models::ProxyType;
use rtao_signer::BoxFuture;
use rtao_tx::{ExtrinsicResult, Plan};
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
    let delay = grants
        .proxies
        .iter()
        .filter(|grant| grant.delegate == controller && grant.proxy_type == ProxyType::Any)
        .map(|grant| grant.delay)
        .min();
    let live = announcements_for(&announcements.announcements, protected);
    let protected = json!({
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
    let payload = if let Some(index) = index {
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
            "protected": protected,
            "current_block": height,
            "block_hash": block_hash,
            "saved": row,
            "hash_match": journal::hash_matches(row)?,
            "on_chain": evidence.map(|item| item.details(height, delay)),
        })
    } else {
        let pending = live
            .iter()
            .map(|item| {
                let mut matches = saved.iter().filter(|row| item.matches(row));
                let index = matches.next().and_then(journal::row_index);
                let index = index.filter(|_| matches.next().is_none());
                let mut evidence = item.details(height, delay);
                evidence["index"] = json!(index);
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
            "protected": protected,
            "current_block": height,
            "block_hash": block_hash,
            "proxy_grants": grants.proxies,
            "pending": pending,
            "saved_only": saved_only,
        })
    };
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
            row["controller_wallet"].as_str() == Some(wallet) && row["genesis_hash"].is_null()
        })
    {
        return Err(CliError::failure(
            "the saved protected-account binding has no chain genesis",
        ));
    }
    Ok(binding)
}

/// Use the same protected dispatch for the public proof and its submission.
/// A delayed controller cannot carry this short-lived registration.
pub(crate) async fn pow_registration_context(
    ctx: &AppContext,
    client: &Client,
) -> Result<Option<AppContext>, CliError> {
    if ctx.has_dispatch_proxy_override() {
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
            "protected-account setup is incomplete; complete it before registering",
        ));
    }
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
}

pub(super) async fn prepare_saved_execution(
    ctx: &AppContext,
    client: &Client,
    paths: &Paths,
    index: u64,
    period: Option<u32>,
) -> Result<SavedExecution, CliError> {
    let wallet = &ctx.globals.wallet_name;
    let genesis = format!("0x{}", hex::encode(client.genesis().0));
    let path = paths.protected_accounts().to_owned();
    let bindings = rtao_core::offload(move || load_bindings(&path))
        .await
        .map_err(failure)?
        .map_err(failure)?;
    let binding = binding_for(&bindings, wallet, &genesis)?.ok_or_else(|| {
        CliError::input("the selected wallet has no protected account on this chain")
    })?;
    let rows = journal::scoped_rows(paths.proxy_announcements(), wallet, &genesis).await?;
    let mut matching = rows
        .iter()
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
    let saved = saved_execution(row, binding, index, period, paths.proxy_announcements())?;
    saved
        .check_ready(&client.at(BlockRef::Finalized).await?)
        .await?;
    Ok(saved)
}

fn saved_execution(
    row: &Value,
    binding: &Value,
    index: u64,
    period: Option<u32>,
    journal: &Path,
) -> Result<SavedExecution, CliError> {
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
    if announcement.real != binding_account(binding, "protected_ss58")?
        || (!binding["controller_ss58"].is_null()
            && announcement.delegate != binding_account(binding, "controller_ss58")?)
    {
        return Err(CliError::input(format!(
            "announcement #{index} does not match the saved protected account and controller"
        )));
    }
    if journal::hash_matches(row)? != Some(true) {
        return Err(CliError::input(format!(
            "announcement #{index} has no valid saved call bytes matching its hash"
        )));
    }
    if announcement.ordinal != 0 {
        return Err(CliError::input(
            "saved announcement selects a duplicate call hash",
        ));
    }
    let force_proxy_type = if row["force_proxy_type"].is_null() {
        ProxyType::Any
    } else {
        serde_json::from_value(row["force_proxy_type"].clone())
            .map_err(|error| CliError::input(error.to_string()))?
    };
    if let Some(category) = row["category"].as_str()
        && (matches!(category, "rotate-controller" | "delay-change")
            || category.starts_with("allow:")
            || category.starts_with("disallow:"))
    {
        return Err(CliError::input(
            "this announcement requires the protected account's lifecycle command",
        ));
    }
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
    })
}

impl SavedExecution {
    async fn check_ready(&self, state: &Snapshot) -> Result<(), CliError> {
        // Account management needs the lifecycle command's queue and record
        // updates. Check the committed call, including any nested calls.
        let data = self.request.args["announced_call_data"]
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
        if changes_proxy_grants(&rtao_core::codec::value::to_corpus_json(&decoded)) {
            return Err(CliError::input(
                "a proxy grant change requires the protected account's lifecycle command",
            ));
        }
        let (grants, queue) = futures::try_join!(
            proxies(state, self.announcement.real),
            proxy_announcements(state, self.announcement.delegate),
        )?;
        let mut matching = queue.announcements.iter().filter(|item| {
            item.real == self.announcement.real
                && item.call_hash.eq_ignore_ascii_case(&self.announcement.hash)
        });
        let live = matching.next().ok_or_else(|| {
            CliError::input(format!(
                "announcement #{} is absent from the finalized proxy queue",
                self.announcement.index
            ))
        })?;
        if matching.next().is_some() || u64::from(live.height) != self.announcement.announced_at {
            return Err(CliError::input(format!(
                "announcement #{} is ambiguous or its inclusion block changed",
                self.announcement.index
            )));
        }
        let live_delay = grants
            .proxies
            .iter()
            .filter(|grant| {
                grant.delegate == self.announcement.delegate
                    && grant.proxy_type == self.force_proxy_type
            })
            .map(|grant| u64::from(grant.delay))
            .min()
            .ok_or_else(|| CliError::input("the delegate no longer has the saved proxy grant"))?;
        let executable_at = self
            .announcement
            .announced_at
            .checked_add(live_delay)
            .ok_or_else(|| CliError::input("announcement delay exceeds the block number range"))?;
        if state.block().number < executable_at {
            return Err(CliError::input(format!(
                "announcement #{} is ready at finalized block {executable_at}",
                self.announcement.index
            )));
        }
        Ok(())
    }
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

pub(super) async fn execute_saved(
    ctx: &AppContext,
    client: &Client,
    saved: &SavedExecution,
    fee_payer: Option<&str>,
    options: SubmissionOptions<'_>,
    external: Option<&dyn ExternalSignerFactory>,
    history: &mut PromptHistory,
) -> Result<Option<ExtrinsicResult>, CliError> {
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
    }
    if payer.books.multisig(&payer.globals.wallet_name).is_some() {
        return Err(CliError::input(
            "choose a single-key execution wallet with --fee-payer",
        ));
    }
    let hook = ExecutionGuard {
        saved,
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

struct ExecutionGuard<'a> {
    saved: &'a SavedExecution,
    client: &'a Client,
    forwarded: Option<&'a dyn SubmissionHooks>,
}

impl SubmissionHooks for ExecutionGuard<'_> {
    fn before_submit(&self) -> BoxFuture<'_, Result<(), CliError>> {
        Box::pin(async {
            Err(CliError::failure(
                "saved execution requires a reviewed call",
            ))
        })
    }

    fn before_submit_with_plan<'a>(
        &'a self,
        plan: &'a Plan,
    ) -> BoxFuture<'a, Result<(), CliError>> {
        Box::pin(async move {
            self.saved
                .check_ready(&self.client.at(BlockRef::Finalized).await?)
                .await?;
            if let Some(hooks) = self.forwarded {
                hooks.before_submit_with_plan(plan).await?;
            }
            Ok(())
        })
    }

    fn on_result<'a>(&'a self, result: &'a ExtrinsicResult) -> BoxFuture<'a, Result<(), CliError>> {
        Box::pin(async move {
            let persisted =
                journal::record_execution(&self.saved.journal, &self.saved.announcement, result)
                    .await;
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

fn binding_account(row: &Value, field: &str) -> Result<AccountId, CliError> {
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
            && match row.get("announcement_ordinal") {
                None => self.ordinal == 0,
                Some(ordinal) => ordinal.as_u64() == Some(self.ordinal),
            }
    }

    fn details(&self, height: u64, delay: Option<u32>) -> Value {
        let executable_at = delay.map(|delay| u64::from(self.chain.height) + u64::from(delay));
        json!({
            "call_hash": self.chain.call_hash,
            "announced_at_block": self.chain.height,
            "announcement_ordinal": self.ordinal,
            "executable_at_block": executable_at,
            "delay_elapsed": executable_at.map(|at| height >= at),
        })
    }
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
