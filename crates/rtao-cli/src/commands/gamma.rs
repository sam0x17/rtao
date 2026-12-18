// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/gamma.py @ b6a81d144078eac18bd25c3af7cb31579bb670f3 (Apache-2.0); modified by rtao.
//! `rtao gamma`: gamma minting, deposits, balances, transfers and spending.

use super::generated::{self, TxRequest};
use crate::{
    context::AppContext,
    error::CliError,
    globals::{Tier, with_globals},
    output::{DiagnosticContext, TableSpec},
    prompt::PromptHistory,
};
use clap::{Arg, ArgMatches, Command};
use rtao_client::{Client, View};
use rtao_primitives::AccountId;
use rtao_reads::ReadName;
use serde_json::{Map, Value, json};

/// The Gamma calls are the generated intent commands (`tx
/// mint-gamma` and so on), mounted as `stake` mounts its verbs, so both
/// spellings stay in sync.
const INTENT_COMMANDS: [(&str, &str); 9] = [
    ("mint", "mint_gamma"),
    ("mint-with-stake", "mint_gamma_with_stake"),
    ("move", "move_gamma"),
    ("close", "close_gamma_deposit"),
    ("spend", "spend_gamma"),
    ("set-cap", "set_gamma_deposit_daily_spend_cap"),
    ("deposit", "deposit_gamma"),
    ("withdraw", "withdraw_gamma"),
    ("transfer", "transfer_gamma"),
];

fn netuid(help: &'static str) -> Arg {
    Arg::new("netuid")
        .long("netuid")
        .required(true)
        .value_parser(clap::value_parser!(u16))
        .help(help)
}

/// A required hotkey option, which never falls back to the wallet's hotkey.
fn hotkey(help: &str) -> Arg {
    Arg::new("hotkey_ss58")
        .long("hotkey")
        .required(true)
        .help(format!(
            "{help} {}",
            crate::books::ss58_param_help_for("hotkey_ss58", false)
        ))
}

/// Build the gamma command group.
pub fn command() -> Result<Command, CliError> {
    let mut group = Command::new("gamma")
        .about("Gamma: dollar-valued service credits.")
        .long_about(format!(
            "Gamma: dollar-valued service credits.\n\nGuide: {}/guides/gamma",
            rtao_catalog::py::DOCS_URL
        ))
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(with_globals(
            Command::new("show")
                .about("Show the gamma deposit at a hotkey on a subnet.")
                .long_about(format!(
                    "Show the gamma deposit at a hotkey on a subnet.\n\nDocs: {}/query/gamma-deposit",
                    rtao_catalog::py::DOCS_URL
                ))
                .arg(netuid("Subnet of the deposit."))
                .arg(hotkey("Hotkey of the deposit.")),
            Tier::Read,
        ))
        .subcommand(with_globals(
            Command::new("list")
                .about("List every gamma deposit and balance of a coldkey, on every subnet.")
                .long_about(format!(
                    "List every gamma deposit and balance of a coldkey, on every subnet. With --json, lists only deposits. Use `rtao query gamma-balances` to list balances in JSON.\n\nDocs: {}/query/gamma-deposits",
                    rtao_catalog::py::DOCS_URL
                ))
                .arg(Arg::new("coldkey_ss58").long("coldkey").help(format!(
                    "Coldkey owning the deposits and balances. {}",
                    crate::books::ss58_param_help("coldkey_ss58")
                ))),
            Tier::Read,
        ));
    for (alias, op) in INTENT_COMMANDS {
        group = group.subcommand(generated::intent_command(op)?.name(alias));
    }
    Ok(group)
}

pub(crate) fn intent_op(name: &str) -> Option<&'static str> {
    INTENT_COMMANDS
        .iter()
        .find(|(alias, _)| *alias == name)
        .map(|(_, op)| *op)
}

/// Reserve command fields from global wallet aliases.
pub fn reserved(matches: &ArgMatches) -> Result<Vec<&'static str>, CliError> {
    match matches.subcommand_name() {
        Some("show") => Ok(vec!["netuid", "hotkey_ss58"]),
        Some("list") => Ok(vec!["coldkey_ss58"]),
        Some(name) => match intent_op(name) {
            Some(op) => generated::intent_reserved(op),
            None => Err(CliError::input("unknown gamma command")),
        },
        None => Err(CliError::input("missing gamma command")),
    }
}

