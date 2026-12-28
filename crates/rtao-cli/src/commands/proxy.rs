// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/proxy.py @ 8cf229f8ef969389d054a4c161b53ffd164a041f (Apache-2.0); modified by rtao.
// Additional source at the same commit/license: sdk/python/bittensor/config.py.
//! Proxy delegation, saved announcements and pure-account bookkeeping.

use super::{
    generated::{self, TxRequest},
    schema::{self, Field},
};
use crate::{
    books::{AccountLookup, FsAccountLookup, ProxyBook, public_json_truthy},
    context::{AppContext, ExternalSignerFactory, SubmissionOptions},
    error::CliError,
    globals::{Tier, with_globals},
    output::TableSpec,
    prompt::{
        PromptError, PromptFlow, PromptHistory, PromptResolver, PromptSpec, PromptValidation,
        Terminal, ask_with, fill_missing, python_strip,
    },
};
use clap::{Arg, ArgAction, ArgMatches, Command};
use rtao_client::{Client, config::Paths};
use rtao_primitives::{AccountId, pyfmt};
use rtao_tx::ExtrinsicResult;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

mod fund;
mod funding;
mod journal;
pub(crate) use journal::load as load_announcement_rows;
mod protected;
pub(super) use protected::pow_registration_context;
pub(crate) use protected::{check_controller_dispatch, protected_owner};

fn failure(error: impl std::fmt::Display) -> CliError {
    CliError::failure(error.to_string())
}

fn prompt_error(error: PromptError) -> CliError {
    CliError {
        code: error.exit_code(),
        ..crate::error::CliError::failure(error.to_string())
    }
}

fn fields(op: &str) -> Result<Vec<Field>, CliError> {
    schema::intent_fields(
        rtao_catalog::INTENTS
            .iter()
            .find(|spec| spec.name == op)
            .ok_or_else(|| CliError::input(format!("unknown proxy operation {op:?}")))?,
    )
}

fn proxy_choices(command: Command, field: &str) -> Command {
    command.mut_arg(field, |arg| {
        arg.value_parser(rtao_intents::proxy::PROXY_TYPES)
    })
}

pub(crate) const EXPLICIT_EXECUTE_FIELDS: [&str; 3] = ["delegate_ss58", "real_ss58", "inner_op"];

const EXPLICIT_EXECUTE_OPTIONS: [&str; 6] = [
    "inner_args",
    "force_proxy_type",
    "announced_call_data",
    "expected_call_hash",
    "announced_spec_version",
    "announced_call_semantics",
];

pub(crate) fn is_explicit_execution(matches: &ArgMatches) -> bool {
    EXPLICIT_EXECUTE_FIELDS
        .iter()
        .any(|field| matches.value_source(field) == Some(clap::parser::ValueSource::CommandLine))
}

/// Build proxy lifecycle, execution and local inspection commands.
pub fn command() -> Result<Command, CliError> {
    let create = proxy_choices(
        generated::intent_command("create_pure_proxy")?,
        "proxy_type",
    )
    .name("create")
    .arg(
        Arg::new("name")
            .long("name")
            .help("Save the spawned address and creation coordinates in the local proxy book."),
    );
    let add = proxy_choices(generated::intent_command("add_proxy")?, "proxy_type")
        .name("add")
        .mut_arg("delegate_ss58", |arg| arg.required(true));
    let remove = proxy_choices(generated::intent_command("remove_proxy")?, "proxy_type")
        .name("remove")
        .arg(
            Arg::new("all_proxies")
                .long("all")
                .action(ArgAction::SetTrue)
                .help("Remove every proxy at once, including the hotkey's Validate/Weights grants; pure accounts may become inaccessible."),
        );
    let kill = proxy_choices(generated::intent_command("kill_pure_proxy")?, "proxy_type")
        .name("kill")
        .about("Kill a pure proxy; empty it first, because remaining funds become inaccessible.")
        .arg(Arg::new("name").index(1).help(
            "Saved proxy entry supplying its spawner, type, index, height and ext-index; flags override it."));
    let list = with_globals(
        Command::new("list")
            .about("Show an account's on-chain proxy delegations and reserved deposit.")
            .arg(
                Arg::new("coldkey_ss58")
                    .long("coldkey")
                    .help(crate::books::ss58_param_help("coldkey_ss58")),
            ),
        Tier::Read,
    );
    let mut execute = proxy_choices(
        generated::intent_command("execute_proxy_announced")?,
        "force_proxy_type",
    )
    .name("execute")
    .after_help("With --wallet, execute all ready saved ordinary announcements, or select one with --index. To supply an explicit call, pass --delegate, --real and --inner-op together.")
    .mut_arg("inner_args", |arg| arg.default_value("{}"))
    .arg(
        Arg::new("execute_index")
            .long("index")
            .value_name("NUMBER")
            .value_parser(clap::value_parser!(u64).range(1..))
            .conflicts_with_all(EXPLICIT_EXECUTE_FIELDS)
            .conflicts_with_all(EXPLICIT_EXECUTE_OPTIONS)
            .help("Execute one saved protected-account announcement."),
    )
    .arg(
        Arg::new("fee_payer")
            .long("fee-payer")
            .conflicts_with_all(EXPLICIT_EXECUTE_FIELDS)
            .help("Local single-key wallet that signs and pays for execution."),
    );
    for field in EXPLICIT_EXECUTE_FIELDS {
        execute = execute.mut_arg(field, |arg| {
            arg.required(false).requires_all(
                EXPLICIT_EXECUTE_FIELDS
                    .into_iter()
                    .filter(|other| *other != field),
            )
        });
    }
    for field in EXPLICIT_EXECUTE_OPTIONS {
        execute = execute.mut_arg(field, |arg| arg.requires_all(EXPLICIT_EXECUTE_FIELDS));
    }
    let journal = with_globals(
        Command::new("journal")
            .about("Inspect saved delayed proxy announcements for the selected wallet and chain.")
            .arg(
                Arg::new("journal_index")
                    .long("index")
                    .value_name("NUMBER")
                    .value_parser(clap::value_parser!(u64).range(1..))
                    .help("Inspect one saved announcement and check its call bytes."),
            ),
        Tier::Read,
    );
    Ok(Command::new("proxy")
        .about("On-chain proxy management and the local proxy book.")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommands([
            create,
            add,
            remove,
            kill,
            list,
            execute,
            with_globals(
                Command::new("fund")
                    .about("Top up a protected account's controller from a separate local wallet after migration.")
                    .after_help("Select the controller with --wallet. The transfer covers only the shortfall shown by proxy show. Use --dry-run to review the amount and payer.")
                    .arg(Arg::new("from_wallet").long("from-wallet").required(true)
                        .value_name("NAME").help("Single-key wallet paying the top-up and transfer fee."))
                    .arg(Arg::new("__period").long("period").value_parser(clap::value_parser!(u32))),
                Tier::Tx,
            ),
            with_globals(
                Command::new("cancel")
                    .about("Cancel saved ordinary protected-account announcements as their controller.")
                    .arg(
                        Arg::new("cancel_index")
                            .long("index")
                            .value_name("NUMBER")
                            .value_parser(clap::value_parser!(u64).range(1..))
                            .help("Cancel one saved announcement by index. Omit to review the selected protected account's entire pending queue."),
                    )
                    .arg(
                        Arg::new("__period")
                            .long("period")
                            .value_parser(clap::value_parser!(u32)),
                    ),
                Tier::Tx,
            ),
            journal,
            with_globals(
                Command::new("show")
                    .about("Show a protected account and pending announcements at finalized state.")
                    .after_help("The countdown uses the saved proxy type and its live delay. An elapsed delay alone does not guarantee execution. If the same call hash appears more than once for this controller and protected account, saved execution remains blocked even with --index.")
                    .arg(
                        Arg::new("show_index")
                            .long("index")
                            .value_name("NUMBER")
                            .value_parser(clap::value_parser!(u64).range(1..))
                            .help("Show chain evidence for one saved announcement."),
                    ),
                Tier::Read,
            ),
            book_command(),
        ]))
}

/// Reserve command fields so execute's inner force type stays an intent input.
pub fn reserved(matches: &ArgMatches) -> Result<Vec<&'static str>, CliError> {
    let (name, _) = matches
        .subcommand()
        .ok_or_else(|| CliError::input("missing proxy command"))?;
    match name {
        "create" => {
            let mut names = generated::intent_reserved("create_pure_proxy")?;
            names.push("name");
            Ok(names)
        }
        "add" => generated::intent_reserved("add_proxy"),
        "remove" => {
            let mut names = generated::intent_reserved("remove_proxy")?;
            names.push("all_proxies");
            Ok(names)
        }
        "kill" => {
            let mut names = generated::intent_reserved("kill_pure_proxy")?;
            names.push("name");
            Ok(names)
        }
        "list" => Ok(vec!["coldkey_ss58"]),
        "execute" => {
            let mut names = generated::intent_reserved("execute_proxy_announced")?;
            names.extend(["execute_index", "fee_payer"]);
            Ok(names)
        }
        "fund" => Ok(vec!["from_wallet"]),
        "journal" => Ok(vec!["journal_index"]),
        "cancel" => Ok(vec!["cancel_index"]),
        "show" => Ok(vec!["show_index"]),
        "book" => Ok(Vec::new()),
        _ => Err(CliError::input(format!("unknown proxy command {name:?}"))),
    }
}

enum AfterSubmit {
    None,
    Create { name: Option<String> },
    Kill { name: Option<String> },
    RemoveHotkeyProxies,
}

enum RequestKind {
    Transaction {
        tx: TxRequest,
        after: AfterSubmit,
        proxy_override: Option<String>,
    },
    List(AccountId),
    Journal(Option<u64>),
    ShowProtected(Option<u64>),
    Fund {
        from_wallet: String,
        period: Option<u32>,
    },
    ExecuteSaved {
        index: Option<u64>,
        fee_payer: Option<String>,
        period: Option<u32>,
    },
    CancelSaved {
        index: Option<u64>,
        period: Option<u32>,
    },
}

/// Prepared command, including the pure-account lifecycle metadata.
pub struct Request {
    kind: RequestKind,
}

impl Request {
    /// Resolve public arguments and safety prompts before connecting/unlocking.
    pub fn from_matches(
        ctx: &mut AppContext,
        matches: &ArgMatches,
        history: &mut PromptHistory,
    ) -> Result<Self, CliError> {
        let (name, leaf) = matches
            .subcommand()
            .ok_or_else(|| CliError::input("missing proxy command"))?;
        if name == "journal" {
            return Ok(Self {
                kind: RequestKind::Journal(leaf.get_one::<u64>("journal_index").copied()),
            });
        }
        if name == "fund" {
            if !ctx.globals.wallet_given || ctx.globals.wallet_name.is_empty() {
                return Err(CliError::input("select the controller with --wallet"));
            }
            let from_wallet = text(leaf, "from_wallet")
                .filter(|name| !name.trim().is_empty() && *name != ctx.globals.wallet_name)
                .ok_or_else(|| {
                    CliError::input("choose a separate funding wallet with --from-wallet")
                })?;
            return Ok(Self {
                kind: RequestKind::Fund {
                    from_wallet: from_wallet.to_owned(),
                    period: period(leaf),
                },
            });
        }
        if name == "show" {
            return Ok(Self {
                kind: RequestKind::ShowProtected(leaf.get_one::<u64>("show_index").copied()),
            });
        }
        if name == "cancel" {
            return Ok(Self {
                kind: RequestKind::CancelSaved {
                    index: leaf.get_one::<u64>("cancel_index").copied(),
                    period: period(leaf),
                },
            });
        }
        if name == "execute" && !is_explicit_execution(leaf) {
            let index = leaf.get_one::<u64>("execute_index").copied();
            if index.is_none() && (!ctx.globals.wallet_given || ctx.globals.wallet_name.is_empty())
            {
                return Err(CliError::input(
                    "select a wallet with --wallet to execute ready announcements",
                ));
            }
            return Ok(Self {
                kind: RequestKind::ExecuteSaved {
                    index,
                    fee_payer: text(leaf, "fee_payer").map(str::to_owned),
                    period: period(leaf),
                },
            });
        }
        if name == "list" {
            return Ok(Self {
                kind: RequestKind::List(
                    ctx.resolve_address("coldkey_ss58", text(leaf, "coldkey_ss58"))?
                        .ok_or_else(|| CliError::input("proxy list requires a public coldkey"))?,
                ),
            });
        }
        if name == "kill" {
            return kill_request(ctx, leaf, history);
        }
        let (op, after) = match name {
            "create" => (
                "create_pure_proxy",
                AfterSubmit::Create {
                    name: text(leaf, "name").map(str::to_owned),
                },
            ),
            "add" => ("add_proxy", AfterSubmit::None),
            "remove" if leaf.get_flag("all_proxies") => {
                confirm_remove_all(ctx)?;
                let tx = TxRequest {
                    op: "remove_proxies",
                    args: Map::new(),
                    period: period(leaf),
                };
                tx.intent()?;
                // Resolve once: when acting for another account (--proxy-for or
                // the proxy_for config), only that account's proxies are in scope.
                let dispatch_as = ctx.dispatch_proxy(None)?;
                return Ok(Self {
                    kind: RequestKind::Transaction {
                        tx,
                        after: if dispatch_as.is_none() {
                            AfterSubmit::RemoveHotkeyProxies
                        } else {
                            AfterSubmit::None
                        },
                        proxy_override: Some(
                            dispatch_as.map_or_else(|| "self".into(), |real| real.to_string()),
                        ),
                    },
                });
            }
            "remove" => ("remove_proxy", AfterSubmit::None),
            "execute" => ("execute_proxy_announced", AfterSubmit::None),
            _ => return Err(CliError::input(format!("unknown proxy command {name:?}"))),
        };
        let tx = TxRequest::from_matches(ctx, op, leaf, history)?;
        // Proxy.proxy_announced identifies its own real account. The signing
        // account submits it directly, even if the CLI defaults to a proxy.
        let proxy_override = (name == "execute").then(|| "self".to_owned());
        Ok(Self {
            kind: RequestKind::Transaction {
                tx,
                after,
                proxy_override,
            },
        })
    }
}

fn text<'a>(matches: &'a ArgMatches, field: &str) -> Option<&'a str> {
    matches.get_one::<String>(field).map(String::as_str)
}

fn period(matches: &ArgMatches) -> Option<u32> {
    matches.get_one::<u32>("__period").copied()
}

fn confirm_remove_all(ctx: &AppContext) -> Result<(), CliError> {
    let mut terminal = ctx.terminal.clone();
    if ctx.globals.assume_yes || !ctx.prompt_context().interactive(&terminal) {
        return Ok(());
    }
    ctx.output.message("removing ALL proxies: any pure proxy spawned by this account becomes permanently inaccessible, along with its funds").map_err(failure)?;
    let reply = terminal
        .read_line("type \"remove all\" to continue: ")
        .map_err(prompt_error)?;
    if python_strip(&reply).to_lowercase() != "remove all" {
        return Err(CliError::failure("aborted."));
    }
    Ok(())
}

