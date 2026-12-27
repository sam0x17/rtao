// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/evm/__init__.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/evm/_shared.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/evm/address.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/evm/money.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/evm/stake.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! EVM keys, native funding, JSON-RPC transactions, precompiles and configuration.

mod association;
/// Contract artifact deployment commands.
pub mod contracts;
mod keys;
/// Precompile discovery and generic read/write calls.
pub mod precompiles;
/// Public endpoint diagnosis and existing-node native setup commands.
pub mod setup;

use super::generated::{self, TxRequest};
use crate::{
    context::{AppContext, ExternalSignerFactory, SubmissionOptions},
    error::CliError,
    globals::{Tier, with_globals},
    output::ReviewSection,
    prompt::{PromptHistory, PromptSpec, PromptValidation, ask_with, python_strip},
};
use clap::{Arg, ArgAction, ArgMatches, Command};
use rtao_client::Client;
use rtao_evm::{self as evm, Address, EvmKeyInfo, EvmNetwork, EvmRpc, EvmTxPreview, U256};
use rtao_primitives::{DynBalance, NetUid};
use serde_json::{Map, Value, json};
use std::{future::Future, pin::Pin, str::FromStr, time::Duration};

fn failure(error: impl std::fmt::Display) -> CliError {
    CliError::failure(error.to_string())
}
fn optional<'a>(matches: &'a ArgMatches, field: &str) -> Option<&'a str> {
    matches
        .try_get_one::<String>(field)
        .ok()
        .flatten()
        .map(String::as_str)
}
fn required<'a>(matches: &'a ArgMatches, field: &str) -> Result<&'a str, CliError> {
    optional(matches, field)
        .ok_or_else(|| CliError::input(format!("missing --{}", field.replace('_', "-"))))
}
fn evm_key(command: Command) -> Command {
    command.arg(
        Arg::new("evm_key")
            .long("evm-key")
            .help("Stored EVM key NAME or WALLET/NAME; defaults to default."),
    )
}
fn rpc_url(command: Command) -> Command {
    command.arg(
        Arg::new("rpc_url")
            .long("rpc-url")
            .help("EVM HTTP(S) JSON-RPC endpoint."),
    )
}
fn netuid(command: Command) -> Command {
    command
        .arg(
            Arg::new("netuid")
                .long("netuid")
                .required(true)
                .value_parser(clap::value_parser!(u16).range(0..4096)),
        )
        .arg(
            Arg::new("hotkey_ss58")
                .long("hotkey")
                .help("Validator hotkey, book name or local hotkey."),
        )
}

/// Construct all twenty-five pinned Python EVM command routes.
pub fn command() -> Result<Command, CliError> {
    let mut group = Command::new("evm")
        .about("Bittensor EVM: keys, funding, transfers, association, and precompiles.")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(keys::command())
        .subcommand(
            Command::new("stake")
                .subcommand_required(true)
                .arg_required_else_help(true)
                .subcommand(with_globals(
                    rpc_url(evm_key(netuid(Command::new("add"))))
                        .arg(Arg::new("amount_tao").long("amount-tao").required(true)),
                    Tier::Tx,
                ))
                .subcommand(with_globals(
                    rpc_url(evm_key(netuid(Command::new("remove"))))
                        .arg(Arg::new("amount_alpha").long("amount-alpha").required(true)),
                    Tier::Tx,
                ))
                .subcommand(with_globals(
                    rpc_url(evm_key(netuid(Command::new("show")))),
                    Tier::Read,
                )),
        )
        .subcommand(with_globals(
            Command::new("mirror").arg(Arg::new("address")),
            Tier::Read,
        ))
        .subcommand(with_globals(
            Command::new("pubkey").arg(Arg::new("ss58").required(true)),
            Tier::Read,
        ))
        .subcommand(with_globals(Command::new("deposit-address"), Tier::Read))
        .subcommand(with_globals(
            rpc_url(Command::new("balance").arg(Arg::new("address"))),
            Tier::Read,
        ))
        .subcommand(with_globals(
            evm_key(Command::new("fund"))
                .arg(Arg::new("amount_tao").long("amount-tao"))
                .arg(
                    Arg::new("all_amount")
                        .long("all")
                        .action(ArgAction::SetTrue),
                ),
            Tier::Tx,
        ))
        .subcommand(with_globals(
            rpc_url(evm_key(Command::new("send")))
                .arg(Arg::new("to").long("to").required(true))
                .arg(Arg::new("amount_tao").long("amount-tao").required(true)),
            Tier::Tx,
        ))
        .subcommand(with_globals(
            rpc_url(evm_key(Command::new("send-to-ss58")))
                .arg(Arg::new("to").long("to"))
                .arg(Arg::new("amount_tao").long("amount-tao").required(true)),
            Tier::Tx,
        ))
        .subcommand(generated::intent_command("evm_withdraw")?.name("claim-deposit"))
        .subcommand(association::command());
    for command in std::iter::once(contracts::command())
        .chain(precompiles::commands())
        .chain(setup::commands())
    {
        group = group.subcommand(command);
    }
    Ok(group)
}

/// Leaf-owned IDs excluded from global flag resolution.
pub fn reserved(group: &ArgMatches) -> Result<Vec<&'static str>, CliError> {
    let (name, child) = group
        .subcommand()
        .ok_or_else(|| CliError::input("missing evm command"))?;
    Ok(match name {
        "key" => keys::reserved(child)?,
        "stake" => vec![
            "netuid",
            "hotkey_ss58",
            "amount_tao",
            "amount_alpha",
            "evm_key",
            "rpc_url",
        ],
        "mirror" | "balance" => vec!["address", "rpc_url"],
        "pubkey" => vec!["ss58"],
        "fund" => vec!["evm_key", "amount_tao", "all_amount"],
        "send" | "send-to-ss58" => vec!["to", "amount_tao", "evm_key", "rpc_url"],
        "claim-deposit" => return generated::intent_reserved("evm_withdraw"),
        "associate" => association::reserved(),
        "precompiles" | "abi" | "call" => precompiles::reserved(name),
        "deploy" => contracts::reserved(),
        "networks" | "config" | "doctor" | "setup-localnet" => setup::reserved(name),
        "deposit-address" => vec![],
        _ => return Err(CliError::input(format!("unknown evm command {name:?}"))),
    })
}

/// Whether a route needs a native Subtensor client; EVM HTTP/key operations do not.
pub fn needs_native(group: &ArgMatches) -> bool {
    matches!(
        group.subcommand_name(),
        Some("fund" | "claim-deposit" | "associate" | "setup-localnet")
    )
}

/// Reject invalid native-route public flags before opening a Subtensor connection.
pub fn validate_before_connect(ctx: &AppContext, group: &ArgMatches) -> Result<(), CliError> {
    let (name, leaf) = group
        .subcommand()
        .ok_or_else(|| CliError::input("missing evm command"))?;
    if name == "setup-localnet" {
        setup::refuse_public_network(ctx)?;
    }
    if name == "fund" {
        fund_amount(leaf)?;
    }
    Ok(())
}

