// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/commands/subnet_emission.py @ d967d13588834f4f5aaa8ef4c8fc1a865d581462 (Apache-2.0); modified by rtao.
//! `rtao subnets emission`: view and change how a subnet splits its alpha emission.
//!
//! The vector is `[burn, recycle, owner, validator, miner]`. `show` prints the
//! vector, what root keeps, the allowed range of every slot and when the owner
//! may change it next. `set` writes owner / validator / miner (and optionally
//! burn / recycle) in one go; `set-value`, `increase` and `decrease` move one
//! slot and rescale the others to fill the rest. Every write is checked
//! against the chain's rules locally first, and a rejected change names the
//! rule and the allowed range, so nothing the chain would refuse is signed.
//!
//! Writes print the receipt at inclusion, as Python does, then wait up to
//! [`FINALITY_WAIT`](crate::commands::subnet_emission::FINALITY_WAIT) (or
//! the submission deadline) for the inclusion block to finalize, read the
//! subnet's stored vector back at that block and compare it, slot by slot
//! and in exact parts, with the vector the extrinsic applied: its
//! `SubnetEmissionWeightsSet` event, else the previewed vector. A difference
//! means another change landed in the same block and is an error.
//! When finality does not arrive in time, the read fails, or a saved multisig
//! approval has not executed yet, the read-back is skipped with the reason and
//! the receipt stands. Previews read nothing back.
//!
//! Exit codes: 0 success, including a skipped read-back; 1 the subnet does not
//! exist, the change is blocked right now (owner rate limit), the chain
//! rejected it or the vector read back at the finalized inclusion block
//! differs from the one the extrinsic applied; 2 invalid input or a vector the
//! chain's rules would reject.

use crate::{
    context::{AppContext, CommandReview, ExternalSignerFactory, SubmissionOptions},
    error::CliError,
    globals::{Tier, with_globals},
    output::{DiagnosticContext, KvSection, ReviewSection},
    prompt::PromptHistory,
};
use clap::{Arg, ArgAction, ArgMatches, Command};
use rtao_client::{BlockRef, Client, Inclusion};
use rtao_intents::SetSubnetEmissionWeights;
use rtao_primitives::{H256, NetUid, emission_weights as ew, pyfmt::fmt_grouped};
use rtao_reads::reads::subnets::{SubnetEmissionWeights, subnet_emission_weights};
use rtao_tx::ExtrinsicResult;
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};

const EXIT_CODES: &str = "Exit codes: 0 done, including a read-back skipped with its reason; 1 subnet missing, change blocked right now, rejected by the chain, or the vector read back at the finalized inclusion block differs from the one the extrinsic applied; 2 invalid input or a vector the chain's rules would reject.";
const NETUID_HELP: &str = "Numeric identifier of the subnet.";
const SLOT_HELP: &str = "Slot to change: burn, recycle, owner, validator, miner or gamma:N (the gamma share to subnet N). Other gamma shares are kept.";
const GAMMA_HELP: &str = "Gamma share to subnet N as N=SHARE (3=5%); 0 removes it. Repeatable. Gamma shares not named are kept.";
const SHARE_HELP: &str = "A percentage (41%), a 0..1 fraction (0.41), or raw u64 parts.";

fn show_hint(netuid: NetUid) -> String {
    format!(
        "`rtao subnets emission show --netuid {netuid}` prints the vector and every allowed range"
    )
}

/// Which slot each chain error is about; `None` for whole-vector rules.
fn error_slot(error: &str) -> Option<&'static str> {
    match error {
        "BurnRecycleEmissionAboveMaximum" => None,
        "BurnEmissionMustBeZero" => Some("burn"),
        "RecycleEmissionMustBeZero" => Some("recycle"),
        "OwnerEmissionAboveMaximum" | "LeasedSubnetOwnerCutBelowMinimum" => Some("owner"),
        "ValidatorEmissionAboveMaximum" | "ValidatorEmissionTooLowToPreserveRoot" => {
            Some("validator")
        }
        "MinerEmissionBelowMinimum" => Some("miner"),
        "InvalidValue"
        | "GammaEmissionTargetNotWhitelisted"
        | "GammaDisabled"
        | "GammaEmissionAboveMaximum"
        | "TooManyGammaShares"
        | "GammaEmissionNotSettableOnLeasedSubnet" => Some("gamma"),
        _ => None,
    }
}

fn netuid_arg() -> Arg {
    Arg::new("netuid")
        .long("netuid")
        .required(true)
        .value_parser(clap::value_parser!(u16))
        .help(NETUID_HELP)
}

fn text_arg(id: &'static str, help: String) -> Arg {
    Arg::new(id).long(id).required(true).help(help)
}

fn optional_share_arg(id: &'static str, help: String) -> Arg {
    Arg::new(id).long(id).default_value("0").help(help)
}