struct KillResolver<'a> {
    ctx: &'a AppContext,
    fields: &'a [Field],
}
impl PromptResolver for KillResolver<'_> {
    fn parse(&mut self, spec: &PromptSpec, raw: &str) -> Result<Value, PromptValidation> {
        if spec.field == "spawner_ss58" {
            return self
                .ctx
                .resolve_address("coldkey_ss58", Some(raw))
                .map(|account| json!(account))
                .map_err(|error| PromptValidation::Message(error.message));
        }
        schema::coerce(
            self.fields
                .iter()
                .find(|field| field.name == spec.field)
                .ok_or_else(|| {
                    PromptValidation::Message("unknown pure-proxy creation field".into())
                })?,
            raw,
        )
        .map_err(|error| PromptValidation::Message(error.message))
    }
    fn custom(
        &mut self,
        spec: &PromptSpec,
        terminal: &mut dyn Terminal,
        answers: &mut Map<String, Value>,
    ) -> Result<Vec<String>, PromptError> {
        let lookup = FsAccountLookup::new(self.ctx.globals.wallet_path.clone())
            .map_err(|error| PromptError::InvalidValue(error.to_string()))?;
        let mut seen = BTreeSet::new();
        let mut choices = Vec::new();
        for entry in &self.ctx.books.addresses {
            if let (Some(name), Some(address)) = (entry["name"].as_str(), entry["address"].as_str())
                && seen.insert(address.to_owned())
            {
                choices.push((name.to_owned(), address.to_owned()));
            }
        }
        for entry in lookup
            .candidates()
            .into_iter()
            .filter(|entry| entry.source == "wallet" && entry.name != self.ctx.globals.wallet_name)
        {
            if seen.insert(entry.address.clone()) {
                choices.push((entry.name, entry.address));
            }
        }
        for (index, (name, account)) in choices.iter().enumerate() {
            terminal.message(&format!("{}  {name}  {account}", index + 1))?;
        }
        let (value, _) = ask_with(&self.ctx.prompt_context(), terminal, spec, |raw| {
            let raw = if let Ok(index) = raw.parse::<usize>()
                && !choices.is_empty()
            {
                choices
                    .get(index.saturating_sub(1))
                    .filter(|_| index > 0)
                    .map(|(_, address)| address.as_str())
                    .ok_or_else(|| {
                        PromptValidation::Message(format!(
                            "enter a number between 1 and {}",
                            choices.len()
                        ))
                    })?
            } else {
                raw
            };
            self.parse(spec, raw)
        })?;
        let token = value
            .as_str()
            .ok_or_else(|| PromptError::InvalidValue("selected account is not text".into()))?
            .to_owned();
        answers.insert(spec.field.clone(), value);
        Ok(vec![spec.flag.clone(), token])
    }
}

fn kill_request(
    ctx: &mut AppContext,
    matches: &ArgMatches,
    history: &mut PromptHistory,
) -> Result<Request, CliError> {
    let name = text(matches, "name").map(str::to_owned);
    let entry = name
        .as_deref()
        .map(|name| {
            ctx.books.proxy(name).cloned().ok_or_else(|| {
                CliError::failure(format!(
                    "proxy {} not found in the proxy book",
                    pyfmt::string_repr(name)
                ))
                .with_help("`rtao proxy book list` shows saved entries")
            })
        })
        .transpose()?;
    let entry_value = |key: &str| {
        entry
            .as_ref()
            .and_then(|entry| entry.get(key))
            .filter(|value| !value.is_null())
            .cloned()
    };
    let fields = fields("kill_pure_proxy")?;
    let mut answers = Map::new();
    for field in &fields {
        let value = text(matches, field.name)
            .filter(|raw| field.name != "spawner_ss58" || !raw.is_empty())
            .map(|raw| schema::coerce(field, raw))
            .transpose()?
            .or_else(|| {
                entry_value(if field.name == "spawner_ss58" {
                    "spawner"
                } else {
                    field.name
                })
            });
        let value = if matches!(field.name, "index" | "height" | "ext_index") {
            value
                .map(|value| match value.as_str() {
                    Some(raw) => schema::coerce(field, raw),
                    None => Ok(value),
                })
                .transpose()?
        } else {
            value
        };
        if let Some(value) = value {
            answers.insert(field.name.into(), value);
        }
    }
    // CLI requires these creation coordinates even though the lower-level
    // intent's constructor has zero defaults. Explicit zero overrides the book.
    let mut missing = Vec::new();
    for field in ["spawner_ss58", "height", "ext_index"] {
        if !answers.get(field).is_some_and(|value| !value.is_null()) {
            let mut spec = PromptSpec::new(
                field,
                format!("--{}", field.trim_end_matches("_ss58").replace('_', "-")),
            );
            if field == "spawner_ss58" {
                spec.flow = PromptFlow::DestinationAccount;
            } else {
                spec.placeholder = Some("integer".into());
            }
            missing.push(spec);
        }
    }
    let mut terminal = ctx.terminal.clone();
    fill_missing(
        &ctx.prompt_context(),
        &mut terminal,
        &missing,
        &mut answers,
        &mut KillResolver {
            ctx,
            fields: &fields,
        },
        history,
    )
    .map_err(prompt_error)?;
    let raw = answers
        .get("spawner_ss58")
        .and_then(Value::as_str)
        .ok_or_else(|| CliError::input("--spawner requires an account reference"))?;
    let spawner = ctx
        .resolve_address("coldkey_ss58", Some(raw))?
        .ok_or_else(|| CliError::input("--spawner requires an account reference"))?;
    answers.insert("spawner_ss58".into(), json!(spawner));
    if answers
        .get("proxy_type")
        .is_none_or(|value| value.as_str() == Some(""))
    {
        answers.insert("proxy_type".into(), json!("Staking"));
    }
    if !answers.contains_key("index") {
        answers.insert("index".into(), json!(0));
    }
    let proxy_override = match ctx.globals.proxy_for.as_deref() {
        Some("self") => Some("self".into()),
        Some(raw) if !raw.is_empty() => Some(
            ctx.resolve_address("proxy_for", Some(raw))?
                .ok_or_else(|| CliError::input("--proxy-for requires an account reference"))?
                .to_string(),
        ),
        _ => entry_value("address")
            .and_then(|value| {
                value
                    .as_str()
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
            })
            .map(|raw| {
                ctx.resolve_address("proxy_for", Some(&raw))?
                    .ok_or_else(|| CliError::input("saved proxy has no account"))
                    .map(|account| account.to_string())
            })
            .transpose()?,
    };
    if proxy_override
        .as_deref()
        .is_none_or(|target| target == "self")
    {
        ctx.output.message("note: kill_pure must be dispatched by the pure account itself; without `--proxy-for` the call is signed directly and will likely fail with NoPermission").map_err(failure)?;
    }
    let tx = TxRequest {
        op: "kill_pure_proxy",
        args: answers,
        period: period(matches),
    };
    tx.intent()?;
    Ok(Request {
        kind: RequestKind::Transaction {
            tx,
            after: AfterSubmit::Kill { name },
            proxy_override,
        },
    })
}

/// Execute through the ordinary SDK review, proxy/multisig and receipt boundary.
/// Pure-account book changes happen only after a successful actual receipt.
pub async fn execute(
    ctx: &mut AppContext,
    client: &Client,
    request: &Request,
    options: SubmissionOptions<'_>,
    external: Option<&dyn ExternalSignerFactory>,
    history: &mut PromptHistory,
) -> Result<Option<ExtrinsicResult>, CliError> {
    match &request.kind {
        RequestKind::Journal(index) => {
            let paths = context_paths(ctx)?;
            journal::show(ctx, paths.proxy_announcements(), client.genesis(), *index).await?;
            Ok(None)
        }
        RequestKind::Fund {
            from_wallet,
            period,
        } => {
            fund::execute(
                ctx,
                client,
                from_wallet,
                SubmissionOptions {
                    period: period.or(options.period),
                    ..options
                },
                external,
                history,
            )
            .await
        }
        RequestKind::ShowProtected(index) => {
            protected::show(ctx, client, context_paths(ctx)?, *index).await?;
            Ok(None)
        }
        RequestKind::List(owner) => {
            list(ctx, client, *owner).await?;
            Ok(None)
        }
        RequestKind::ExecuteSaved {
            index,
            fee_payer,
            period,
        } => {
            let paths = context_paths(ctx)?;
            let ready =
                protected::prepare_saved_executions(ctx, client, &paths, *index, *period).await?;
            protected::execute_ready(
                ctx,
                client,
                &ready,
                fee_payer.as_deref(),
                options,
                external,
                history,
            )
            .await
        }
        RequestKind::CancelSaved { index, period } => {
            let paths = context_paths(ctx)?;
            protected::cancel_saved(
                ctx,
                client,
                &paths,
                *index,
                SubmissionOptions {
                    period: period.or(options.period),
                    ..options
                },
                external,
                history,
            )
            .await
        }
        RequestKind::Transaction {
            tx,
            after,
            proxy_override,
        } => {
            let previous = ctx.globals.proxy_for.clone();
            if let Some(target) = proxy_override {
                ctx.globals.proxy_for = Some(target.clone());
            }
            let result = generated::execute_tx(ctx, client, tx, options, external, history).await;
            ctx.globals.proxy_for = previous;
            let result = result?;
            if let Some(receipt) = result.as_ref().filter(|receipt| receipt.success) {
                // Approval success alone does not mean the pure account died.
                // Retain its recovery coordinates until as_multi executed it.
                if !matches!(after, AfterSubmit::Kill { .. }) || kill_dispatched(ctx, receipt) {
                    after_submit(ctx, tx, after, receipt).await?;
                }
            }
            if matches!(after, AfterSubmit::RemoveHotkeyProxies)
                && result.as_ref().is_none_or(|receipt| receipt.success)
            {
                let hotkey =
                    remove_hotkey_proxies(ctx, client, tx, options, external, history).await?;
                return Ok(hotkey.or(result));
            }
            Ok(result)
        }
    }
}

/// Validate/Weights grants are keyed by the hotkey, which the coldkey's
/// `remove_proxies` cannot revoke. Follow it with a hotkey-signed call when
/// the local hotkey holds any proxies.
async fn remove_hotkey_proxies(
    ctx: &mut AppContext,
    client: &Client,
    coldkey: &TxRequest,
    options: SubmissionOptions<'_>,
    external: Option<&dyn ExternalSignerFactory>,
    history: &mut PromptHistory,
) -> Result<Option<ExtrinsicResult>, CliError> {
    let Some(hotkey) = local_hotkey(ctx) else {
        return Ok(None);
    };
    let data = rtao_reads::generated::interfaces::proxies(client, hotkey)
        .await
        .map_err(CliError::from)?;
    if data.proxies.is_empty() {
        return Ok(None);
    }
    let tx = TxRequest {
        op: "remove_proxies",
        args: Map::from_iter([("from_hotkey".into(), json!(true))]),
        period: coldkey.period,
    };
    let previous = ctx.globals.proxy_for.replace("self".into());
    let result = generated::execute_tx(ctx, client, &tx, options, external, history).await;
    ctx.globals.proxy_for = previous;
    result
}

/// Address of the wallet's hotkey, or `None` when no local hotkey is available.
fn local_hotkey(ctx: &AppContext) -> Option<AccountId> {
    if ctx.globals.uses_external_signer() {
        return None;
    }
    ctx.resolve_address("hotkey_ss58", None).ok().flatten()
}

fn kill_dispatched(ctx: &AppContext, receipt: &ExtrinsicResult) -> bool {
    let Some(entry) = ctx.books.multisig(&ctx.globals.wallet_name) else {
        return true;
    };
    // as_multi_threshold_1 dispatches immediately and emits no MultisigExecuted.
    entry.get("threshold").and_then(Value::as_u64) == Some(1)
        || crate::call::multisig_executed(receipt)
}

async fn list(ctx: &AppContext, client: &Client, owner: AccountId) -> Result<(), CliError> {
    let lookup = FsAccountLookup::new(ctx.globals.wallet_path.clone()).map_err(failure)?;
    for entry in lookup
        .candidates()
        .into_iter()
        .filter(|entry| entry.source == "wallet")
    {
        ctx.output
            .name_address(&entry.address, &entry.name)
            .map_err(failure)?;
    }
    for entry in ctx.books.addresses.iter().chain(&ctx.books.proxies) {
        if let (Some(name), Some(address)) = (entry["name"].as_str(), entry["address"].as_str()) {
            ctx.output.name_address(address, name).map_err(failure)?;
        }
    }
    let data = rtao_reads::generated::interfaces::proxies(client, owner)
        .await
        .map_err(CliError::from)?;
    let records = serde_json::to_value(&data.proxies).map_err(failure)?;
    let payload = json!({"account":owner,"proxies":records,"deposit":data.deposit.to_string()});
    if ctx.output.options.json_mode {
        return ctx.output.value(&payload).map_err(failure);
    }
    let names = ctx.output.address_names().map_err(failure)?;
    let label = |account: &str| {
        names
            .get(account)
            .map(|name| format!("{name} ({account})"))
            .unwrap_or_else(|| account.to_owned())
    };
    let rows = records
        .as_array()
        .ok_or_else(|| failure("proxy delegations are not a list"))?
        .iter()
        .map(|row| {
            vec![
                json!(label(row["delegate"].as_str().unwrap_or(""))),
                row["proxy_type"].clone(),
                row["delay"].clone(),
            ]
        })
        .collect();
    ctx.output
        .columns(&TableSpec {
            title: format!("on-chain proxies — {}", label(&owner.to_string())),
            columns: vec!["delegate".into(), "type".into(), "delay".into()],
            rows,
            records: Some(records),
            right_align: BTreeSet::new(),
            legend: Vec::new(),
            footer: (!data.proxies.is_empty()).then(|| format!("deposit {}", data.deposit)),
        })
        .map_err(failure)
}

fn context_paths(ctx: &AppContext) -> Result<Paths, CliError> {
    match &ctx.config_store {
        Some(store) => Ok(store.paths().clone()),
        None => Paths::from_process().map_err(failure),
    }
}

fn context_book(ctx: &AppContext) -> Result<ProxyBook, CliError> {
    Ok(ProxyBook::new(&context_paths(ctx)?))
}

fn book_command() -> Command {
    let add = Command::new("add")
        .about("Add an entry to the local proxy address book.")
        .arg(Arg::new("name").long("name").required(true))
        .arg(
            Arg::new("address")
                .long("address")
                .required(true)
                .help("Pure or delegate proxy SS58."),
        )
        .arg(Arg::new("spawner").long("spawner").default_value(""))
        .arg(
            Arg::new("proxy_type")
                .long("proxy-type")
                .default_value("Staking")
                .value_parser(rtao_intents::proxy::PROXY_TYPES),
        )
        .arg(
            Arg::new("delay")
                .long("delay")
                .default_value("0")
                .allow_hyphen_values(true),
        )
        .arg(
            Arg::new("index")
                .long("index")
                .default_value("0")
                .allow_hyphen_values(true),
        )
        .arg(Arg::new("height").long("height").allow_hyphen_values(true))
        .arg(
            Arg::new("ext_index")
                .long("ext-index")
                .allow_hyphen_values(true),
        )
        .arg(Arg::new("note").long("note").default_value(""))
        .arg(
            Arg::new("account_mode")
                .long("account-mode")
                .default_value("legacy")
                .help("Derivation mode used at creation: legacy or safe."),
        );
    Command::new("book")
        .about("Local proxy address book (named pure/delegate proxies).")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommands([
            with_globals(add, Tier::Read),
            with_globals(
                Command::new("list").about("List saved proxies.").arg(
                    Arg::new("verify")
                        .long("verify")
                        .action(ArgAction::SetTrue)
                        .help("Check each entry against on-chain proxy state."),
                ),
                Tier::Read,
            ),
            with_globals(
                Command::new("remove")
                    .about("Remove a proxy book entry.")
                    .arg(Arg::new("name").required(true)),
                Tier::Read,
            ),
            with_globals(
                Command::new("update")
                    .about("Update a proxy book entry.")
                    .arg(Arg::new("name").required(true))
                    .arg(Arg::new("address").long("address"))
                    .arg(Arg::new("note").long("note")),
                Tier::Read,
            ),
            with_globals(
                Command::new("clear").about("Clear the local proxy address book."),
                Tier::Read,
            ),
        ])
}

/// Execute a `proxy book` group. Only a nonempty `list --verify` connects.
pub async fn book_run(ctx: &AppContext, paths: &Paths, group: &ArgMatches) -> Result<(), CliError> {
    let (name, leaf) = group
        .subcommand()
        .ok_or_else(|| CliError::input("missing proxy book command"))?;
    if name == "list" && leaf.get_flag("verify") {
        let entries = ProxyBook::new(paths).load().await.map_err(failure)?;
        if !entries.is_empty() {
            return ctx
                .run(|client| async move { book_list(ctx, paths, entries, Some(&client)).await })
                .await;
        }
        return book_list(ctx, paths, entries, None).await;
    }
    book_execute(ctx, paths, group, None).await
}