/// Prepare transactions before signing; reads return an empty sequence.
pub fn tx_requests(
    ctx: &mut AppContext,
    matches: &ArgMatches,
    history: &mut PromptHistory,
) -> Result<Vec<TxRequest>, CliError> {
    let (name, leaf) = matches
        .subcommand()
        .ok_or_else(|| CliError::input("missing gamma command"))?;
    match name {
        "show" | "list" => Ok(vec![]),
        name => match intent_op(name) {
            Some(op) => Ok(vec![TxRequest::from_matches(ctx, op, leaf, history)?]),
            None => Err(CliError::input("unknown gamma command")),
        },
    }
}

/// Public read inputs resolved before connecting.
pub enum ReadRequest {
    /// One deposit.
    Show {
        /// Subnet of the deposit.
        netuid: u16,
        /// Hotkey of the deposit.
        hotkey: AccountId,
    },
    /// Every deposit and balance of a coldkey.
    List {
        /// The owning coldkey.
        coldkey: AccountId,
    },
}

/// Resolve the public read target once.
pub fn prepare_read(
    ctx: &mut AppContext,
    matches: &ArgMatches,
    history: &mut PromptHistory,
) -> Result<ReadRequest, CliError> {
    let (name, leaf) = matches
        .subcommand()
        .ok_or_else(|| CliError::input("missing gamma command"))?;
    match name {
        "show" => {
            let netuid = *leaf
                .get_one::<u16>("netuid")
                .ok_or_else(|| CliError::input("missing --netuid"))?;
            let hotkey = ctx
                .resolve_target(
                    "hotkey_ss58",
                    leaf.get_one::<String>("hotkey_ss58").map(String::as_str),
                    history,
                )?
                .ok_or_else(|| CliError::input("gamma show requires --hotkey"))?;
            Ok(ReadRequest::Show { netuid, hotkey })
        }
        "list" => {
            let coldkey = ctx
                .resolve_target(
                    "coldkey_ss58",
                    leaf.get_one::<String>("coldkey_ss58").map(String::as_str),
                    history,
                )?
                .ok_or_else(|| CliError::input("gamma list requires a public coldkey"))?;
            Ok(ReadRequest::List { coldkey })
        }
        _ => Err(CliError::input("not a gamma read command")),
    }
}

fn failure(error: impl std::fmt::Display) -> CliError {
    CliError::failure(error.to_string())
}

/// Python's `f"{Decimal(value):,f} gamma"`, or `no cap` for an absent cap.
fn gamma_text(value: &Value) -> String {
    let Some(text) = value.as_str() else {
        return "no cap".into();
    };
    let (whole, fraction) = text
        .split_once('.')
        .map_or((text, None), |(w, f)| (w, Some(f)));
    let digits: Vec<char> = whole.chars().collect();
    let mut grouped = String::new();
    for (index, digit) in digits.iter().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(*digit);
    }
    match fraction {
        Some(fraction) => format!("{grouped}.{fraction} gamma"),
        None => format!("{grouped} gamma"),
    }
}

fn text(value: &Value) -> Value {
    match value {
        Value::String(_) => value.clone(),
        Value::Null => json!(""),
        other => json!(other.to_string()),
    }
}

