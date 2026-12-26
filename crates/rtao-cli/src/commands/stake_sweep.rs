// Derived from RaoFoundation/subtensor sdk/python/bittensor/cli/stake_sweep.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
//! Explicit bulk exits with pinned eligibility reads and one direct transaction per coldkey.

use super::{failure, generated::TxRequest, picker};
use crate::{
    books::{AccountLookup, FsAccountLookup},
    commands::{schema, wallet},
    context::{AppContext, CommandReview, PlanCheck, SubmissionHooks, SubmissionOptions},
    error::CliError,
    output::{DiagnosticContext, TableSpec, terminal_text},
};
use clap::{Arg, ArgAction, ArgMatches, Command};
use futures::{StreamExt, TryStreamExt};
use rtao_client::{Client, Snapshot, View, ViewExt};
use rtao_core::value_ext::ValueExt;
use rtao_primitives::{AccountId, CryptoType, DynBalance, NetUid, pyfmt::fmt_grouped};
use rtao_reads::{
    SubnetLifecycleState,
    reads::{m6_staking, owner},
};
use rtao_runtime::storage::subtensor_module as st;
use rtao_signer::{BoxFuture, DynKeySource, KeyView, Signer, SignerError, SignerRole};
use rtao_tx::{ExtrinsicResult, Plan};
use serde_json::{Map, Value, json};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

const DEFAULT_MIN_RAO: u64 = 50_000_000;
const SMALL_MIN_RAO: u64 = 100_000;

