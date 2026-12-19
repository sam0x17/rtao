// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/commitments.py @ e51a5410a594c9e9db91ea3cac66c093e0c832ce (Apache-2.0); modified by rtao.
//! Independent hotkey channels and their burn prices.

use super::generated::{self, TxRequest};
use crate::{
    context::{AppContext, SubmissionOptions},
    error::CliError,
    globals::{Tier, with_globals},
    output::Output,
    prompt::PromptHistory,
};
use clap::{Arg, ArgAction, ArgMatches, Command};
use rtao_primitives::{MechId, NetUid};
use rtao_reads::generated::interfaces::{channel_commitment, commit_burn};
use serde::Serialize;
use serde_json::{Map, Value, json};

fn channel_command(name: &'static str, about: &'static str) -> Command {
    Command::new(name)
        .about(about)
        .arg(
            Arg::new("netuid")
                .long("netuid")
                .required(true)
                .value_parser(clap::value_parser!(u16))
                .help("Subnet containing the channel."),
        )
        .arg(
            Arg::new("mechid")
                .long("mechid")
                .default_value("0")
                .value_parser(clap::value_parser!(u8))
                .help("Mechanism containing the channel."),
        )
        .arg(
            Arg::new("channel")
                .long("channel")
                .default_value("0")
                .value_parser(clap::value_parser!(u8))
                .help("Independent channel index (0..255)."),
        )
}

fn hotkey() -> Arg {
    Arg::new("hotkey_ss58")
        .long("hotkey")
        .help("Commitment hotkey; defaults to the configured wallet hotkey.")
}

/// Build the channel commitment group.
pub fn command() -> Command {
    Command::new("commitments")
        .about("Publish independent channel commitments.")
        .long_about(format!(
            "Publish independent channel commitments.\n\nGuide: {}/guides/channel-commitments",
            rtao_catalog::py::DOCS_URL
        ))
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(with_globals(
            channel_command(
                "commit",
                "Publish a channel commitment paid for by the coldkey.",
            )
            .arg(hotkey())
            .arg(
                Arg::new("data")
                    .long("data")
                    .required(true)
                    .allow_hyphen_values(true)
                    .help("UTF-8 text, hex with --hex, or empty text to clear."),
            )
            .arg(
                Arg::new("hex")
                    .long("hex")
                    .action(ArgAction::SetTrue)
                    .help("Interpret --data as hexadecimal."),
            )
            .arg(
                Arg::new("max_burn")
                    .long("max-burn")
                    .default_value("0")
                    .help("Maximum accepted TAO burn as an exact decimal."),
            )
            .arg(
                Arg::new("reveal_round")
                    .long("reveal-round")
                    .value_parser(clap::value_parser!(u64))
                    .help("Future drand round for a timelocked commitment."),
            ),
            Tier::Tx,
        ))
        .subcommand(with_globals(
            channel_command(
                "price",
                "Show the live burn price and stored configuration.",
            ),
            Tier::Read,
        ))
        .subcommand(with_globals(
            channel_command("show", "Show a hotkey's independent channel commitment.")
                .arg(hotkey()),
            Tier::Read,
        ))
        .subcommand(with_globals(
            channel_command(
                "burn-config",
                "Set one owner-controlled commitment burn parameter.",
            )
            .arg(
                Arg::new("name")
                    .long("name")
                    .required(true)
                    .help("enabled, min_burn, max_burn, half_life, or increase_mult."),
            )
            .arg(
                Arg::new("value")
                    .long("value")
                    .required(true)
                    .allow_hyphen_values(true)
                    .help("Enabled flag, exact TAO amount, block half-life, or decimal in 1..3."),
            ),
            Tier::Tx,
        ))
}