// py: sdk/python/bittensor/cli/commands/subnet_emission.py:34-46
/// The `subnets emission` command group.
pub fn command() -> Command {
    Command::new("emission")
        .about(
            "Subnet emission weights: how a subnet splits its alpha emission between burn, recycle, the owner, validators, miners and gamma shares to other subnets.",
        )
        .long_about(format!(
            "Subnet emission weights: how a subnet splits its alpha emission between burn, recycle, the owner, validators, miners and gamma shares to other subnets.\n\nOnly the subnet owner coldkey can change the vector, subject to the configured per-subnet rate limit (360 blocks by default). Root is paid its baseline share of emission off the top of the validator slot every block, whatever the subnet sets. On runtime 505 and later, burn, recycle and miner can each take any share within the total. Add --dry-run to any write to preview the before/after vector and what root and validators keep; --json for machine-readable output. A write prints its receipt at inclusion, then waits up to 3 minutes for that block to finalize, reads the stored vector back there and checks it equals the vector the extrinsic applied; if finality does not arrive in time or the read fails, the read-back is skipped with the reason. With --json the receipt and the {{\"readback\": ...}} result are two documents.\n\n{EXIT_CODES}\n\nGuide: {}/guides/subnets",
            rtao_catalog::py::DOCS_URL
        ))
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(with_globals(
            Command::new("show")
                .about("Show the emission split, what root keeps, the allowed ranges and the next change window.")
                .after_help("Example: rtao subnets emission show --netuid 4\n\nJSON fields: netuid, block, weights (u64 parts), shares (0..1), gamma_share (parts), gamma_shares{netuid: parts}, gamma_targets{netuid: gamma enabled}, global_tao_weight, root_share, baseline_root_share, validator_share_after_root, root_capped, root_tao, alpha_issuance (rao), min_validator (parts), created_via_lease, leased, limits{slot or gamma: min, max, min_parts, max_parts, why}, rate_limit{limit_blocks, last_change_block, next_allowed_block, blocks_until_allowed, owner_can_change_now}.")
                .arg(netuid_arg()),
            Tier::Read,
        ))
        .subcommand(with_globals(
            Command::new("set")
                .about("Set all five slots in one go; gamma shares not named are kept.")
                .long_about("Set all five slots in one go; gamma shares not named are kept.\n\nOn runtime 505 and later, burn, recycle and miner can each take any share within the total. Root stakers always keep their baseline share: it is paid off the top of the validator slot every block, so the validator share must stay above it (a share at or below the baseline is rejected) and alpha validators share what is left.")
                .after_help(format!("Example: rtao subnets emission set --netuid 4 --owner 18% --validator 20% --miner 62% --dry-run\nExample with burn: rtao subnets emission set --netuid 4 --burn 5% --owner 10% --validator 40% --miner 45%\nExample with gamma: rtao subnets emission set --netuid 4 --owner 18% --validator 31% --miner 46% --gamma 3=5%\n\n{EXIT_CODES}"))
                .arg(netuid_arg())
                .arg(text_arg("owner", format!("Owner share. {SHARE_HELP}")))
                .arg(text_arg("validator", format!("Validator share. {SHARE_HELP}")))
                .arg(text_arg("miner", format!("Miner share. {SHARE_HELP}")))
                .arg(optional_share_arg("burn", format!("Burn share (default 0). {SHARE_HELP}")))
                .arg(optional_share_arg("recycle", format!("Recycle share (default 0). {SHARE_HELP}")))
                .arg(Arg::new("gamma").long("gamma").action(ArgAction::Append).help(GAMMA_HELP))
                .arg(Arg::new("no-gamma").long("no-gamma").action(ArgAction::SetTrue).help("Remove every gamma share not named with --gamma.")),
            Tier::Tx,
        ))
        .subcommand(with_globals(
            Command::new("set-value")
                .about("Set one slot; the other slots are rescaled to fill the rest.")
                .long_about("Set one slot; the other slots are rescaled to fill the rest.\n\nThe untouched slots keep their ratio: lowering owner from 18% to 10% hands the 8% to the other non-zero slots in their current proportions.")
                .after_help(format!("Example: rtao subnets emission set-value --netuid 4 --slot validator --value 20% --dry-run\nExample with gamma: rtao subnets emission set-value --netuid 4 --slot gamma:3 --value 5%\n\n{EXIT_CODES}"))
                .arg(netuid_arg())
                .arg(text_arg("slot", SLOT_HELP.into()))
                .arg(text_arg("value", format!("New share for the slot. {SHARE_HELP}"))),
            Tier::Tx,
        ))
        .subcommand(with_globals(
            Command::new("increase")
                .about("Raise one slot by an amount; the other slots are rescaled to fill the rest.")
                .after_help(format!("Example: rtao subnets emission increase --netuid 4 --slot miner --by 5%\n\n{EXIT_CODES}"))
                .arg(netuid_arg())
                .arg(text_arg("slot", SLOT_HELP.into()))
                .arg(text_arg("by", format!("Amount to add to the slot. {SHARE_HELP}"))),
            Tier::Tx,
        ))
        .subcommand(with_globals(
            Command::new("decrease")
                .about("Lower one slot by an amount; the other slots are rescaled to fill the rest.")
                .after_help(format!("Example: rtao subnets emission decrease --netuid 4 --slot validator --by 10%\n\n{EXIT_CODES}"))
                .arg(netuid_arg())
                .arg(text_arg("slot", SLOT_HELP.into()))
                .arg(text_arg("by", format!("Amount to take from the slot. {SHARE_HELP}"))),
            Tier::Tx,
        ))
}

/// Command-owned identifiers to reserve from leaf-global overrides.
pub fn reserved(matches: &ArgMatches) -> Result<Vec<&'static str>, CliError> {
    match matches.subcommand_name() {
        Some("show") => Ok(vec!["netuid"]),
        Some("set") => Ok(vec![
            "netuid",
            "owner",
            "validator",
            "miner",
            "burn",
            "recycle",
            "gamma",
            "no-gamma",
        ]),
        Some("set-value") => Ok(vec!["netuid", "slot", "value"]),
        Some("increase" | "decrease") => Ok(vec!["netuid", "slot", "by"]),
        _ => Err(CliError::input("missing subnets emission command")),
    }
}

/// One parsed `subnets emission` invocation; shares are read after the vector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Print the vector, root's shares, the allowed ranges and the window.
    Show {
        /// Subnet to inspect.
        netuid: NetUid,
    },
    /// Write the full split; burn and recycle default to `0`.
    Set {
        /// Subnet to configure.
        netuid: NetUid,
        /// Burn share text.
        burn: String,
        /// Recycle share text.
        recycle: String,
        /// Owner share text.
        owner: String,
        /// Validator share text.
        validator: String,
        /// Miner share text.
        miner: String,
        /// Repeatable target=share gamma edits.
        gamma: Vec<String>,
        /// Remove every existing gamma share not named by `gamma`.
        no_gamma: bool,
    },
    /// Set one slot and rescale the others.
    SetValue {
        /// Subnet to configure.
        netuid: NetUid,
        /// Slot name or uid.
        slot: String,
        /// New share text.
        value: String,
    },
    /// Move one slot by an amount and rescale the others.
    Adjust {
        /// Subnet to configure.
        netuid: NetUid,
        /// Slot name or uid.
        slot: String,
        /// Amount text.
        by: String,
        /// Whether the amount is added rather than taken.
        increase: bool,
    },
}

impl Request {
    /// Parse one leaf; share and slot text are validated after the chain read,
    /// in Python's order.
    pub fn from_matches(matches: &ArgMatches) -> Result<Self, CliError> {
        let (name, leaf) = matches
            .subcommand()
            .ok_or_else(|| CliError::input("missing subnets emission command"))?;
        let netuid = NetUid(
            *leaf
                .get_one::<u16>("netuid")
                .ok_or_else(|| CliError::input("missing --netuid"))?,
        );
        let text = |id: &str| {
            leaf.get_one::<String>(id)
                .cloned()
                .ok_or_else(|| CliError::input(format!("missing --{id}")))
        };
        Ok(match name {
            "show" => Self::Show { netuid },
            "set" => Self::Set {
                netuid,
                burn: text("burn")?,
                recycle: text("recycle")?,
                owner: text("owner")?,
                validator: text("validator")?,
                miner: text("miner")?,
                gamma: leaf
                    .get_many::<String>("gamma")
                    .map(|values| values.cloned().collect())
                    .unwrap_or_default(),
                no_gamma: leaf.get_flag("no-gamma"),
            },
            "set-value" => Self::SetValue {
                netuid,
                slot: text("slot")?,
                value: text("value")?,
            },
            "increase" | "decrease" => Self::Adjust {
                netuid,
                slot: text("slot")?,
                by: text("by")?,
                increase: name == "increase",
            },
            _ => {
                return Err(CliError::input(format!(
                    "unknown subnets emission command {name:?}"
                )));
            }
        })
    }