pub(super) fn command(verb: Command) -> Command {
    verb.mut_arg("__all_amount", |arg| arg.help("Exit the full position. Combine with --all-positions or --all-wallets for a bulk exit."))
        .arg(Arg::new("all_positions").long("all-positions").action(ArgAction::SetTrue)
            .help("With --all and -w NAME, exit eligible positions of that wallet across all subnets and hotkeys."))
        .arg(Arg::new("all_wallets").long("all-wallets").action(ArgAction::SetTrue)
            .help("With --all, exit eligible positions in every local wallet on disk. Each signing wallet submits one atomic transaction."))
        .arg(Arg::new("exclude").long("exclude").action(ArgAction::Append).value_name("WALLETS")
            .help("With --all-wallets, keep these wallets' stake. Accepts comma-separated or repeated names."))
        .arg(Arg::new("include_small").long("include-small").action(ArgAction::SetTrue)
            .help("Include positions below 0.05 TAO at spot, down to 0.0001 TAO."))
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Disposition {
    Sweep,
    Excluded,
    WatchOnly,
}

struct WalletScope {
    name: String,
    account: AccountId,
    disposition: Disposition,
}

/// Validated bulk options and the exact public account of every wallet in scope.
pub struct Request {
    wallets: Vec<WalletScope>,
    all_wallets: bool,
    minimum: u64,
    child_args: Map<String, Value>,
    period: Option<u32>,
}

impl Request {
    pub(super) fn from_matches(
        ctx: &AppContext,
        leaf: &ArgMatches,
    ) -> Result<Option<Self>, CliError> {
        let all_positions = leaf.get_flag("all_positions");
        let all_wallets = leaf.get_flag("all_wallets");
        let raw_exclusions = leaf.get_many::<String>("exclude");
        let include_small = leaf.get_flag("include_small");
        if !all_positions && !all_wallets {
            if raw_exclusions.is_some() || include_small {
                return Err(CliError::input(
                    "--exclude and --include-small require an explicit bulk scope",
                ));
            }
            return Ok(None);
        }
        if !leaf.get_flag("__all_amount") {
            return Err(CliError::input("a bulk scope requires --all"));
        }
        if all_positions && all_wallets {
            return Err(CliError::input(
                "--all-positions and --all-wallets are mutually exclusive",
            ));
        }
        // Global resolution ignores empty leaf overrides. A blank -w must
        // never fall back to BT_WALLET or disappear from an all-wallet exit.
        if leaf
            .get_one::<String>("wallet")
            .is_some_and(|name| name.trim().is_empty())
            || (ctx.globals.wallet_given && ctx.globals.wallet_name.trim().is_empty())
        {
            return Err(CliError::input(
                "a bulk sweep requires a non-empty wallet name when -w or BT_WALLET is set",
            ));
        }
        if (all_positions && !ctx.globals.wallet_given)
            || (all_wallets && ctx.globals.wallet_flag_given)
        {
            return Err(CliError::input(
                "choose --all-positions with a named wallet or --all-wallets without -w",
            ));
        }
        if !all_wallets && raw_exclusions.is_some() {
            return Err(CliError::input("--exclude applies only to --all-wallets"));
        }
        let mut excluded = BTreeSet::new();
        for name in raw_exclusions
            .into_iter()
            .flatten()
            .flat_map(|value| value.split(',').map(str::trim))
        {
            if name.is_empty() {
                return Err(CliError::input("--exclude requires non-empty wallet names"));
            }
            excluded.insert(name);
        }
        if ctx
            .globals
            .proxy_for
            .as_deref()
            .is_some_and(|proxy| proxy != "self")
            || ctx.globals.force_proxy_type.is_some()
            || !ctx.globals.signatories.is_empty()
            || ctx.globals.uses_external_signer()
        {
            return Err(CliError::input(
                "a bulk sweep requires each local wallet's own coldkey",
            ));
        }
        let spec = rtao_catalog::INTENTS
            .iter()
            .find(|spec| spec.name == "remove_stake")
            .ok_or_else(|| failure("remove-stake intent unavailable"))?;
        let mut child_args = schema::values(leaf, &schema::intent_fields(spec)?)?;
        if child_args
            .get("hotkey_ss58")
            .is_some_and(|value| !value.is_null())
            || child_args
                .get("netuid")
                .is_some_and(|value| !value.is_null())
        {
            return Err(CliError::input(
                "bulk scopes cannot select --hotkey or --netuid",
            ));
        }
        if child_args.get("amount_alpha").is_some_and(|value| {
            !value.is_null()
                && value.as_str().is_none_or(|amount| {
                    let amount = amount.trim();
                    !amount.is_empty() && !amount.eq_ignore_ascii_case("all")
                })
        }) {
            return Err(CliError::input("pass --amount-alpha or --all, not both"));
        }
        child_args.insert("amount_alpha".into(), json!("all"));
        let period = leaf.get_one::<u32>("__period").copied();
        // Validate the full set of options, including root claims, before
        // reading any wallet. Real positions supply their own hotkey and subnet.
        TxRequest {
            op: "remove_stake",
            args: Self::child(&child_args, AccountId([0; 32]), NetUid::ROOT),
            period,
        }
        .intent()?;
        let wallets = wallet_scope(ctx, all_wallets, &excluded)?;
        if ctx.globals.json
            && wallets
                .iter()
                .filter(|wallet| wallet.disposition == Disposition::Sweep)
                .count()
                > 1
        {
            return Err(CliError::input("--json supports one wallet per sweep")
                .with_help("use --all-positions -w NAME"));
        }
        if !ctx.globals.assume_yes
            && !ctx.globals.dry_run
            && (ctx.globals.json
                || !ctx
                    .terminal
                    .lock()
                    .map_err(|_| failure("terminal lock poisoned"))?
                    .stdin_is_tty())
        {
            return Err(failure("refusing to submit without confirmation")
                .with_help("pass --dry-run or --yes in non-interactive sessions"));
        }
        Ok(Some(Self {
            wallets,
            all_wallets,
            minimum: if include_small {
                SMALL_MIN_RAO
            } else {
                DEFAULT_MIN_RAO
            },
            child_args,
            period,
        }))
    }

    fn child(
        options: &Map<String, Value>,
        hotkey: AccountId,
        netuid: NetUid,
    ) -> Map<String, Value> {
        let mut args = options.clone();
        args.insert("hotkey_ss58".into(), json!(hotkey));
        args.insert("netuid".into(), json!(netuid));
        if netuid != NetUid::ROOT {
            args.remove("claim");
        }
        args
    }

    fn transaction(&self, positions: &[Position]) -> Result<TxRequest, CliError> {
        if let [position] = positions {
            return Ok(TxRequest {
                op: "remove_stake",
                args: Self::child(&self.child_args, position.hotkey, position.netuid),
                period: self.period,
            });
        }
        let intents = positions
            .iter()
            .map(|position| {
                let mut args = Self::child(&self.child_args, position.hotkey, position.netuid);
                args.insert("op".into(), json!("remove_stake"));
                args
            })
            .collect::<Vec<_>>();
        Ok(TxRequest {
            op: "batch",
            args: Map::from_iter([("intents".into(), json!(intents))]),
            period: self.period,
        })
    }

    fn claim(&self) -> bool {
        self.child_args
            .get("claim")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }
}

fn check_wallet_name(ctx: &AppContext, name: &str, all_wallets: bool) -> Result<(), CliError> {
    if ctx.books.multisig(name).is_none() {
        return Ok(());
    }
    let error = CliError::input(format!(
        "wallet {name:?} has the same name as a saved multisig"
    ));
    Err(if all_wallets {
        error.with_help("rename the wallet or multisig, or omit the wallet with --exclude")
    } else {
        error.with_help("rename the wallet or multisig before a bulk exit")
    })
}

fn wallet_scope(
    ctx: &AppContext,
    all_wallets: bool,
    excluded: &BTreeSet<&str>,
) -> Result<Vec<WalletScope>, CliError> {
    let lookup = FsAccountLookup::new(&ctx.globals.wallet_path).map_err(failure)?;
    let wallet = |name: &str| -> Result<_, CliError> {
        let account = lookup
            .coldkey(name)
            .map_err(|error| CliError::input(error.to_string()))?
            .parse::<AccountId>()
            .map_err(failure)?;
        let reference =
            rtao_wallet::WalletRef::new(name, "default", lookup.root()).map_err(failure)?;
        Ok((name.to_owned(), account, reference.coldkey_path().is_file()))
    };
    let mut holders = BTreeMap::new();
    let mut excluded_accounts = BTreeSet::new();
    for name in excluded {
        excluded_accounts.insert(wallet(name)?.1);
    }
    if all_wallets {
        let mut names: Vec<_> = lookup
            .candidates()
            .into_iter()
            .filter(|candidate| candidate.source == "wallet")
            .map(|candidate| candidate.name)
            .collect();
        names.sort_by(|left, right| wallet::natural_cmp(left, right));
        for name in names {
            let (name, account, signable) = wallet(&name)?;
            let entry = holders
                .entry(account)
                .or_insert_with(|| (name.clone(), signable));
            if signable && !entry.1 {
                *entry = (name, true);
            }
        }
    } else {
        let (name, account, signable) = wallet(&ctx.globals.wallet_name)?;
        if !signable && !ctx.globals.dry_run {
            return Err(
                CliError::input(format!("wallet {name:?} has no local coldkey"))
                    .with_help("use --dry-run to preview a watch-only wallet"),
            );
        }
        holders.insert(account, (name, signable));
    }
    if holders.is_empty() {
        return Err(failure("no local wallets with public coldkeys found"));
    }
    let mut scope = Vec::with_capacity(holders.len());
    for (account, (name, signable)) in holders {
        let disposition = if excluded_accounts.contains(&account) {
            Disposition::Excluded
        } else if signable || ctx.globals.dry_run {
            check_wallet_name(ctx, &name, all_wallets)?;
            Disposition::Sweep
        } else {
            Disposition::WatchOnly
        };
        scope.push(WalletScope {
            name,
            account,
            disposition,
        });
    }
    scope.sort_by(|left, right| wallet::natural_cmp(&left.name, &right.name));
    Ok(scope)
}

struct Position {
    hotkey: AccountId,
    netuid: NetUid,
    stake: DynBalance,
    value: DynBalance,
    dissolving: bool,
}

#[derive(Default)]
struct WalletPlan {
    exits: Vec<Position>,
    small: usize,
    locked: BTreeMap<(NetUid, &'static str), usize>,
    held: usize,
    has_partial_balance: bool,
}

async fn wallet_plan(
    view: &Snapshot,
    scope: &WalletScope,
    valuation: &owner::StakeValuation,
    request: &Request,
) -> Result<WalletPlan, CliError> {
    let mut plan = WalletPlan::default();
    for position in valuation
        .positions
        .iter()
        .filter(|position| position.stake.rao != 0)
    {
        if scope.disposition != Disposition::Sweep {
            plan.held += 1;
            continue;
        }
        if position.coldkey != scope.account {
            return Err(failure(
                "stake position does not belong to its queried coldkey",
            ));
        }
        let value = valuation
            .spot_value(&position.stake)
            .map_err(CliError::from)?;
        if value.rao < request.minimum {
            plan.small += 1;
            continue;
        }
        plan.exits.push(Position {
            hotkey: position.hotkey,
            netuid: position.netuid,
            stake: position.stake.clone(),
            value,
            dissolving: position.subnet_state == Some(SubnetLifecycleState::Dissolving),
        });
    }
    if plan.exits.is_empty() {
        return Ok(plan);
    }
    plan.exits
        .sort_by_key(|p| (Reverse(p.value.rao), p.netuid, p.hotkey));
    let mut seen = BTreeSet::new();
    if plan
        .exits
        .iter()
        .any(|p| !seen.insert((p.netuid, p.hotkey)))
    {
        return Err(failure("stake valuation contains duplicate positions"));
    }
    let netuids = plan.exits.iter().map(|p| p.netuid).collect::<BTreeSet<_>>();
    let availability = m6_staking::stake_availability_for_coldkey(
        view,
        scope.account,
        netuids.iter().copied().collect(),
    )
    .await
    .map_err(CliError::from)?;
    let mut free: BTreeMap<_, _> = availability
        .into_iter()
        .map(|row| {
            let total = row.total.rao;
            let available = row.available.rao;
            (row.netuid, (available.min(total), available < total))
        })
        .collect();
    let interval = if netuids.contains(&NetUid::ROOT) {
        view.storage(&st::ROOT_STAKE_UNLOCK_INTERVAL, ()).await?
    } else {
        0
    };
    let enabled: BTreeMap<_, _> =
        futures::stream::iter(netuids.into_iter().filter(|netuid| *netuid != NetUid::ROOT))
            .map(|netuid| async move {
                Ok::<_, rtao_client::ClientError>((
                    netuid,
                    view.storage(&st::SUBTOKEN_ENABLED, (netuid,)).await?,
                ))
            })
            .buffer_unordered(8)
            .try_collect()
            .await?;
    let mut shortfalls = BTreeSet::new();
    let candidates = std::mem::take(&mut plan.exits);
    for position in candidates {
        let (remaining, limited) = free.entry(position.netuid).or_default();
        let reason = if position.dissolving {
            Some("subnet is dissolving")
        } else if enabled.get(&position.netuid) == Some(&false) {
            Some("subtoken is disabled")
        } else if position.stake.rao > *remaining {
            if *remaining > 0 && position.netuid != NetUid::ROOT {
                shortfalls.insert(position.netuid);
            }
            Some("the reported available balance cannot cover a full exit")
        } else if position.netuid == NetUid::ROOT && interval > 0 && request.claim() {
            Some("--claim would renew the root unlock hold")
        } else if position.netuid == NetUid::ROOT
            && interval > 0
            && view.block().number.saturating_sub(
                view.storage(
                    &st::LAST_COLDKEY_HOTKEY_STAKE_BLOCK,
                    (scope.account, position.hotkey),
                )
                .await?
                .unwrap_or_default(),
            ) < interval
        {
            Some("root unlock hold is still active")
        } else if *limited
            && view
                .storage(
                    &st::MINER_COLLATERAL,
                    (position.netuid, position.hotkey, scope.account),
                )
                .await?
                .is_some_and(|bond| bond.locked.0 != 0)
        {
            Some("the hotkey has locked miner collateral")
        } else {
            None
        };
        if let Some(reason) = reason {
            *plan.locked.entry((position.netuid, reason)).or_default() += 1;
            continue;
        }
        *remaining -= position.stake.rao;
        plan.exits.push(position);
    }
    // A smaller position can consume the rest of a subnet's allowance.
    plan.has_partial_balance = shortfalls.iter().any(|netuid| free[netuid].0 > 0);
    Ok(plan)
}

// Keep all nine digits of each amount, including stakes above 2^53 rao.
fn review_amount(rao: u64) -> String {
    let whole = fmt_grouped(u128::from(rao / 1_000_000_000));
    format!("{whole}.{:09}", rao % 1_000_000_000)
}

fn review_total(spot: u128) -> String {
    // Round once, after summing the spot estimates, with ties to even.
    let units = spot / 100_000;
    let remainder = spot % 100_000;
    let rounded = units + u128::from(remainder > 50_000 || (remainder == 50_000 && units % 2 == 1));
    format!("{}.{:04}", fmt_grouped(rounded / 10_000), rounded % 10_000)
}

fn render_plan(ctx: &AppContext, request: &Request, plans: &[WalletPlan]) -> Result<(), CliError> {
    for (scope, plan) in request.wallets.iter().zip(plans) {
        if plan.held > 0 {
            let kind = if scope.disposition == Disposition::Excluded {
                "excluded"
            } else {
                "watch-only"
            };
            ctx.output
                .message(&format!(
                    "Leaving {} positions in {kind} wallet {:?}.",
                    plan.held, scope.name
                ))
                .map_err(failure)?;
        }
        if plan.small > 0 {
            let noun = if plan.small == 1 {
                "position"
            } else {
                "positions"
            };
            let hint = if request.minimum == SMALL_MIN_RAO {
                "The fee may exceed the value of each position."
            } else {
                "Use --include-small to lower the threshold to 0.0001 TAO."
            };
            ctx.output
                .message(&format!(
                    "Leaving {} {noun} worth under {} TAO in {:?}. {hint}",
                    plan.small,
                    DynBalance::from_rao(request.minimum, NetUid::ROOT).amount(),
                    scope.name
                ))
                .map_err(failure)?;
        }
        for ((netuid, reason), count) in &plan.locked {
            let noun = if *count == 1 { "position" } else { "positions" };
            ctx.output
                .message(&format!(
                    "Leaving {count} {noun} in {:?} on subnet {netuid} because {reason}.",
                    scope.name
                ))
                .map_err(failure)?;
        }
    }
    if ctx.globals.json {
        return Ok(());
    }
    if plans.iter().any(|plan| plan.has_partial_balance) {
        ctx.output
            .message(concat!(
                "For a partial exit, check the available stake first. ",
                "Use rtao stake remove --proxy-for self -w WALLET --hotkey H --netuid N --amount-alpha A."
            ))
            .map_err(failure)?;
    }
    let names = picker::local_names(ctx)?;
    let mut rows = Vec::new();
    let mut spot = 0u128;
    let mut wallets = 0;
    for (scope, plan) in request.wallets.iter().zip(plans) {
        wallets += usize::from(!plan.exits.is_empty());
        for position in &plan.exits {
            let hotkey = names.get(&position.hotkey).cloned().unwrap_or_else(|| {
                format!(
                    "{}…",
                    position
                        .hotkey
                        .to_string()
                        .chars()
                        .take(8)
                        .collect::<String>()
                )
            });
            rows.push(vec![
                json!(scope.name),
                json!(ctx.output.subnet_text(position.netuid, false)),
                json!(hotkey),
                json!(review_amount(position.stake.rao)),
                json!(review_amount(position.value.rao)),
                json!(ctx.output.unit(position.netuid)),
            ]);
            spot += u128::from(position.value.rao);
        }
        let mut by_subnet = BTreeMap::new();
        for position in plan
            .exits
            .iter()
            .filter(|position| position.netuid != NetUid::ROOT)
        {
            *by_subnet.entry(position.netuid).or_insert(0) += 1;
        }
        for (netuid, count) in by_subnet.into_iter().filter(|(_, count)| *count > 1) {
            let protection = request
                .child_args
                .get("slippage_protection")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let tolerance = request
                .child_args
                .get("rate_tolerance")
                .and_then(Value::as_f64)
                .unwrap_or(0.05);
            let effect = if protection {
                format!(
                    "the whole batch fails if their combined price impact exceeds {:.2}%",
                    100.0 * tolerance
                )
            } else {
                "each exit moves the price for the next, with no price limit".to_owned()
            };
            ctx.output
                .message(&format!(
                    "{count} exits for {:?} share the same pool on subnet {netuid}. {effect}.",
                    scope.name
                ))
                .map_err(failure)?;
        }
    }
    if rows.is_empty() {
        return Ok(());
    }
    let mut spec = TableSpec::new(
        if request.all_wallets {
            "stake remove --all --all-wallets"
        } else {
            "stake remove --all --all-positions"
        },
        ["wallet", "netuid", "hotkey", "stake (α)", "value (τ)", ""]
            .map(str::to_owned)
            .to_vec(),
        rows,
    );
    spec.right_align.extend([3, 4]);
    let count = spec.rows.len();
    let position_word = if count == 1 { "position" } else { "positions" };
    let wallet_word = if wallets == 1 { "wallet" } else { "wallets" };
    spec.footer = Some(format!(
        "{count} {position_word} in {wallets} {wallet_word} · τ{} at spot before slippage and fees · minimum {} TAO",
        review_total(spot),
        DynBalance::from_rao(request.minimum, NetUid::ROOT).amount(),
    ));
    ctx.output
        .columns_with_isolated_unit(&spec)
        .map_err(failure)?;
    if request.all_wallets {
        let omitted = request
            .wallets
            .iter()
            .filter(|wallet| wallet.disposition != Disposition::Sweep)
            .map(|wallet| format!("{:?}", wallet.name))
            .collect::<Vec<_>>();
        let mut scope = format!(
            "WARNING: ALL WALLETS. This sweep covers {wallets} wallets with eligible positions."
        );
        if !omitted.is_empty() {
            scope.push_str(&format!(" Leaving out {}.", omitted.join(", ")));
        }
        ctx.output.alert(&scope).map_err(failure)?;
    }
    ctx.output
        .alert("WARNING: ALL SUBNETS. This sweep covers eligible positions on every subnet.")
        .map_err(failure)
}

const UNSENT: u8 = 0;
const UNCERTAIN: u8 = 1;
const DONE: u8 = 2;

struct SweepHooks<'a> {
    client: &'a Client,
    keys: &'a BoundColdkey,
    name: &'a str,
    count: usize,
    period: Option<u32>,
}

impl SubmissionHooks for SweepHooks<'_> {
    fn review_plan<'a>(
        &'a self,
        plan: &'a Plan,
    ) -> BoxFuture<'a, Result<Option<PlanCheck>, CliError>> {
        Box::pin(async move {
            if plan.signer_address != self.keys.expected || plan.signer != SignerRole::Coldkey {
                return Err(failure(
                    "planned signer differs from the selected wallet's coldkey",
                ));
            }
            if self.count < 2 {
                return Ok(None);
            }
            Ok(match self.weight_excess(plan).await {
                Ok(Some(excess)) => Some(PlanCheck::Violation(format!(
                    "wallet {:?} has {} positions whose combined weight exceeds the per-extrinsic limit ({excess}). Exit one position at a time with rtao stake remove --proxy-for self -w WALLET --hotkey H --netuid N --all.",
                    self.name, self.count
                ))),
                Ok(None) => None,
                Err(error) => Some(PlanCheck::Warning(format!(
                    "could not verify per-extrinsic weight limit: {error}"
                ))),
            })
        })
    }

    fn before_submit(&self) -> BoxFuture<'_, Result<(), CliError>> {
        Box::pin(async { Ok(()) })
    }

    fn on_result<'a>(
        &'a self,
        receipt: &'a ExtrinsicResult,
    ) -> BoxFuture<'a, Result<(), CliError>> {
        Box::pin(async move {
            self.keys.outcome.store(
                if receipt.success { DONE } else { UNCERTAIN },
                Ordering::Relaxed,
            );
            Ok(())
        })
    }
}