/// Execute book mutations or verification with an injected, already-open client.
/// Mutations never request a signer or submit an extrinsic.
pub async fn book_execute(
    ctx: &AppContext,
    paths: &Paths,
    group: &ArgMatches,
    client: Option<&Client>,
) -> Result<(), CliError> {
    let (name, leaf) = group
        .subcommand()
        .ok_or_else(|| CliError::input("missing proxy book command"))?;
    let book = ProxyBook::new(paths);
    let name_arg = || text(leaf, "name").ok_or_else(|| CliError::input("missing proxy book name"));
    match name {
        "add" => {
            let account_mode = match text(leaf, "account_mode").unwrap_or("legacy") {
                mode @ ("legacy" | "safe") => mode,
                _ => return Err(CliError::input("account_mode must be 'legacy' or 'safe'")),
            };
            let mut entry = json!({"name":name_arg()?,"address":text(leaf,"address").ok_or_else(|| CliError::input("missing proxy address"))?,"spawner":text(leaf,"spawner").unwrap_or_default(),"proxy_type":text(leaf,"proxy_type").unwrap_or("Staking"),"note":text(leaf,"note").unwrap_or_default(),"account_mode":account_mode});
            for field in ["delay", "index", "height", "ext_index"] {
                if let Some(raw) = text(leaf, field) {
                    let value = rtao_primitives::pyfmt::parse_integer(raw).ok_or_else(|| {
                        CliError::input(format!("expected an integer, got {raw:?}"))
                    })?;
                    entry[field] =
                        rtao_primitives::json::from_str(&value.to_string()).map_err(failure)?;
                }
            }
            let stored = book.add(entry).await.map_err(failure)?;
            show_detail(
                ctx,
                "added proxy",
                json!({"entry":stored,"path":book.path()}),
            )
        }
        "list" => {
            let entries = book.load().await.map_err(failure)?;
            if leaf.get_flag("verify") && !entries.is_empty() && client.is_none() {
                return Err(CliError::input("proxy book verification requires a client"));
            }
            book_list(
                ctx,
                paths,
                entries,
                if leaf.get_flag("verify") {
                    client
                } else {
                    None
                },
            )
            .await
        }
        "remove" => {
            let name = name_arg()?;
            let existed = book.remove(name).await.map_err(failure)?;
            show_detail(ctx, "removed proxy", json!({"name":name,"existed":existed}))
        }
        "update" => {
            let name = name_arg()?;
            let updates = ["address", "note"]
                .into_iter()
                .filter_map(|key| text(leaf, key).map(|value| (key.to_owned(), json!(value))))
                .collect();
            let entry = book
                .update(name, updates)
                .await
                .map_err(failure)?
                .ok_or_else(|| failure(format!("proxy {} not found", pyfmt::string_repr(name))))?;
            show_detail(ctx, "updated proxy", entry)
        }
        "clear" => {
            let count = book.clear().await.map_err(failure)?;
            show_detail(
                ctx,
                "cleared proxies",
                json!({"removed":count,"path":book.path()}),
            )
        }
        _ => Err(CliError::input(format!(
            "unknown proxy book command {name:?}"
        ))),
    }
}