// Resolve --all once so early admission and actual dispatch share its semantics.
// Only the --all companion accepts blank text; ordinary amounts retain native grammar.
fn fund_amount(leaf: &ArgMatches) -> Result<Option<String>, CliError> {
    let amount = optional(leaf, "amount_tao");
    if leaf.get_flag("all_amount") {
        if amount.is_some_and(|amount| {
            let amount = python_strip(amount);
            !amount.is_empty() && !amount.eq_ignore_ascii_case("all")
        }) {
            return Err(CliError::input("pass --amount-tao or --all, not both"));
        }
        return Ok(Some("all".into()));
    }
    if let Some(amount) = amount {
        rtao_primitives::Amount::parse(amount)
            .and_then(|amount| amount.resolve(NetUid::ROOT, true))
            .map_err(|error| CliError::input(error.to_string()))?;
    }
    Ok(amount.map(str::to_owned))
}

async fn fund_request(
    ctx: &AppContext,
    leaf: &ArgMatches,
    history: &mut PromptHistory,
) -> Result<TxRequest, CliError> {
    let amount = fund_amount(leaf)?;
    let address = address_of(ctx, optional(leaf, "evm_key")).await?;
    let amount = if let Some(amount) = amount {
        amount
    } else {
        let mut terminal = ctx.terminal.clone();
        let (_, raw) = ask_with(
            &ctx.prompt_context(),
            &mut terminal,
            &PromptSpec::new("amount_tao", "--amount-tao"),
            |raw| {
                rtao_primitives::Amount::parse(raw)
                    .and_then(|amount| amount.resolve(NetUid::ROOT, true))
                    .map_err(|error| PromptValidation::Message(error.to_string()))
            },
        )
        .map_err(|error| CliError {
            code: error.exit_code(),
            ..crate::error::CliError::failure(error.to_string())
        })?;
        history.record_answers(vec!["--amount-tao".into(), raw.clone()]);
        raw
    };
    Ok(TxRequest {
        op: "fund_evm_key",
        args: Map::from_iter([
            ("evm_address".into(), json!(address)),
            ("amount_tao".into(), json!(amount)),
        ]),
        period: None,
    })
}

/// Resolve a native identity flag as Python v488's `resolve_address`: a
/// complete receiving address is kept for [`native_account`].
async fn resolve_text(
    ctx: &AppContext,
    param: &'static str,
    value: Option<&str>,
) -> Result<String, CliError> {
    let ctx = ctx.clone();
    let value = value.map(str::to_owned);
    rtao_core::offload(move || ctx.resolve_address_text(param, value.as_deref()))
        .await
        .map_err(failure)??
        .ok_or_else(|| CliError::input(format!("cannot resolve {param}")))
}

/// Python v488 `_native_account`: the account a native identity names in an
/// EVM call. An EVM transaction cannot carry a recipient registration guard,
/// so a receiving address in a write resolves only after its finalized
/// registration (`account_for_registered_write`), on the selected network;
/// a custom EVM endpoint need not be that chain, so a write through one is
/// refused. Reads take the address's account.
async fn native_account(
    ctx: &AppContext,
    address: &str,
    rpc_url: Option<&str>,
    write: bool,
) -> Result<rtao_primitives::AccountId, CliError> {
    if !rtao_primitives::receiving::is_receiving_address(address) {
        return crate::books::account_of(address)
            .map_err(|error| CliError::input(error.to_string()));
    }
    if write && rpc_url.is_some() {
        return Err(CliError::input(
            "invalid value for --rpc-url: cannot verify recipient registration for an EVM RPC override; select the chain with --network and omit --rpc-url",
        ));
    }
    if !write {
        return crate::books::account_of(address)
            .map_err(|error| CliError::input(error.to_string()));
    }
    let address = address.to_owned();
    ctx.run(move |client| async move {
        rtao_tx::receiving::account_for_registered_write(&client, &address)
            .await
            .map_err(|error| CliError::input(error.to_string()))
    })
    .await
}

/// Python v488 `resolve_evm_recipient` on the selected network's best block.
async fn evm_recipient(
    ctx: &AppContext,
    address: &str,
) -> Result<(rtao_primitives::receiving::Recipient, Option<bool>), CliError> {
    let address = address.to_owned();
    ctx.run(move |client| async move {
        let snapshot = client
            .at(rtao_client::BlockRef::Best)
            .await
            .map_err(CliError::from)?;
        let runtime = snapshot.block().runtime.clone();
        let recipient = rtao_intents::evm::resolve_evm_recipient(&snapshot, &runtime, &address)
            .await
            .map_err(|error| CliError::input(error.to_string()))?;
        let enabled = rtao_tx::hashed::hashed_accounts_enabled(&snapshot, &runtime)
            .await
            .map_err(|error| CliError::input(error.to_string()))?;
        Ok((recipient, enabled))
    })
    .await
}

fn key_ref(ctx: &AppContext, value: Option<&str>) -> (String, String) {
    match value.filter(|value| !value.is_empty()) {
        Some(value) => match value.rsplit_once('/') {
            Some((wallet, name)) => (
                if wallet.is_empty() {
                    ctx.globals.wallet_name.clone()
                } else {
                    wallet.into()
                },
                name.into(),
            ),
            None => (ctx.globals.wallet_name.clone(), value.into()),
        },
        None => (ctx.globals.wallet_name.clone(), "default".into()),
    }
}
async fn key_info(ctx: &AppContext, value: Option<&str>) -> Result<EvmKeyInfo, CliError> {
    let (wallet, name) = key_ref(ctx, value);
    let root = ctx.globals.wallet_path.clone();
    rtao_core::offload(move || evm::get_evm_key_info(&name, &wallet, &root))
        .await
        .map_err(failure)?
        .map_err(|error| failure(error).with_help("create one with `rtao evm key new`"))
}
async fn address_of(ctx: &AppContext, value: Option<&str>) -> Result<String, CliError> {
    if let Some(value) = value
        && rtao_primitives::receiving::is_receiving_address(value)
    {
        rtao_primitives::receiving::parse_recipient(value)
            .map_err(|error| CliError::input(error.to_string()))?;
        return Err(CliError::input(
            "EVM routes cannot set up a receiving address; use `wallet transfer` with the complete receiving address",
        ));
    }
    if let Some(value) = value
        && (value.starts_with("0x")
            || value.starts_with("0X")
            || evm::is_h160(&format!("0x{value}")))
    {
        return evm::normalize_h160(value).map_err(|error| CliError::input(error.to_string()));
    }
    Ok(key_info(ctx, value).await?.address)
}
fn tao_to_wei(raw: &str) -> Result<U256, CliError> {
    let amount = DynBalance::from_tao(raw)
        .map_err(|error| CliError::input(format!("invalid TAO amount {raw:?}: {error}")))?;
    evm::balance_to_wei(&amount).map_err(failure)
}
fn rpc_network_with_env(
    configured: &str,
    endpoint: Option<&str>,
    lookup: impl FnOnce(&str) -> Option<String>,
) -> evm::Result<EvmNetwork> {
    evm::networks::evm_network_with_env(
        endpoint
            .filter(|endpoint| !endpoint.is_empty())
            .unwrap_or(configured),
        lookup,
    )
}