impl SweepHooks<'_> {
    async fn weight_excess(&self, plan: &Plan) -> Result<Option<String>, CliError> {
        use rtao_client::{Mortality, Period, ProbeSigner, ShieldPeriod};
        let weights = self
            .client
            .constant(&rtao_runtime::constants::system::BLOCK_WEIGHTS)
            .await?;
        let Some(max) = weights
            .as_core()
            .field("per_class")
            .and_then(|row| row.field("normal"))
            .and_then(|row| row.field("max_extrinsic"))
        else {
            return Ok(None);
        };
        let descriptor = self.keys.authority_descriptor(SignerRole::Coldkey);
        let scheme = match descriptor.as_deref() {
            Some(descriptor) => ProbeSigner::Authority {
                kind: rtao_primitives::AuthorityType::from_descriptor(descriptor)
                    .ok_or_else(|| failure("invalid coldkey descriptor"))?,
                descriptor,
            },
            None => ProbeSigner::Classical(CryptoType::Sr25519),
        };
        let call = plan.call().clone();
        let quote = if plan.shielded {
            let period = if self.period == Some(4) {
                ShieldPeriod::P4
            } else {
                ShieldPeriod::P8
            };
            self.client
                .estimate_shielded_inner_weight_as(call, self.keys.expected, scheme, period)
                .await?
        } else {
            let period = self.period.or(rtao_tx::ExecuteOptions::default().period);
            let mortality = period.map_or(Mortality::Immortal, |period| {
                Mortality::Mortal(Period::new(u64::from(period)))
            });
            self.client
                .estimate_weight_with_mortality(call, self.keys.expected, scheme, mortality)
                .await?
        };
        let exceeded = ["ref_time", "proof_size"]
            .into_iter()
            .filter_map(|field| {
                let limit = max.field(field)?.as_u128()?;
                let weight = quote.weight.field(field)?.as_u128()?;
                (weight > limit).then(|| format!("{field} {weight} > {limit}"))
            })
            .collect::<Vec<_>>();
        Ok((!exceeded.is_empty()).then(|| exceeded.join(", ")))
    }
}