    /// Whether this invocation signs a transaction.
    pub fn is_write(&self) -> bool {
        !matches!(self, Self::Show { .. })
    }
}

/// Print a diagnostic with Python's note and help, then exit with `code`.
fn report(
    ctx: &AppContext,
    code: u8,
    text: &str,
    note: Option<&str>,
    help: Option<&str>,
) -> CliError {
    if let Err(error) = ctx.output.error(
        text,
        DiagnosticContext {
            note,
            help,
            see: None,
        },
    ) {
        return CliError::failure(error.to_string());
    }
    // The diagnostic is already rendered; only the status remains.
    CliError {
        code,
        ..CliError::failure(String::new())
    }
}

// py: sdk/python/bittensor/cli/commands/subnet_emission.py:69-77
async fn fetch(
    ctx: &AppContext,
    client: &Client,
    netuid: NetUid,
    at: BlockRef,
) -> Result<SubnetEmissionWeights, CliError> {
    let view = client.at(at).await.map_err(CliError::from)?;
    subnet_emission_weights(&view, netuid)
        .await
        .map_err(CliError::from)?
        .ok_or_else(|| {
            report(
                ctx,
                1,
                &format!("subnet {netuid} does not exist or has no emission vector"),
                None,
                Some("the root subnet (netuid 0) has no alpha emission to divide"),
            )
        })
}

// py: sdk/python/bittensor/cli/commands/subnet_emission.py:80-99
/// The stable machine-readable shape of `show`.
pub fn record(info: &SubnetEmissionWeights) -> Value {
    json!({
        "netuid": info.netuid,
        "block": info.block,
        "weights": info.weights,
        "shares": info.shares,
        "gamma_share": info.gamma_share,
        "gamma_shares": info.gamma_shares,
        "gamma_targets": info.gamma_targets.as_ref().map_or_else(|| json!({}), |targets| json!(targets)),
        "global_tao_weight": info.global_tao_weight,
        "root_share": info.root_share,
        "baseline_root_share": info.baseline_root_share,
        "validator_share_after_root": info.validator_share_after_root,
        "root_capped": info.root_capped,
        "root_tao": info.root_tao,
        "alpha_issuance": info.alpha_issuance,
        "min_validator": info.min_validator,
        "created_via_lease": info.created_via_lease,
        "leased": info.leased,
        "limits": info.rules().limits(),
        "rate_limit": info.rate_limit(),
    })
}

fn pct4(value: f64) -> String {
    format!("{:.4}%", value * 100.0)
}

// Python's `f"{x:,.0f}"`: round the binary value half to even, then group.
fn grouped_whole(value: f64) -> String {
    let text = format!("{value:.0}");
    match text.strip_prefix('-') {
        Some(digits) => format!("-{}", group_digits(digits)),
        None => group_digits(&text),
    }
}

fn group_digits(digits: &str) -> String {
    digits
        .parse::<u128>()
        .map_or_else(|_| digits.to_owned(), fmt_grouped)
}

// py: sdk/python/bittensor/cli/commands/subnet_emission.py:102-104
fn hours(blocks: u64) -> String {
    let hours = blocks as f64 * ew::BLOCK_SECONDS as f64 / 3600.0;
    if hours >= 48.0 {
        format!("{:.1} d", hours / 24.0)
    } else {
        format!("{hours:.1} h")
    }
}

// py: sdk/python/bittensor/cli/commands/subnet_emission.py:107-116
fn next_change(rate: &ew::RateLimitStatus) -> (String, String) {
    if rate.limit_blocks == 0 {
        return ("now".into(), "the rate limit is disabled".into());
    }
    if rate.owner_can_change_now {
        let why = if rate.last_change_block == 0 {
            "first change"
        } else {
            "the rate limit has passed"
        };
        return (
            "now".into(),
            format!(
                "{why}; owners may change once per {} blocks",
                fmt_grouped(u128::from(rate.limit_blocks))
            ),
        );
    }
    (
        format!("block {}", fmt_grouped(u128::from(rate.next_allowed_block))),
        format!(
            "in {} blocks (~{}); last changed at block {}; root is exempt",
            fmt_grouped(u128::from(rate.blocks_until_allowed)),
            hours(rate.blocks_until_allowed),
            fmt_grouped(u128::from(rate.last_change_block))
        ),
    )
}

fn ranges(rules: &ew::Rules) -> Vec<(&'static str, String, String)> {
    rules.table()
}

fn range(rules: &ew::Rules, slot: &str) -> Option<(String, String)> {
    ranges(rules)
        .into_iter()
        .find(|(name, _, _)| *name == slot)
        .map(|(_, rule, why)| (rule, why))
}

// py: sdk/python/bittensor/cli/commands/subnet_emission.py:124-129
fn parse_share(ctx: &AppContext, raw: &str, flag: &str) -> Result<u64, CliError> {
    ew::parse_share(raw).map_err(|error| {
        report(
            ctx,
            2,
            &format!("invalid value for `{flag}`: {error}"),
            None,
            None,
        )
    })
}

// py: sdk/python/bittensor/cli/commands/subnet_emission.py:132-137
#[derive(Clone, Copy)]
enum Slot {
    Vector(usize),
    Gamma(u16),
}

fn target_uid(text: &str) -> Option<u16> {
    if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) {
        text.parse().ok()
    } else {
        None
    }
}

fn parse_slot(ctx: &AppContext, raw: &str) -> Result<Slot, CliError> {
    let (kind, target) = raw.split_once(':').unwrap_or((raw, ""));
    if kind.eq_ignore_ascii_case("gamma") {
        return target_uid(target).map(Slot::Gamma).ok_or_else(|| {
            report(
                ctx,
                2,
                &format!("invalid value for `--slot`: {raw:?}"),
                None,
                Some(SLOT_HELP),
            )
        });
    }
    ew::slot_index(raw)
        .map(Slot::Vector)
        .map_err(|error| report(ctx, 2, &error.to_string(), None, Some(SLOT_HELP)))
}