async fn rpc(ctx: &AppContext, endpoint: Option<&str>) -> Result<(EvmNetwork, EvmRpc), CliError> {
    let network = rpc_network_with_env(&ctx.globals.network, endpoint, |name| {
        std::env::var(name).ok()
    })
    .map_err(failure)?;
    let url = network.rpc_url.clone();
    let rpc = rtao_core::offload(move || EvmRpc::new(url))
        .await
        .map_err(failure)?
        .map_err(failure)?;
    Ok((network, rpc))
}
fn bytes(raw: &str) -> Result<Vec<u8>, CliError> {
    hex::decode(raw.strip_prefix("0x").unwrap_or(raw))
        .map_err(|_| CliError::input("invalid EVM calldata hex"))
}

/// Injected preparation or submission future, with no implicit sockets or key access.
pub type EvmFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, CliError>> + Send + 'a>>;

/// Side-effect boundary for testing the shared EVM preview/confirm/submit discipline.
pub trait EvmTxBackend: Send + Sync {
    /// Inspect public keystore metadata without decrypting it.
    fn key_info<'a>(
        &'a self,
        ctx: &'a AppContext,
        key: Option<&'a str>,
    ) -> EvmFuture<'a, EvmKeyInfo>;
    /// Resolve gas, nonce and chain ID before any private material is acquired.
    fn prepare<'a>(
        &'a self,
        ctx: &'a AppContext,
        endpoint: Option<&'a str>,
        sender: Address,
        to: Option<Address>,
        value: U256,
        data: Vec<u8>,
    ) -> EvmFuture<'a, EvmTxPreview>;
    /// Unlock, sign and submit once, only after the caller has confirmed the preview.
    fn submit<'a>(
        &'a self,
        ctx: &'a AppContext,
        key: Option<&'a str>,
        endpoint: Option<&'a str>,
        preview: EvmTxPreview,
    ) -> EvmFuture<'a, Value>;
}
struct NativeEvmTx;
impl EvmTxBackend for NativeEvmTx {
    fn key_info<'a>(
        &'a self,
        ctx: &'a AppContext,
        key: Option<&'a str>,
    ) -> EvmFuture<'a, EvmKeyInfo> {
        Box::pin(key_info(ctx, key))
    }
    fn prepare<'a>(
        &'a self,
        ctx: &'a AppContext,
        endpoint: Option<&'a str>,
        sender: Address,
        to: Option<Address>,
        value: U256,
        data: Vec<u8>,
    ) -> EvmFuture<'a, EvmTxPreview> {
        Box::pin(async move {
            let (_, rpc) = rpc(ctx, endpoint).await?;
            match evm::prepare_transaction(&rpc, sender, to, value, &data).await {
                Ok(preview) => Ok(preview),
                Err(error) => {
                    let mut findings = Vec::new();
                    if let Ok(balance) = rpc.get_balance_wei(sender).await {
                        if balance.is_zero() {
                            findings.push(format!(
                                "sender {sender} has zero balance; fund it with `rtao evm fund`"
                            ));
                        } else if balance < value {
                            findings.push("sender balance is less than the attached value".into());
                        }
                    }
                    if rpc.chain_id().await.is_err() {
                        findings.push("the node has no EVM chain ID; use `rtao evm setup-localnet` for an existing local endpoint".into());
                    }
                    if to.is_none() && findings.is_empty() {
                        findings.push(
                            "contract deployment may be blocked by the deployment whitelist".into(),
                        );
                    }
                    let note = if findings.is_empty() {
                        "eth_estimateGas also reports insufficient balance, invalid calls, unset chain IDs and deployment whitelist failures".into()
                    } else {
                        findings.join("; ")
                    };
                    Err(failure(error).with_help(note))
                }
            }
        })
    }
    fn submit<'a>(
        &'a self,
        ctx: &'a AppContext,
        key: Option<&'a str>,
        endpoint: Option<&'a str>,
        preview: EvmTxPreview,
    ) -> EvmFuture<'a, Value> {
        Box::pin(async move {
            let account = keys::unlock_key(ctx, key).await?;
            let signed =
                rtao_core::offload(move || evm::transactions::sign_transaction(&account, &preview))
                    .await
                    .map_err(failure)?
                    .map_err(failure)?;
            let (_, rpc) = rpc(ctx, endpoint).await?;
            let hash = signed.hash;
            rpc.send_raw_transaction(&signed.raw)
                .await
                .map_err(|error| unresolved(hash, error))?;
            let receipt = rpc
                .wait_for_receipt(hash, Duration::from_secs(120))
                .await
                .map_err(|error| unresolved(hash, error))?;
            Ok(evm::transactions::EvmTxResult {
                tx_hash: hash,
                receipt: Some(receipt),
            }
            .to_json())
        })
    }
}
fn unresolved(hash: evm::B256, error: evm::EvmError) -> CliError {
    failure(evm::EvmError::UnknownFate { hash,cause:Box::new(error) })
        .with_help(format!("transaction fate is unknown; inspect receipt for {hash:#x} before any new submission; do not resend automatically"))
}