// Use the same lazy wallet source for review and signing, with an identity
// check both before planning and after the private key is unlocked.
struct BoundColdkey {
    inner: Arc<dyn DynKeySource>,
    expected: AccountId,
    outcome: Arc<AtomicU8>,
}

impl KeyView for BoundColdkey {
    fn coldkey_address(&self) -> Result<AccountId, SignerError> {
        let account = self.inner.coldkey_address()?;
        if account != self.expected {
            return Err(SignerError::KeyView(
                "wallet coldkey changed since stake discovery".into(),
            ));
        }
        Ok(account)
    }

    fn hotkey_address(&self) -> Result<AccountId, SignerError> {
        self.inner.hotkey_address()
    }

    fn hotkey_public_key(&self) -> Result<[u8; 32], SignerError> {
        self.inner.hotkey_public_key()
    }

    fn hotkey_descriptor(&self) -> Option<Vec<u8>> {
        self.inner.hotkey_descriptor()
    }

    fn local_descriptor(&self, account: &AccountId) -> Option<Vec<u8>> {
        self.inner.local_descriptor(account)
    }

    fn authority_descriptor(&self, role: SignerRole) -> Option<Vec<u8>> {
        self.inner.authority_descriptor(role)
    }
}

impl DynKeySource for BoundColdkey {
    fn signer_for<'a>(
        &'a self,
        role: SignerRole,
    ) -> BoxFuture<'a, Result<Arc<dyn Signer>, SignerError>> {
        Box::pin(async move {
            if role != SignerRole::Coldkey {
                return Err(SignerError::KeyUnavailable(role));
            }
            let signer = self.inner.signer_for(role).await?;
            if signer.account() != self.expected {
                return Err(SignerError::KeyView(
                    "unlocked coldkey differs from the reviewed wallet".into(),
                ));
            }
            // A separately approved root claim can reuse this key. Its failure
            // must never obscure a confirmed exit.
            let _ = self.outcome.compare_exchange(
                UNSENT,
                UNCERTAIN,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
            Ok(signer)
        })
    }
}

