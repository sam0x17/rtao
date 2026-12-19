// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/weights.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! Validator weight commands routed through the SDK's semantic intents.

use super::generated::TxRequest;
use crate::{
    context::AppContext,
    error::CliError,
    globals::{Tier, with_globals},
    prompt::{PromptHistory, python_strip},
};
use clap::{Arg, ArgAction, ArgMatches, Command};
use rtao_client::{
    Client,
    config::{MAX_JSON_FILE_BYTES, read_bounded_json_file},
};
use rtao_primitives::{AccountId, MechId, NetUid, pyfmt};
use serde_json::{Map, Value, json};
use std::path::Path;

fn csv(id: &'static str, help: &'static str) -> Arg {
    Arg::new(id).long(id).allow_hyphen_values(true).help(help)
}

fn subnet() -> Arg {
    Arg::new("netuid")
        .long("netuid")
        .required(true)
        .value_parser(clap::value_parser!(u16))
        .help("Subnet whose miners the weights score.")
}

fn version_key() -> Arg {
    Arg::new("version_key")
        .long("version-key")
        .default_value("0")
        .value_parser(clap::value_parser!(u64))
        .help("Weights version key; leave 0 unless the subnet owner requires a value.")
}

fn mechanism() -> Arg {
    Arg::new("mechid")
        .long("mechid")
        .default_value("0")
        .value_parser(clap::value_parser!(u8))
        .help("Mechanism index within the subnet; 0 is the default.")
}

fn for_hotkey() -> Arg {
    Arg::new("for_hotkey")
        .long("for-hotkey")
        .help("Validator hotkey that has authorized the signer on this mechanism.")
}

fn delegate_leaf(name: &'static str, help: &'static str) -> Command {
    Command::new(name)
        .about(help)
        .arg(subnet().help("Subnet containing the validator hotkey."))
        .arg(mechanism())
}

fn period() -> Arg {
    Arg::new("__period")
        .long("period")
        .value_parser(clap::value_parser!(u32))
        .help("Mortal transaction period in blocks (rtao addition).")
}

fn weighted(name: &'static str, description: &'static str) -> Command {
    with_globals(
        Command::new(name)
            .about(description)
            .arg(subnet())
            .arg(csv(
                "uids",
                "Comma-separated miner UIDs, parallel to --weights.",
            ))
            .arg(csv(
                "weights",
                if name == "set" {
                    "Comma-separated relative weights, parallel to --uids. Clipped to the subnet's max-weight limit, normalized, and quantized before submission."
                } else {
                    "Comma-separated relative weights, parallel to --uids."
                },
            ))
            .arg(
                Arg::new("raw_u16")
                    .long("raw-u16")
                    .action(ArgAction::SetTrue)
                    .help("Preserve exact integer weights (Null consensus only)."),
            )
            .arg(
                Arg::new("weights_file")
                    .long("weights-file")
                    .value_parser(clap::value_parser!(std::path::PathBuf))
                    .help("Regular JSON file mapping UID to weight (at most 16 MiB); supports full Null rows with up to 2,500 UIDs divided by the mechanism count."),
            )
            .arg(mechanism())
            .arg(version_key())
            .arg(for_hotkey())
            .arg(period()),
        Tier::Tx,
    )
}

