// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/lending.py @ e51a5410a594c9e9db91ea3cac66c093e0c832ce (Apache-2.0); modified by rtao.
//! Lending market and position views, and aliases for generated intents.

use super::generated;
use crate::{
    context::AppContext,
    error::CliError,
    globals::{Tier, with_globals},
    output::TableSpec,
    prompt::PromptHistory,
};
use clap::{Arg, ArgMatches, Command};
use rtao_client::{Client, Snapshot, View};
use rtao_primitives::{AccountId, NetUid, drand::format_duration, pyfmt::fmt_grouped};
use rtao_reads::{ReadError, generated::interfaces::block_time, reads::lending};
use serde_json::{Value, json};

const ADMIN: [&str; 9] = [
    "set_shorting_enabled",
    "set_longing_enabled",
    "set_buy_longing_enabled",
    "set_short_funding",
    "set_short_yield_per_root_proportion",
    "set_long_yield_per_root_proportion",
    "set_short_params",
    "set_long_params",
    "set_lending_params",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Short,
    Borrow,
    Long,
}

impl Side {
    const ALL: [Self; 3] = [Self::Short, Self::Borrow, Self::Long];

    fn name(self) -> &'static str {
        match self {
            Self::Short => "short",
            Self::Borrow => "borrow",
            Self::Long => "long",
        }
    }

    fn intents(self) -> (&'static str, &'static str) {
        match self {
            Self::Short => ("open_short", "close_short"),
            Self::Borrow => ("open_long", "close_long"),
            Self::Long => ("open_buy_long", "close_buy_long"),
        }
    }

    fn amounts(self) -> (&'static str, &'static str) {
        match self {
            Self::Short => ("amount_alpha", "collateral_tao"),
            Self::Borrow | Self::Long => ("amount_tao", "collateral_alpha"),
        }
    }
}

fn netuid() -> Arg {
    Arg::new("netuid")
        .long("netuid")
        .required(true)
        .value_parser(clap::value_parser!(u16))
        .help("Subnet to inspect.")
}

fn coldkey() -> Arg {
    Arg::new("coldkey_ss58").long("coldkey").help(format!(
        "Coldkey holding the positions. {}",
        crate::books::ss58_param_help("coldkey_ss58")
    ))
}

/// Build the lending command group using the shared transaction command builder.
pub fn command() -> Result<Command, CliError> {
    let mut group = Command::new("lending")
        .about("Inspect lending markets, short alpha or borrow TAO against stake.")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(with_globals(
            Command::new("market")
                .about("Show a subnet's lending market, rates and capacity.")
                .arg(netuid()),
            Tier::Read,
        ))
        .subcommand(with_globals(
            Command::new("params").about("Show the network lending settings and enable switches."),
            Tier::Read,
        ))
        .subcommand(with_globals(
            Command::new("positions")
                .about("List a coldkey's shorts, borrows and longs across subnets.")
                .arg(coldkey()),
            Tier::Read,
        ))
        .subcommand(with_globals(
            Command::new("show")
                .about("Show positions and close quotes for a coldkey on a subnet.")
                .arg(netuid())
                .arg(coldkey()),
            Tier::Read,
        ));
    for (side, about) in Side::ALL.into_iter().zip([
        "Short a subnet's alpha.",
        "Borrow TAO against staked alpha.",
        "Buy alpha with borrowed TAO.",
    ]) {
        let (open, close) = side.intents();
        let mut sub = Command::new(side.name())
            .about(about)
            .subcommand_required(true)
            .arg_required_else_help(true)
            .subcommand(generated::intent_command(open)?.name("open"))
            .subcommand(generated::intent_command(close)?.name("close"));
        if side == Side::Short {
            sub = sub.subcommand(
                generated::intent_command("open_short_with_root_stake")?
                    .name("open-with-root-stake"),
            );
        }
        group = group.subcommand(sub);
    }
    for op in ADMIN {
        group = group.subcommand(generated::intent_command(op)?);
    }
    Ok(group)
}

pub(crate) fn intent_op(matches: &ArgMatches) -> Option<&'static str> {
    let (name, leaf) = matches.subcommand()?;
    if let Some(side) = Side::ALL.into_iter().find(|side| side.name() == name) {
        let verb = leaf.subcommand_name()?;
        let (open, close) = side.intents();
        match verb {
            "open" => Some(open),
            "close" => Some(close),
            "open-with-root-stake" if side == Side::Short => Some("open_short_with_root_stake"),
            _ => None,
        }
    } else {
        ADMIN.into_iter().find(|op| op.replace('_', "-") == name)
    }
}