/// Prepare and review exactly one EVM transaction, then authorize its injected secret boundary.
#[allow(clippy::too_many_arguments)]
pub async fn submit_evm_tx_with_backend(
    ctx: &AppContext,
    key: Option<&str>,
    to: Option<&str>,
    value_wei: U256,
    data: Vec<u8>,
    summary: String,
    endpoint: Option<&str>,
    preview_fields: Map<String, Value>,
    backend: &dyn EvmTxBackend,
) -> Result<Option<Value>, CliError> {
    evm::wei_to_balance(value_wei).map_err(|error| CliError::input(error.to_string()))?;
    if data.len() > 8 * 1024 * 1024 {
        return Err(CliError::input("EVM transaction data exceeds 8 MiB"));
    }
    let info = backend.key_info(ctx, key).await?;
    let sender = Address::from_str(&info.address).map_err(failure)?;
    let recipient = to.map(Address::from_str).transpose().map_err(failure)?;
    let requested_data = data.clone();
    let preview = backend
        .prepare(ctx, endpoint, sender, recipient, value_wei, data)
        .await?;
    // An injectable transport cannot silently change the reviewed signing domain.
    if preview.sender != sender
        || preview.to != recipient
        || preview.value_wei != value_wei
        || preview.data != requested_data
    {
        return Err(failure(
            "EVM preparation changed the requested sender, recipient, value or calldata",
        ));
    }
    let cloned = preview.clone();
    let public = rtao_core::offload(move || cloned.to_json())
        .await
        .map_err(failure)?
        .map_err(failure)?;
    let data = public["data"].as_str().unwrap_or("0x");
    let shown_data = if data.len() > 80 {
        format!("{}… (+{} chars)", &data[..80], data.len() - 80)
    } else {
        data.into()
    };
    let mut context = vec![
        ("summary".into(), json!(summary)),
        ("from".into(), json!(info.address)),
        ("to".into(), public["to"].clone()),
    ];
    if !value_wei.is_zero() {
        context.push((
            "value".into(),
            json!(preview.value().map_err(failure)?.to_string()),
        ));
    }
    context.extend(
        preview_fields
            .into_iter()
            .map(|(name, value)| (name.replace('_', " "), value)),
    );
    let sections = [
        ReviewSection {
            title: "Evm".into(),
            rows: context,
        },
        ReviewSection {
            title: "Fees".into(),
            rows: vec![
                (
                    "max fee".into(),
                    json!(preview.max_fee().map_err(failure)?.to_string()),
                ),
                ("gas".into(), json!(preview.gas.to_string())),
            ],
        },
        ReviewSection {
            title: "Signer".into(),
            rows: vec![("signer".into(), json!(info.address))],
        },
        ReviewSection {
            title: "Transaction".into(),
            rows: vec![
                ("operation".into(), json!(summary)),
                ("nonce".into(), json!(preview.nonce)),
                ("chain id".into(), json!(preview.chain_id)),
                ("data".into(), json!(shown_data)),
            ],
        },
    ];
    ctx.output.transaction_card(&sections).map_err(failure)?;
    if ctx.globals.dry_run {
        let fields = public
            .as_object()
            .map(|map| {
                map.iter()
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        ctx.output
            .detail(Some("evm transaction preview"), &fields, Some(&public))
            .map_err(failure)?;
        return Ok(None);
    }
    ctx.confirm(&format!(
        "{} (max fee {})",
        crate::output::terminal_text(&summary),
        preview.max_fee().map_err(failure)?
    ))?;
    let mut result = backend.submit(ctx, key, endpoint, preview).await?;
    result["from"] = json!(info.address);
    result["to"] = json!(to.unwrap_or("(contract creation)"));
    if result.get("success") == Some(&Value::Bool(false)) {
        return Err(failure("transaction reverted")
            .with_help(serde_json::to_string(&result).map_err(failure)?));
    }
    let fields = result
        .as_object()
        .map(|map| {
            map.iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    ctx.output
        .detail(Some(&summary), &fields, Some(&result))
        .map_err(|error| {
            failure(error).with_help(format!(
                "transaction already submitted; retain this result before retrying: {result}"
            ))
        })?;
    Ok(Some(result))
}

/// Dispatch an EVM route; the caller supplies one native client only for native operations.
pub async fn run(
    ctx: &mut AppContext,
    client: Option<&Client>,
    group: &ArgMatches,
    options: SubmissionOptions<'_>,
    external: Option<&dyn ExternalSignerFactory>,
    history: &mut PromptHistory,
) -> Result<(), CliError> {
    validate_before_connect(ctx, group)?;
    let (name, leaf) = group
        .subcommand()
        .ok_or_else(|| CliError::input("missing evm command"))?;
    match name {
        "key" => keys::run(ctx, leaf).await,
        "precompiles" | "abi" | "call" => precompiles::run(ctx, name, leaf).await,
        "deploy" => contracts::run(ctx, leaf).await,
        "networks" | "config" | "doctor" | "setup-localnet" => {
            setup::run(ctx, name, leaf, client, options, external, history).await
        }
        "associate" => {
            association::run(
                ctx,
                client.ok_or_else(|| failure("native client is required"))?,
                leaf,
                options,
                external,
                history,
            )
            .await
        }
        "claim-deposit" => {
            let client = client.ok_or_else(|| failure("native client is required"))?;
            let request =
                TxRequest::from_matches_with_client(ctx, client, "evm_withdraw", leaf, history)
                    .await?;
            generated::execute_tx(ctx, client, &request, options, external, history).await?;
            Ok(())
        }
        "fund" => {
            let request = fund_request(ctx, leaf, history).await?;
            generated::execute_tx(
                ctx,
                client.ok_or_else(|| failure("native client is required"))?,
                &request,
                options,
                external,
                history,
            )
            .await?;
            Ok(())
        }
        "stake" => stake(ctx, leaf).await,
        "mirror" | "pubkey" | "deposit-address" | "balance" => address(ctx, name, leaf).await,
        "send" | "send-to-ss58" => send(ctx, name, leaf, &NativeEvmTx).await,
        _ => Err(CliError::input(format!("unknown evm command {name:?}"))),
    }
}

async fn address(ctx: &AppContext, name: &str, leaf: &ArgMatches) -> Result<(), CliError> {
    let (title, human, payload) = match name {
        "pubkey" => {
            let ss58 = required(leaf, "ss58")?;
            // Python's `identity_address`: an SS58 or complete receiving
            // address names its account.
            let pubkey = crate::books::account_of(ss58)
                .map_err(|error| error.to_string())
                .and_then(|account| {
                    evm::ss58_to_pubkey(&account.to_string()).map_err(|error| error.to_string())
                })
                .map_err(|error| {
                    CliError::input(format!("invalid ss58 address {ss58:?}: {error}"))
                })?;
            let payload = json!({"ss58":ss58,"pubkey":pubkey});
            (
                None,
                vec![
                    ("ss58".into(), json!(ss58)),
                    ("pubkey".into(), json!(pubkey)),
                ],
                payload,
            )
        }
        "deposit-address" => {
            // The coldkey is an identity here: its alias is read by account.
            let account = crate::books::account_of(&resolve_text(ctx, "coldkey_ss58", None).await?)
                .map_err(|error| CliError::input(error.to_string()))?;
            let coldkey = account.to_string();
            let route = ctx
                .run(move |client| async move { deposit_route(&client, account).await })
                .await?;
            let truncated = route.alias.clone();
            let title = format!("EVM deposit address for {}", ctx.globals.wallet_name);
            if route.direct {
                ctx.output
                    .detail(
                        Some(&title),
                        &[
                            ("coldkey".into(), json!(coldkey)),
                            ("evm deposit address".into(), json!(truncated)),
                            ("native receiving address".into(), json!(route.recipient)),
                            ("claim required".into(), json!(false)),
                        ],
                        Some(&json!({"coldkey":coldkey,"evm_deposit_address":truncated,"native_receiving_address":route.recipient,"claim_required":false})),
                    )
                    .map_err(failure)?;
                return ctx
                    .output
                    .message("EVM deposits are credited directly to this native account; no claim is needed")
                    .map_err(failure);
            }
            if route.hashed_enabled {
                let funding = if route.native_deposit {
                    format!("use `rtao evm fund --evm-key {truncated}`")
                } else {
                    "unsupported; send from an EVM wallet to the H160 address".to_owned()
                };
                return ctx
                    .output
                    .detail(
                        Some(&title),
                        &[
                            ("coldkey".into(), json!(coldkey)),
                            ("evm deposit address".into(), json!(truncated)),
                            ("claim required".into(), json!(true)),
                            ("native mirror funding".into(), json!(funding)),
                        ],
                        Some(&json!({"coldkey":coldkey,"evm_deposit_address":truncated,"claim_required":true,"native_mirror_funding":funding})),
                    )
                    .map_err(failure);
            }
            let mirror = route.recipient;
            (
                Some(format!(
                    "EVM deposit address for {}",
                    ctx.globals.wallet_name
                )),
                vec![
                    ("coldkey".into(), json!(coldkey)),
                    ("evm deposit address".into(), json!(truncated)),
                    ("its ss58 mirror".into(), json!(mirror)),
                ],
                json!({"coldkey":coldkey,"evm_deposit_address":truncated,"mirror_ss58":mirror}),
            )
        }
        "mirror" => {
            let address = address_of(ctx, optional(leaf, "address")).await?;
            let lookup = address.clone();
            // Python v488: the current native receiving address of the EVM
            // account, refusing an unprotected alias while hashed aliases are
            // enabled.
            let recipient = ctx
                .run(move |client| async move {
                    let snapshot = client
                        .at(rtao_client::BlockRef::Best)
                        .await
                        .map_err(CliError::from)?;
                    let runtime = snapshot.block().runtime.clone();
                    rtao_intents::evm::resolve_evm_funding_recipient(&snapshot, &runtime, &lookup)
                        .await
                        .map_err(|error| CliError::input(error.to_string()))
                })
                .await?;
            let direct = recipient.account
                != rtao_primitives::evm::mirror_account(&address).map_err(failure)?;
            let (label, key) = if direct {
                ("native receiving address", "native_receiving_address")
            } else {
                ("ss58 mirror", "ss58_mirror")
            };
            (
                None,
                vec![
                    ("address".into(), json!(address)),
                    (label.into(), json!(recipient.address)),
                ],
                json!({"address":address, key:recipient.address}),
            )
        }
        name => {
            let address = address_of(ctx, optional(leaf, "address")).await?;
            if name == "balance" {
                let (_, rpc) = rpc(ctx, optional(leaf, "rpc_url")).await?;
                let wei = rpc
                    .get_balance_wei(Address::from_str(&address).map_err(failure)?)
                    .await
                    .map_err(failure)?;
                let balance = evm::wei_to_balance(wei).map_err(failure)?;
                let wei: Value = serde_json::from_str(&wei.to_string()).map_err(failure)?;
                // Python v488: a custom Ethereum endpoint need not be the
                // selected Substrate network, so the native route is reported
                // only without one: a registered alias's receiving address,
                // else the mirror unless hashed accounts are enabled.
                let native = if optional(leaf, "rpc_url").is_none() {
                    let (recipient, enabled) = evm_recipient(ctx, &address).await?;
                    if recipient.descriptor.is_some() {
                        Some(("native_receiving_address", recipient.address))
                    } else if enabled != Some(true) {
                        Some(("ss58_mirror", recipient.account.to_string()))
                    } else {
                        None
                    }
                } else {
                    None
                };
                let mut human = vec![
                    ("address".into(), json!(address)),
                    ("balance".into(), json!(balance.to_string())),
                    ("wei".into(), wei.clone()),
                ];
                let mut payload = json!({"address":address,"balance_tao":balance.to_decimal_string().trim_end_matches('0').trim_end_matches('.'),"balance_wei":wei});
                if let Some((key, value)) = native {
                    human.push((key.replace('_', " "), json!(value)));
                    payload[key] = json!(value);
                }
                (None, human, payload)
            } else {
                let mirror = evm::h160_to_ss58(&address).map_err(failure)?;
                (
                    None,
                    vec![
                        ("address".into(), json!(address)),
                        ("ss58 mirror".into(), json!(mirror)),
                    ],
                    json!({"address":address,"ss58_mirror":mirror}),
                )
            }
        }
    };
    ctx.output
        .detail(title.as_deref(), &human, Some(&payload))
        .map_err(failure)?;
    if name == "deposit-address" {
        ctx.output.message("send TAO from the EVM side to the deposit address, then run `rtao evm claim-deposit --amount-tao <n>` to pull it into the coldkey").map_err(failure)?;
    }
    Ok(())
}
/// Python `evm deposit-address`'s route: the coldkey's truncated alias, the
/// recipient its EVM deposits reach, and whether native mirror funding is
/// available.
struct DepositRoute {
    alias: String,
    recipient: String,
    direct: bool,
    hashed_enabled: bool,
    native_deposit: bool,
}

async fn deposit_route(
    client: &Client,
    account: rtao_primitives::AccountId,
) -> Result<DepositRoute, CliError> {
    use rtao_client::ViewExt;
    let snapshot = client
        .at(rtao_client::BlockRef::Best)
        .await
        .map_err(CliError::from)?;
    let runtime = snapshot.block().runtime.clone();
    let invalid = |error: rtao_tx::IntentError| CliError::input(error.to_string());
    let (alias, recipient) =
        rtao_intents::evm::resolve_evm_deposit(&snapshot, &runtime, account, None)
            .await
            .map_err(invalid)?;
    let direct =
        recipient.account != rtao_primitives::evm::mirror_account(&alias).map_err(failure)?;
    let hashed_enabled = rtao_tx::hashed::hashed_accounts_enabled(&snapshot, &runtime)
        .await
        .map_err(invalid)?
        == Some(true);
    let native_deposit = runtime
        .core()
        .constant("EVM", "NativeDepositSupported")
        .is_some()
        && snapshot
            .constant(&rtao_runtime::constants::evm::NATIVE_DEPOSIT_SUPPORTED)
            .await
            .map_err(CliError::from)?;
    Ok(DepositRoute {
        alias,
        recipient: if direct {
            recipient.address
        } else {
            recipient.account.to_string()
        },
        direct,
        hashed_enabled,
        native_deposit,
    })
}

async fn send(
    ctx: &AppContext,
    name: &str,
    leaf: &ArgMatches,
    backend: &dyn EvmTxBackend,
) -> Result<(), CliError> {
    let amount = required(leaf, "amount_tao")?;
    let value = tao_to_wei(amount)?;
    let balance = DynBalance::from_tao(amount).map_err(failure)?;
    let (recipient, summary) = if name == "send" {
        let dest = address_of(ctx, Some(required(leaf, "to")?)).await?;
        let summary = format!("send {balance} to {dest}");
        (dest, summary)
    } else {
        let dest = resolve_text(ctx, "coldkey_ss58", optional(leaf, "to")).await?;
        let account = native_account(ctx, &dest, optional(leaf, "rpc_url"), true).await?;
        (
            account.to_string(),
            format!("send {balance} from the EVM key to {dest}"),
        )
    };
    let (target, data) = evm::transfer_call(&recipient).map_err(failure)?;
    let to = format!("{target:#x}");
    submit_evm_tx_with_backend(
        ctx,
        optional(leaf, "evm_key"),
        Some(&to),
        value,
        data,
        summary,
        optional(leaf, "rpc_url"),
        Map::new(),
        backend,
    )
    .await?;
    Ok(())
}
async fn stake(ctx: &AppContext, group: &ArgMatches) -> Result<(), CliError> {
    stake_with_backend(ctx, group, &NativeEvmTx).await
}

async fn stake_with_backend(
    ctx: &AppContext,
    group: &ArgMatches,
    backend: &dyn EvmTxBackend,
) -> Result<(), CliError> {
    let (name, leaf) = group
        .subcommand()
        .ok_or_else(|| CliError::input("missing evm stake command"))?;
    let netuid = *leaf
        .get_one::<u16>("netuid")
        .ok_or_else(|| CliError::input("missing --netuid"))?;
    let rpc_url = optional(leaf, "rpc_url");
    if name == "show" && rpc_url.is_some() {
        // Python v488: the stake's coldkey is the runtime's native mapping of
        // the EVM key, read from the selected network.
        return Err(CliError::input(
            "invalid value for --rpc-url: cannot verify the native account mapping for an EVM RPC override; select the chain with --network and omit --rpc-url",
        ));
    }
    let hotkey = resolve_text(ctx, "hotkey_ss58", optional(leaf, "hotkey_ss58")).await?;
    let hotkey_account = native_account(ctx, &hotkey, rpc_url, name != "show").await?;
    let precompile = evm::get_precompile("staking-v2").map_err(failure)?;
    if name == "show" {
        let info = key_info(ctx, optional(leaf, "evm_key")).await?;
        let (recipient, _) = evm_recipient(ctx, &info.address).await?;
        let data = precompile
            .encode_call(
                "getStake",
                &[
                    json!(hotkey_account.to_string()),
                    json!(recipient.account.to_string()),
                    json!(netuid),
                ],
            )
            .map_err(failure)?;
        let (_, rpc) = rpc(ctx, optional(leaf, "rpc_url")).await?;
        let raw = rpc
            .eth_call(&json!({"to":precompile.address(),"data":data}))
            .await
            .map_err(failure)?;
        let function = precompile.function("getStake").map_err(failure)?;
        let decoded = evm::precompiles::decode_result_bytes(&function, &raw).map_err(failure)?;
        let rao = decoded
            .first()
            .and_then(|value| {
                value
                    .as_u64()
                    .or_else(|| value.as_str().and_then(|value| value.parse().ok()))
            })
            .ok_or_else(|| failure("staking result exceeds native u64 rao"))?;
        let amount = DynBalance::from_rao(rao, NetUid(netuid));
        let mut payload = json!({"evm_key":info.name,"address":info.address});
        if recipient.descriptor.is_some() {
            payload["coldkey_address"] = json!(recipient.address);
        } else {
            payload["coldkey_mirror"] = json!(recipient.account.to_string());
        }
        for (key, value) in [
            ("hotkey", json!(hotkey)),
            ("netuid", json!(netuid)),
            ("stake_rao", json!(rao)),
        ] {
            payload[key] = value;
        }
        return ctx
            .output
            .detail(
                Some(&format!("EVM stake on netuid {netuid}")),
                &[
                    (
                        "evm key".into(),
                        json!(format!("{} ({})", info.name, info.address)),
                    ),
                    ("coldkey".into(), json!(recipient.address)),
                    ("hotkey".into(), json!(hotkey)),
                    ("stake".into(), json!(amount.to_string())),
                ],
                Some(&payload),
            )
            .map_err(failure);
    }
    let (function, amount, summary) = match name {
        "add" => {
            let amount = DynBalance::from_tao(required(leaf, "amount_tao")?)
                .map_err(|error| CliError::input(error.to_string()))?;
            let summary = format!("stake {amount} from the EVM key to {hotkey} on netuid {netuid}");
            ("addStake", amount, summary)
        }
        "remove" => {
            let amount = DynBalance::from_amount(required(leaf, "amount_alpha")?, NetUid(netuid))
                .map_err(|error| CliError::input(error.to_string()))?;
            let summary =
                format!("unstake {amount} from {hotkey} on netuid {netuid} to the EVM key");
            ("removeStake", amount, summary)
        }
        _ => {
            return Err(CliError::input(format!(
                "unknown evm stake command {name:?}"
            )));
        }
    };
    let data = precompile
        .encode_call(
            function,
            &[
                json!(hotkey_account.to_string()),
                json!(amount.rao),
                json!(netuid),
            ],
        )
        .map_err(failure)?;
    submit_evm_tx_with_backend(
        ctx,
        optional(leaf, "evm_key"),
        Some(&precompile.address()),
        U256::ZERO,
        bytes(&data)?,
        summary,
        optional(leaf, "rpc_url"),
        Map::new(),
        backend,
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod input_regression_tests {
    use super::*;
    use crate::{
        application,
        books::Books,
        globals::Globals,
        output::{MemorySink, Output, OutputOptions, Stream},
        prompt::{PromptError, Terminal},
    };
    use std::{
        error::Error,
        path::Path,
        sync::{Arc, Mutex},
    };

    type TestResult = Result<(), Box<dyn Error>>;

    #[tokio::test]
    async fn uppercase_prefixed_address_is_resolved_without_a_keystore() -> TestResult {
        let address = format!("0X{}", "AB".repeat(20));
        let fixture = Fixture::new(&["rtao", "evm", "mirror", &address])?;
        assert_eq!(
            address_of(&fixture.ctx, Some(&address)).await?,
            format!("0x{}", "ab".repeat(20))
        );
        Ok(())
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

    struct Fixture {
        matches: ArgMatches,
        ctx: AppContext,
        sink: MemorySink,
    }
    impl Fixture {
        fn new(args: &[&str]) -> Result<Self, Box<dyn Error>> {
            let matches = application::command_tree([command()?]).try_get_matches_from(args)?;
            let group = matches.subcommand().ok_or("missing EVM group")?.1;
            let leaf = group
                .subcommand()
                .map(|(_, command)| command)
                .and_then(|command| {
                    if group.subcommand_name() == Some("stake") {
                        command.subcommand().map(|(_, leaf)| leaf)
                    } else {
                        Some(command)
                    }
                })
                .ok_or("missing EVM leaf")?;
            let mut globals = Globals::resolve(
                &matches,
                &Map::new(),
                Path::new("/fixture/evm-cli-core-no-wallets"),
                |_| None,
            )?;
            globals.apply_with_env(leaf, &reserved(group)?, |_| None)?;
            let sink = MemorySink::default();
            let mut ctx = AppContext::new(
                globals,
                Map::new(),
                Books::default(),
                Arc::new(Mutex::new(Box::new(NoTerminal))),
            );
            ctx.output = Output::with_sink(
                OutputOptions {
                    json_mode: ctx.globals.json,
                    quiet: ctx.globals.quiet,
                    network: None,
                },
                Arc::new(sink.clone()),
            );
            Ok(Self { matches, ctx, sink })
        }
        fn group(&self) -> Result<&ArgMatches, Box<dyn Error>> {
            Ok(self.matches.subcommand().ok_or("missing EVM group")?.1)
        }
        fn leaf(&self) -> Result<&ArgMatches, Box<dyn Error>> {
            Ok(self.group()?.subcommand().ok_or("missing EVM command")?.1)
        }
    }

    #[test]
    fn rpc_override_uses_configured_network_only_for_absent_or_exact_empty() -> TestResult {
        const ADDRESS: &str = "0x1111111111111111111111111111111111111111";
        for endpoint in [None, Some(""), Some("https://rpc.example.test/evm")] {
            let mut args = vec!["rtao", "evm", "balance", ADDRESS, "--network", "test"];
            if let Some(endpoint) = endpoint {
                args.extend(["--rpc-url", endpoint]);
            }
            let fixture = Fixture::new(&args)?;
            assert_eq!(fixture.ctx.globals.network, "test");
            let leaf = fixture.leaf()?;
            assert_eq!(optional(leaf, "rpc_url"), endpoint);
            let mut environment_reads = 0;
            let selected = rpc_network_with_env(
                &fixture.ctx.globals.network,
                optional(leaf, "rpc_url"),
                |_| {
                    environment_reads += 1;
                    None
                },
            )?;
            assert_eq!(environment_reads, 0);
            match endpoint {
                None | Some("") => {
                    assert_eq!(selected.chain_id, Some(945));
                    assert_eq!(selected.rpc_url, "https://test.chain.opentensor.ai");
                }
                Some(endpoint) => {
                    assert_eq!(selected.chain_id, None);
                    assert_eq!(selected.rpc_url, endpoint);
                }
            }
        }
        for endpoint in [" ", "\t", "unknown-network"] {
            let fixture = Fixture::new(&[
                "rtao",
                "evm",
                "balance",
                ADDRESS,
                "--network",
                "test",
                "--rpc-url",
                endpoint,
            ])?;
            assert!(
                rpc_network_with_env(
                    &fixture.ctx.globals.network,
                    optional(fixture.leaf()?, "rpc_url"),
                    |_| None,
                )
                .is_err()
            );
        }
        let fixture = Fixture::new(&[
            "rtao",
            "evm",
            "balance",
            ADDRESS,
            "--network",
            "local",
            "--rpc-url",
            "",
        ])?;
        let mut names = Vec::new();
        let selected = rpc_network_with_env(
            &fixture.ctx.globals.network,
            optional(fixture.leaf()?, "rpc_url"),
            |name| {
                names.push(name.to_owned());
                Some("http://rpc.example.test:8545".into())
            },
        )?;
        assert_eq!(names, ["BT_EVM_ENDPOINT"]);
        assert_eq!(selected.rpc_url, "http://rpc.example.test:8545");
        Ok(())
    }

    #[tokio::test]
    async fn fund_all_blank_companions_reach_the_real_intent_as_all() -> TestResult {
        const ADDRESS: &str = "0x1111111111111111111111111111111111111111";
        for amount in [
            None,
            Some(""),
            Some(" \t"),
            Some("\u{1c}\u{1f}"),
            Some(" AlL "),
        ] {
            let mut args = vec!["rtao", "evm", "fund", "--evm-key", ADDRESS, "--all"];
            if let Some(amount) = amount {
                args.extend(["--amount-tao", amount]);
            }
            let fixture = Fixture::new(&args)?;
            validate_before_connect(&fixture.ctx, fixture.group()?)?;
            let request =
                fund_request(&fixture.ctx, fixture.leaf()?, &mut PromptHistory::default()).await?;
            assert_eq!(request.op, "fund_evm_key");
            assert_eq!(request.args["amount_tao"], "all");
            assert_eq!(request.args["evm_address"], ADDRESS);
            assert_eq!(request.intent()?.to_json()["amount_tao"], "all");
        }
        Ok(())
    }

    #[tokio::test]
    async fn fund_conflicts_and_ordinary_blank_amounts_refuse_in_both_paths() -> TestResult {
        const ADDRESS: &str = "0x1111111111111111111111111111111111111111";
        for all in [true, false] {
            let amounts: &[&str] = if all {
                &["1", "0", "bogus"]
            } else {
                &["", " \t"]
            };
            for amount in amounts {
                let mut args = vec!["rtao", "evm", "fund", "--evm-key", ADDRESS];
                if all {
                    args.push("--all");
                }
                args.extend(["--amount-tao", amount]);
                let fixture = Fixture::new(&args)?;
                let early = validate_before_connect(&fixture.ctx, fixture.group()?)
                    .err()
                    .ok_or("expected early refusal")?;
                let actual =
                    fund_request(&fixture.ctx, fixture.leaf()?, &mut PromptHistory::default())
                        .await
                        .err()
                        .ok_or("expected dispatch refusal")?;
                assert_eq!(early.code, 2);
                assert_eq!(actual.code, 2);
                assert_eq!(early.message, actual.message);
            }
        }
        let fixture = Fixture::new(&[
            "rtao",
            "evm",
            "fund",
            "--evm-key",
            ADDRESS,
            "--amount-tao",
            "1.000000001",
        ])?;
        validate_before_connect(&fixture.ctx, fixture.group()?)?;
        let request =
            fund_request(&fixture.ctx, fixture.leaf()?, &mut PromptHistory::default()).await?;
        assert_eq!(request.args["amount_tao"], "1.000000001");
        assert!(request.intent().is_ok());
        Ok(())
    }

    #[derive(Default)]
    struct FakeTx {
        calls: Mutex<Vec<&'static str>>,
        previews: Mutex<Vec<EvmTxPreview>>,
    }
    impl EvmTxBackend for FakeTx {
        fn key_info<'a>(
            &'a self,
            _: &'a AppContext,
            _: Option<&'a str>,
        ) -> EvmFuture<'a, EvmKeyInfo> {
            Box::pin(async move {
                self.calls
                    .lock()
                    .map_err(|_| failure("poisoned"))?
                    .push("public-key");
                let address = format!("{:#x}", Address::from([7; 20]));
                Ok(EvmKeyInfo {
                    name: "fixture".into(),
                    ss58_mirror: evm::h160_to_ss58(&address).map_err(failure)?,
                    address,
                    path: "/fixture/no-keystore".into(),
                })
            })
        }
        fn prepare<'a>(
            &'a self,
            _: &'a AppContext,
            _: Option<&'a str>,
            sender: Address,
            to: Option<Address>,
            value_wei: U256,
            data: Vec<u8>,
        ) -> EvmFuture<'a, EvmTxPreview> {
            Box::pin(async move {
                self.calls
                    .lock()
                    .map_err(|_| failure("poisoned"))?
                    .push("prepare");
                let preview = EvmTxPreview {
                    sender,
                    to,
                    value_wei,
                    data,
                    gas: 21_000,
                    gas_price_wei: U256::from(1_000_000_000_u64),
                    nonce: 9,
                    chain_id: 964,
                };
                self.previews
                    .lock()
                    .map_err(|_| failure("poisoned"))?
                    .push(preview.clone());
                Ok(preview)
            })
        }
        fn submit<'a>(
            &'a self,
            _: &'a AppContext,
            _: Option<&'a str>,
            _: Option<&'a str>,
            _: EvmTxPreview,
        ) -> EvmFuture<'a, Value> {
            Box::pin(async move {
                self.calls
                    .lock()
                    .map_err(|_| failure("poisoned"))?
                    .push("submit");
                Err(failure("fixture must never unlock, sign or submit"))
            })
        }
    }

    #[tokio::test]
    async fn send_previews_the_resolved_destination_and_exact_payment() -> TestResult {
        let ss58 = rtao_primitives::AccountId([9; 32]).to_string();
        let bare = "Ab".repeat(20);
        for (command, dest) in [
            ("send", bare.clone()),
            ("send", format!("0X{bare}")),
            ("send-to-ss58", ss58),
        ] {
            let fixture = Fixture::new(&[
                "rtao",
                "evm",
                command,
                "--to",
                &dest,
                "--amount-tao",
                "1.000000001",
                "--dry-run",
                "--json",
            ])?;
            let fake = FakeTx::default();
            send(&fixture.ctx, command, fixture.leaf()?, &fake).await?;
            assert_eq!(
                *fake.calls.lock().map_err(|_| "poisoned")?,
                ["public-key", "prepare"]
            );
            let previews = fake.previews.lock().map_err(|_| "poisoned")?;
            assert_eq!(previews.len(), 1);
            let preview = &previews[0];
            assert_eq!(preview.value_wei, U256::from(1_000_000_001_000_000_000_u64));
            if command == "send" {
                assert_eq!(preview.to, Some(Address::from([0xab; 20])));
                assert!(preview.data.is_empty());
            } else {
                assert_eq!(
                    preview.to.map(|a| format!("{a:#x}")).as_deref(),
                    Some("0x0000000000000000000000000000000000000800")
                );
                assert_eq!(preview.data.len(), 36);
                assert_eq!(&preview.data[4..], &[9; 32]);
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn invalid_send_targets_fail_before_preparation() -> TestResult {
        let key = rtao_core::keys::Keypair::from_seed(&[21; 32], rtao_core::keys::CRYPTO_HASHED)?;
        let receiving =
            rtao_core::keys::encode_hashed_receiving_address(&key.hashed_descriptor()?)?;
        for (command, dest) in [
            ("send", format!("0X{}", "ab".repeat(32))),
            ("send-to-ss58", receiving),
        ] {
            let fixture = Fixture::new(&[
                "rtao",
                "evm",
                command,
                "--to",
                &dest,
                "--amount-tao",
                "1",
                "--rpc-url",
                "http://127.0.0.1:1",
                "--dry-run",
            ])?;
            let fake = FakeTx::default();
            let error = send(&fixture.ctx, command, fixture.leaf()?, &fake)
                .await
                .err()
                .ok_or("accepted invalid destination")?;
            assert_eq!(error.code, 2);
            assert!(fake.calls.lock().map_err(|_| "poisoned")?.is_empty());
        }
        Ok(())
    }

    #[tokio::test]
    async fn receiving_hotkeys_refuse_an_rpc_override_before_any_backend_call() -> TestResult {
        // Python v488 `_native_account`: an EVM write cannot carry a
        // recipient guard and a custom endpoint need not be the selected
        // chain, so a receiving address there is refused; stake show needs
        // the selected chain's native mapping and refuses any override.
        let key = rtao_core::keys::Keypair::from_seed(&[21; 32], rtao_core::keys::CRYPTO_HASHED)?;
        let receiving =
            rtao_core::keys::encode_hashed_receiving_address(&key.hashed_descriptor()?)?;
        for (verb, amount) in [("add", "--amount-tao"), ("remove", "--amount-alpha")] {
            let fixture = Fixture::new(&[
                "rtao",
                "evm",
                "stake",
                verb,
                "--netuid",
                "1",
                amount,
                "1",
                "--hotkey",
                &receiving,
                "--rpc-url",
                "http://127.0.0.1:1",
                "--json",
                "--yes",
            ])?;
            let fake = FakeTx::default();
            let error = stake_with_backend(&fixture.ctx, fixture.leaf()?, &fake)
                .await
                .err()
                .ok_or("receiving hotkey with an override must refuse")?;
            assert_eq!(error.code, 2);
            assert!(
                error
                    .message
                    .contains("cannot verify recipient registration")
            );
            assert!(fake.calls.lock().map_err(|_| "poisoned")?.is_empty());
        }
        let hotkey = rtao_primitives::AccountId([9; 32]).to_string();
        let fixture = Fixture::new(&[
            "rtao",
            "evm",
            "stake",
            "show",
            "--netuid",
            "1",
            "--hotkey",
            &hotkey,
            "--rpc-url",
            "http://127.0.0.1:1",
            "--json",
        ])?;
        let fake = FakeTx::default();
        let error = stake_with_backend(&fixture.ctx, fixture.leaf()?, &fake)
            .await
            .err()
            .ok_or("stake show with an override must refuse")?;
        assert_eq!(error.code, 2);
        assert!(
            error
                .message
                .contains("cannot verify the native account mapping")
        );
        Ok(())
    }

    #[tokio::test]
    async fn subnet_and_root_stake_amounts_keep_exact_call_words_and_dry_run() -> TestResult {
        let hotkey = rtao_primitives::AccountId([9; 32]).to_string();
        for (command, flag, netuid, amount, rao, function) in [
            (
                "remove",
                "--amount-alpha",
                "0",
                "1.000000001",
                1_000_000_001_u64,
                "removeStake",
            ),
            (
                "remove",
                "--amount-alpha",
                "7",
                "1.000000001",
                1_000_000_001_u64,
                "removeStake",
            ),
            (
                "remove",
                "--amount-alpha",
                "7",
                "18446744073.709551615",
                u64::MAX,
                "removeStake",
            ),
            (
                "add",
                "--amount-tao",
                "0",
                "1",
                1_000_000_000_u64,
                "addStake",
            ),
        ] {
            let fixture = Fixture::new(&[
                "rtao",
                "evm",
                "stake",
                command,
                "--netuid",
                netuid,
                flag,
                amount,
                "--hotkey",
                &hotkey,
                "--json",
                "--dry-run",
            ])?;
            let fake = FakeTx::default();
            stake_with_backend(&fixture.ctx, fixture.leaf()?, &fake).await?;
            assert_eq!(
                *fake.calls.lock().map_err(|_| "poisoned")?,
                ["public-key", "prepare"]
            );
            let previews = fake.previews.lock().map_err(|_| "poisoned")?;
            assert_eq!(previews.len(), 1);
            let preview = &previews[0];
            assert_eq!(preview.value_wei, U256::ZERO);
            assert_eq!(
                preview.to.map(|address| format!("{address:#x}")),
                Some("0x0000000000000000000000000000000000000805".into())
            );
            assert_eq!(preview.data.len(), 100);
            let selected = evm::get_precompile("staking-v2")?.function(function)?;
            assert_eq!(&preview.data[..4], selected.selector().as_slice());
            assert_eq!(&preview.data[4..36], &[9; 32]);
            assert_eq!(&preview.data[36..68], &U256::from(rao).to_be_bytes::<32>());
            let netuid = netuid.parse::<u16>()?;
            assert_eq!(
                &preview.data[68..100],
                &U256::from(netuid).to_be_bytes::<32>()
            );
            let public: Value = serde_json::from_str(&fixture.sink.text(Stream::Stdout)?)?;
            assert_eq!(public["data"], format!("0x{}", hex::encode(&preview.data)));
            assert_eq!(public["value_wei"], 0);
        }
        Ok(())
    }

    #[tokio::test]
    async fn alpha_remove_retains_native_negative_precision_range_and_text_refusals() -> TestResult
    {
        let hotkey = rtao_primitives::AccountId([9; 32]).to_string();
        for amount in ["-1", "0.0000000001", "18446744073.709551616", "+1", " 1"] {
            let amount_flag = format!("--amount-alpha={amount}");
            let fixture = Fixture::new(&[
                "rtao",
                "evm",
                "stake",
                "remove",
                "--netuid",
                "7",
                &amount_flag,
                "--hotkey",
                &hotkey,
                "--json",
                "--yes",
            ])?;
            let fake = FakeTx::default();
            let error = stake_with_backend(&fixture.ctx, fixture.leaf()?, &fake)
                .await
                .err()
                .ok_or("expected native amount refusal")?;
            assert_eq!(error.code, 2);
            assert!(fake.calls.lock().map_err(|_| "poisoned")?.is_empty());
        }
        Ok(())
    }
}