/// Build weight submission and mechanism delegate commands.
pub fn command() -> Command {
    Command::new("weights")
        .about("Validator weight commands.")
        .long_about(format!(
            "Validator weight commands.\n\nGuide: {}/guides/validating",
            rtao_catalog::py::DOCS_URL
        ))
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            weighted(
                "set",
                "Set weights using the subnet's plaintext or timelocked commit path.",
            )
            .long_about(concat!(
                "Set validator weights (auto-selects plaintext or commit-reveal).\n\n",
                "Signed by the hotkey, which must be registered on the subnet. Weights are ",
                "conformed to the subnet's hyperparameters, and the submission path ",
                "(plaintext or timelocked commit) follows the subnet's on-chain ",
                "configuration; registration and rate limits are checked before signing."
            ))
            .after_help("Example: rtao weights set --netuid 1 --uids 0,1,2 --weights 0.5,0.3,0.2"),
        )
        .subcommand(
            weighted(
                "commit",
                "Force a timelocked commit; the chain reveals it automatically.",
            )
            .long_about(concat!(
                "Commit timelock-encrypted weights (forces the commit-reveal path).\n\n",
                "Unlike `weights set`, this always submits a timelocked commit even if the ",
                "subnet runs plaintext weights. The chain auto-reveals the commit at the ",
                "drand reveal round; no manual reveal is needed."
            )),
        )
        .subcommand(with_globals(
            Command::new("reveal")
                .about("Reveal a legacy salt-based commit using its original inputs.")
                .long_about(concat!(
                    "Reveal previously committed weights.\n\n",
                    "Legacy salt-based commit-reveal: the mechanism, uids, weights, salt, and version key ",
                    "must reproduce the earlier commit exactly or the reveal fails. Timelocked ",
                    "commits made by `weights set`/`weights commit` reveal automatically and do ",
                    "not need this command."
                ))
                .arg(subnet().help("Subnet the commit was made on."))
                .arg(
                    csv("uids", "Comma-separated miner UIDs, exactly as committed.").required(true),
                )
                .arg(
                    csv("weights", "Comma-separated weights, exactly as committed.").required(true),
                )
                .arg(csv("salt", "Comma-separated salt values used at commit time.").required(true))
                .arg(version_key().help("Weights version key used at commit time."))
                .arg(mechanism().help("Mechanism index used at commit time; defaults to 0."))
                .arg(for_hotkey())
                .arg(period()),
            Tier::Tx,
        ))
        .subcommand(with_globals(
            Command::new("hash")
                .about("Commit an explicit legacy weight hash.")
                .arg(subnet())
                .arg(
                    Arg::new("commit_hash")
                        .long("hash")
                        .required(true)
                        .help("Legacy weight commit hash (0x-prefixed H256)."),
                )
                .arg(mechanism())
                .arg(for_hotkey())
                .arg(period()),
            Tier::Tx,
        ))
        .subcommand(
            Command::new("delegate")
                .about("Authorize a hotkey to submit weights for one validator mechanism.")
                .subcommand_required(true)
                .arg_required_else_help(true)
                .subcommand(with_globals(
                    delegate_leaf("set", "Authorize a weight delegate on one mechanism.")
                        .arg(
                            Arg::new("delegate")
                                .long("delegate")
                                .required(true)
                                .help("Account authorized to submit weights for this hotkey."),
                        )
                        .arg(period()),
                    Tier::Tx,
                ))
                .subcommand(with_globals(
                    delegate_leaf("revoke", "Revoke a weight delegate on one mechanism.")
                        .alias("clear")
                        .arg(period()),
                    Tier::Tx,
                ))
                .subcommand(with_globals(
                    delegate_leaf("show", "Show the weight delegate for a validator mechanism.")
                        .arg(
                            Arg::new("hotkey_ss58")
                                .long("hotkey")
                                .help("Validator hotkey; defaults to the configured wallet hotkey."),
                        ),
                    Tier::Read,
                )),
        )
}

fn netuid(matches: &ArgMatches) -> Result<NetUid, CliError> {
    matches
        .get_one::<u16>("netuid")
        .copied()
        .map(NetUid)
        .ok_or_else(|| CliError::input("missing --netuid"))
}

fn mechid(matches: &ArgMatches) -> MechId {
    MechId(matches.get_one::<u8>("mechid").copied().unwrap_or_default())
}

/// A resolved public delegate lookup.
pub struct DelegateRead {
    netuid: NetUid,
    mechid: MechId,
    hotkey: AccountId,
}

/// Resolve the optional read before connecting; mutation commands return None.
pub fn prepare_read(
    ctx: &mut AppContext,
    matches: &ArgMatches,
    history: &mut PromptHistory,
) -> Result<Option<DelegateRead>, CliError> {
    let Some(leaf) = matches
        .subcommand_matches("delegate")
        .and_then(|group| group.subcommand_matches("show"))
    else {
        return Ok(None);
    };
    let hotkey = ctx
        .resolve_target(
            "hotkey_ss58",
            leaf.get_one::<String>("hotkey_ss58").map(String::as_str),
            history,
        )?
        .ok_or_else(|| CliError::input("delegate show requires a public hotkey"))?;
    Ok(Some(DelegateRead {
        netuid: netuid(leaf)?,
        mechid: mechid(leaf),
        hotkey,
    }))
}