/// Reserve command arguments from the global wallet aliases.
pub fn reserved(matches: &ArgMatches) -> Result<Vec<&'static str>, CliError> {
    match matches.subcommand_name() {
        Some("params") => Ok(vec![]),
        Some("market") => Ok(vec!["netuid"]),
        Some("positions") => Ok(vec!["coldkey_ss58"]),
        Some("show") => Ok(vec!["netuid", "coldkey_ss58"]),
        _ => generated::intent_reserved(intent_op(matches).ok_or_else(unknown)?),
    }
}

/// Read variants with public arguments resolved before connection.
pub enum ReadRequest {
    /// Network parameters.
    Params,
    /// One subnet's market.
    Market(NetUid),
    /// All positions of one coldkey.
    Positions(AccountId),
    /// Positions and close quotes for one coldkey and subnet.
    Show(NetUid, AccountId),
}

fn failure(error: impl std::fmt::Display) -> CliError {
    CliError::failure(error.to_string())
}

fn unknown() -> CliError {
    CliError::input("unknown lending command")
}

/// Resolve the read target using the same public address handling as queries.
pub fn prepare_read(
    ctx: &mut AppContext,
    matches: &ArgMatches,
    history: &mut PromptHistory,
) -> Result<ReadRequest, CliError> {
    let (name, leaf) = matches.subcommand().ok_or_else(unknown)?;
    let subnet = || {
        leaf.get_one::<u16>("netuid")
            .copied()
            .map(NetUid)
            .ok_or_else(|| CliError::input("missing --netuid"))
    };
    match name {
        "params" => Ok(ReadRequest::Params),
        "market" => Ok(ReadRequest::Market(subnet()?)),
        "positions" | "show" => {
            let coldkey = ctx
                .resolve_target(
                    "coldkey_ss58",
                    leaf.get_one::<String>("coldkey_ss58").map(String::as_str),
                    history,
                )?
                .ok_or_else(|| CliError::input("lending positions require a public coldkey"))?;
            if name == "positions" {
                Ok(ReadRequest::Positions(coldkey))
            } else {
                Ok(ReadRequest::Show(subnet()?, coldkey))
            }
        }
        _ => Err(unknown()),
    }
}