fn slot_share(info: &SubnetEmissionWeights, slot: Slot) -> (String, u64) {
    match slot {
        Slot::Vector(index) => (ew::SLOT_NAMES[index].into(), info.weights[index]),
        Slot::Gamma(target) => (
            format!("gamma:{target}"),
            info.gamma_shares.get(&target).copied().unwrap_or(0),
        ),
    }
}

fn parse_gamma(ctx: &AppContext, raw: &[String]) -> Result<BTreeMap<u16, u64>, CliError> {
    let mut shares = BTreeMap::new();
    for item in raw {
        let Some((target, share)) = item.split_once('=') else {
            return Err(report(
                ctx,
                2,
                &format!("invalid value for `--gamma`: {item:?}"),
                None,
                Some(GAMMA_HELP),
            ));
        };
        let target = target_uid(target).ok_or_else(|| {
            report(
                ctx,
                2,
                &format!("invalid value for `--gamma`: {item:?}"),
                None,
                Some(GAMMA_HELP),
            )
        })?;
        if shares.contains_key(&target) {
            return Err(report(
                ctx,
                2,
                &format!("`--gamma` names subnet {target} more than once"),
                None,
                None,
            ));
        }
        shares.insert(target, parse_share(ctx, share, "--gamma")?);
    }
    Ok(shares)
}

fn gamma_total(shares: &BTreeMap<u16, u64>) -> Result<u64, CliError> {
    u64::try_from(
        shares
            .values()
            .map(|share| u128::from(*share))
            .sum::<u128>(),
    )
    .map_err(|_| CliError::input("gamma shares exceed 100%"))
}