fn detail(output: &Output, title: &str, row: Option<&impl Serialize>) -> Result<(), CliError> {
    let row = row
        .map(serde_json::to_value)
        .transpose()
        .map_err(|error| CliError::failure(error.to_string()))?;
    let fields = match row {
        Some(Value::Object(fields)) => fields.into_iter().collect::<Vec<_>>(),
        None => Vec::new(),
        Some(_) => return Err(CliError::failure("commitment read did not return a record")),
    };
    output
        .detail(Some(title), &fields, None)
        .map_err(|error| CliError::failure(error.to_string()))
}

fn commit_args(matches: &ArgMatches, hotkey: Option<String>) -> [(&'static str, Value); 5] {
    [
        ("hotkey_ss58", json!(hotkey)),
        ("data", json!(matches.get_one::<String>("data"))),
        (
            "encoding",
            json!(if matches.get_flag("hex") {
                "hex"
            } else {
                "utf8"
            }),
        ),
        ("max_burn_tao", json!(matches.get_one::<String>("max_burn"))),
        (
            "reveal_round",
            json!(matches.get_one::<u64>("reveal_round")),
        ),
    ]
}

/// Execute a read or submit through the ordinary semantic transaction path.
pub async fn run(
    ctx: &mut AppContext,
    matches: &ArgMatches,
    replay_args: &[String],
    history: &mut PromptHistory,
) -> Result<(), CliError> {
    let (name, leaf) = matches
        .subcommand()
        .ok_or_else(|| CliError::input("missing commitments command"))?;
    let netuid = NetUid(
        leaf.get_one::<u16>("netuid")
            .copied()
            .ok_or_else(|| CliError::input("missing --netuid"))?,
    );
    let mechid = MechId(leaf.get_one::<u8>("mechid").copied().unwrap_or_default());
    let channel = leaf.get_one::<u8>("channel").copied().unwrap_or_default();
    let mut args = Map::from_iter([
        ("netuid".into(), json!(netuid)),
        ("mechid".into(), json!(mechid)),
        ("channel".into(), json!(channel)),
    ]);
    let op = match name {
        "price" => {
            let output = &ctx.output;
            return ctx
                .run(|client| async move {
                    let row = commit_burn(&client, netuid, mechid, i64::from(channel)).await?;
                    detail(output, "channel commitment burn", row.as_ref())?;
                    if row.is_some_and(|burn| !burn.price_is_decayed) {
                        output
                            .message(concat!(
                                "warning: burn is disabled or absent at the runtime quote; ",
                                "stored parameters are shown. Stored prices can be stale because decay is lazy."
                            ))
                            .map_err(|error| CliError::failure(error.to_string()))?;
                    }
                    Ok(())
                })
                .await;
        }
        "show" => {
            let hotkey = ctx.resolve_target(
                "hotkey_ss58",
                leaf.get_one::<String>("hotkey_ss58").map(String::as_str),
                history,
            )?;
            let output = &ctx.output;
            return ctx
                .run(|client| async move {
                    let row =
                        channel_commitment(&client, netuid, mechid, i64::from(channel), hotkey)
                            .await?;
                    detail(output, "channel commitment", row.as_ref())
                })
                .await;
        }
        "commit" => {
            let hotkey = ctx.resolve_target_text(
                "hotkey_ss58",
                leaf.get_one::<String>("hotkey_ss58").map(String::as_str),
                history,
            )?;
            args.extend(commit_args(leaf, hotkey).map(|(key, value)| (key.into(), value)));
            "set_channel_commitment"
        }
        "burn-config" => {
            args.insert("name".into(), json!(leaf.get_one::<String>("name")));
            args.insert("value".into(), json!(leaf.get_one::<String>("value")));
            "set_commit_burn"
        }
        _ => return Err(CliError::input("unknown commitments command")),
    };
    let request = TxRequest {
        op,
        args,
        period: None,
    };
    request.intent()?;
    let replay = history.replay_command(replay_args);
    let runner = ctx.clone();
    runner
        .run(|client| async move {
            generated::execute_tx(
                ctx,
                &client,
                &request,
                SubmissionOptions {
                    replay: Some(&replay),
                    ..Default::default()
                },
                None,
                history,
            )
            .await
            .map(|_| ())
        })
        .await
}