/// Render the mechanism and the selected validator alongside the optional delegate.
pub async fn execute_prepared_read(
    ctx: &AppContext,
    client: &Client,
    read: DelegateRead,
) -> Result<(), CliError> {
    let delegate = rtao_reads::reads::weights::mech_weight_delegate(
        client,
        read.netuid,
        read.mechid,
        Some(read.hotkey),
    )
    .await
    .map_err(CliError::from)?;
    let fields = vec![
        ("netuid".into(), json!(read.netuid)),
        ("mechid".into(), json!(read.mechid)),
        ("hotkey".into(), json!(read.hotkey)),
        ("delegate".into(), json!(delegate)),
    ];
    ctx.output
        .detail(Some("mechanism weight delegate"), &fields, None)
        .map_err(|error| CliError::failure(error.to_string()))
}

fn text<'a>(matches: &'a ArgMatches, name: &str) -> Result<&'a str, CliError> {
    matches
        .get_one::<String>(name)
        .map(String::as_str)
        .ok_or_else(|| CliError::input(format!("missing --{}", name.replace('_', "-"))))
}

fn integers(raw: &str) -> Result<Value, CliError> {
    check_input_length(raw)?;
    raw.split(',')
        .map(python_strip)
        .filter(|part| !part.is_empty())
        .map(|part| {
            pyfmt::parse_integer(part)
                .and_then(|number| u16::try_from(number).ok())
                .map(Value::from)
                .ok_or_else(|| CliError::input("Invalid comma-separated u16 integers."))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}

fn floats(raw: &str) -> Result<Value, CliError> {
    check_input_length(raw)?;
    raw.split(',')
        .map(python_strip)
        .filter(|part| !part.is_empty())
        .map(|part| {
            let value = pyfmt::parse_float(part)
                .ok_or_else(|| CliError::input("Invalid comma-separated UIDs or weights."))?;
            if !value.is_finite() {
                return Err(CliError::input("Weights must be finite and non-negative."));
            }
            Ok(json!(value))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}

fn check_input_length(raw: &str) -> Result<(), CliError> {
    if raw.len() > MAX_JSON_FILE_BYTES {
        return Err(CliError::input("Weights input exceeds 16 MiB limit"));
    }
    Ok(())
}

fn inputs(
    matches: &ArgMatches,
    read: impl FnOnce(&Path) -> Result<String, std::io::Error>,
) -> Result<Map<String, Value>, CliError> {
    let uids = matches.get_one::<String>("uids");
    let weights = matches.get_one::<String>("weights");
    let raw = matches.get_flag("raw_u16");
    let mut args = Map::new();
    if let Some(path) = matches.get_one::<std::path::PathBuf>("weights_file") {
        if uids.is_some() || weights.is_some() {
            return Err(CliError::input(
                "Use --weights-file or --uids/--weights, not both.",
            ));
        }
        let contents = read(path)
            .map_err(|error| CliError::input(format!("Cannot read weights file: {error}")))?;
        check_input_length(&contents)?;
        let data: Value = serde_json::from_str(&contents)
            .map_err(|error| CliError::input(format!("Cannot read weights file: {error}")))?;
        if !data.is_object() {
            return Err(CliError::input(
                "Weights file must contain a UID-to-weight JSON object.",
            ));
        }
        args.insert("weights".into(), data);
    } else {
        let (Some(uids), Some(weights)) = (uids, weights) else {
            return Err(CliError::input(
                "Provide --weights-file or both --uids and --weights.",
            ));
        };
        args.insert("uids".into(), integers(uids)?);
        args.insert(
            "weights".into(),
            if raw {
                integers(weights)?
            } else {
                floats(weights)?
            },
        );
    }
    args.insert("raw_u16".into(), json!(raw));
    Ok(args)
}

/// Parse a weights group before connecting; execution uses `generated::execute_tx`.
pub fn request(matches: &ArgMatches) -> Result<TxRequest, CliError> {
    request_with_reader(matches, read_file)
}

fn read_file(path: &Path) -> Result<String, std::io::Error> {
    let bytes = read_bounded_json_file(path)?;
    String::from_utf8(bytes)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

/// Parse with an injected file reader, preserving file and CSV exclusivity.
/// The injected reader must bound acquisition itself, as [`request`] does.
pub fn request_with_reader(
    matches: &ArgMatches,
    read: impl FnOnce(&Path) -> Result<String, std::io::Error>,
) -> Result<TxRequest, CliError> {
    request_resolved(matches, read, |_, raw| Ok(raw.to_owned()))
}

/// Resolve public aliases before validating the transaction intent.
pub fn request_with_context(
    ctx: &mut AppContext,
    matches: &ArgMatches,
    history: &mut PromptHistory,
) -> Result<TxRequest, CliError> {
    request_resolved(matches, read_file, |param, raw| {
        ctx.resolve_target_text(param, Some(raw), history)?
            .ok_or_else(|| CliError::input(format!("missing {param}")))
    })
}

fn request_resolved(
    matches: &ArgMatches,
    read: impl FnOnce(&Path) -> Result<String, std::io::Error>,
    mut resolve: impl FnMut(&str, &str) -> Result<String, CliError>,
) -> Result<TxRequest, CliError> {
    let (name, matches) = matches
        .subcommand()
        .ok_or_else(|| CliError::input("missing weights command"))?;
    if name == "delegate" {
        let (action, leaf) = matches
            .subcommand()
            .ok_or_else(|| CliError::input("missing weights delegate command"))?;
        let delegate = match action {
            "set" => Some(resolve("delegate", text(leaf, "delegate")?)?),
            "revoke" => None,
            _ => return Err(CliError::input("expected a weights delegate transaction")),
        };
        return transaction(
            "set_mech_weight_delegate",
            Map::from_iter([("delegate".into(), json!(delegate))]),
            leaf,
        );
    }
    // Check the complete inline input before splitting, allocating converted
    // arrays, looking up public keys or making any transport request.
    let mut inline_bytes = 0usize;
    for field in ["uids", "weights", "salt"] {
        if let Some(value) = matches.try_get_one::<String>(field).ok().flatten() {
            inline_bytes = inline_bytes.saturating_add(value.len());
        }
    }
    if inline_bytes > MAX_JSON_FILE_BYTES {
        return Err(CliError::input("Weights input exceeds 16 MiB limit"));
    }
    let (op, mut args) = match name {
        "set" => ("set_weights", inputs(matches, read)?),
        "commit" => ("commit_weights", inputs(matches, read)?),
        "reveal" => (
            "reveal_weights",
            Map::from_iter([
                ("uids".into(), integers(text(matches, "uids")?)?),
                ("weights".into(), floats(text(matches, "weights")?)?),
                ("salt".into(), integers(text(matches, "salt")?)?),
            ]),
        ),
        "hash" => (
            "commit_weight_hash",
            Map::from_iter([("commit_hash".into(), json!(text(matches, "commit_hash")?))]),
        ),
        _ => return Err(CliError::input("unknown weights command")),
    };
    if let Some(version) = matches.try_get_one::<u64>("version_key").ok().flatten() {
        args.insert("version_key".into(), json!(version));
    }
    if let Some(target) = matches.get_one::<String>("for_hotkey") {
        args.insert("for_hotkey".into(), json!(resolve("for_hotkey", target)?));
    }
    transaction(op, args, matches)
}

fn transaction(
    op: &'static str,
    mut args: Map<String, Value>,
    matches: &ArgMatches,
) -> Result<TxRequest, CliError> {
    args.insert("netuid".into(), json!(netuid(matches)?));
    args.insert("mechid".into(), json!(mechid(matches)));
    let request = TxRequest {
        op,
        args,
        period: matches.get_one::<u32>("__period").copied(),
    };
    request.intent()?;
    Ok(request)
}