// py: sdk/python/bittensor/cli/commands/subnet_emission.py:140-169
fn reject(
    ctx: &AppContext,
    info: &SubnetEmissionWeights,
    proposed: &ew::Weights,
    gamma_after: &BTreeMap<u16, u64>,
) -> Result<(), CliError> {
    let mut rules = info.rules();
    rules.gamma_share = gamma_total(gamma_after)?;
    let mut violations = ew::validate(proposed, &rules);
    violations.extend(ew::validate_gamma(info.netuid.0, gamma_after, &rules));
    if violations.is_empty() {
        return Ok(());
    }
    let mut allowed: Vec<(&'static str, String, String)> = Vec::new();
    for violation in &violations {
        if let Some(slot) = error_slot(violation.error)
            && !allowed.iter().any(|(known, _, _)| *known == slot)
            && let Some((rule, why)) = range(&rules, slot)
        {
            allowed.push((slot, rule, why));
        } else if violation.error == "BurnRecycleEmissionAboveMaximum"
            && !allowed.iter().any(|(known, _, _)| *known == "burn+recycle")
            && let Some((rule, why)) = range(&rules, "burn+recycle")
        {
            allowed.push(("burn+recycle", rule, why));
        }
    }
    let text = if let [violation] = violations.as_slice() {
        format!("the chain would reject this change: {violation}")
    } else {
        format!(
            "the chain would reject this change:\n{}",
            violations
                .iter()
                .map(|violation| format!("  - {violation}"))
                .collect::<Vec<_>>()
                .join("\n")
        )
    };
    let note = (!allowed.is_empty()).then(|| {
        format!(
            "allowed on subnet {} right now: {}",
            info.netuid,
            allowed
                .iter()
                .map(|(slot, rule, why)| format!("{slot} {rule} ({why})"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    });
    Err(report(
        ctx,
        2,
        &text,
        note.as_deref(),
        Some(&show_hint(info.netuid)),
    ))
}

// py: sdk/python/bittensor/cli/commands/subnet_emission.py:172-214
/// Review-card rows: each moving slot, what root keeps, what validators are left.
pub fn card(
    info: &SubnetEmissionWeights,
    preview: &ew::Preview,
    gamma_after: &BTreeMap<u16, u64>,
) -> Vec<(String, Value)> {
    let (before, after) = (&preview.before.weights, &preview.after.weights);
    let mut rows = Vec::new();
    for slot in ew::ADJUSTABLE_SLOTS {
        if after[slot] == before[slot] && after[slot] == 0 {
            continue;
        }
        let mut value = ew::format_share(after[slot], 2);
        if after[slot] != before[slot] {
            value = format!("{} -> {value}", ew::format_share(before[slot], 2));
        }
        rows.push((ew::SLOT_NAMES[slot].to_owned(), json!(value)));
    }
    for target in info
        .gamma_shares
        .keys()
        .chain(gamma_after.keys())
        .copied()
        .collect::<std::collections::BTreeSet<_>>()
    {
        let old = info.gamma_shares.get(&target).copied().unwrap_or(0);
        let new = gamma_after.get(&target).copied().unwrap_or(0);
        let mut value = ew::format_share(new, 2);
        if old != new {
            value = format!("{} -> {value}", ew::format_share(old, 2));
        }
        rows.push((format!("gamma:{target}"), json!(value)));
    }
    if info
        .gamma_shares
        .keys()
        .any(|target| !gamma_after.contains_key(target))
    {
        rows.push((
            "removed gamma shares".into(),
            json!("their unconverted alpha goes to the miners"),
        ));
    }
    let root = &preview.root;
    rows.push((
        "root share of emission".into(),
        json!(format!(
            "{} -> {} (baseline {}, paid off the top)",
            pct4(root.share_before),
            root.share_after.map_or_else(|| "rejected".into(), pct4),
            pct4(root.baseline_share)
        )),
    ));
    rows.push((
        "validators after root".into(),
        json!(format!(
            "{} -> {}",
            pct4(root.validators_before),
            root.validators_after.map_or_else(
                || "rejected".into(),
                |after| format!(
                    "{}{}",
                    pct4(after),
                    if root.capped_after {
                        " (capped: root takes the whole slot)"
                    } else {
                        ""
                    }
                )
            )
        )),
    ));
    let rate = info.rate_limit();
    rows.push((
        "next owner change after this".into(),
        json!(format!(
            "about block {} ({} blocks after the one that includes this call)",
            fmt_grouped(u128::from(info.block) + u128::from(rate.limit_blocks)),
            fmt_grouped(u128::from(rate.limit_blocks))
        )),
    ));
    rows
}

// py: sdk/python/bittensor/cli/commands/subnet_emission.py:217-240
#[allow(clippy::too_many_arguments)]
async fn submit(
    ctx: &mut AppContext,
    client: &Client,
    info: &SubnetEmissionWeights,
    proposed: &ew::Weights,
    slots: &[usize],
    renormalize: bool,
    gamma: &BTreeMap<u16, u64>,
    options: SubmissionOptions<'_>,
    external: Option<&dyn ExternalSignerFactory>,
    history: &mut PromptHistory,
) -> Result<Option<ExtrinsicResult>, CliError> {
    let gamma_after = ew::merge_gamma(&info.gamma_shares, gamma);
    reject(ctx, info, proposed, &gamma_after)?;
    // Apply generated defaults for fields this slot-only command does not edit.
    let intent: SetSubnetEmissionWeights = serde_json::from_value(json!({
        "netuid": info.netuid,
        "slots": slots,
        "values": slots.iter().map(|slot| proposed[*slot]).collect::<Vec<_>>(),
        "renormalize": renormalize,
        "gamma": gamma,
    }))
    .map_err(|error| CliError::failure(error.to_string()))?;
    rtao_tx::Intent::validate(&intent).map_err(|error| CliError::input(error.to_string()))?;
    let preview = ew::preview(&info.weights, proposed, &info.root_inputs());
    let review = CommandReview::new(
        &intent,
        rtao_tx::Intent::summary(&intent),
        vec![ReviewSection {
            title: "Emission weights".into(),
            rows: card(info, &preview, &gamma_after),
        }],
    );
    // The receipt is rendered at inclusion, as in Python; the read-back then
    // waits, bounded, for that block to finalize.
    let finality_wait = options.deadline.unwrap_or(FINALITY_WAIT);
    let receipt = ctx
        .submit_with_options(
            client,
            &intent,
            SubmissionOptions {
                review: Some(&review),
                ..options
            },
            external,
            history,
        )
        .await?;
    match receipt {
        // A preview or a declined confirmation submitted nothing.
        None => Ok(None),
        Some(receipt) => {
            read_back(
                ctx,
                client,
                info.netuid,
                proposed,
                &gamma_after,
                receipt,
                finality_wait,
            )
            .await
        }
    }
}

/// How long a write waits for its inclusion block to finalize before it skips
/// the read-back; an explicit submission deadline replaces it.
pub const FINALITY_WAIT: Duration = Duration::from_secs(180);
const FINALITY_POLL: Duration = Duration::from_secs(2);

/// Whether a saved multisig approval left the change unexecuted: the vector
/// only moves once the final approval executes it.
///
/// `entry` is the wallet's multisig book entry. `as_multi_threshold_1`
/// dispatches immediately and emits no MultisigExecuted, as in proxy kill.
fn saved_unexecuted(entry: Option<&Value>, executed: bool) -> bool {
    entry.is_some_and(|entry| entry.get("threshold").and_then(Value::as_u64) != Some(1))
        && !executed
}

/// The block to read a write back at and whether it is already finalized,
/// or why there is none.
fn readback_block(
    saved_unexecuted: bool,
    receipt: &ExtrinsicResult,
) -> Result<(H256, bool), &'static str> {
    if saved_unexecuted {
        return Err(
            "the multisig approval is saved but has not executed the change; the vector changes only when the final approval executes it",
        );
    }
    if !receipt.success {
        return Err("the extrinsic did not succeed");
    }
    match (receipt.inclusion, receipt.block_hash) {
        (Inclusion::Finalized, Some(block)) => Ok((block, true)),
        (Inclusion::InBlock, Some(block)) => Ok((block, false)),
        _ => Err("the receipt has no inclusion block to read at"),
    }
}

/// The full vector the extrinsic applied, from its `SubnetEmissionWeightsSet`
/// event; the chain stores exactly this post-merge vector.
fn applied_weights(receipt: &ExtrinsicResult, netuid: NetUid) -> Option<ew::Weights> {
    receipt
        .events
        .iter()
        .rev()
        .filter(|event| event.matches("SubtensorModule", "SubnetEmissionWeightsSet"))
        .find_map(|event| {
            let attributes = rtao_core::DynValue::new(event.attributes.clone()).to_json();
            if attributes.get("netuid")?.as_u64()? != u64::from(netuid.0) {
                return None;
            }
            let weights: Vec<u64> =
                serde_json::from_value(attributes.get("weights")?.clone()).ok()?;
            weights.try_into().ok()
        })
}

/// Wait until the endpoint that reported `block` finalizes its height, and
/// say whether `block` is the block finalized there.
async fn finalizes(client: &Client, block: H256) -> Result<bool, rtao_client::ClientError> {
    let chain = client.receipt_client().await?;
    let number = chain.at(BlockRef::Hash(block)).await?.block().number;
    loop {
        if chain.at(BlockRef::Finalized).await?.block().number >= number {
            return Ok(chain.at(BlockRef::Number(number)).await?.block().hash == block);
        }
        tokio::time::sleep(FINALITY_POLL).await;
    }
}

/// The vector stored at the inclusion block once it is final, or why it was
/// not read. Every failure here leaves the receipt authoritative.
async fn stored_at(
    client: &Client,
    netuid: NetUid,
    block: H256,
    finalized: bool,
    finality_wait: Duration,
) -> Result<SubnetEmissionWeights, String> {
    if !finalized {
        match tokio::time::timeout(finality_wait, finalizes(client, block)).await {
            Err(_) => {
                return Err(format!(
                    "the inclusion block was not finalized within {finality_wait:?}; the change is included but not verified"
                ));
            }
            Ok(Err(error)) => {
                return Err(format!(
                    "the finality of the inclusion block could not be checked: {error}"
                ));
            }
            Ok(Ok(false)) => {
                return Err(
                    "the inclusion block is not on the finalized chain; the change may not have landed".into(),
                );
            }
            Ok(Ok(true)) => {}
        }
    }
    // The submission endpoint serves the block when the read endpoint lags.
    let snapshot = client
        .at_receipt(block)
        .await
        .map_err(|error| format!("the inclusion block could not be read: {error}"))?;
    subnet_emission_weights(&snapshot, netuid)
        .await
        .map_err(|error| format!("the vector could not be read at the inclusion block: {error}"))?
        .ok_or_else(|| "the subnet has no emission vector at the inclusion block".into())
}

/// The machine shape of a read-back: the stored vector beside the one the
/// extrinsic applied (its event), or the previewed one when there is no event.
pub fn readback_record(
    previewed: &ew::Weights,
    applied: Option<&ew::Weights>,
    submitted_gamma: &BTreeMap<u16, u64>,
    stored: &SubnetEmissionWeights,
    block_hash: H256,
) -> Value {
    let submitted = applied.unwrap_or(previewed);
    let mut differs: Vec<String> = (0..ew::SLOT_NAMES.len())
        .filter(|slot| submitted[*slot] != stored.weights[*slot])
        .map(|slot| ew::SLOT_NAMES[slot].to_owned())
        .collect();
    for target in submitted_gamma
        .keys()
        .chain(stored.gamma_shares.keys())
        .copied()
        .collect::<std::collections::BTreeSet<_>>()
    {
        if submitted_gamma.get(&target) != stored.gamma_shares.get(&target) {
            differs.push(format!("gamma:{target}"));
        }
    }
    json!({
        "status": if differs.is_empty() { "match" } else { "mismatch" },
        "matches": differs.is_empty(),
        "netuid": stored.netuid,
        "block": stored.block,
        "block_hash": format!("0x{}", hex::encode(block_hash.0)),
        "submitted": submitted,
        "submitted_from": if applied.is_some() { "event" } else { "preview" },
        "previewed": previewed,
        "base_changed": applied.is_some_and(|applied| applied != previewed),
        "stored": stored.weights,
        "stored_shares": stored.shares,
        "submitted_gamma": submitted_gamma,
        "stored_gamma": stored.gamma_shares,
        "differs": differs,
    })
}

/// `burn 5.0000% / recycle 0.0000% / owner ... / miner ...` in slot order.
fn slot_shares(weights: &ew::Weights) -> String {
    ew::SLOT_NAMES
        .iter()
        .zip(weights)
        .map(|(name, parts)| format!("{name} {}", ew::format_share(*parts, 4)))
        .collect::<Vec<_>>()
        .join(" / ")
}

/// Print a skipped read-back with its reason; the receipt stands.
fn skipped(ctx: &AppContext, netuid: NetUid, reason: &str) -> Result<(), CliError> {
    ctx.output
        .kv_sections(
            Some(&format!(
                "subnet {netuid} emission weights read-back skipped"
            )),
            &[KvSection {
                header: None,
                rows: vec![("reason".into(), reason.into(), None)],
            }],
            &json!({"readback": {"status": "skipped", "matches": null, "reason": reason}}),
            Some(&show_hint(netuid)),
        )
        .map_err(|error| CliError::failure(error.to_string()))
}

/// Read the vector back at the finalized inclusion block and compare it with
/// what the extrinsic applied. Only a mismatch is an error, and it keeps the
/// receipt; a read-back that cannot run is skipped with the reason.
async fn read_back(
    ctx: &AppContext,
    client: &Client,
    netuid: NetUid,
    previewed: &ew::Weights,
    gamma_after: &BTreeMap<u16, u64>,
    receipt: ExtrinsicResult,
    finality_wait: Duration,
) -> Result<Option<ExtrinsicResult>, CliError> {
    let keep = |mut error: CliError| {
        // An empty message was already rendered; only add the receipt then.
        if !error.message.is_empty() {
            error = crate::context::known_receipt_error(error, &receipt);
        }
        error.submitted_receipt = Some(Box::new(receipt.clone()));
        error
    };
    let unexecuted = saved_unexecuted(
        ctx.books.multisig(&ctx.globals.wallet_name),
        crate::call::multisig_executed(&receipt),
    );
    let read = match readback_block(unexecuted, &receipt) {
        Ok((block, finalized)) => stored_at(client, netuid, block, finalized, finality_wait)
            .await
            .map(|stored| (block, stored)),
        Err(reason) => Err(reason.to_owned()),
    };
    let (block, stored) = match read {
        Ok(read) => read,
        Err(reason) => {
            skipped(ctx, netuid, &reason).map_err(keep)?;
            return Ok(Some(receipt));
        }
    };
    let applied = applied_weights(&receipt, netuid);
    let submitted = applied.unwrap_or(*previewed);
    let record = readback_record(previewed, applied.as_ref(), gamma_after, &stored, block);
    let matches = record["matches"] == json!(true);
    let gamma_mismatch = stored.gamma_shares != *gamma_after;
    let mut vector = Vec::new();
    for slot in ew::ADJUSTABLE_SLOTS {
        let parts = stored.weights[slot];
        let mut note = format!("{parts} parts");
        if parts != submitted[slot] {
            note.push_str(&format!("; submitted {} parts", submitted[slot]));
        }
        vector.push((
            ew::SLOT_NAMES[slot].to_owned(),
            ew::format_share(parts, 4),
            Some(note),
        ));
    }
    for target in gamma_after
        .keys()
        .chain(stored.gamma_shares.keys())
        .copied()
        .collect::<std::collections::BTreeSet<_>>()
    {
        let stored_share = stored.gamma_shares.get(&target).copied().unwrap_or(0);
        let submitted_share = gamma_after.get(&target).copied().unwrap_or(0);
        let mut note = format!("{stored_share} parts");
        if stored_share != submitted_share {
            note.push_str(&format!("; submitted {submitted_share} parts"));
        }
        vector.push((
            format!("gamma:{target}"),
            ew::format_share(stored_share, 4),
            Some(note),
        ));
    }
    let result = if matches {
        "matches the submitted vector exactly"
    } else if gamma_mismatch {
        "differs from the submitted emission split"
    } else {
        "differs from the submitted vector"
    };
    let mut rows = vec![
        ("result".into(), result.into(), None),
        (
            "block".into(),
            stored.block.to_string(),
            Some(format!("0x{}", hex::encode(block.0))),
        ),
    ];
    match applied {
        Some(applied) if applied != *previewed => rows.push((
            "base".into(),
            "changed before submission".into(),
            Some(format!(
                "the change was rebuilt on a newer vector: {} instead of the previewed {}",
                slot_shares(&applied),
                slot_shares(previewed),
            )),
        )),
        Some(_) => {}
        None => rows.push((
            "compared with".into(),
            "the previewed vector".into(),
            Some("the receipt has no SubnetEmissionWeightsSet event".into()),
        )),
    }
    ctx.output
        .kv_sections(
            Some(&format!(
                "subnet {netuid} emission weights read back at finalized block {}",
                fmt_grouped(u128::from(stored.block))
            )),
            &[
                KvSection {
                    header: Some("Stored".into()),
                    rows: vector,
                },
                KvSection {
                    header: Some("Read-back".into()),
                    rows,
                },
            ],
            &json!({ "readback": record }),
            None,
        )
        .map_err(|error| keep(CliError::failure(error.to_string())))?;
    if matches {
        return Ok(Some(receipt));
    }
    let differs = record["differs"]
        .as_array()
        .map(|slots| {
            slots
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    Err(keep(report(
        ctx,
        1,
        &format!(
            "the emission {} stored on subnet {netuid} at finalized block {} differs from the one submitted ({differs})",
            if gamma_mismatch { "split" } else { "vector" },
            fmt_grouped(u128::from(stored.block))
        ),
        Some(if applied.is_some() {
            "another change to this subnet's emission weights landed in the same block after this one"
        } else {
            "another change landed in the same block, or the vector moved before submission; the receipt has no SubnetEmissionWeightsSet event to tell them apart"
        }),
        Some(&format!(
            "the change was finalized; inspect the vector with `rtao subnets emission show --netuid {netuid}` before submitting again"
        )),
    )))
}

// py: sdk/python/bittensor/cli/commands/subnet_emission.py:243-251
type Renormalized = (ew::Weights, Vec<usize>, BTreeMap<u16, u64>);

fn renormalized(
    ctx: &AppContext,
    info: &SubnetEmissionWeights,
    slot: Slot,
    parts: u64,
) -> Result<Renormalized, CliError> {
    let fixed = match slot {
        Slot::Vector(index) => vec![(index, parts)],
        Slot::Gamma(_) => Vec::new(),
    };
    let gamma = match slot {
        Slot::Vector(_) => BTreeMap::new(),
        Slot::Gamma(target) => BTreeMap::from([(target, parts)]),
    };
    let after = ew::merge_gamma(&info.gamma_shares, &gamma);
    let total = gamma_total(&after)?;
    let weights = ew::renormalize_with_gamma(&info.weights, &fixed, total).map_err(|error| {
        report(
            ctx,
            2,
            &error.to_string(),
            None,
            Some(&show_hint(info.netuid)),
        )
    })?;
    Ok((
        weights,
        fixed.iter().map(|(slot, _)| *slot).collect(),
        gamma,
    ))
}

// py: sdk/python/bittensor/cli/commands/subnet_emission.py:254-328
fn show(ctx: &AppContext, info: &SubnetEmissionWeights) -> Result<(), CliError> {
    let netuid = info.netuid;
    let mut vector = Vec::new();
    for slot in ew::ADJUSTABLE_SLOTS {
        vector.push((
            ew::SLOT_NAMES[slot].to_owned(),
            ew::format_share(info.weights[slot], 2),
            Some(format!("{} parts", info.weights[slot])),
        ));
    }
    for (&target, &share) in &info.gamma_shares {
        let note = match info
            .gamma_targets
            .as_ref()
            .and_then(|targets| targets.get(&target))
        {
            Some(true) => format!("{share} parts"),
            Some(false) => format!(
                "{share} parts; subnet {target} has gamma disabled, so every change must remove it (--gamma {target}=0)"
            ),
            None if info.gamma_targets.is_some() => format!(
                "{share} parts; subnet {target} is not whitelisted for gamma emission, so every change must remove it (--gamma {target}=0)"
            ),
            None => format!("{share} parts; gamma target state unavailable at this runtime"),
        };
        vector.push((
            format!("gamma:{target}"),
            ew::format_share(share, 2),
            Some(note),
        ));
    }
    let (next_value, next_note) = next_change(&info.rate_limit());
    let root = vec![
        (
            "root share of emission".to_owned(),
            pct4(info.root_share),
            Some(if info.root_capped {
                "the baseline, capped at the validator slot: root takes the whole slot".to_owned()
            } else {
                "what root TAO stakers earn from this subnet now, paid off the top of the validator slot".to_owned()
            }),
        ),
        (
            "root baseline share".to_owned(),
            pct4(info.baseline_root_share),
            Some(format!(
                "with the default validator share and the global TaoWeight ({:.2}%); recomputed every block, so it moves with root stake and alpha issuance, not with this vector",
                info.global_tao_weight * 100.0
            )),
        ),
        (
            "validators after root".to_owned(),
            pct4(info.validator_share_after_root),
            Some(if info.root_capped {
                "nothing: raise the validator share above the baseline to pay validators".to_owned()
            } else {
                "what alpha validators share once root is paid".to_owned()
            }),
        ),
        (
            "validator floor".to_owned(),
            format!("> {}", pct4(info.baseline_root_share)),
            Some("a change must leave the validator share above the baseline".to_owned()),
        ),
        (
            "root tao".to_owned(),
            format!("{} TAO", grouped_whole(info.root_tao as f64 / 1e9)),
            None,
        ),
        (
            "alpha issuance".to_owned(),
            format!("{} alpha", grouped_whole(info.alpha_issuance as f64 / 1e9)),
            None,
        ),
        ("next owner change".to_owned(), next_value, Some(next_note)),
        (
            "created via lease".to_owned(),
            if info.created_via_lease { "yes" } else { "no" }.to_owned(),
            None,
        ),
    ];
    let table = ranges(&info.rules());
    let mut allowed: Vec<(String, String, Option<String>)> = ew::SLOT_NAMES
        .into_iter()
        .chain(["burn+recycle", "gamma", "sum"])
        .filter_map(|name| {
            table
                .iter()
                .find(|(known, _, _)| *known == name)
                .map(|(name, rule, why)| ((*name).to_owned(), rule.clone(), Some(why.clone())))
        })
        .collect();
    let targets = info
        .gamma_targets
        .as_ref()
        .map(|targets| {
            targets
                .iter()
                .filter(|(target, _)| **target != netuid.0)
                .map(|(target, enabled)| {
                    if *enabled {
                        target.to_string()
                    } else {
                        format!("{target} (gamma disabled)")
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    allowed.push((
        "gamma targets".into(),
        if info.leased {
            "none: this subnet is leased".into()
        } else if targets.is_empty() {
            "none".into()
        } else {
            targets
        },
        Some("the subnets root whitelisted for gamma emission".into()),
    ));
    ctx.output
        .kv_sections(
            Some(&format!("subnet {netuid} emission weights")),
            &[
                KvSection {
                    header: Some("Vector".into()),
                    rows: vector,
                },
                KvSection {
                    header: Some("Root".into()),
                    rows: root,
                },
                KvSection {
                    header: Some("Allowed".into()),
                    rows: allowed,
                },
            ],
            &record(info),
            Some(&format!(
                "change one slot with `rtao subnets emission set-value --netuid {netuid} --slot owner --value 10%` (the other slots rescale to fill the rest); add --dry-run to preview"
            )),
        )
        .map_err(|error| CliError::failure(error.to_string()))
}

/// Read the vector, then show it or check and submit a change.
pub async fn execute(
    ctx: &mut AppContext,
    client: &Client,
    request: &Request,
    options: SubmissionOptions<'_>,
    external: Option<&dyn ExternalSignerFactory>,
    history: &mut PromptHistory,
) -> Result<Option<ExtrinsicResult>, CliError> {
    match request {
        Request::Show { netuid } => {
            let info = fetch(ctx, client, *netuid, BlockRef::Best).await?;
            show(ctx, &info)?;
            Ok(None)
        }
        // py: sdk/python/bittensor/cli/commands/subnet_emission.py:331-379
        Request::Set {
            netuid,
            burn,
            recycle,
            owner,
            validator,
            miner,
            gamma,
            no_gamma,
        } => {
            let info = fetch(ctx, client, *netuid, BlockRef::Best).await?;
            let burn = parse_share(ctx, burn, "--burn")?;
            let recycle = parse_share(ctx, recycle, "--recycle")?;
            let owner = parse_share(ctx, owner, "--owner")?;
            let validator = parse_share(ctx, validator, "--validator")?;
            let miner = parse_share(ctx, miner, "--miner")?;
            let mut gamma_changes = if *no_gamma {
                info.gamma_shares
                    .keys()
                    .map(|target| (*target, 0))
                    .collect::<BTreeMap<_, _>>()
            } else {
                BTreeMap::new()
            };
            gamma_changes.extend(parse_gamma(ctx, gamma)?);
            let gamma_after = ew::merge_gamma(&info.gamma_shares, &gamma_changes);
            let gamma_share = gamma_total(&gamma_after)?;
            let proposed =
                ew::absorb_rounding(&[burn, recycle, owner, validator, miner], gamma_share)
                    .map_err(|error| report(ctx, 2, &error.to_string(), None, None))?;
            let total = proposed
                .iter()
                .map(|share| u128::from(*share))
                .sum::<u128>()
                + u128::from(gamma_share);
            if total != u128::from(ew::ONE) {
                let mut help =
                    "give all shares, or use set-value to move one slot and rescale the rest"
                        .to_owned();
                if info
                    .gamma_shares
                    .keys()
                    .any(|target| !gamma_changes.contains_key(target))
                {
                    help.push_str("; gamma shares not named are kept (--no-gamma removes them)");
                }
                return Err(report(
                    ctx,
                    2,
                    &format!(
                        "burn + recycle + owner + validator + miner{} must add up to 100%, not {}",
                        ew::and_gamma(gamma_share),
                        ew::format_share(total, 4)
                    ),
                    None,
                    Some(&help),
                ));
            }
            let slots: Vec<usize> = (0..ew::SLOT_NAMES.len()).collect();
            submit(
                ctx,
                client,
                &info,
                &proposed,
                &slots,
                false,
                &gamma_changes,
                options,
                external,
                history,
            )
            .await
        }
        // py: sdk/python/bittensor/cli/commands/subnet_emission.py:382-406
        Request::SetValue {
            netuid,
            slot,
            value,
        } => {
            let info = fetch(ctx, client, *netuid, BlockRef::Best).await?;
            let slot = parse_slot(ctx, slot)?;
            let parts = parse_share(ctx, value, "--value")?;
            let (proposed, slots, gamma) = renormalized(ctx, &info, slot, parts)?;
            submit(
                ctx, client, &info, &proposed, &slots, true, &gamma, options, external, history,
            )
            .await
        }
        // py: sdk/python/bittensor/cli/commands/subnet_emission.py:409-451
        Request::Adjust {
            netuid,
            slot,
            by,
            increase,
        } => {
            let info = fetch(ctx, client, *netuid, BlockRef::Best).await?;
            let slot = parse_slot(ctx, slot)?;
            let delta = parse_share(ctx, by, "--by")?;
            let (name, current) = slot_share(&info, slot);
            let parts = if *increase {
                current.saturating_add(delta)
            } else if delta > current {
                return Err(report(
                    ctx,
                    2,
                    &format!(
                        "{} is only {}; cannot take {} from it",
                        name,
                        ew::format_share(current, 2),
                        ew::format_share(delta, 2)
                    ),
                    None,
                    Some(&show_hint(info.netuid)),
                ));
            } else {
                current - delta
            };
            let (proposed, slots, gamma) = renormalized(ctx, &info, slot, parts)?;
            submit(
                ctx, client, &info, &proposed, &slots, true, &gamma, options, external, history,
            )
            .await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;

    fn receipt(success: bool, inclusion: Inclusion, block_hash: Option<H256>) -> ExtrinsicResult {
        ExtrinsicResult {
            success,
            message: String::new(),
            extrinsic_hash: None,
            block_hash,
            extrinsic_id: None,
            explorer_url: None,
            fee: None,
            events: Vec::new(),
            error: None,
            data: Map::new(),
            output: (),
            inclusion,
            fate_unknown: None,
        }
    }

    #[test]
    fn read_back_needs_an_included_executed_receipt() {
        let block = H256([7; 32]);
        assert_eq!(
            readback_block(false, &receipt(true, Inclusion::Finalized, Some(block))),
            Ok((block, true))
        );
        // An in-block receipt is read back once its block finalizes.
        assert_eq!(
            readback_block(false, &receipt(true, Inclusion::InBlock, Some(block))),
            Ok((block, false))
        );
        // A saved approval that did not execute changes nothing yet.
        assert!(
            readback_block(true, &receipt(true, Inclusion::Finalized, Some(block)))
                .is_err_and(|reason| reason.contains("multisig approval is saved"))
        );
        for unincluded in [
            receipt(true, Inclusion::PoolAccepted, None),
            receipt(true, Inclusion::Unobserved, None),
            receipt(true, Inclusion::Finalized, None),
            receipt(true, Inclusion::InBlock, None),
        ] {
            assert_eq!(
                readback_block(false, &unincluded),
                Err("the receipt has no inclusion block to read at")
            );
        }
        assert_eq!(
            readback_block(false, &receipt(false, Inclusion::Finalized, Some(block))),
            Err("the extrinsic did not succeed")
        );
    }

    #[test]
    fn only_a_saved_multisig_of_threshold_two_or_more_can_leave_the_change_unexecuted() {
        let one = json!({"name": "team", "threshold": 1, "signatories": []});
        let two = json!({"name": "team", "threshold": 2, "signatories": []});
        // Not a saved multisig: the receipt is the change.
        assert!(!saved_unexecuted(None, false));
        // as_multi_threshold_1 dispatched the call without MultisigExecuted.
        assert!(!saved_unexecuted(Some(&one), false));
        assert!(!saved_unexecuted(Some(&one), true));
        // A threshold >= 2 approval executes only with MultisigExecuted.
        assert!(saved_unexecuted(Some(&two), false));
        assert!(!saved_unexecuted(Some(&two), true));
        let block = H256([7; 32]);
        assert_eq!(
            readback_block(
                saved_unexecuted(Some(&one), false),
                &receipt(true, Inclusion::InBlock, Some(block))
            ),
            Ok((block, false))
        );
        assert!(
            readback_block(
                saved_unexecuted(Some(&two), false),
                &receipt(true, Inclusion::InBlock, Some(block))
            )
            .is_err()
        );
    }
}