/// Execute a resolved public read.
pub async fn execute_prepared_read(
    ctx: &AppContext,
    client: &Client,
    request: &ReadRequest,
) -> Result<(), CliError> {
    match request {
        ReadRequest::Show { netuid, hotkey } => {
            let params = Map::from_iter([
                ("netuid".into(), json!(netuid)),
                ("hotkey_ss58".into(), json!(hotkey)),
            ]);
            let deposit = rtao_reads::dispatch(client, ReadName::GammaDeposit, &params)
                .await
                .map_err(CliError::from)?;
            if deposit.is_null() {
                if let Err(error) = ctx.output.error(
                    &format!("no gamma deposit at {hotkey} on netuid {netuid}"),
                    DiagnosticContext {
                        note: None,
                        help: Some("list a coldkey's deposits with `rtao gamma list`"),
                        see: None,
                    },
                ) {
                    return Err(failure(error));
                }
                return Err(CliError {
                    code: 1,
                    ..CliError::failure(String::new())
                });
            }
            let fields = vec![
                ("hotkey".to_owned(), text(&deposit["hotkey"])),
                ("coldkey".to_owned(), text(&deposit["coldkey"])),
                (
                    "balance".to_owned(),
                    json!(gamma_text(&deposit["balance_gamma"])),
                ),
                (
                    "daily spend cap".to_owned(),
                    json!(gamma_text(&deposit["daily_spend_cap_gamma"])),
                ),
                (
                    "spendable".to_owned(),
                    json!(gamma_text(&deposit["spendable_gamma"])),
                ),
            ];
            ctx.output
                .detail(
                    Some(&format!("gamma deposit on netuid {netuid}")),
                    &fields,
                    Some(&deposit),
                )
                .map_err(failure)
        }
        ReadRequest::List { coldkey } => {
            let params = Map::from_iter([("coldkey_ss58".into(), json!(coldkey))]);
            let output = &ctx.output;
            if output.options.json_mode {
                let deposits = rtao_reads::dispatch(client, ReadName::GammaDeposits, &params)
                    .await
                    .map_err(CliError::from)?;
                return output.value(&deposits).map_err(failure);
            }
            let snapshot = client.pin().await.map_err(CliError::from)?;
            let (deposits, balances) = tokio::try_join!(
                rtao_reads::dispatch(&snapshot, ReadName::GammaDeposits, &params),
                rtao_reads::generated::interfaces::gamma_balances(&snapshot, *coldkey),
            )
            .map_err(CliError::from)?;
            let rows = deposits
                .as_array()
                .map(|deposits| {
                    deposits
                        .iter()
                        .map(|d| {
                            vec![
                                d["netuid"].clone(),
                                d["hotkey"].clone(),
                                json!(gamma_text(&d["balance_gamma"])),
                                json!(gamma_text(&d["daily_spend_cap_gamma"])),
                                json!(gamma_text(&d["spendable_gamma"])),
                            ]
                        })
                        .collect()
                })
                .unwrap_or_default();
            output
                .columns(&TableSpec {
                    title: "gamma deposits".into(),
                    columns: [
                        "netuid",
                        "hotkey",
                        "balance",
                        "daily spend cap",
                        "spendable",
                    ]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                    rows,
                    records: Some(deposits),
                    right_align: [0, 2, 3, 4].into_iter().collect(),
                    legend: vec![],
                    footer: None,
                })
                .map_err(failure)?;
            if !balances.is_empty() {
                let rows = balances
                    .into_iter()
                    .map(|balance| {
                        vec![
                            json!(balance.netuid),
                            json!(gamma_text(&json!(balance.balance_gamma))),
                        ]
                    })
                    .collect();
                let mut table = TableSpec::new(
                    "gamma balances (on no hotkey)",
                    vec!["netuid".into(), "balance".into()],
                    rows,
                );
                table.right_align = [0, 1].into_iter().collect();
                output.columns(&table).map_err(failure)?;
                output.message("A balance is spent once moved to a deposit. Use `rtao gamma deposit --netuid N --hotkey HOTKEY --all`.")
                    .map_err(failure)?;
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamma_amounts_render_as_python_decimal_with_thousands() {
        assert_eq!(gamma_text(&json!("0")), "0 gamma");
        assert_eq!(
            gamma_text(&json!("1234567.000000001")),
            "1,234,567.000000001 gamma"
        );
        assert_eq!(gamma_text(&json!("999")), "999 gamma");
        assert_eq!(gamma_text(&json!("1000")), "1,000 gamma");
        assert_eq!(gamma_text(&Value::Null), "no cap");
    }

    #[tokio::test]
    async fn gamma_list_shares_one_snapshot_and_preserves_deposit_only_json()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::{
            application,
            books::Books,
            globals::Globals,
            output::{MemorySink, Output, OutputOptions, Stream},
            prompt::LiveTerminal,
        };
        use rtao_client::{ClientConfig, Network};
        use rtao_testkit::{FakeChain, FakeState, rpc::RpcClient};
        use std::{
            path::Path,
            sync::{Arc, Mutex},
        };

        let coldkey = AccountId([1; 32]);
        let hotkey = AccountId([2; 32]);
        let mut state = FakeState::try_default()?;
        state.seed_runtime("GammaRuntimeApi", "get_gamma_deposits_for_coldkey",
            json!([{"netuid":1, "hotkey":hotkey,
                    "deposit":{"coldkey":coldkey, "balance":3_000_000_001u64, "daily_spend_cap":null},
                    "spendable":500_000_000}]))?;
        state.seed_runtime(
            "GammaRuntimeApi",
            "get_gamma_balances",
            json!([[3, 9_007_199_254_740_993u64]]),
        )?;
        let chain = FakeChain::from_state(state);
        let mut config = ClientConfig::new(Network::resolve_with("local", |_| None)?)?;
        config.track_heads = false;
        config.runtime_cache_dir = None;
        config.config_store = None;
        let client = Client::from_rpc(RpcClient::new(chain.clone()), config).await?;
        let coldkey_arg = coldkey.to_string();
        let expected = json!([{"netuid":1, "hotkey":hotkey, "coldkey":coldkey,
                               "balance_gamma":"3.000000001", "daily_spend_cap_gamma":null,
                               "spendable_gamma":"0.5"}]);

        for machine in [true, false] {
            let mut args = vec!["rtao", "gamma", "list", "--coldkey", &coldkey_arg];
            if machine {
                args.push("--json");
            }
            let parsed = application::command_tree([command()?]).try_get_matches_from(args)?;
            let group = parsed.subcommand().ok_or("gamma group")?.1;
            let leaf = group.subcommand().ok_or("list")?.1;
            let config = Map::new();
            let mut globals =
                Globals::resolve(&parsed, &config, Path::new("/isolated/gamma"), |_| None)?;
            globals.apply_with_env(leaf, &reserved(group)?, |_| None)?;
            let mut ctx = AppContext::new(
                globals,
                config,
                Books::default(),
                Arc::new(Mutex::new(Box::new(LiveTerminal))),
            );
            let sink = MemorySink::default();
            ctx.output = Output::new(
                OutputOptions {
                    json_mode: machine,
                    quiet: false,
                    network: None,
                },
                Arc::new(sink.clone()),
            );
            let request = prepare_read(&mut ctx, group, &mut PromptHistory::default())?;
            let start = chain.requests().len();
            execute_prepared_read(&ctx, &client, &request).await?;
            let stdout = sink.text(Stream::Stdout)?;
            let calls = chain
                .requests()
                .into_iter()
                .skip(start)
                .filter(|request| {
                    request.method == "state_call"
                        && request.params[0]
                            .as_str()
                            .is_some_and(|method| method.starts_with("GammaRuntimeApi_"))
                })
                .collect::<Vec<_>>();
            if machine {
                assert_eq!(serde_json::from_str::<Value>(&stdout)?, expected);
                assert_eq!(calls.len(), 1);
                assert_eq!(
                    calls[0].params[0],
                    "GammaRuntimeApi_get_gamma_deposits_for_coldkey"
                );
            } else {
                assert!(stdout.contains("gamma deposits"));
                assert!(stdout.contains("gamma balances (on no hotkey)"));
                assert!(stdout.contains("9,007,199.254740993 gamma"));
                assert!(
                    sink.text(Stream::Stderr)?
                        .contains("rtao gamma deposit --netuid N --hotkey HOTKEY --all")
                );
                assert_eq!(calls.len(), 2);
                assert!(calls[0].params[2].is_string());
                assert_eq!(calls[0].params[2], calls[1].params[2]);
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
    fn the_group_mounts_every_owner_call_and_spend() -> Result<(), CliError> {
        let group = command()?;
        for name in [
            "show",
            "list",
            "mint",
            "mint-with-stake",
            "move",
            "close",
            "set-cap",
            "spend",
            "deposit",
            "withdraw",
            "transfer",
        ] {
            assert!(
                group.find_subcommand(name).is_some(),
                "missing gamma {name}"
            );
        }
        let show = group
            .find_subcommand("show")
            .ok_or_else(|| CliError::input("show"))?;
        let hotkey = show
            .get_arguments()
            .find(|arg| arg.get_id() == "hotkey_ss58")
            .ok_or_else(|| CliError::input("hotkey"))?;
        assert!(hotkey.is_required_set());
        assert!(
            !hotkey
                .get_help()
                .map(|h| h.to_string())
                .unwrap_or_default()
                .contains("Defaults to your wallet")
        );
        Ok(())
    }
}