pub(super) async fn execute(
    ctx: &AppContext,
    client: &Client,
    request: &Request,
    options: SubmissionOptions<'_>,
) -> Result<(), CliError> {
    let view = client.pin().await?;
    let accounts = request
        .wallets
        .iter()
        .map(|wallet| wallet.account)
        .collect();
    let valuations = owner::stake_value_for_coldkeys(&view, accounts)
        .await
        .map_err(CliError::from)?;
    let mut plans = Vec::with_capacity(request.wallets.len());
    for wallet in &request.wallets {
        let valuation = valuations
            .get(&wallet.account)
            .ok_or_else(|| failure("missing wallet valuation"))?;
        plans.push(wallet_plan(&view, wallet, valuation, request).await?);
    }
    if plans.iter().all(|plan| plan.exits.is_empty()) {
        let minimum = DynBalance::from_rao(request.minimum, NetUid::ROOT).amount();
        if ctx.globals.json {
            return ctx
                .output
                .value(&json!({"unstaked_positions":0,"minimum_value_tao":minimum,
                "locked_positions":plans.iter().flat_map(|plan| plan.locked.values()).sum::<usize>()}))
                .map_err(failure);
        }
        render_plan(ctx, request, &plans)?;
        return ctx
            .output
            .message(&format!(
                "No eligible positions worth {minimum} TAO or more."
            ))
            .map_err(failure);
    }
    render_plan(ctx, request, &plans)?;
    let mut failures = Vec::new();
    let mut unresolved = Vec::new();
    let mut pending = request
        .wallets
        .iter()
        .zip(plans)
        .filter(|(_, plan)| !plan.exits.is_empty());
    while let Some((wallet, plan)) = pending.next() {
        let mut direct = ctx.clone();
        direct.globals.wallet_name.clone_from(&wallet.name);
        direct.globals.wallet_given = true;
        direct.globals.proxy_for = Some("self".into());
        let outcome = Arc::new(AtomicU8::new(UNSENT));
        let result = Box::pin(submit_wallet(
            &direct,
            client,
            request,
            wallet,
            &plan.exits,
            options,
            outcome.clone(),
        ))
        .await;
        let Err(error) = result else {
            ctx.output
                .message(&format!(
                    "{} {:?}.",
                    if ctx.globals.dry_run {
                        "Previewed"
                    } else {
                        "Unstaked"
                    },
                    wallet.name
                ))
                .map_err(failure)?;
            continue;
        };
        if ctx.globals.json {
            return Err(error);
        }
        if error.code == 130 {
            // Cancellation suppresses the outer diagnostic. Report what is
            // known here, preserving exit 130 even if the terminal closed.
            if !ctx.globals.dry_run {
                let state = outcome.load(Ordering::Relaxed);
                if state == DONE {
                    let _ = ctx.output.alert(&format!("Unstaked {:?}.", wallet.name));
                } else if state == UNCERTAIN {
                    unresolved.push(wallet.name.as_str());
                }
                for name in unresolved {
                    let _ = ctx.output.alert(&format!(
                        "Check transaction outcomes for {name:?} before retrying."
                    ));
                }
                let unsent = (state == UNSENT).then_some(wallet);
                for untouched in unsent.into_iter().chain(pending.map(|(w, _)| w)) {
                    let _ = ctx
                        .output
                        .message(&format!("Nothing submitted for {:?}.", untouched.name));
                }
            }
            return Err(error);
        }
        // The submission context already rendered receipts for empty errors.
        if !error.message.is_empty() {
            ctx.output
                .error(
                    &format!("{:?}: {}", wallet.name, error.message),
                    DiagnosticContext {
                        help: error.help.as_deref(),
                        ..DiagnosticContext::default()
                    },
                )
                .map_err(failure)?;
        }
        if !ctx.globals.dry_run {
            if outcome.load(Ordering::Relaxed) == UNSENT {
                ctx.output
                    .message(&format!("Nothing submitted for {:?}.", wallet.name))
                    .map_err(failure)?;
            } else {
                unresolved.push(wallet.name.as_str());
            }
        }
        failures.push(wallet.name.as_str());
    }
    if !failures.is_empty() {
        if ctx.globals.dry_run {
            return Err(failure(format!(
                "sweep preview failed for {}",
                failures.join(", ")
            )));
        }
        let error = failure(format!("sweep incomplete for {}", failures.join(", ")));
        return Err(if unresolved.is_empty() {
            error
        } else {
            error.with_help(format!("check transaction outcomes for {} and list remaining stake before retrying with the original exclusions", unresolved.join(", ")))
        });
    }
    Ok(())
}