fn show_detail(ctx: &AppContext, title: &str, payload: Value) -> Result<(), CliError> {
    let fields = payload
        .as_object()
        .map(|object| {
            object
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    ctx.output
        .detail(Some(title), &fields, Some(&payload))
        .map_err(failure)
}

async fn book_list(
    ctx: &AppContext,
    paths: &Paths,
    mut entries: Vec<Value>,
    client: Option<&Client>,
) -> Result<(), CliError> {
    if let Some(client) = client {
        for entry in &mut entries {
            let status = book_status(client, entry).await?;
            entry
                .as_object_mut()
                .ok_or_else(|| failure("proxy book entry must be an object"))?
                .insert("status".into(), json!(status));
        }
    }
    let book = ProxyBook::new(paths);
    if ctx.globals.json {
        return ctx
            .output
            .value(&json!({"path":book.path(),"proxies":entries}))
            .map_err(failure);
    }
    let names = ctx.output.address_names().map_err(failure)?;
    let nodes = entries
        .iter()
        .map(|entry| {
            let string = |key| {
                entry
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
            };
            let mut meta = vec![string("proxy_type").unwrap_or("Staking").to_owned()];
            if let Some(delay) = entry.get("delay").filter(|value| public_json_truthy(value)) {
                meta.push(format!("delay {}", crate::globals::config_string(delay)));
            }
            if let Some(spawner) = string("spawner") {
                meta.push(format!(
                    "pure, spawned by {}",
                    names.get(spawner).map(String::as_str).unwrap_or(spawner)
                ));
            }
            let mut leaves = vec![
                string("address").unwrap_or("—").to_owned(),
                meta.join(" · "),
            ];
            for key in ["note", "status"] {
                if let Some(text) = string(key) {
                    leaves.push(text.to_owned());
                }
            }
            (string("name").unwrap_or_default().to_owned(), leaves)
        })
        .collect::<Vec<_>>();
    ctx.output
        .tree(
            &format!("proxy book ({})", book.path().display()),
            &nodes,
            Some(&json!(entries)),
        )
        .map_err(failure)
}

async fn book_status(client: &Client, entry: &Value) -> Result<String, CliError> {
    let Some(address) = entry
        .get("address")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    else {
        return Ok("no address recorded".into());
    };
    let account = address.parse::<AccountId>().map_err(failure)?;
    let data = rtao_reads::generated::interfaces::proxies(client, account)
        .await
        .map_err(CliError::from)?;
    if data.proxies.is_empty() {
        return Ok("stale: account has no on-chain delegations".into());
    }
    let Some(spawner) = entry
        .get("spawner")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
    else {
        let count = data.proxies.len();
        return Ok(format!(
            "ok: {count} on-chain delegation{}",
            if count == 1 { "" } else { "s" }
        ));
    };
    let wanted = entry
        .get("proxy_type")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or("Staking");
    let mut has_spawner = false;
    for delegation in data.proxies {
        if delegation.delegate.to_string() == spawner {
            has_spawner = true;
            if serde_json::to_value(delegation.proxy_type)
                .map_err(failure)?
                .as_str()
                == Some(wanted)
            {
                return Ok("ok".into());
            }
        }
    }
    Ok(if has_spawner {
        "mismatch: spawner is a delegate but with a different proxy type"
    } else {
        "stale: spawner is not a delegate of this account"
    }
    .into())
}

async fn after_submit(
    ctx: &mut AppContext,
    tx: &TxRequest,
    after: &AfterSubmit,
    receipt: &ExtrinsicResult,
) -> Result<(), CliError> {
    match after {
        AfterSubmit::None | AfterSubmit::RemoveHotkeyProxies => Ok(()),
        AfterSubmit::Kill { name: Some(name) } => {
            context_book(ctx)?.remove(name).await.map_err(failure)?;
            ctx.books
                .proxies
                .retain(|entry| entry.get("name").and_then(Value::as_str) != Some(name));
            ctx.output
                .message(&format!(
                    "removed {} from the proxy book",
                    pyfmt::string_repr(name)
                ))
                .map_err(failure)
        }
        AfterSubmit::Kill { name: None } => Ok(()),
        AfterSubmit::Create { name } => {
            let Some(pure) = receipt
                .data
                .get("pure_proxy")
                .and_then(Value::as_str)
                .filter(|pure| !pure.is_empty())
            else {
                if name.is_some() {
                    ctx.output.message("could not read the spawned address from the PureCreated event — add it manually with `rtao proxy book add`").map_err(failure)?;
                }
                return Ok(());
            };
            if let Some(name) = name {
                let mut entry = json!({"name":name,"address":pure,"spawner":receipt.data.get("spawner").cloned().unwrap_or_else(|| json!("")),
                    "proxy_type":tx.args.get("proxy_type").cloned().unwrap_or_else(|| json!("Staking")),
                    "delay":tx.args.get("delay").cloned().unwrap_or_else(|| json!(0)),
                    "index":tx.args.get("index").cloned().unwrap_or_else(|| json!(0)),"note":"",
                    "account_mode":receipt.data.get("pure_proxy_account_mode").cloned().unwrap_or_else(|| json!("legacy"))});
                for field in ["height", "ext_index"] {
                    if let Some(value) = receipt.data.get(field).filter(|value| !value.is_null()) {
                        entry[field] = value.clone();
                    }
                }
                let book = context_book(ctx)?;
                book.add(entry.clone()).await.map_err(failure)?;
                ctx.books
                    .proxies
                    .retain(|entry| entry.get("name").and_then(Value::as_str) != Some(name));
                ctx.books.proxies.push(entry);
                ctx.output
                    .message(&format!(
                        "saved to proxy book as {} ({}) — use it with `--proxy-for {name}`",
                        pyfmt::string_repr(name),
                        book.path().display()
                    ))
                    .map_err(failure)
            } else {
                // Python v488: the hint restores everything kill-pure needs.
                let text_of = |value: Option<&Value>, default: &str| match value {
                    Some(Value::String(text)) => text.clone(),
                    Some(value) if !value.is_null() => value.to_string(),
                    _ => default.to_owned(),
                };
                let mut restore = format!(
                    "rtao proxy book add --name NAME --address {pure} --account-mode {} --proxy-type {} --delay {} --index {}",
                    text_of(receipt.data.get("pure_proxy_account_mode"), "legacy"),
                    text_of(tx.args.get("proxy_type"), "Staking"),
                    text_of(tx.args.get("delay"), "0"),
                    text_of(tx.args.get("index"), "0"),
                );
                for key in ["spawner", "height", "ext_index"] {
                    if let Some(value) = receipt.data.get(key).filter(|value| !value.is_null()) {
                        restore.push_str(&format!(
                            " --{} {}",
                            key.replace('_', "-"),
                            text_of(Some(value), "")
                        ));
                    }
                }
                ctx.output.message(&format!("tip: save this pure proxy for later with `{restore}` (or pass --name on create to do it automatically)")).map_err(failure)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        application::command_tree,
        books::Books,
        globals::Globals,
        output::{MemorySink, Output, OutputOptions, Stream},
    };
    use rtao_client::{ClientConfig, Network, config::ConfigFile};
    use rtao_primitives::{CryptoType, IntoCoreValue};
    use rtao_signer::{
        BoxFuture, DynKeySource, KeyView, KeypairSigner, Signer, SignerError, SignerRole,
    };
    use rtao_testkit::{FakeChain, FakeState, Reply, SubmitScript, rpc::RpcClient};
    use std::{
        collections::VecDeque,
        path::{Path, PathBuf},
        sync::{
            Arc, Mutex,
            atomic::{AtomicU64, AtomicUsize, Ordering},
        },
    };

    type TestResult = Result<(), Box<dyn std::error::Error>>;
    const SPAWNER: AccountId = AccountId([3; 32]);
    const PURE: AccountId = AccountId([4; 32]);

    struct TerminalFixture {
        tty: bool,
        replies: VecDeque<String>,
        reads: Arc<AtomicUsize>,
    }
    impl Terminal for TerminalFixture {
        fn stdin_is_tty(&self) -> bool {
            self.tty
        }
        fn stderr_is_tty(&self) -> bool {
            self.tty
        }
        fn read_line(&mut self, _: &str) -> Result<String, PromptError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            self.replies.pop_front().ok_or(PromptError::Aborted)
        }
        fn read_secret(&mut self, _: &str) -> Result<rtao_wallet::SecretString, PromptError> {
            Err(PromptError::Unavailable)
        }
        fn message(&mut self, _: &str) -> Result<(), PromptError> {
            Ok(())
        }
    }

    fn parse(args: &[&str]) -> Result<ArgMatches, Box<dyn std::error::Error>> {
        Ok(command_tree([command()?]).try_get_matches_from(args)?)
    }

    fn context(
        parsed: &ArgMatches,
        books: Books,
        tty: bool,
        replies: &[&str],
    ) -> Result<(AppContext, MemorySink, Arc<AtomicUsize>), Box<dyn std::error::Error>> {
        let group = parsed.subcommand().ok_or("proxy group")?.1;
        let leaf = group.subcommand().ok_or("proxy command")?.1;
        let config = Map::new();
        let mut globals = Globals::resolve(
            parsed,
            &config,
            Path::new("/isolated/nonexistent-home"),
            |_| None,
        )?;
        globals.apply(leaf, &reserved(group)?)?;
        let reads = Arc::new(AtomicUsize::new(0));
        let mut ctx = AppContext::new(
            globals,
            config,
            books,
            Arc::new(Mutex::new(Box::new(TerminalFixture {
                tty,
                replies: replies.iter().map(|reply| (*reply).to_owned()).collect(),
                reads: reads.clone(),
            }))),
        );
        let sink = MemorySink::default();
        ctx.output = Output::new(
            OutputOptions {
                json_mode: ctx.globals.json,
                quiet: ctx.globals.quiet,
                network: Some("local".into()),
            },
            Arc::new(sink.clone()),
        );
        Ok((ctx, sink, reads))
    }

    fn book() -> Books {
        Books::from_values(
            json!([]),
            json!([{"name":"treasury","address":PURE,"spawner":SPAWNER,
            "proxy_type":"Any","delay":7,"index":9,"height":123,"ext_index":6,"note":"keep exact coordinates"}]),
            json!([]),
        )
    }

    fn transaction(request: &Request) -> Result<&TxRequest, CliError> {
        match &request.kind {
            RequestKind::Transaction { tx, .. } => Ok(tx),
            _ => Err(CliError::failure("expected transaction")),
        }
    }

    #[test]
    fn proxy_parser_preserves_choices_defaults_and_execute_field_ownership() -> TestResult {
        let delegate = SPAWNER.to_string();
        for choice in rtao_intents::proxy::PROXY_TYPES {
            let parsed = parse(&[
                "rtao",
                "proxy",
                "create",
                "--proxy-type",
                choice,
                "--delay",
                "4294967295",
                "--index",
                "65535",
                "--name",
                "treasury",
                "--period",
                "16",
                "--yes",
            ])?;
            let (mut ctx, _, _) = context(&parsed, Books::default(), false, &[])?;
            let request = Request::from_matches(
                &mut ctx,
                parsed.subcommand().ok_or("proxy")?.1,
                &mut PromptHistory::default(),
            )?;
            let tx = transaction(&request)?;
            assert_eq!(tx.op, "create_pure_proxy");
            assert_eq!(tx.args["proxy_type"], choice);
            assert_eq!(tx.args["delay"], u32::MAX);
            assert_eq!(tx.args["index"], u16::MAX);
            assert_eq!(tx.period, Some(16));
            tx.intent()?;
        }
        let parsed = parse(&[
            "rtao",
            "proxy",
            "execute",
            "--delegate",
            &delegate,
            "--real",
            &PURE.to_string(),
            "--inner-op",
            "remove_proxies",
            "--force-proxy-type",
            "Any",
            "--proxy-for",
            &delegate,
            "--yes",
        ])?;
        let (mut ctx, _, _) = context(&parsed, Books::default(), false, &[])?;
        let request = Request::from_matches(
            &mut ctx,
            parsed.subcommand().ok_or("proxy")?.1,
            &mut PromptHistory::default(),
        )?;
        assert_eq!(transaction(&request)?.args["inner_args"], json!({}));
        assert_eq!(transaction(&request)?.args["force_proxy_type"], "Any");
        assert!(ctx.globals.force_proxy_type.is_none());
        assert_eq!(ctx.globals.proxy_for.as_deref(), Some(delegate.as_str()));
        let RequestKind::Transaction { proxy_override, .. } = &request.kind else {
            return Err("expected transaction".into());
        };
        assert_eq!(proxy_override.as_deref(), Some("self"));
        for spelling in ["any", "Staking ", "unknown"] {
            assert!(parse(&["rtao", "proxy", "create", "--proxy-type", spelling]).is_err());
        }
        assert!(parse(&["rtao", "proxy", "add"]).is_err());
        assert!(
            parse(&[
                "rtao",
                "proxy",
                "execute",
                "--delegate",
                &delegate,
                "--real",
                &delegate
            ])
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn kill_uses_book_coordinates_flags_override_zero_and_self_bypasses_book_target() -> TestResult
    {
        let spawner = SPAWNER.to_string();
        let pure = PURE.to_string();
        for target in [None, Some("self"), Some(spawner.as_str())] {
            let mut argv = vec![
                "rtao", "proxy", "kill", "treasury", "--index", "0", "--height", "0", "--yes",
            ];
            if let Some(target) = target {
                argv.extend(["--proxy-for", target]);
            }
            let parsed = parse(&argv)?;
            let (mut ctx, _, reads) = context(&parsed, book(), false, &[])?;
            let request = Request::from_matches(
                &mut ctx,
                parsed.subcommand().ok_or("proxy")?.1,
                &mut PromptHistory::default(),
            )?;
            let tx = transaction(&request)?;
            assert_eq!(tx.args["spawner_ss58"], SPAWNER.to_string());
            assert_eq!(tx.args["proxy_type"], "Any");
            assert_eq!(tx.args["index"], 0);
            assert_eq!(tx.args["height"], 0);
            assert_eq!(tx.args["ext_index"], 6);
            let RequestKind::Transaction { proxy_override, .. } = &request.kind else {
                return Err("not transaction".into());
            };
            assert_eq!(proxy_override.as_deref(), Some(target.unwrap_or(&pure)));
            assert_eq!(reads.load(Ordering::SeqCst), 0);
        }
        let parsed = parse(&["rtao", "proxy", "kill", "missing", "--yes"])?;
        let (mut ctx, _, _) = context(&parsed, book(), false, &[])?;
        assert!(
            Request::from_matches(
                &mut ctx,
                parsed.subcommand().ok_or("proxy")?.1,
                &mut PromptHistory::default()
            )
            .err()
            .ok_or("missing error")?
            .message
            .contains("not found")
        );
        let parsed = parse(&[
            "rtao",
            "proxy",
            "kill",
            "--spawner",
            &SPAWNER.to_string(),
            "--yes",
        ])?;
        let (mut ctx, _, reads) = context(&parsed, book(), false, &[])?;
        let error = Request::from_matches(
            &mut ctx,
            parsed.subcommand().ok_or("proxy")?.1,
            &mut PromptHistory::default(),
        )
        .err()
        .ok_or("coordinates must be required")?;
        assert!(error.message.contains("--height"));
        assert!(error.message.contains("--ext-index"));
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        Ok(())
    }

    #[test]
    fn remove_all_requires_exact_extra_confirmation_and_yes_skips_it() -> TestResult {
        for (reply, succeeds) in [
            ("yes", false),
            ("remove all", true),
            (" REMOVE ALL\u{001f}", true),
        ] {
            let parsed = parse(&["rtao", "proxy", "remove", "--all"])?;
            let (mut ctx, sink, reads) = context(&parsed, Books::default(), true, &[reply])?;
            let request = Request::from_matches(
                &mut ctx,
                parsed.subcommand().ok_or("proxy")?.1,
                &mut PromptHistory::default(),
            );
            assert_eq!(request.is_ok(), succeeds);
            if let Ok(request) = request {
                assert_eq!(transaction(&request)?.op, "remove_proxies");
            }
            assert_eq!(reads.load(Ordering::SeqCst), 1);
            assert!(
                sink.text(Stream::Stderr)?
                    .contains("permanently inaccessible")
            );
        }
        let parsed = parse(&["rtao", "proxy", "remove", "--all", "--yes", "--json"])?;
        let (mut ctx, _, reads) = context(&parsed, Books::default(), true, &[])?;
        let request = Request::from_matches(
            &mut ctx,
            parsed.subcommand().ok_or("proxy")?.1,
            &mut PromptHistory::default(),
        )?;
        assert_eq!(transaction(&request)?.op, "remove_proxies");
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        Ok(())
    }

    #[test]
    fn remove_all_scopes_to_the_dispatch_account_and_follows_up_only_when_direct() -> TestResult {
        let spawner = SPAWNER.to_string();
        for (target, expected, follow_up) in [
            (None, "self".to_owned(), true),
            (Some("self"), "self".to_owned(), true),
            (Some(spawner.as_str()), spawner.clone(), false),
        ] {
            let mut argv = vec!["rtao", "proxy", "remove", "--all", "--yes", "--json"];
            if let Some(target) = target {
                argv.extend(["--proxy-for", target]);
            }
            let parsed = parse(&argv)?;
            let (mut ctx, _, _) = context(&parsed, Books::default(), false, &[])?;
            let request = Request::from_matches(
                &mut ctx,
                parsed.subcommand().ok_or("proxy")?.1,
                &mut PromptHistory::default(),
            )?;
            let RequestKind::Transaction {
                tx,
                after,
                proxy_override,
            } = &request.kind
            else {
                return Err("not transaction".into());
            };
            assert_eq!(tx.op, "remove_proxies");
            assert!(tx.args.is_empty());
            assert_eq!(proxy_override.as_deref(), Some(expected.as_str()));
            assert_eq!(matches!(after, AfterSubmit::RemoveHotkeyProxies), follow_up);
        }
        // An external signer has no local hotkey whose grants could be revoked.
        let parsed = parse(&["rtao", "proxy", "remove", "--all", "--signer", "vault"])?;
        let (ctx, _, _) = context(&parsed, Books::default(), false, &[])?;
        assert!(local_hotkey(&ctx).is_none());
        Ok(())
    }

    #[tokio::test]
    async fn list_keeps_chain_order_exact_json_and_named_human_rows_without_submit() -> TestResult {
        let mut state = FakeState::try_default()?;
        state.seed_python("Proxy", "Proxies", &[json!(PURE)], json!([
            [{"delegate":SPAWNER,"proxy_type":"Any","delay":7}, {"delegate":PURE,"proxy_type":"Staking","delay":0}], 1_000_000_000]))?;
        let chain = FakeChain::from_state(state);
        let client = client(chain.clone()).await?;
        for json_mode in [false, true] {
            let mut args = vec!["rtao", "proxy", "list", "--coldkey", "treasury"];
            if json_mode {
                args.push("--json");
            }
            let parsed = parse(&args)?;
            let (mut ctx, sink, reads) = context(&parsed, book(), false, &[])?;
            let request = Request::from_matches(
                &mut ctx,
                parsed.subcommand().ok_or("proxy")?.1,
                &mut PromptHistory::default(),
            )?;
            execute(
                &mut ctx,
                &client,
                &request,
                SubmissionOptions::default(),
                None,
                &mut PromptHistory::default(),
            )
            .await?;
            let stdout = sink.text(Stream::Stdout)?;
            if json_mode {
                assert_eq!(
                    serde_json::from_str::<Value>(&stdout)?,
                    json!({"account":PURE,"proxies":[
                    {"delegate":SPAWNER,"proxy_type":"Any","delay":7}, {"delegate":PURE,"proxy_type":"Staking","delay":0}],"deposit":"τ1.000000000"})
                );
            } else {
                assert!(stdout.contains("on-chain proxies — treasury"));
                assert!(stdout.contains("deposit τ1.000000000"));
                assert!(
                    stdout.find("Any").ok_or("Any")? < stdout.find("Staking").ok_or("Staking")?
                );
            }
            assert_eq!(reads.load(Ordering::SeqCst), 0);
        }
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn journal_uses_override_and_checks_exact_scoped_call_bytes() -> TestResult {
        let chain = FakeChain::from_state(FakeState::try_default()?);
        let client = client(chain.clone()).await?;
        let genesis = format!("0x{}", hex::encode(client.genesis().0));
        let fixture = Files::new()?;
        let path = fixture.root.join("selected-journal.json");
        let paths = Paths::new(&fixture.root, |name| {
            (name == "BTCLI_PROXY_ANNOUNCEMENTS_PATH").then(|| path.clone().into_os_string())
        });
        let expected_hash = "0x01cf79da4945c370c68b265ef70641aaa65eaa8f5953e3900d97724c2c5aa095";
        let document = json!({"version":1,"announcements":[
            {"index":9, "controller_wallet":"owner", "genesis_hash":genesis,
             "call_data":"0x0002", "call_hash":expected_hash},
            {"index":"7", "controller_wallet":"owner", "genesis_hash":genesis.to_uppercase(),
             "call_data":"0x0001", "call_hash":expected_hash, "status":"pending"},
            {"index":7, "controller_wallet":"other", "genesis_hash":genesis},
            {"index":7, "controller_wallet":"owner", "genesis_hash":format!("0x{}", "24".repeat(32))},
            {"index":7, "controller_wallet":"owner"},
            null
        ]});
        let original = serde_json::to_vec(&document)?;
        std::fs::write(&path, &original)?;
        for index in [None, Some("7"), Some("9"), Some("8")] {
            let mut args = vec!["rtao", "proxy", "journal", "--wallet", "owner", "--json"];
            if let Some(index) = index {
                args.extend(["--index", index]);
            }
            let parsed = parse(&args)?;
            let (mut ctx, sink, reads) = context(&parsed, Books::default(), false, &[])?;
            ctx.config_store = Some(rtao_client::config::Store::new(paths.clone()));
            let mut history = PromptHistory::default();
            let request = Request::from_matches(
                &mut ctx,
                parsed.subcommand().ok_or("proxy")?.1,
                &mut history,
            )?;
            let result = execute(
                &mut ctx,
                &client,
                &request,
                SubmissionOptions::default(),
                None,
                &mut history,
            )
            .await;
            if index == Some("8") {
                assert!(
                    result
                        .err()
                        .ok_or("expected an absent row")?
                        .message
                        .contains("#8")
                );
                continue;
            }
            assert!(result?.is_none());
            let output: Value = serde_json::from_str(&sink.text(Stream::Stdout)?)?;
            match index {
                None => {
                    assert_eq!(output[0]["index"], 7);
                    assert_eq!(output[1]["index"], 9);
                    assert_eq!(output.as_array().ok_or("rows")?.len(), 2);
                    assert!(output[0].get("call_data").is_none());
                }
                Some("7") => assert_eq!(output["hash_match"], true),
                Some("9") => assert_eq!(output["hash_match"], false),
                _ => unreachable!(),
            }
            assert_eq!(reads.load(Ordering::SeqCst), 0);
        }
        assert_eq!(std::fs::read(path)?, original);
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn saved_cancellation_requires_the_delegate_and_finalized_queue_removal() -> TestResult {
        let files = Files::new()?;
        let delegate = Keys {
            key: KeypairSigner::from_seed(&[19; 32], CryptoType::Ed25519)?,
            unlocks: Arc::new(AtomicUsize::new(0)),
        };
        let delegate_account = delegate.key.account();
        let other = Keys {
            key: KeypairSigner::from_seed(&[20; 32], CryptoType::Ed25519)?,
            unlocks: Arc::new(AtomicUsize::new(0)),
        };
        let mut state = FakeState::try_default()?;
        for account in [delegate_account, other.key.account()] {
            state.seed_python(
                "System",
                "Account",
                &[json!(account)],
                json!({"data":{"free":10_000_000_000u64}}),
            )?;
        }
        let announced_at = state.block;
        let chain = FakeChain::from_state(state);
        let client = client(chain.clone()).await?;
        let snapshot = client.at(rtao_client::BlockRef::Finalized).await?;
        let call = rtao_runtime::calls::system::remark_with_event(vec![3, 4])
            .compose(&snapshot.block().runtime)?;
        let hash = format!("0x{}", hex::encode(call.hash()));
        let item = json!({"real":PURE,"call_hash":hash,"height":announced_at});
        chain.mutate_state(|state| {
            state.seed_python(
                "Proxy",
                "Announcements",
                &[json!(delegate_account)],
                json!([[item], 420]),
            )
        })?;
        let genesis = format!("0x{}", hex::encode(client.genesis().0));
        let binding = files.paths.protected_accounts();
        std::fs::create_dir_all(binding.parent().ok_or("binding directory")?)?;
        std::fs::write(
            binding,
            serde_json::to_vec(&json!([
                {"controller_wallet":"owner","genesis_hash":genesis,"protected_ss58":PURE,
                 "controller_ss58":delegate_account,"setup":{"status":"ready"}}
            ]))?,
        )?;
        let journal = files.paths.proxy_announcements();
        std::fs::create_dir_all(journal.parent().ok_or("journal directory")?)?;
        let document = serde_json::to_vec(&json!({"version":1,"announcements":[
            {"index":7,"controller_wallet":"owner","genesis_hash":genesis,"status":"pending",
             "real_ss58":PURE,"delegate_ss58":delegate_account,"call_hash":hash,
             "announced_at_block":announced_at,"delay_blocks":20,
             "call_data":format!("0x{}",hex::encode(call.as_bytes()))}
        ]}))?;
        std::fs::write(journal, &document)?;
        let parsed = parse(&[
            "rtao",
            "proxy",
            "cancel",
            "--index",
            "7",
            "--wallet",
            "owner",
            "--signer",
            "vault",
            "--yes",
            "--json",
            "--no-mev-shield",
        ])?;
        let (mut ctx, _, _) = context(&parsed, Books::default(), false, &[])?;
        ctx.config_store = Some(rtao_client::config::Store::new(files.paths.clone()));
        let mut history = PromptHistory::default();
        let request = Request::from_matches(
            &mut ctx,
            parsed.subcommand().ok_or("proxy")?.1,
            &mut history,
        )?;
        let wrong_signer = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&Factory(other.clone())),
            &mut history,
        )
        .await;
        assert!(
            wrong_signer
                .err()
                .ok_or("wrong signer must fail")?
                .message
                .contains("account that announced it")
        );
        assert_eq!(other.unlocks.load(Ordering::SeqCst), 0);

        let factory = Factory(delegate.clone());
        let still_live = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await;
        assert!(
            still_live
                .err()
                .ok_or("an unchanged queue must fail")?
                .message
                .contains("remains in the finalized proxy queue")
        );
        assert_eq!(
            journal::scoped_rows(journal, "owner", &genesis).await?[0]["status"],
            "pending"
        );

        chain.mutate_state(|state| {
            state.set_handler("author_submitAndWatchExtrinsic", move |state, request| {
                let reply = state.dispatch(request);
                if let Err(error) = state.seed_python(
                    "Proxy",
                    "Announcements",
                    &[json!(delegate_account)],
                    json!([[], 0]),
                ) {
                    return Reply::error(-32602, error.to_string(), None);
                }
                reply
            });
        });
        let receipt = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await?
        .ok_or("missing cancellation receipt")?;
        assert!(receipt.success);
        let expected = rtao_runtime::calls::proxy::remove_announcement(
            rtao_core::DynValue::new((&PURE).into_core_value()),
            rtao_primitives::H256(call.hash()),
        )
        .compose(&snapshot.block().runtime)?;
        let submissions = chain.mutate_state(|state| state.submissions.clone());
        assert_eq!(submissions.len(), 2);
        assert!(submissions[1].ends_with(expected.as_bytes()));
        let rows = journal::scoped_rows(journal, "owner", &genesis).await?;
        assert_eq!(rows[0]["status"], "cancelled");
        assert_eq!(
            rows[0]["cancellation_receipt"]["extrinsic_id"],
            json!(receipt.extrinsic_id)
        );
        assert_eq!(std::fs::read(journal)?, document);

        let repeat = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await;
        assert!(
            repeat
                .err()
                .ok_or("saved cancellation must prevent repeat dispatch")?
                .message
                .contains("no longer pending")
        );
        assert_eq!(delegate.unlocks.load(Ordering::SeqCst), 2);
        client.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn bulk_cancellation_preflights_the_queue_and_preserves_partial_progress() -> TestResult {
        let files = Files::new()?;
        let keys = Keys {
            key: KeypairSigner::from_seed(&[19; 32], CryptoType::Ed25519)?,
            unlocks: Arc::new(AtomicUsize::new(0)),
        };
        let delegate = keys.key.account();
        let mut state = FakeState::try_default()?;
        state.seed_python(
            "System",
            "Account",
            &[json!(delegate)],
            json!({"data":{"free":10_000_000_000u64}}),
        )?;
        let announced_at = state.block;
        let chain = FakeChain::from_state(state);
        let client = client(chain.clone()).await?;
        let snapshot = client.at(rtao_client::BlockRef::Finalized).await?;
        let genesis = format!("0x{}", hex::encode(client.genesis().0));
        let binding = files.paths.protected_accounts();
        std::fs::create_dir_all(binding.parent().ok_or("binding directory")?)?;
        std::fs::write(
            binding,
            serde_json::to_vec(&json!([
                {"controller_wallet":"owner","genesis_hash":genesis,"protected_ss58":PURE,
                 "controller_ss58":delegate}
            ]))?,
        )?;
        let journal = files.paths.proxy_announcements();
        std::fs::create_dir_all(journal.parent().ok_or("journal directory")?)?;
        let mut rows = Vec::new();
        let mut queue = Vec::new();
        for index in [8u8, 7] {
            let call = rtao_runtime::calls::system::remark_with_event(vec![index])
                .compose(&snapshot.block().runtime)?;
            let hash = format!("0x{}", hex::encode(call.hash()));
            queue.push(json!({"real":PURE,"call_hash":hash,"height":announced_at}));
            rows.push(json!({
                "index":index,"controller_wallet":"owner","genesis_hash":genesis,"status":"pending",
                "real_ss58":PURE,"delegate_ss58":delegate,"call_hash":hash,
                "announced_at_block":announced_at,"announcement_ordinal":null,
                "call_data":format!("0x{}",hex::encode(call.as_bytes()))
            }));
        }
        let foreign =
            json!({"real":SPAWNER,"call_hash":queue[0]["call_hash"],"height":announced_at});
        queue.push(foreign.clone());
        let write_rows = |rows: &[Value]| -> TestResult {
            std::fs::write(
                journal,
                serde_json::to_vec(&json!({"version":1,"announcements":rows}))?,
            )?;
            Ok(())
        };
        let seed_queue = |queue: &[Value]| {
            chain.mutate_state(|state| {
                state.seed_python(
                    "Proxy",
                    "Announcements",
                    &[json!(delegate)],
                    json!([queue, 420]),
                )
            })
        };
        write_rows(&rows)?;
        let parsed = parse(&[
            "rtao",
            "proxy",
            "cancel",
            "--wallet",
            "owner",
            "--signer",
            "vault",
            "--no-mev-shield",
        ])?;
        let (mut ctx, _, reads) = context(&parsed, Books::default(), true, &["n"])?;
        ctx.config_store = Some(rtao_client::config::Store::new(files.paths.clone()));
        let mut history = PromptHistory::default();
        let request = Request::from_matches(
            &mut ctx,
            parsed.subcommand().ok_or("proxy")?.1,
            &mut history,
        )?;
        let factory = Factory(keys.clone());

        let mut unsaved = queue.clone();
        unsaved.push(json!({
            "real":PURE,"call_hash":format!("0x{}", "ab".repeat(32)),"height":announced_at
        }));
        seed_queue(&unsaved)?;
        let issue = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await
        .err()
        .ok_or("an unsaved live commitment must stop preflight")?;
        assert!(issue.message.contains("unsaved announcement"));
        let mut duplicate = queue.clone();
        duplicate.push(queue[1].clone());
        seed_queue(&duplicate)?;
        let issue = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await
        .err()
        .ok_or("duplicate live hashes must stop preflight")?;
        assert!(issue.message.contains("ambiguous"));
        seed_queue(&queue)?;
        let mut lifecycle = rows.clone();
        lifecycle[0]["category"] = json!("rotate-controller");
        write_rows(&lifecycle)?;
        let issue = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await
        .err()
        .ok_or("lifecycle work must stop ordinary bulk cancellation")?;
        assert!(issue.message.contains("lifecycle command"));
        write_rows(&rows)?;
        assert_eq!(reads.load(Ordering::SeqCst), 0);

        let issue = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await
        .err()
        .ok_or("declining bulk cancellation must abort")?;
        assert_eq!(issue.message, "aborted.");
        assert_eq!(reads.load(Ordering::SeqCst), 1);
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 0);
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));

        let remaining = vec![queue[0].clone(), foreign.clone()];
        chain.mutate_state(|state| {
            state.set_handler("author_submitAndWatchExtrinsic", move |state, request| {
                let reply = state.dispatch(request);
                let queue: &[Value] = match state.submissions.len() {
                    1 => &remaining,
                    3 => std::slice::from_ref(&foreign),
                    _ => return reply,
                };
                if let Err(error) = state.seed_python(
                    "Proxy",
                    "Announcements",
                    &[json!(delegate)],
                    json!([queue, 420]),
                ) {
                    return Reply::error(-32602, error.to_string(), None);
                }
                reply
            });
        });
        ctx.globals.assume_yes = true;
        let issue = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await
        .err()
        .ok_or("the second removal was not finalized")?;
        assert!(issue.message.contains("stopped at #8 after 1 of 2"));
        assert!(
            issue
                .message
                .contains("remains in the finalized proxy queue")
        );
        let saved = journal::scoped_rows(journal, "owner", &genesis).await?;
        assert_eq!(saved[0]["status"], "pending");
        assert_eq!(saved[1]["status"], "cancelled");

        execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await?;
        execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await?;
        assert_eq!(chain.mutate_state(|state| state.submissions.len()), 3);
        let saved = journal::scoped_rows(journal, "owner", &genesis).await?;
        assert!(saved.iter().all(|row| row["status"] == "cancelled"));
        client.close().await;
        Ok(())
    }

    #[test]
    fn explicit_announcement_payer_replaces_controller_signer_settings() -> TestResult {
        let parsed = parse(&[
            "rtao",
            "proxy",
            "execute",
            "--wallet",
            "owner",
            "--index",
            "7",
            "--fee-payer",
            "payer",
        ])?;
        let files = Files::new()?;
        let books = Books::from_values(
            json!([]),
            json!([]),
            json!([{"name":"owner","threshold":2,"signatories":[SPAWNER,PURE]}]),
        );
        let (mut ctx, _, _) = context(&parsed, books, false, &[])?;
        ctx.globals.wallet_path = files.root.join("wallets");
        for name in ["payer", "owner"] {
            let dir = ctx.globals.wallet_path.join(name);
            std::fs::create_dir_all(&dir)?;
            std::fs::write(
                dir.join("coldkeypub.txt"),
                serde_json::to_vec(&json!({"ss58Address":AccountId([22;32]),"cryptoType":1}))?,
            )?;
        }
        ctx.globals.signatories = vec!["member-a".into(), "member-b".into()];
        ctx.globals.signer_backend = Some("vault".into());
        ctx.globals.signer_address = Some(SPAWNER.to_string());
        let payer = protected::execution_context(&ctx, Some("payer"))?;
        assert_eq!(payer.globals.wallet_name, "payer");
        assert_eq!(payer.globals.signer_backend.as_deref(), Some("wallet"));
        assert!(payer.globals.signer_address.is_none() && payer.globals.signatories.is_empty());
        assert_eq!(ctx.globals.signatories.len(), 2);
        assert!(
            protected::execution_context(&ctx, Some("owner"))
                .err()
                .ok_or("multisig payer")?
                .message
                .contains("single-key")
        );
        Ok(())
    }

    #[test]
    fn bulk_execution_requires_wallet_and_keeps_low_level_fields_together() -> TestResult {
        let parsed = parse(&[
            "rtao",
            "proxy",
            "execute",
            "--fee-payer",
            "payer",
            "--wallet",
            "owner",
        ])?;
        let (mut ctx, _, _) = context(&parsed, Books::default(), false, &[])?;
        let request = Request::from_matches(
            &mut ctx,
            parsed.subcommand().ok_or("proxy")?.1,
            &mut PromptHistory::default(),
        )?;
        assert!(
            matches!(request.kind, RequestKind::ExecuteSaved { index: None, fee_payer: Some(ref payer), .. } if payer == "payer")
        );
        let empty = parse(&["rtao", "proxy", "execute", "--yes"])?;
        let (mut ctx, _, _) = context(&empty, Books::default(), false, &[])?;
        assert!(
            Request::from_matches(
                &mut ctx,
                empty.subcommand().ok_or("proxy")?.1,
                &mut PromptHistory::default()
            )
            .is_err()
        );
        for (arg, val) in [
            ("--inner-args", "{}"),
            ("--force-proxy-type", "Any"),
            ("--delegate", &SPAWNER.to_string()),
            ("--real", &PURE.to_string()),
            ("--inner-op", "remark"),
            ("--announced-call-data", "0x00"),
        ] {
            assert!(
                parse(&["rtao", "proxy", "execute", "--wallet", "owner", arg, val]).is_err(),
                "{arg}"
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn bulk_execution_checks_every_ready_commitment_before_unlock() -> TestResult {
        let files = Files::new()?;
        let keys = Keys {
            key: KeypairSigner::from_seed(&[19; 32], CryptoType::Ed25519)?,
            unlocks: Arc::new(AtomicUsize::new(0)),
        };
        let delegate = keys.key.account();
        let mut state = FakeState::try_default()?;
        state.seed_python(
            "System",
            "Account",
            &[json!(delegate)],
            json!({"data":{"free":10_000_000_000u64}}),
        )?;
        state.seed_python(
            "Proxy",
            "Proxies",
            &[json!(PURE)],
            json!([[{"delegate":delegate,"proxy_type":"Any","delay":5}],0]),
        )?;
        let announced_at = state.block - 5;
        let chain = FakeChain::from_state(state);
        let client = client(chain.clone()).await?;
        let snapshot = client.at(rtao_client::BlockRef::Finalized).await?;
        let genesis = format!("0x{}", hex::encode(client.genesis().0));
        let binding = files.paths.protected_accounts();
        std::fs::create_dir_all(binding.parent().ok_or("binding directory")?)?;
        std::fs::write(
            binding,
            serde_json::to_vec(&json!([
                {"controller_wallet":"owner","genesis_hash":genesis,"protected_ss58":PURE,
                 "controller_ss58":delegate}
            ]))?,
        )?;
        let journal = files.paths.proxy_announcements();
        std::fs::create_dir_all(journal.parent().ok_or("journal directory")?)?;
        let mut rows = Vec::new();
        let mut queue = Vec::new();
        for index in [8u8, 7, 9, 10, 11, 12] {
            let announced_at = if index == 9 {
                announced_at + 5
            } else {
                announced_at
            };
            let call = rtao_runtime::calls::system::remark_with_event(vec![index])
                .compose(&snapshot.block().runtime)?;
            let hash = format!("0x{}", hex::encode(call.hash()));
            queue.push(json!({"real":PURE,"call_hash":hash,"height":announced_at}));
            rows.push(json!({
                "index":index,"controller_wallet":"owner","genesis_hash":genesis,"status":"pending",
                "real_ss58":PURE,"delegate_ss58":delegate,"call_hash":hash,
                "announced_at_block":announced_at,"announcement_ordinal":null, "delay_blocks":1,
                "force_proxy_type":"Any","inner_op":"remark","inner_args":{"remark":char::from(index).to_string()},
                "runtime_spec_version":snapshot.block().runtime.spec_version(),
                "call_data":format!("0x{}",hex::encode(call.as_bytes()))
            }));
        }
        let foreign =
            json!({"real":SPAWNER,"call_hash":queue[0]["call_hash"],"height":announced_at});
        queue.push(foreign.clone());
        let write_rows = |rows: &[Value]| -> TestResult {
            std::fs::write(
                journal,
                serde_json::to_vec(&json!({"version":1,"announcements":rows}))?,
            )?;
            Ok(())
        };
        let seed_queue = |queue: &[Value]| {
            chain.mutate_state(|state| {
                state.seed_python(
                    "Proxy",
                    "Announcements",
                    &[json!(delegate)],
                    json!([queue, 420]),
                )
            })
        };
        // Include a duplicate of a previously executed payload at a new height.
        let mut prior = rows[3].clone();
        prior["index"] = json!(2);
        prior["status"] = json!("executed");
        prior["announced_at_block"] = json!(announced_at - 1);
        rows.push(prior);
        rows[4]["call_data"] = Value::Null;
        rows[4]["plaintext_missing"] = json!(true);
        rows[5]["status"] = json!("awaiting_approval");
        queue.remove(5);
        seed_queue(&queue)?;
        let parsed = parse(&[
            "rtao",
            "proxy",
            "execute",
            "--wallet",
            "owner",
            "--signer",
            "vault",
            "--yes",
            "--no-mev-shield",
        ])?;
        let (mut ctx, sink, reads) = context(&parsed, Books::default(), false, &[])?;
        ctx.config_store = Some(rtao_client::config::Store::new(files.paths.clone()));
        let mut history = PromptHistory::default();
        let request = Request::from_matches(
            &mut ctx,
            parsed.subcommand().ok_or("proxy")?.1,
            &mut history,
        )?;
        let factory = Factory(keys.clone());
        let mut broken = rows.clone();
        broken[0]["call_data"] = json!("0x00");
        write_rows(&broken)?;
        let err = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await
        .err()
        .ok_or("must preflight all calls")?;
        assert!(err.message.contains("matching its hash"), "{}", err.message);
        // The second ready row (#8) still has its original bytes and hash.
        // Reject a mismatched declaration before acting on the first (#7).
        let mut drifted = rows.clone();
        drifted[0]["inner_args"]["remark"] = json!("different");
        write_rows(&drifted)?;
        let err = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await
        .err()
        .ok_or("must verify every declared operation")?;
        assert!(
            err.message.contains("saved proxy call differs"),
            "{}",
            err.message
        );
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 0);
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        write_rows(&rows)?;
        let mut ambiguous = queue.clone();
        ambiguous.push(queue[0].clone());
        seed_queue(&ambiguous)?;
        let err = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await
        .err()
        .ok_or("duplicate commitment")?;
        assert!(err.message.contains("ambiguous"));
        seed_queue(&queue)?;
        let ready =
            protected::prepare_saved_executions(&ctx, &client, &files.paths, None, None).await?;
        let mut changed = rows.clone();
        changed[1]["status"] = json!("gone");
        write_rows(&changed)?;
        let err = protected::execute_ready(
            &ctx,
            &client,
            &ready,
            None,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await
        .err()
        .ok_or("changed journal must stop before signing")?;
        assert!(err.message.contains("journal changed"), "{}", err.message);
        write_rows(&rows)?;
        ctx.globals.dry_run = true;
        execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await?;
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 0);
        assert!(chain.mutate_state(|s| s.submissions.is_empty()));
        let messages = sink.text(Stream::Stderr)?;
        for reason in [
            "#9",
            "ready at finalized block",
            "#10",
            "--index 10",
            "#11",
            "plaintext",
            "#12",
            "approval",
        ] {
            assert!(messages.contains(reason), "{reason} missing in {messages}");
        }
        ctx.globals.dry_run = false;
        chain.mutate_state(|state| {
            state.queue_submit(SubmitScript::InBlockThenFinalized { events: json!([
                {"phase":"ApplyExtrinsic","extrinsic_idx":0,"module_id":"System","event_id":"ExtrinsicSuccess","attributes":{"dispatch_info":{"weight":{"ref_time":1000,"proof_size":0},"class":"Normal","pays_fee":"Yes"}},"topics":[]},
                {"phase":"ApplyExtrinsic","extrinsic_idx":0,"module_id":"Proxy","event_id":"ProxyExecuted","attributes":{"result":{"Ok":[]}},"topics":[]}
            ]) });
            state.queue_submit(SubmitScript::InBlockThenFinalized { events: json!([
                {"phase":"ApplyExtrinsic","extrinsic_idx":0,"module_id":"System","event_id":"ExtrinsicSuccess","attributes":{"dispatch_info":{"weight":{"ref_time":1000,"proof_size":0},"class":"Normal","pays_fee":"Yes"}},"topics":[]}
            ]) });
        });
        let err = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await
        .err()
        .ok_or("missing ProxyExecuted must stop execution")?;
        assert!(
            err.message.contains("stopped at #8 after 1 of 2"),
            "{}",
            err.message
        );
        assert_eq!(chain.mutate_state(|s| s.submissions.len()), 2);
        let saved = journal::scoped_rows(journal, "owner", &genesis).await?;
        assert_eq!(saved[1]["status"], "executed");
        assert_eq!(saved[0]["status"], "pending");
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        client.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn saved_execution_waits_for_live_delay_and_records_finalized_execution() -> TestResult {
        for multisig in [false, true] {
            saved_execution_for_controller(multisig).await?;
        }
        Ok(())
    }
    async fn saved_execution_for_controller(multisig: bool) -> TestResult {
        let files = Files::new()?;
        let keys = Keys {
            key: KeypairSigner::from_seed(&[19; 32], CryptoType::Ed25519)?,
            unlocks: Arc::new(AtomicUsize::new(0)),
        };
        let mut state = FakeState::try_default()?;
        state.seed_python(
            "System",
            "Account",
            &[json!(keys.key.account())],
            json!({"data":{"free":10_000_000_000u64}}),
        )?;
        state.seed_python(
            "Proxy",
            "Proxies",
            &[json!(PURE)],
            json!([[{"delegate":SPAWNER,"proxy_type":"Any","delay":5}],0]),
        )?;
        let announced_at = state.block - 4;
        state.queue_submit(SubmitScript::InBlockThenFinalized { events: json!([
            {"phase":"ApplyExtrinsic","extrinsic_idx":0,"module_id":"System","event_id":"ExtrinsicSuccess","attributes":{"dispatch_info":{"weight":{"ref_time":1000,"proof_size":0},"class":"Normal","pays_fee":"Yes"}},"topics":[]},
            {"phase":"ApplyExtrinsic","extrinsic_idx":0,"module_id":"Proxy","event_id":"ProxyExecuted","attributes":{"result":{"Ok":[]}},"topics":[]}
        ]) });
        let chain = FakeChain::from_state(state);
        let client = client(chain.clone()).await?;
        let snapshot = client.at(rtao_client::BlockRef::Finalized).await?;
        let runtime = &snapshot.block().runtime;
        let call = rtao_runtime::calls::system::remark_with_event(b"committed text".to_vec())
            .compose(runtime)?;
        let hash = format!("0x{}", hex::encode(call.hash()));
        let announcement = json!({"real":PURE,"call_hash":hash,"height":announced_at});
        chain.mutate_state(|state| {
            state.seed_python(
                "Proxy",
                "Announcements",
                &[json!(SPAWNER)],
                json!([[announcement], 0]),
            )
        })?;
        let genesis = format!("0x{}", hex::encode(client.genesis().0));
        let binding = files.paths.protected_accounts();
        std::fs::create_dir_all(binding.parent().ok_or("binding directory")?)?;
        std::fs::write(
            binding,
            serde_json::to_vec(&json!([
                {"controller_wallet":"owner","genesis_hash":genesis,"protected_ss58":PURE,
                 "controller_ss58":SPAWNER,"setup":{"status":"ready"}}
            ]))?,
        )?;
        let journal = files.paths.proxy_announcements();
        std::fs::create_dir_all(journal.parent().ok_or("journal directory")?)?;
        let document = serde_json::to_vec(&json!({"version":1,"announcements":[
            {"index":7,"controller_wallet":"owner","genesis_hash":genesis,"status":"pending",
             "real_ss58":PURE,"delegate_ss58":SPAWNER,"call_hash":hash,
             "announced_at_block":announced_at,"delay_blocks":2,"force_proxy_type":"Any",
             "inner_op":"remark","inner_args":{"remark":"do not rebuild"},
             "call_data":format!("0x{}",hex::encode(call.as_bytes())),
             "runtime_spec_version":runtime.spec_version()}
        ]}))?;
        std::fs::write(journal, &document)?;
        let args = [
            "rtao",
            "proxy",
            "execute",
            "--index",
            "7",
            "--wallet",
            "owner",
            "--signer",
            "vault",
            "--yes",
            "--json",
            "--no-mev-shield",
        ];
        let mut conflicting = args.to_vec();
        let delegate = SPAWNER.to_string();
        conflicting.extend(["--delegate", &delegate]);
        assert!(parse(&conflicting).is_err());
        let parsed = parse(&args)?;
        let (mut ctx, _, reads) = context(&parsed, Books::default(), false, &[])?;
        if multisig {
            ctx.books = Books::from_values(
                json!([]),
                json!([]),
                json!([{
                    "name":"owner","threshold":2,"signatories":[keys.key.account(),PURE]
                }]),
            );
            ctx.globals.signer_address = Some(keys.key.account().to_string());
        }
        ctx.config_store = Some(rtao_client::config::Store::new(files.paths.clone()));
        let mut history = PromptHistory::default();
        let request = Request::from_matches(
            &mut ctx,
            parsed.subcommand().ok_or("proxy")?.1,
            &mut history,
        )?;
        let factory = Factory(keys.clone());
        let early = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await;
        assert!(
            early
                .err()
                .ok_or("must wait for live delay")?
                .message
                .contains("ready at finalized block")
        );
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 0);

        chain.mutate_state(|state| state.advance(1));
        chain.mutate_state(|state| {
            state.seed_python(
                "Proxy",
                "Announcements",
                &[json!(SPAWNER)],
                json!([[announcement, announcement], 0]),
            )
        })?;
        let duplicate = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await;
        assert!(
            duplicate
                .err()
                .ok_or("must refuse duplicate commitments")?
                .message
                .contains("ambiguous")
        );
        chain.mutate_state(|state| {
            state.seed_python(
                "Proxy",
                "Announcements",
                &[json!(SPAWNER)],
                json!([[announcement], 0]),
            )
        })?;
        let mismatch = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await
        .err()
        .ok_or("must refuse stale saved arguments")?;
        assert!(
            mismatch.message.contains("saved proxy call differs"),
            "{}",
            mismatch.message
        );
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 0);
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        assert_eq!(std::fs::read(journal)?, document);
        let mut matching: Value = serde_json::from_slice(&document)?;
        matching["announcements"][0]["inner_args"]["remark"] = json!("committed text");
        let document = serde_json::to_vec(&matching)?;
        std::fs::write(journal, &document)?;
        let receipt = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await?
        .ok_or("missing execution receipt")?;
        assert!(receipt.success, "{}", receipt.message);
        let calls = chain.mutate_state(|state| state.submissions.clone());
        assert_eq!(ctx.globals.wallet_name, "owner");
        assert!(!receipt.data.contains_key("multisig_followup"));
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0]
                .windows(call.as_bytes().len())
                .any(|bytes| bytes == call.as_bytes())
        );
        assert!(
            !calls[0]
                .windows(b"do not rebuild".len())
                .any(|bytes| bytes == b"do not rebuild")
        );

        let rows = journal::scoped_rows(journal, "owner", &genesis).await?;
        assert_eq!(rows[0]["status"], "executed");
        assert_eq!(
            rows[0]["execution_receipt"]["extrinsic_id"],
            json!(receipt.extrinsic_id)
        );
        let repeat = execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            Some(&factory),
            &mut history,
        )
        .await;
        assert!(
            repeat
                .err()
                .ok_or("must refuse a completed commitment")?
                .message
                .contains("no longer pending")
        );
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 1);
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        assert_eq!(std::fs::read(journal)?, document);

        let filtered = files.root.join("receipt-filter.json");
        std::fs::write(&filtered, &document)?;
        let id = journal::AnnouncementId::from_row(&rows[0]).ok_or("announcement identity")?;
        let mut in_block = receipt.clone();
        in_block.inclusion = rtao_client::Inclusion::InBlock;
        journal::record_execution(&filtered, &id, &in_block).await?;
        let mut outer_failure = receipt.clone();
        outer_failure.success = false;
        outer_failure.events.clear();
        journal::record_execution(&filtered, &id, &outer_failure).await?;
        let waiting = journal::scoped_rows(&filtered, "owner", &genesis).await?;
        assert_eq!(waiting[0]["status"], "pending");

        let mut inner_failure = receipt.clone();
        inner_failure.success = false;
        journal::record_execution(&filtered, &id, &inner_failure).await?;
        journal::record_execution(&filtered, &id, &inner_failure).await?;
        let failed = journal::scoped_rows(&filtered, "owner", &genesis).await?;
        assert_eq!(failed[0]["status"], "execution_failed");
        assert_eq!(std::fs::read(&filtered)?, document);

        let competing = files.root.join("competing-receipts.json");
        std::fs::write(&competing, &document)?;
        let (execution, cancellation) = tokio::join!(
            journal::record_execution(&competing, &id, &receipt),
            journal::record_cancellation(&competing, &id, &receipt),
        );
        assert_ne!(execution.is_ok(), cancellation.is_ok());
        let rows = journal::scoped_rows(&competing, "owner", &genesis).await?;
        assert_eq!(
            rows[0]["status"],
            if execution.is_ok() {
                "executed"
            } else {
                "cancelled"
            }
        );
        assert_eq!(std::fs::read(&competing)?, document);

        let mut reannounced: Value = serde_json::from_slice(&document)?;
        reannounced["announcements"][0]["announced_at_block"] = json!(announced_at + 1);
        std::fs::write(journal, serde_json::to_vec(&reannounced)?)?;
        let rows = journal::scoped_rows(journal, "owner", &genesis).await?;
        assert_eq!(rows[0]["status"], "pending");
        assert!(rows[0].get("execution_receipt").is_none());
        client.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn protected_root_positions_use_the_connected_owner_only_for_reads() -> TestResult {
        use crate::commands::root::{self, ParsedCommand, Request, RootInput};
        let files = Files::new()?;
        let path = files.paths.protected_accounts();
        std::fs::create_dir_all(path.parent().ok_or("binding directory")?)?;
        let parsed = parse(&["rtao", "proxy", "show", "--wallet", "owner", "--json"])?;
        let (mut ctx, _, reads) = context(&parsed, Books::default(), false, &[])?;
        ctx.config_store = Some(rtao_client::config::Store::new(files.paths.clone()));
        let mut state = FakeState::try_default()?;
        state.seed_runtime(
            "StakeInfoRuntimeApi",
            "get_stake_info_for_coldkey",
            json!([]),
        )?;
        state.seed_runtime(
            "BetaBasketRuntimeApi",
            "get_root_basket_positions",
            json!([]),
        )?;
        let chain = FakeChain::from_state(state);
        let client = client(chain.clone()).await?;
        let mut binding = json!({"controller_wallet":"owner","protected_ss58":PURE,
            "genesis_hash":format!("0x{}", hex::encode(client.genesis().0)),"setup":{"status":"ready"}});
        let save = |row: &Value| std::fs::write(path, json!([row]).to_string());
        let input = |ctx: &mut AppContext, args: &[&str], history: &mut PromptHistory| {
            let group = root::command()?
                .try_get_matches_from(args)
                .map_err(|err| CliError::input(err.to_string()))?;
            RootInput::parse(ctx, &group, history)
        };
        let hot = SPAWNER.to_string();
        let claim = ["root", "claim", "--hotkey", &hot];
        for args in [
            &claim[..],
            &["root", "redeem", "--hotkey", &hot, "--all"],
            &["root", "move", "--from", &hot, "--to", "42"],
        ] {
            save(&binding)?;
            let mut app = ctx.clone();
            let mut history = PromptHistory::default();
            let request = input(&mut app, args, &mut history)?
                .resolve(&mut app, &client, &mut history)
                .await?;
            match &request {
                ParsedCommand::Standard(
                    Request::Claim { owner, .. } | Request::Move { owner, .. },
                )
                | ParsedCommand::Redeem { owner, .. } => assert_eq!(*owner, PURE),
                _ => return Err("wrong root command".into()),
            }
            assert_eq!(app.globals.wallet_name, "owner");
            assert!(app.globals.wallet_given && app.globals.proxy_for.is_none());
            assert_eq!(history.protected_owner, Some(PURE));
            if args[1] == "claim" {
                let error = request
                    .prepare_submission(&mut app, &client, &mut history)
                    .await
                    .err()
                    .ok_or("empty positions")?;
                assert!(
                    error.message.contains("no accrued yield"),
                    "{}",
                    error.message
                );
                for method in [
                    "StakeInfoRuntimeApi_get_stake_info_for_coldkey",
                    "BetaBasketRuntimeApi_get_root_basket_positions",
                ] {
                    let calls: Vec<_> = chain
                        .requests()
                        .into_iter()
                        .filter(|r| r.method == "state_call" && r.params[0] == method)
                        .collect();
                    assert_eq!(calls.len(), 1);
                    assert_eq!(calls[0].params[1], format!("0x{}", hex::encode(PURE.0)));
                }
            }
            std::fs::remove_file(path)?;
            let intent = crate::commands::generated::TxRequest {
                op: "claim_root_with_hotkey",
                args: Map::from_iter([("hotkey_ss58".into(), json!(SPAWNER))]),
                period: None,
            }
            .intent()?;
            let error = app
                .submit_with_options(
                    &client,
                    intent.as_dyn(),
                    Default::default(),
                    None,
                    &mut history,
                )
                .await
                .err()
                .ok_or("controller submission")?;
            assert!(error.message.contains("prepared for protected account"));
        }
        binding["setup"]["status"] = json!("pending");
        save(&binding)?;
        let mut history = PromptHistory::default();
        for args in [
            &["root", "claim"][..],
            &["root", "redeem", "--hotkey", &hot, "--shares", "0"],
            &["root", "move", "--from", &hot],
        ] {
            assert!(input(&mut ctx, args, &mut history).is_err());
        }
        let err = input(&mut ctx, &claim, &mut history)?
            .resolve(&mut ctx, &client, &mut history)
            .await
            .err()
            .ok_or("pending binding")?;
        assert!(err.message.contains("setup is incomplete"));
        assert!(history.protected_owner.is_none());
        ctx.config.insert("proxy_for".into(), json!(SPAWNER));
        assert!(matches!(
            input(&mut ctx, &claim, &mut history)?,
            RootInput::Ready(ParsedCommand::Standard(Request::Claim {
                owner: SPAWNER,
                ..
            }))
        ));
        ctx.globals.proxy_for = Some(PURE.to_string());
        assert!(matches!(
            input(&mut ctx, &claim, &mut history)?,
            RootInput::Ready(ParsedCommand::Standard(Request::Claim { owner: PURE, .. }))
        ));
        assert!(
            input(
                &mut ctx,
                &["root", "claim", "--hotkey", &hot, "--coldkey", &hot],
                &mut history
            )
            .is_err()
        );
        ctx.globals.proxy_for = Some("self".into());
        assert!(input(&mut ctx, &claim, &mut history).is_err());
        ctx.globals.proxy_for = None;
        ctx.config.clear();
        assert!(
            input(
                &mut ctx,
                &["root", "claim", "--hotkey", &hot, "--coldkey", &hot],
                &mut history
            )
            .is_err()
        );
        binding["genesis_hash"] = json!(format!("0x{}", "ff".repeat(32)));
        save(&binding)?;
        let error = input(&mut ctx, &claim, &mut history)?
            .resolve(&mut ctx, &client, &mut history)
            .await
            .err()
            .ok_or("foreign chain")?;
        assert!(!error.message.contains("setup is incomplete"));
        assert!(history.protected_owner.is_none());
        assert_eq!(reads.load(Ordering::Relaxed), 0);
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
    async fn protected_stake_reads_do_not_authorize_direct_controller_submissions() -> TestResult {
        use crate::commands::stake::{exit, picker::owner_with_label};
        let parsed = parse(&["rtao", "proxy", "show", "--wallet", "owner", "--json"])?;
        let files = Files::new()?;
        let path = files.paths.protected_accounts();
        std::fs::create_dir_all(path.parent().ok_or("binding directory")?)?;
        let (mut ctx, _, reads) = context(&parsed, Books::default(), false, &[])?;
        ctx.config_store = Some(rtao_client::config::Store::new(files.paths.clone()));
        let mut state = FakeState::try_default()?;
        state.seed_runtime(
            "StakeInfoRuntimeApi",
            "get_stake_info_for_coldkey",
            json!([]),
        )?;
        let chain = FakeChain::from_state(state);
        let client = client(chain.clone()).await?;
        let genesis = format!("0x{}", hex::encode_upper(client.genesis().0));
        let binding = json!({"controller_wallet":"owner", "protected_ss58":PURE,
                             "genesis_hash":genesis,"setup":{"status":"ready"}});
        let write = |v: Value| std::fs::write(path, v.to_string());
        write(json!([binding]))?;
        let mut history = PromptHistory::default();
        let request = exit::Request {
            include_root: true,
            hotkey: None,
            all_hotkeys: true,
            period: None,
        };
        let err = exit::execute(
            &mut ctx,
            &client,
            &request,
            Default::default(),
            None,
            &mut history,
        )
        .await
        .err()
        .ok_or("empty sweep")?;
        assert_eq!(err.message, format!("coldkey {PURE} has no stake"));
        let calls = chain
            .requests()
            .into_iter()
            .filter(|r| {
                r.method == "state_call"
                    && r.params[0] == "StakeInfoRuntimeApi_get_stake_info_for_coldkey"
            })
            .collect::<Vec<_>>();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].params[1], format!("0x{}", hex::encode(PURE.0)));
        let before = chain.requests().len();
        write(json!([]))?;
        let intent = exit::transaction(true, &[SPAWNER], None)?.intent()?;
        let err = ctx
            .submit_with_options(
                &client,
                intent.as_dyn(),
                Default::default(),
                None,
                &mut history,
            )
            .await
            .err()
            .ok_or("binding disappeared")?;
        assert!(err.message.contains("prepared for protected account"));
        write(json!([binding]))?;
        assert_eq!(
            owner_with_label(&ctx, &client, &mut PromptHistory::default()).await?,
            (PURE, "protected account for 'owner'".into())
        );
        assert!(ctx.globals.proxy_for.is_none());
        assert!(ctx.globals.force_proxy_type.is_none());
        let keys = Keys {
            key: KeypairSigner::from_seed(&[19; 32], CryptoType::Ed25519)?,
            unlocks: Arc::default(),
        };
        for hotkeys in [vec![PURE], vec![SPAWNER, PURE]] {
            let intent = exit::transaction(true, &hotkeys, None)?.intent()?;
            let err = ctx
                .submit_with(&client, intent.as_dyn(), &keys, false, None)
                .await
                .err()
                .ok_or("implicit controller submission")?;
            assert!(
                err.message.contains("automatic protected routing"),
                "{}",
                err.message
            );
        }
        check_controller_dispatch(&ctx, &client, SignerRole::Hotkey, "set_weights").await?;
        check_controller_dispatch(
            &ctx,
            &client,
            SignerRole::Coldkey,
            "execute_proxy_announced",
        )
        .await?;
        let mut other = binding.clone();
        other["genesis_hash"] = json!(format!("0x{}", "ff".repeat(32)));
        write(json!([other]))?;
        assert!(protected_owner(&ctx, &client).await?.is_none());
        write(json!([other, binding]))?;
        assert_eq!(protected_owner(&ctx, &client).await?, Some(PURE));
        write(json!([binding, binding]))?;
        assert!(
            owner_with_label(&ctx, &client, &mut PromptHistory::default())
                .await
                .is_err()
        );
        for (field, value) in [
            ("setup", json!({"status":"pending"})),
            ("genesis_hash", Value::Null),
            ("genesis_hash", json!("")),
            ("genesis_hash", json!(7)),
            ("genesis_hash", json!(format!("0x{}", "zz".repeat(32)))),
            ("protected_ss58", json!("invalid")),
        ] {
            let mut bad = binding.clone();
            bad[field] = value;
            write(json!([bad]))?;
            assert!(
                owner_with_label(&ctx, &client, &mut PromptHistory::default())
                    .await
                    .is_err()
            );
        }
        let mut legacy = binding.clone();
        legacy["setup"] = Value::Null;
        legacy["coldkey_swap"] = json!({"status":"pending"});
        write(json!([legacy]))?;
        assert!(protected_owner(&ctx, &client).await.is_err());
        ctx.config.insert("proxy_for".into(), json!(SPAWNER));
        assert_eq!(
            owner_with_label(&ctx, &client, &mut PromptHistory::default())
                .await?
                .0,
            SPAWNER
        );
        ctx.globals.proxy_for = Some("self".into());
        assert!(protected_owner(&ctx, &client).await?.is_none());
        check_controller_dispatch(&ctx, &client, SignerRole::Coldkey, "unstake_all").await?;
        ctx.globals.proxy_for = None;
        ctx.config.insert("proxy_for".into(), json!("self"));
        assert!(protected_owner(&ctx, &client).await?.is_none());
        ctx.globals.proxy_for = Some(SPAWNER.to_string());
        assert_eq!(
            owner_with_label(&ctx, &client, &mut PromptHistory::default())
                .await?
                .0,
            SPAWNER
        );
        assert_eq!(chain.requests().len(), before);
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 0);
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        assert!(chain.mutate_state(|s| s.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    #[tokio::test]
    async fn protected_pow_uses_only_the_selected_controllers_live_instant_registration_grant()
    -> TestResult {
        let parsed = parse(&["rtao", "proxy", "show", "--wallet", "owner", "--json"])?;
        let files = Files::new()?;
        let wallet_path = files.root.join("wallets");
        let owner_wallet = wallet_path.join("owner");
        std::fs::create_dir_all(&owner_wallet)?;
        std::fs::write(
            owner_wallet.join("coldkeypub.txt"),
            serde_json::to_vec(&json!({"ss58Address":SPAWNER,"cryptoType":1}))?,
        )?;
        let path = files.paths.protected_accounts();
        std::fs::create_dir_all(path.parent().ok_or("protected binding directory")?)?;
        let (mut ctx, _, reads) = context(&parsed, Books::default(), false, &[])?;
        ctx.globals.wallet_path = wallet_path;
        ctx.config_store = Some(rtao_client::config::Store::new(files.paths.clone()));

        for (delegate, kind, delay, ready, allowed) in [
            (SPAWNER, "Registration", 0, true, true),
            (SPAWNER, "Registration", 6, true, false),
            (SPAWNER, "Any", 0, true, false),
            (PURE, "Registration", 0, true, false),
            (SPAWNER, "Registration", 0, false, false),
        ] {
            let mut state = FakeState::try_default()?;
            state.seed_python(
                "Proxy",
                "Proxies",
                &[json!(PURE)],
                json!([[{"delegate":delegate, "proxy_type":kind,"delay":delay}],0]),
            )?;
            let chain = FakeChain::from_state(state);
            let client = client(chain.clone()).await?;
            let genesis = format!("0x{}", hex::encode(client.genesis().0));
            let record = json!([{"controller_wallet":"owner", "controller_ss58":SPAWNER,
                                 "protected_ss58":PURE, "genesis_hash":genesis,
                                 "allows":["Registration"],
                                 "setup":{"status": if ready {"ready"} else {"pending"}}}]);
            std::fs::write(path, serde_json::to_vec(&record)?)?;
            let routed = pow_registration_context(&ctx, &client).await;
            if allowed {
                let routed = routed?.ok_or("expected protected registration route")?;
                assert_eq!(routed.dispatch_proxy(None)?, Some(PURE));
                assert_eq!(
                    routed.globals.force_proxy_type.as_deref(),
                    Some("Registration")
                );
            } else {
                assert_eq!(
                    routed.err().ok_or("unsafe route should be refused")?.code,
                    2
                );
            }
            assert!(ctx.globals.proxy_for.is_none());
            assert!(ctx.globals.force_proxy_type.is_none());
            let before = chain.requests().len();
            ctx.globals.proxy_for = Some("self".into());
            assert!(pow_registration_context(&ctx, &client).await?.is_none());
            ctx.globals.proxy_for = None;
            assert_eq!(chain.requests().len(), before);
            assert!(chain.mutate_state(|state| state.submissions.is_empty()));
            client.close().await;
        }
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        Ok(())
    }

    async fn assert_controller_probes(
        client: &Client,
        chain: &FakeChain,
        before: usize,
        output: &Value,
    ) -> TestResult {
        let quote = &output["controller_funding"];
        let requests = chain.requests();
        let reads = &requests[before..];
        assert!(!reads.iter().any(|r| matches!(
            r.method.as_str(),
            "system_accountNextIndex" | "account_nextIndex"
        ) || r.method.starts_with("author_")));
        let fees = reads
            .iter()
            .filter(|r| {
                r.method == "state_call" && r.params[0] == "TransactionPaymentApi_query_info"
            })
            .collect::<Vec<_>>();
        assert_eq!(fees.len(), 3);
        assert!(fees.iter().all(|r| r.params[2] == output["block_hash"]));
        use rtao_client::ViewExt;
        use rtao_core::value_ext::ValueExt;
        use rtao_runtime::constants::proxy::{
            ANNOUNCEMENT_DEPOSIT_BASE, ANNOUNCEMENT_DEPOSIT_FACTOR,
        };
        let view = client.at(rtao_client::BlockRef::Finalized).await?;
        let base = view.constant(&ANNOUNCEMENT_DEPOSIT_BASE).await?.0;
        let factor = view.constant(&ANNOUNCEMENT_DEPOSIT_FACTOR).await?.0;
        // All six outstanding announcements count, including the one for another account.
        assert_eq!(quote["next_announcement_deposit_rao"], base + 7 * factor);
        let mut calls = Vec::new();
        for request in fees {
            let bytes = hex::decode(
                request.params[1]
                    .as_str()
                    .and_then(|v| v.strip_prefix("0x"))
                    .ok_or("probe")?,
            )?;
            let (tx, len) = bytes.split_at(bytes.len().checked_sub(4).ok_or("length")?);
            assert_eq!(
                u32::from_le_bytes(len.try_into()?),
                u32::try_from(tx.len())?
            );
            let decoded = view.block().runtime.core().decode_extrinsic(tx, true)?;
            assert_eq!(decoded.field("nonce").and_then(ValueExt::as_u128), Some(42));
            assert_eq!(
                decoded
                    .field("address")
                    .and_then(ValueExt::as_str)
                    .ok_or("address")?
                    .parse::<AccountId>()?,
                SPAWNER
            );
            assert_eq!(
                decoded
                    .field("signature")
                    .and_then(|sig| sig.variant("Sr25519"))
                    .and_then(ValueExt::value_bytes),
                Some(vec![0; 64])
            );
            calls.push(
                rtao_core::DynValue::new(decoded.field("call").ok_or("call")?.clone()).to_json(),
            );
        }
        // The three reads may finish in any order.
        calls.sort_by_key(|call| {
            let args = &call["call_args"];
            (
                call["call_function"] != "announce",
                args[3]["value"]["call_args"][0]["value"][1]["call_function"] == "add_stake",
            )
        });
        assert_eq!(calls[0]["call_function"], "announce");
        assert_eq!(calls[0]["call_args"][0]["value"], json!(PURE));
        for (call, op) in calls[1..].iter().zip(["transfer_keep_alive", "add_stake"]) {
            assert_eq!(call["call_function"], "proxy_announced");
            let args = &call["call_args"];
            assert_eq!(args[0]["value"], json!(SPAWNER));
            assert_eq!(args[1]["value"], json!(PURE));
            assert_eq!(args[2]["value"], "Any");
            assert_eq!(args[3]["value"]["call_function"], "batch_all");
            let batch = &args[3]["value"]["call_args"][0]["value"];
            assert_eq!(batch[0]["call_function"], "transfer_keep_alive");
            assert_eq!(batch[0]["call_args"][0]["value"], json!(SPAWNER));
            assert_eq!(batch[0]["call_args"][1]["value"], 1_000_000_000);
            assert_eq!(batch[1]["call_function"], op);
            assert_eq!(batch[1]["call_args"][0]["value"], json!(SPAWNER));
            if op == "add_stake" {
                assert_eq!(batch[1]["call_args"][1]["value"], 0);
                assert_eq!(batch[1]["call_args"][2]["value"], 1_000_000_000);
            } else {
                assert_eq!(batch[0], batch[1]);
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn controller_quotes_use_the_registered_scheme_and_reject_other_accounts() -> TestResult {
        use rtao_primitives::receiving::{descriptor_account, descriptor_value};
        use rtao_reads::reads::owner::proxy_announcements;
        for (version, algorithm, len) in [(1, 1, 32), (2, 4, 64)] {
            let mut descriptor = vec![version, algorithm];
            descriptor.resize(len + 2, 8);
            let controller = descriptor_account(&descriptor)?;
            let kind =
                rtao_primitives::AuthorityType::from_descriptor(&descriptor).ok_or("scheme")?;
            let mut state = FakeState::try_default()?;
            for account in [controller, SPAWNER] {
                state.seed_python("HashedAccounts",kind.records_storage(),&[json!(account)],
                    json!({"descriptor":descriptor_value(&descriptor)?,"generation":1,"commitment":format!("0x{}","09".repeat(len))}))?;
            }
            let chain = FakeChain::from_state(state);
            let client = client(chain.clone()).await?;
            let view = client.at(rtao_client::BlockRef::Finalized).await?;
            let queue = proxy_announcements(&view, controller).await?;
            let quote = funding::estimate(&view, controller, PURE, &queue, true).await?;
            assert_eq!(
                quote["signature_estimate"],
                format!("registered controller signature type {}", kind.code())
            );
            let fees = chain
                .requests()
                .into_iter()
                .filter(|r| {
                    r.method == "state_call" && r.params[0] == "TransactionPaymentApi_query_info"
                })
                .collect::<Vec<_>>();
            assert_eq!(fees.len(), 3);
            use rtao_core::value_ext::ValueExt;
            // Hashed sr25519 splits the proof across the raw address and signature.
            // ML-DSA carries the entire proof in the address with a fixed marker.
            let (expected_address, scheme, signature) = if version == 1 {
                let mut raw = controller.as_bytes().to_vec();
                raw.extend_from_slice(&[version, algorithm]);
                raw.resize(106, 0);
                (raw, "Sr25519", vec![0; 64])
            } else {
                (
                    kind.placeholder_proof(controller, &descriptor, 0),
                    "Ed25519",
                    vec![0x4d; 64],
                )
            };
            for fee in fees {
                let bytes = hex::decode(
                    fee.params[1]
                        .as_str()
                        .and_then(|s| s.strip_prefix("0x"))
                        .ok_or("probe")?,
                )?;
                let (tx, len) = bytes.split_at(bytes.len().checked_sub(4).ok_or("length")?);
                assert_eq!(
                    u32::from_le_bytes(len.try_into()?),
                    u32::try_from(tx.len())?
                );
                let decoded = view.block().runtime.core().decode_extrinsic(tx, true)?;
                let address = decoded
                    .field("address")
                    .and_then(|a| a.variant("Raw"))
                    .and_then(ValueExt::value_bytes)
                    .ok_or("raw address")?;
                assert_eq!(address, expected_address);
                assert_eq!(
                    decoded
                        .field("signature")
                        .and_then(|sig| sig.variant(scheme))
                        .and_then(ValueExt::value_bytes)
                        .as_ref(),
                    Some(&signature)
                );
            }
            assert_eq!(
                funding::estimate(&view, SPAWNER, PURE, &queue, true).await,
                Err("invalid controller registration")
            );
            assert!(chain.mutate_state(|s| s.submissions.is_empty()));
            client.close().await;
        }
        Ok(())
    }

    mod fund_command;

    #[tokio::test]
    async fn protected_show_reconciles_exact_rows_at_one_finalized_block() -> TestResult {
        let mut state = FakeState::try_default()?;
        use rtao_core::DynValue;
        use rtao_primitives::{IntoCoreValue, TaoBalance};
        use rtao_runtime::calls::{balances, utility};

        let golden = rtao_testkit::fixtures::Golden::from_slice(include_bytes!(
            "../../../../vendor/upstream/golden.json"
        ))?;
        let runtime = rtao_runtime::RuntimeHandle::new(golden.runtime()?)?;
        let address = |id: AccountId| DynValue::new(id.into_core_value());
        let call = utility::batch_all(vec![
            balances::transfer_keep_alive(address(SPAWNER), TaoBalance(120)).compose(&runtime)?,
            utility::force_batch(vec![
                balances::transfer_all(address(PURE), false).compose(&runtime)?,
                balances::transfer_allow_death(address(PURE), TaoBalance(444)).compose(&runtime)?,
                balances::transfer_allow_death(address(SPAWNER), TaoBalance(30))
                    .compose(&runtime)?,
            ])
            .compose(&runtime)?,
        ])
        .compose(&runtime)?;
        let hash = format!("0x{}", hex::encode(call.hash()));
        let call_data = format!("0x{}", hex::encode(call.as_bytes()));
        let unknown_hash = format!("0x{}", "ab".repeat(32));
        state.seed_python(
            "Proxy",
            "Proxies",
            &[json!(PURE)],
            json!([
                [{"delegate":SPAWNER,"proxy_type":"Any","delay":9},
                 {"delegate":SPAWNER,"proxy_type":"Staking","delay":111},
                 {"delegate":PURE,"proxy_type":"Staking","delay":1},
                 {"delegate":SPAWNER,"proxy_type":"Any","delay":4},
                 {"delegate":PURE,"proxy_type":"Any","delay":1}], 0
            ]),
        )?;
        state.seed_python(
            "Proxy",
            "Announcements",
            &[json!(SPAWNER)],
            json!([
                [{"real":PURE,"call_hash":hash,"height":1},
                 {"real":SPAWNER,"call_hash":hash,"height":1},
                 {"real":PURE,"call_hash":hash,"height":1},
                 {"real":PURE,"call_hash":format!("0x{}", "ac".repeat(32)),"height":2},
                 {"real":PURE,"call_hash":unknown_hash,"height":3},
                 {"real":PURE,"call_hash":unknown_hash,"height":4}], 0
            ]),
        )?;
        state.fee = 1234;
        state.seed_python(
            "System", "Account", &[json!(SPAWNER)],
            json!({"nonce":42,"data":{"free":500_000_000,"reserved":93_000_000,"frozen":450_000_000}}),
        )?;
        let current = state.block;
        state.advance(2);
        state.set_finalized(current)?;
        state.seed_python(
            "System",
            "Account",
            &[json!(SPAWNER)],
            json!({"data":{"free":9}}),
        )?;
        state.seed_python("Proxy", "Proxies", &[json!(PURE)], json!([[], 0]))?;
        let chain = FakeChain::from_state(state);
        let client = client(chain.clone()).await?;
        let genesis = format!("0x{}", hex::encode(client.genesis().0));
        let fixture = Files::new()?;
        let bindings = fixture.root.join("selected-bindings.json");
        let announcements = fixture.root.join("selected-announcements.json");
        let paths = Paths::new(&fixture.root, |name| match name {
            "BTCLI_PROTECTED_PATH" => Some(bindings.clone().into_os_string()),
            "BTCLI_PROXY_ANNOUNCEMENTS_PATH" => Some(announcements.clone().into_os_string()),
            _ => None,
        });
        let bindings_data = serde_json::to_vec(&json!([
            {"controller_wallet":"owner","controller_ss58":SPAWNER,"protected_ss58":SPAWNER},
            {"controller_wallet":"legacy","controller_ss58":SPAWNER,"protected_ss58":PURE},
            {"controller_wallet":"owner","genesis_hash":format!("0x{}", "23".repeat(32)),
             "controller_ss58":SPAWNER,"protected_ss58":SPAWNER},
            {"controller_wallet":"owner","genesis_hash":genesis.to_uppercase(),
             "controller_ss58":SPAWNER,"protected_ss58":PURE,"delay_blocks":99}
        ]))?;
        let mut saved = Vec::new();
        for (index, height, ordinal, status, real) in [
            (7, 1, 0, "pending", PURE),
            (8, 1, 1, "pending", PURE),
            (9, 2, 0, "awaiting_approval", PURE),
            (10, 1, 0, "pending", SPAWNER),
        ] {
            saved.push(json!({
                "index":index, "controller_wallet":"owner", "genesis_hash":genesis,
                "status":status, "delegate_ss58":SPAWNER, "real_ss58":real, "call_hash":hash,
                "announcement_ordinal":ordinal, "announced_at_block":height, "call_data":call_data,
                "inner_op":"transfer", "inner_args":{"dest_ss58":SPAWNER,"amount_tao":"999"},
            }));
        }
        saved[1]["force_proxy_type"] = json!("Staking");
        // Neither a removed grant nor an unrecognized type can borrow Any's delay.
        for (height, kind) in [(3, "Owner"), (4, "unknown")] {
            saved.push(json!({
                "index": height + 10, "controller_wallet":"owner", "genesis_hash":genesis,
                "delegate_ss58":SPAWNER, "real_ss58":PURE, "call_hash":unknown_hash,
                "announced_at_block":height, "force_proxy_type":kind, "plaintext_missing":true,
            }));
        }
        let announcements_data = serde_json::to_vec(&json!({"version":1,"announcements":saved}))?;
        std::fs::write(&bindings, &bindings_data)?;
        std::fs::write(&announcements, &announcements_data)?;

        for (wallet, index, json_mode) in [
            ("owner", None, true),
            ("owner", Some("8"), true),
            ("owner", Some("9"), true),
            ("legacy", None, true),
            ("owner", None, false),
            ("owner", Some("7"), false),
        ] {
            let mut args = vec!["rtao", "proxy", "show", "--wallet", wallet];
            if json_mode {
                args.push("--json");
            }
            if let Some(index) = index {
                args.extend(["--index", index]);
            }
            let parsed = parse(&args)?;
            let (mut ctx, sink, reads) = context(&parsed, Books::default(), false, &[])?;
            ctx.config_store = Some(rtao_client::config::Store::new(paths.clone()));
            let mut history = PromptHistory::default();
            let request = Request::from_matches(
                &mut ctx,
                parsed.subcommand().ok_or("proxy")?.1,
                &mut history,
            )?;
            let before = chain.requests().len();
            if index == Some("9") {
                chain.mutate_state(|state| {
                    state.queue_reply(
                        "state_call",
                        Reply::error(-32602, "private quote details", None),
                    )
                });
            }
            let result = execute(
                &mut ctx,
                &client,
                &request,
                SubmissionOptions::default(),
                None,
                &mut history,
            )
            .await;
            if wallet == "legacy" {
                assert!(
                    result
                        .err()
                        .ok_or("expected a genesis binding error")?
                        .message
                        .contains("has no chain genesis")
                );
                continue;
            }
            assert!(result?.is_none());
            let text = sink.text(Stream::Stdout)?;
            if !json_mode {
                let warnings = text.matches("Saved execution is blocked.").count();
                assert_eq!(warnings, if index.is_some() { 1 } else { 4 });
                assert_eq!(reads.load(Ordering::SeqCst), 0);
                continue;
            }
            let output: Value = serde_json::from_str(&text)?;
            assert_eq!(output["current_block"], current);
            assert_eq!(output["protected"]["protected_ss58"], json!(PURE));
            assert_eq!(output["protected"]["saved_delay_blocks"], 99);
            assert_eq!(output["protected"]["live_any_delay_blocks"], 4);
            // Count each finalized occurrence exactly once. Neither the saved-only
            // approval nor the other real account contributes. The remaining live
            // announcements have no saved bytes, so this is a partial total.
            assert_eq!(
                output["pending_controller_refills"],
                json!({"rao":300, "unbounded":false, "unknown":true})
            );
            let quote = &output["controller_funding"];
            assert_eq!(quote["controller"], json!(SPAWNER));
            if index == Some("9") {
                assert_eq!(quote["available"], false);
                assert!(quote["top_up_rao"].is_null());
                assert!(!output.to_string().contains("private quote details"));
            } else {
                assert_eq!(quote["estimate"], true);
                assert_eq!(quote["available_rao"], 50_000_000);
                assert_eq!(quote["reserved_rao"], 93_000_000);
                assert_eq!(quote["transfer_fee_rao"], 2468);
                assert_eq!(quote["staking_fee_rao"], 2468);
                assert_controller_probes(&client, &chain, before, &output).await?;
            }
            match index {
                None => {
                    let rows = output["pending"].as_array().ok_or("announcements")?;
                    assert_eq!(rows.len(), 5);
                    assert_eq!(rows[0]["index"], 7);
                    assert_eq!(rows[1]["index"], 8);
                    assert_eq!(rows[0]["executable_at_block"], 5);
                    assert_eq!(rows[0]["force_proxy_type"], "Any");
                    assert_eq!(rows[0]["blocks_remaining"], 0);
                    assert_eq!(rows[0]["delay_elapsed"], true);
                    // An elapsed delay does not disambiguate a live commitment.
                    // Exclude the same hash on a different protected account.
                    for i in [0, 1, 3, 4] {
                        assert_eq!(rows[i]["matching_commitments"], 2);
                        assert_eq!(
                            rows[i]["execution_warning"],
                            "Duplicate call hash for this account. Saved execution is blocked."
                        );
                    }
                    assert_eq!(rows[2]["matching_commitments"], 1);
                    assert!(rows[2].get("execution_warning").is_none());
                    assert_eq!(rows[1]["force_proxy_type"], "Staking");
                    assert_eq!(rows[1]["live_delay_blocks"], 111);
                    assert_eq!(rows[1]["executable_at_block"], 112);
                    assert_eq!(rows[1]["blocks_remaining"], 112 - current);
                    assert_eq!(rows[1]["delay_elapsed"], false);
                    assert!(rows[2]["index"].is_null());
                    assert_eq!(rows[3]["force_proxy_type"], "Owner");
                    assert!(rows[4]["force_proxy_type"].is_null());
                    for row in &rows[2..] {
                        assert!(row["executable_at_block"].is_null());
                        assert!(row["delay_elapsed"].is_null());
                        assert!(row["blocks_remaining"].is_null());
                    }
                    let saved_only = output["saved_only"].as_array().ok_or("saved-only rows")?;
                    assert_eq!(saved_only.len(), 1);
                    assert_eq!(saved_only[0]["index"], 9);
                }
                Some("8") => {
                    assert_eq!(output["hash_match"], true);
                    assert_eq!(output["on_chain"]["announcement_ordinal"], 1);
                    assert_eq!(output["on_chain"]["matching_commitments"], 2);
                    assert!(output["on_chain"]["execution_warning"].is_string());
                    assert_eq!(output["on_chain"]["executable_at_block"], 112);
                    assert_eq!(output["on_chain"]["blocks_remaining"], 112 - current);
                    assert_eq!(output["on_chain"]["delay_elapsed"], false);
                }
                Some("9") => assert!(output["on_chain"].is_null()),
                _ => unreachable!(),
            }
            assert_eq!(reads.load(Ordering::SeqCst), 0);
        }
        assert_eq!(std::fs::read(bindings)?, bindings_data);
        assert_eq!(std::fs::read(announcements)?, announcements_data);
        assert!(chain.mutate_state(|state| state.submissions.is_empty()));
        client.close().await;
        Ok(())
    }

    async fn client(chain: FakeChain) -> Result<Client, Box<dyn std::error::Error>> {
        let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
        config.track_heads = false;
        config.runtime_cache_dir = None;
        config.config_store = None;
        Ok(Client::from_rpc(RpcClient::new(chain), config).await?)
    }

    #[derive(Clone)]
    struct Keys {
        key: KeypairSigner,
        unlocks: Arc<AtomicUsize>,
    }
    impl KeyView for Keys {
        fn coldkey_address(&self) -> Result<AccountId, SignerError> {
            Ok(self.key.account())
        }
        fn hotkey_address(&self) -> Result<AccountId, SignerError> {
            Ok(self.key.account())
        }
        fn hotkey_public_key(&self) -> Result<[u8; 32], SignerError> {
            Ok(self.key.account().0)
        }
    }
    impl DynKeySource for Keys {
        fn signer_for<'a>(
            &'a self,
            _: SignerRole,
        ) -> BoxFuture<'a, Result<Arc<dyn Signer>, SignerError>> {
            Box::pin(async move {
                self.unlocks.fetch_add(1, Ordering::SeqCst);
                Ok(Arc::new(self.key.clone()) as Arc<dyn Signer>)
            })
        }
    }
    struct Factory(Keys);
    impl ExternalSignerFactory for Factory {
        fn keys<'a>(
            &'a self,
            _: &'a Globals,
            role: SignerRole,
        ) -> BoxFuture<'a, Result<Arc<dyn DynKeySource>, CliError>> {
            assert_eq!(role, SignerRole::Coldkey);
            Box::pin(async move { Ok(Arc::new(self.0.clone()) as Arc<dyn DynKeySource>) })
        }
    }

    struct Files {
        root: PathBuf,
        paths: Paths,
    }
    impl Files {
        fn new() -> Result<Self, Box<dyn std::error::Error>> {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let base = std::env::var_os("RTAO_TEMP_ROOT")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/m5-proxy-tests")
                });
            let root = base.join("tmp").join(format!(
                "proxy-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&root)?;
            let paths = Paths::new(&root, |name| {
                (name == "BTCLI_PROXIES_PATH").then(|| root.join("proxies.json").into_os_string())
            });
            Ok(Self { root, paths })
        }
    }
    impl Drop for Files {
        fn drop(&mut self) {
            // All awaited book workers have finished; this exact fixture owns
            // public JSON only and has no service/config/venv dependencies.
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[tokio::test]
    async fn pure_lifecycle_persists_event_coordinates_only_after_actual_success() -> TestResult {
        let files = Files::new()?;
        let keys = Keys {
            key: KeypairSigner::from_seed(&[19; 32], CryptoType::Ed25519)?,
            unlocks: Arc::new(AtomicUsize::new(0)),
        };
        let mut state = FakeState::try_default()?;
        state.seed_python(
            "System",
            "Account",
            &[json!(keys.key.account())],
            json!({"data":{"free":10_000_000_000u64}}),
        )?;
        state.queue_submit(SubmitScript::InBlockThenFinalized { events: json!([
            {"phase":"ApplyExtrinsic","extrinsic_idx":0,"module_id":"System","event_id":"ExtrinsicSuccess","attributes":{"dispatch_info":{"weight":{"ref_time":1000,"proof_size":0},"class":"Normal","pays_fee":"Yes"}},"topics":[]},
            {"phase":"ApplyExtrinsic","extrinsic_idx":0,"module_id":"Proxy","event_id":"PureCreated","attributes":{"pure":PURE,"who":keys.key.account(),"proxy_type":"Any","disambiguation_index":9},"topics":[]}
        ]) });
        let chain = FakeChain::from_state(state);
        let client = client(chain.clone()).await?;
        let parsed = parse(&[
            "rtao",
            "proxy",
            "create",
            "--name",
            "treasury",
            "--proxy-type",
            "Any",
            "--delay",
            "7",
            "--index",
            "9",
            "--signer",
            "vault",
            "--yes",
            "--json",
            "--no-mev-shield",
        ])?;
        let (mut ctx, sink, _) = context(&parsed, Books::default(), false, &[])?;
        ctx.config_store = Some(rtao_client::config::Store::new(files.paths.clone()));
        let request = Request::from_matches(
            &mut ctx,
            parsed.subcommand().ok_or("proxy")?.1,
            &mut PromptHistory::default(),
        )?;
        ctx.globals.dry_run = true;
        let factory = Factory(keys.clone());
        assert!(
            execute(
                &mut ctx,
                &client,
                &request,
                SubmissionOptions::default(),
                Some(&factory),
                &mut PromptHistory::default()
            )
            .await?
            .is_none()
        );
        assert!(!files.paths.path(ConfigFile::Proxies).exists());
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 0);
        ctx.globals.dry_run = false;
        let receipt = execute(
            &mut ctx,
            &client,
            &request,
            SubmissionOptions::default(),
            Some(&factory),
            &mut PromptHistory::default(),
        )
        .await?
        .ok_or("create receipt")?;
        assert!(receipt.success);
        assert_eq!(keys.unlocks.load(Ordering::SeqCst), 1);
        // A normal success proves execution for threshold one, but an ordinary
        // approval success cannot retire a threshold-two pure-account entry.
        ctx.books.multisigs = vec![json!({"name":ctx.globals.wallet_name,"threshold":1})];
        assert!(kill_dispatched(&ctx, &receipt));
        ctx.books.multisigs[0]["threshold"] = json!(2);
        assert!(!kill_dispatched(&ctx, &receipt));
        ctx.books.multisigs.clear();
        let stored: Value =
            serde_json::from_slice(&std::fs::read(files.paths.path(ConfigFile::Proxies))?)?;
        assert_eq!(stored[0]["address"], PURE.to_string());
        assert_eq!(stored[0]["spawner"], keys.key.account().to_string());
        assert_eq!(stored[0]["proxy_type"], "Any");
        assert_eq!(stored[0]["delay"], 7);
        assert_eq!(stored[0]["index"], 9);
        assert_eq!(stored[0]["height"], receipt.data["height"]);
        assert_eq!(stored[0]["ext_index"], receipt.data["ext_index"]);
        assert_eq!(
            ctx.books.proxies,
            stored.as_array().ok_or("book array")?.clone()
        );
        assert!(sink.text(Stream::Stderr)?.is_empty());
        let parsed = parse(&[
            "rtao",
            "proxy",
            "kill",
            "treasury",
            "--signer",
            "vault",
            "--yes",
            "--json",
            "--no-mev-shield",
        ])?;
        let kill = Request::from_matches(
            &mut ctx,
            parsed.subcommand().ok_or("proxy")?.1,
            &mut PromptHistory::default(),
        )?;
        chain.mutate_state(|state| {
            state.queue_submit(SubmitScript::Invalid("fixture refusal".into()))
        });
        let failed = execute(
            &mut ctx,
            &client,
            &kill,
            SubmissionOptions::default(),
            Some(&factory),
            &mut PromptHistory::default(),
        )
        .await;
        assert!(
            failed.is_err()
                || failed
                    .as_ref()
                    .is_ok_and(|receipt| receipt.as_ref().is_some_and(|receipt| !receipt.success))
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(
                files.paths.path(ConfigFile::Proxies)
            )?)?,
            stored
        );
        assert!(ctx.books.proxy("treasury").is_some());
        // The fake runtime accepts the next call; no transfer is injected and
        // only successful kill removes the public creation coordinates.
        let killed = execute(
            &mut ctx,
            &client,
            &kill,
            SubmissionOptions::default(),
            Some(&factory),
            &mut PromptHistory::default(),
        )
        .await?
        .ok_or("kill receipt")?;
        assert!(killed.success);
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(
                files.paths.path(ConfigFile::Proxies)
            )?)?,
            json!([])
        );
        assert!(ctx.books.proxy("treasury").is_none());
        assert!(ctx.globals.proxy_for.is_none());
        client.close().await;
        Ok(())
    }
}