/// Execute every read and any quote against the same immutable block.
pub async fn execute_prepared_read(
    ctx: &AppContext,
    client: &Client,
    request: &ReadRequest,
) -> Result<(), CliError> {
    let view = client.pin().await.map_err(CliError::from)?;
    match *request {
        ReadRequest::Params => params(ctx, &view).await,
        ReadRequest::Market(netuid) => market(ctx, &view, netuid).await,
        ReadRequest::Positions(coldkey) => positions(ctx, &view, coldkey).await,
        ReadRequest::Show(netuid, coldkey) => show(ctx, &view, netuid, coldkey).await,
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn uint(value: &Value) -> u64 {
    value.as_u64().unwrap_or_default()
}

fn require_parameters(group: &Value, names: &[&str]) -> Result<(), CliError> {
    if let Some(name) = names.iter().find(|&&name| !group[name].is_u64()) {
        return Err(CliError::failure(format!(
            "lending parameter {name} is missing or is not an unsigned integer"
        )));
    }
    Ok(())
}

fn percent(value: &Value) -> String {
    format!("{:.2}%", uint(value) as f64 / 100.0)
}

fn yearly(value: &Value) -> String {
    format!("{} a year", percent(value))
}

fn times(value: &Value) -> String {
    let bps = uint(value);
    format!(
        "{:.2} times ({} bps)",
        bps as f64 / 10_000.0,
        fmt_grouped(bps.into())
    )
}

fn duration(blocks: u64, seconds: f64) -> Result<String, CliError> {
    Ok(format_duration(blocks as f64 * seconds)
        .map_err(failure)?
        .split_whitespace()
        .take(2)
        .collect::<Vec<_>>()
        .join(" "))
}

fn blocks(value: &Value, seconds: f64) -> Result<String, CliError> {
    let blocks = uint(value);
    Ok(format!(
        "{} blocks ({})",
        fmt_grouped(blocks.into()),
        duration(blocks, seconds)?
    ))
}

fn by_block(value: &Value, now: u64, seconds: f64) -> Result<String, CliError> {
    let block = uint(value);
    if block <= now {
        return Ok("a random block, any block now".into());
    }
    Ok(format!(
        "a random block, at the latest block {} (in {})",
        fmt_grouped(block.into()),
        duration(block - now, seconds)?
    ))
}

fn end_window(position: &Value, now: u64, seconds: f64) -> Result<String, CliError> {
    let start = uint(&position["ends_from"]);
    if now < start {
        let end = uint(&position["ends_by"]);
        return Ok(format!(
            "a random block from {} to {} (the window starts in {})",
            fmt_grouped(start.into()),
            fmt_grouped(end.into()),
            duration(start - now, seconds)?,
        ));
    }
    by_block(&position["ends_by"], now, seconds)
}

fn detail(
    ctx: &AppContext,
    title: &str,
    fields: Value,
    raw: Option<&Value>,
) -> Result<(), CliError> {
    let Value::Object(fields) = fields else {
        return Err(CliError::failure("lending detail fields must be an object"));
    };
    ctx.output
        .detail(Some(title), &fields.into_iter().collect::<Vec<_>>(), raw)
        .map_err(failure)
}

fn switch(value: &Value) -> &'static str {
    if value.as_bool() == Some(true) {
        "on"
    } else {
        "off"
    }
}

fn open_status(market: &Value, enabled: &Value, side: &str) -> String {
    if market["is_dissolving"].as_bool() == Some(true) {
        "closed: the subnet is being dissolved".into()
    } else if market["in_emission_set"].as_bool() != Some(true) {
        "closed: the chain does not emit to this subnet".into()
    } else if enabled.as_bool() != Some(true) {
        format!("closed: {side} are switched off")
    } else {
        "open".into()
    }
}

async fn params(ctx: &AppContext, view: &Snapshot) -> Result<(), CliError> {
    let (params, seconds) = tokio::try_join!(lending::lending_params(view), block_time(view))?;
    let (short, long, interest) = (&params["short"], &params["long"], &params["lending"]);
    require_parameters(
        short,
        &[
            "cover_bps",
            "max_short_share_bps",
            "max_short_duration_blocks",
        ],
    )?;
    require_parameters(
        long,
        &[
            "dump_cover_bps",
            "max_long_share_bps",
            "max_long_duration_blocks",
        ],
    )?;
    require_parameters(
        interest,
        &[
            "apr_bps",
            "yield_margin_bps",
            "rate_cap_bps",
            "charge_interval_blocks",
        ],
    )?;
    detail(
        ctx,
        "lending parameters",
        json!({
            "new shorts": switch(&params["shorting_enabled"]),
            "new borrows": switch(&params["longing_enabled"]),
            "new longs": switch(&params["buy_longing_enabled"]),
            "shorts": {
                "funding of new shorts": if params["short_funding"] == "lift" { "lifted from the pool" } else { "minted" },
                "yield multiplier on root proportion": params["short_yield_per_root_proportion"],
                "collateral and sale TAO needed": format!("{} the short's value", times(&short["cover_bps"])),
                "cap on all shorts": format!("{} of the pool TAO", percent(&short["max_short_share_bps"])),
                "longest duration": blocks(&short["max_short_duration_blocks"], seconds)?,
            },
            "borrows and longs": {
                "yield multiplier on root proportion": params["long_yield_per_root_proportion"],
                "cover scale": if uint(&long["dump_cover_bps"]) == 0 { "off".into() } else { times(&long["dump_cover_bps"]) },
                "cap on all loans": format!("{} of the pool TAO", percent(&long["max_long_share_bps"])),
                "longest duration": blocks(&long["max_long_duration_blocks"], seconds)?,
            },
            "interest and size": {
                "smallest position": format!("{} of value", text(&interest["min_notional_tao"])),
                "base interest rate": yearly(&interest["apr_bps"]),
                "margin over staker yield": format!("{:.2} percentage points a year", uint(&interest["yield_margin_bps"]) as f64 / 100.0),
                "highest interest rate": yearly(&interest["rate_cap_bps"]),
                "interest charged every": blocks(&interest["charge_interval_blocks"], seconds)?,
            },
        }),
        Some(&params),
    )
}

async fn market(ctx: &AppContext, view: &Snapshot, netuid: NetUid) -> Result<(), CliError> {
    let (market, params) = tokio::try_join!(
        lending::lending_market(view, netuid),
        lending::lending_params(view)
    )?;
    let mut market =
        market.ok_or_else(|| CliError::failure(format!("netuid {netuid} does not exist")))?;
    require_parameters(&params["short"], &["max_short_share_bps"])?;
    require_parameters(&params["long"], &["max_long_share_bps"])?;
    for flag in ["shorting_enabled", "longing_enabled", "buy_longing_enabled"] {
        market[flag] = params[flag].clone();
    }
    detail(
        ctx,
        &format!("lending market on netuid {netuid}"),
        json!({
            "pool reserves": format!("{} and {}", text(&market["pool_tao"]), text(&market["pool_alpha"])),
            "alpha price": format!("{:.6} TAO per alpha", market["spot_price"].as_f64().unwrap_or_default()),
            "short staker yield": yearly(&market["staker_yield_bps"]),
            "long staker yield": yearly(&market["long_staker_yield_bps"]),
            "smallest position": format!("{} of value", text(&params["lending"]["min_notional_tao"])),
            "shorts": {
                "new shorts": open_status(&market, &market["shorting_enabled"], "shorts"),
                "base interest rate": yearly(&market["short_base_rate_bps"]),
                "alpha owed by all shorts": market["short_alpha_owed"],
                "TAO locked from their sales": market["short_proceeds_tao"],
                "room for new shorts": format!("{} of sales (cap: {} of the pool TAO)", text(&market["short_room_tao"]), percent(&params["short"]["max_short_share_bps"])),
            },
            "borrows and longs": {
                "new borrows": open_status(&market, &market["longing_enabled"], "borrows"),
                "new longs": open_status(&market, &market["buy_longing_enabled"], "longs"),
                "base interest rate": yearly(&market["long_base_rate_bps"]),
                "TAO lent out": market["long_borrowed_tao"],
                "room for new loans": format!("{} to borrow (cap: {} of the pool TAO)", text(&market["long_room_tao"]), percent(&params["long"]["max_long_share_bps"])),
            },
        }),
        Some(&market),
    )
}

async fn positions(ctx: &AppContext, view: &Snapshot, coldkey: AccountId) -> Result<(), CliError> {
    let (shorts, borrows, longs, seconds) = tokio::try_join!(
        lending::short_positions(view, coldkey),
        lending::long_positions(view, coldkey),
        lending::buy_long_positions(view, coldkey),
        block_time(view),
    )?;
    let mut records = Vec::new();
    let mut rows = Vec::new();
    for (side, positions) in Side::ALL.into_iter().zip([shorts, borrows, longs]) {
        let (owes, locked) = side.amounts();
        for mut position in positions {
            let label = if side == Side::Short {
                format!("short ({})", position["kind"].as_str().unwrap_or("mint"))
            } else {
                side.name().to_owned()
            };
            rows.push(vec![
                json!(label),
                position["netuid"].clone(),
                position[owes].clone(),
                position[locked].clone(),
                json!(yearly(&position["rate_bps"])),
                json!(end_window(&position, view.block().number, seconds)?),
            ]);
            position["side"] = json!(side.name());
            records.push(position);
        }
    }
    let has_positions = !rows.is_empty();
    let mut table = TableSpec::new(
        "lending positions",
        [
            "side",
            "netuid",
            "owes",
            "locked collateral",
            "interest",
            "ended by the chain",
        ]
        .map(str::to_owned)
        .to_vec(),
        rows,
    );
    table.records = Some(Value::Array(records));
    table.right_align = [1, 2, 3, 4].into_iter().collect();
    ctx.output.columns(&table).map_err(failure)?;
    if has_positions {
        ctx.output
            .message("what a close would do now: `rtao lending show --netuid N`")
            .map_err(failure)?;
    }
    Ok(())
}

struct CloseQuote {
    raw: Value,
    error_text: Option<String>,
}

async fn quote(
    view: &Snapshot,
    side: Side,
    netuid: NetUid,
    coldkey: AccountId,
    exists: bool,
) -> Result<Option<CloseQuote>, CliError> {
    if !exists {
        return Ok(None);
    }
    let result = match side {
        Side::Short => lending::quote_close_short(view, netuid, coldkey).await,
        Side::Borrow => lending::quote_close_long(view, netuid, coldkey).await,
        Side::Long => lending::quote_close_buy_long(view, netuid, coldkey).await,
    };
    let (name, pallet) = match result {
        Ok(raw) => {
            return Ok(Some(CloseQuote {
                raw,
                error_text: None,
            }));
        }
        Err(ReadError::ModuleDispatch { pallet, name, .. }) => (name, Some(pallet)),
        Err(ReadError::Chain { name, message }) => (name.unwrap_or(message), None),
        Err(error) => return Err(error.into()),
    };
    let label = rtao_catalog::lending::for_error(&name, pallet.as_deref(), false).map_or_else(
        || format!("not possible: {name}"),
        |guide| {
            format!(
                "not possible ({} {}): {}",
                guide.code, guide.name, guide.what
            )
        },
    );
    Ok(Some(CloseQuote {
        raw: json!({"error":name}),
        error_text: Some(label),
    }))
}

fn closing(side: Side, quote: &CloseQuote) -> String {
    if let Some(error) = &quote.error_text {
        return error.clone();
    }
    let q = &quote.raw;
    match side {
        Side::Short => format!(
            "interest {}, buy-back ~{}, you get back ~{}",
            text(&q["interest_tao"]),
            text(&q["buyback_cost_tao"]),
            text(&q["refund_tao"])
        ),
        Side::Borrow => format!(
            "you repay {}, interest {}, ~{} goes back to your stake",
            text(&q["repay_tao"]),
            text(&q["interest_tao"]),
            text(&q["collateral_returned_alpha"])
        ),
        Side::Long => format!(
            "~{} of locked alpha repays {}, interest {}, ~{} goes back to your stake",
            text(&q["repay_alpha_sold"]),
            text(&q["repay_tao"]),
            text(&q["interest_tao"]),
            text(&q["collateral_returned_alpha"])
        ),
    }
}

fn position_detail(
    side: Side,
    position: &Value,
    quote: &CloseQuote,
    now: u64,
    seconds: f64,
) -> Result<Value, CliError> {
    let (owes, locked) = side.amounts();
    let mut fields = if side == Side::Short {
        let lifted = position["kind"] == "lift";
        let mut collateral = format!(
            "{} of collateral and {} of proceeds",
            text(&position[locked]),
            text(&position["proceeds_tao"])
        );
        if lifted {
            collateral.push_str(&format!(
                ", and {} lifted from the pool, which goes back to it",
                text(&position["lifted_tao"])
            ));
        }
        json!({
            "kind": if lifted { "lifted from the pool" } else { "minted" },
            "owes": format!("{}, worth {} now", text(&position[owes]), text(&position["debt_value_tao"])),
            "locked": collateral,
        })
    } else {
        json!({
            "owes": position[owes],
            "locked": format!("{} of {}, worth {} now", text(&position[locked]), if side == Side::Borrow { "collateral" } else { "alpha" }, text(&position["collateral_value_tao"])),
            "stake hotkey": position["hotkey"],
        })
    };
    fields["interest rate"] = json!(yearly(&position["rate_bps"]));
    fields["next charge"] = json!(by_block(&position["charge_by"], now, seconds)?);
    fields["ended by the chain"] = json!(end_window(position, now, seconds)?);
    fields["a close now"] = json!(closing(side, quote));
    Ok(fields)
}

async fn show(
    ctx: &AppContext,
    view: &Snapshot,
    netuid: NetUid,
    coldkey: AccountId,
) -> Result<(), CliError> {
    let (short, borrow, long, seconds) = tokio::try_join!(
        lending::short_position(view, netuid, coldkey),
        lending::long_position(view, netuid, coldkey),
        lending::buy_long_position(view, netuid, coldkey),
        block_time(view),
    )?;
    if short.is_none() && borrow.is_none() && long.is_none() {
        return Err(CliError::failure(format!(
            "{coldkey} has no short, no borrow and no long on netuid {netuid}"
        ))
        .with_help("list a coldkey's positions with `rtao lending positions`"));
    }
    let (short_quote, borrow_quote, long_quote) = tokio::try_join!(
        quote(view, Side::Short, netuid, coldkey, short.is_some()),
        quote(view, Side::Borrow, netuid, coldkey, borrow.is_some()),
        quote(view, Side::Long, netuid, coldkey, long.is_some()),
    )?;
    let mut records = json!({"short": null, "borrow": null, "long": null});
    for ((side, position), quote) in Side::ALL.into_iter().zip([short, borrow, long]).zip([
        short_quote,
        borrow_quote,
        long_quote,
    ]) {
        if let (Some(mut position), Some(quote)) = (position, quote) {
            if ctx.output.options.json_mode {
                position["close"] = quote.raw;
                records[side.name()] = position;
            } else {
                let fields =
                    position_detail(side, &position, &quote, view.block().number, seconds)?;
                detail(
                    ctx,
                    &format!("{} on netuid {netuid}", side.name()),
                    fields,
                    None,
                )?;
            }
        }
    }
    if ctx.output.options.json_mode {
        ctx.output.value(&records).map_err(failure)?;
    }
    Ok(())
}