async fn submit_wallet(
    ctx: &AppContext,
    client: &Client,
    request: &Request,
    wallet: &WalletScope,
    positions: &[Position],
    options: SubmissionOptions<'_>,
    outcome: Arc<AtomicU8>,
) -> Result<(), CliError> {
    ctx.ensure_not_interrupted()?;
    // Resolve the name against the submission context as well as the planning context.
    check_wallet_name(ctx, &wallet.name, request.all_wallets)?;
    let tx = request.transaction(positions)?;
    let intent = tx.intent()?;
    let keys = BoundColdkey {
        inner: ctx.signing_keys(SignerRole::Coldkey, None).await?,
        expected: wallet.account,
        outcome,
    };
    let hooks = SweepHooks {
        client,
        keys: &keys,
        name: &wallet.name,
        count: positions.len(),
        period: tx.period.or(options.period),
    };
    let review = CommandReview::new(
        intent.as_dyn(),
        format!(
            "unstake {} positions of wallet {:?}",
            positions.len(),
            wallet.name
        ),
        Vec::new(),
    );
    let result = ctx
        .submit_with_keys_options(
            client,
            intent.as_dyn(),
            &keys,
            SubmissionOptions {
                period: tx.period.or(options.period),
                mev_shield_default: Some(true),
                bind_reviewed_call: true,
                replan_owner_rate_limit: Some(false),
                hooks: Some(&hooks),
                review: Some(&review),
                ..options
            },
        )
        .await;
    match result {
        Ok(_) => Ok(()),
        Err(error) if error.code == 130 => Err(error),
        Err(error) if !ctx.globals.json && keys.outcome.load(Ordering::Relaxed) == DONE => ctx
            .output
            .alert(&format!(
                "Wallet {:?} exit succeeded. Follow-up: {} {}",
                wallet.name,
                terminal_text(&error.message),
                error.help.as_deref().unwrap_or_default()
            ))
            .map_err(failure),
        Err(mut error) if keys.outcome.load(Ordering::Relaxed) == UNCERTAIN => {
            if error.help.is_none() {
                error.help = Some("inspect transaction status before retrying".into());
            }
            Err(error)
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::{review_amount, review_total};

    #[test]
    fn sweep_amounts_keep_native_precision_and_totals_round_half_to_even() {
        assert_eq!(review_amount(u64::MAX), "18,446,744,073.709551615");
        assert_eq!(review_total(50_000), "0.0000");
        assert_eq!(review_total(50_001), "0.0001");
        assert_eq!(review_total(149_999), "0.0001");
        assert_eq!(review_total(150_000), "0.0002");
        assert_eq!(review_total(999_999_950_000), "1,000.0000");
        assert_eq!(
            review_total(2 * u128::from(u64::MAX)),
            "36,893,488,147.4191"
        );
    }
}
