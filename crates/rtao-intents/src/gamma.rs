// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/gamma.py @ 8b407e40988ea7a251abb6dbc07a9ab7d602b740 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/gamma.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
//! Gamma intents: minting, deposits, services and daily spend caps, and spending.
//!
//! Gamma is not a balance unit: amounts are exact decimal strings of gamma,
//! [`rtao_primitives::gamma::GAMMA_UNITS`] chain units per gamma.

use rtao_client::{View, ViewExt};
use rtao_core::DynValue;
use rtao_core::codec::Value as CoreValue;
use rtao_primitives::{
    AccountId, AlphaBalance, Amount, DynBalance, Money, NetUid, Ratio, Spend, Ss58Address,
    TaoBalance, gamma::gamma_from_units, pyfmt,
};
use rtao_runtime::{
    calls::subtensor_module as calls, runtime_apis::stake_info_runtime_api as stake_api,
    storage::subtensor_module as st,
};
use rtao_tx::{
    BuildCx, Built, ChainError, FactsTitle, Intent, IntentError, IntentPreflight, PreflightCx,
};
use serde_json::{Map, Value, json};

pub use crate::{
    CloseGammaDeposit, DepositGamma, MintGamma, MintGammaWithStake, MoveGamma,
    SetGammaDepositDailySpendCap, SpendGamma, TransferGamma, WithdrawGamma,
};

/// Minimum partial spend, move, remaining balance or nonzero daily cap, in gamma units.
const MIN_GAMMA_AMOUNT: u64 = 100_000_000;

const U64_MAX: u64 = u64::MAX;

fn validation(message: impl Into<String>) -> IntentError {
    IntentError::validation(message)
}

fn units(value: u128) -> DynValue {
    DynValue::new(CoreValue::Uint(value))
}

// py: sdk/python/bittensor/intents/staking.py:101-111 (can_disable=False)
fn check_rate_tolerance(tolerance: Ratio) -> Result<(), IntentError> {
    if !(0.0..1.0).contains(&tolerance.get()) {
        return Err(validation(format!(
            "rate_tolerance must be a fraction in [0, 1), got {} (0.05 = 5%).",
            pyfmt::float_repr(tolerance.get())
        )));
    }
    Ok(())
}

// py: sdk/python/bittensor/intents/_money.py:89-110
/// A gamma amount in chain units; `None` for `all` when it is allowed.
fn gamma_units(amount: &Amount, allow_all: bool) -> Result<Option<u64>, IntentError> {
    match amount {
        Amount::All if allow_all => Ok(None),
        Amount::All => Err(validation("gamma amount does not accept 'all'.")),
        Amount::Exact(Money::Untagged { rao }) => Ok(Some(*rao)),
        Amount::Exact(Money::Tagged(balance)) => Err(validation(format!(
            "gamma amounts are plain numbers, not a Balance: {balance}."
        ))),
    }
}

fn daily_cap(amount: Option<&Amount>) -> Result<Option<u64>, IntentError> {
    let Some(amount) = amount else {
        return Ok(None);
    };
    let cap = gamma_units(amount, false)?;
    if cap.is_some_and(|cap| cap > 0 && cap < MIN_GAMMA_AMOUNT) {
        return Err(validation("a daily spend cap is 0 or at least 0.1 gamma"));
    }
    Ok(cap)
}

pub(crate) fn canonicalize_amounts(args: &mut Value) -> Result<(), IntentError> {
    use rtao_primitives::gamma::{gamma_amount, gamma_amount_json};

    for field in ["amount_gamma", "daily_spend_cap_gamma"] {
        let Some(value) = args.get_mut(field) else {
            continue;
        };
        let normalized = match &*value {
            Value::Null if field == "daily_spend_cap_gamma" => continue,
            Value::Number(number) => gamma_amount(&number.to_string(), true),
            other => gamma_amount_json(other, true),
        }
        .map_err(|error| validation(error.to_string()))?;
        *value = Value::String(normalized);
    }
    Ok(())
}

fn gamma_string(amount: &Amount) -> String {
    match amount {
        Amount::All => "all".into(),
        Amount::Exact(money) => money.to_decimal_string(),
    }
}

// py: sdk/python/bittensor/intents/gamma.py:103-104
/// `"1,234.5 gamma"`: Python's `f"{Decimal(text):,f}"`.
fn gamma_text(units: u128) -> String {
    let text = gamma_from_units(units);
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let grouped = whole
        .parse::<u128>()
        .map_or_else(|_| whole.to_owned(), pyfmt::fmt_grouped);
    if fraction.is_empty() {
        format!("{grouped} gamma")
    } else {
        format!("{grouped}.{fraction} gamma")
    }
}

fn cap_text(cap: Option<u64>) -> String {
    cap.map_or_else(
        || "no daily spend cap".into(),
        |cap| format!("a daily spend cap of {}", gamma_text(u128::from(cap))),
    )
}

// py: sdk/python/bittensor/intents/gamma.py:57-58
fn min_out(gamma: u128, tolerance: Ratio) -> u128 {
    if tolerance.get() == 0.0 {
        // Python's integer zero tolerance keeps the quote exact (D-132).
        return gamma;
    }
    // Python's int(gamma * (1 - tolerance)): a binary64 product, truncated.
    (gamma as f64 * (1.0 - tolerance.get())) as u128
}

/// One gamma deposit's stored record.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Deposit {
    coldkey: AccountId,
    balance: u64,
    cap: Option<u64>,
}

fn surface(detail: &str) -> IntentError {
    validation(format!(
        "SubtensorModule.GammaDeposits record changed shape: {detail}"
    ))
}

fn json_account(value: &Value, name: &str) -> Result<AccountId, IntentError> {
    value
        .get(name)
        .and_then(Value::as_str)
        .and_then(|text| text.parse().ok())
        .ok_or_else(|| surface(&format!("{name} is not an account")))
}

fn json_u64(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| {
        value
            .as_array()
            .filter(|items| items.len() == 1)
            .and_then(|items| items[0].as_u64())
    })
}

impl Deposit {
    fn decode(value: &DynValue) -> Result<Self, IntentError> {
        let record = value.to_json();
        let cap = match record.get("daily_spend_cap") {
            None | Some(Value::Null) => None,
            Some(cap) => Some(
                cap.get("cap")
                    .and_then(json_u64)
                    .ok_or_else(|| surface("daily_spend_cap.cap is not a u64"))?,
            ),
        };
        Ok(Self {
            coldkey: json_account(&record, "coldkey")?,
            balance: record
                .get("balance")
                .and_then(json_u64)
                .ok_or_else(|| surface("balance is not a u64"))?,
            cap,
        })
    }
}

async fn deposit<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    hotkey: AccountId,
) -> Result<Option<Deposit>, IntentError> {
    view.storage(&st::GAMMA_DEPOSITS, (netuid, hotkey))
        .await?
        .as_ref()
        .map(Deposit::decode)
        .transpose()
}

// py: sdk/python/bittensor/intents/gamma.py:78-91
/// What stops `signer` opening a new deposit at `hotkey`, as the runtime's
/// `Owner::try_get` decides it (runtime 489): an unassociated hotkey (no
/// `Owner` entry) may be used, a hotkey with a stored owner only by that
/// coldkey, and a stored zero account is still an owner. Owners compare as
/// account IDs, so the same coldkey written with another SS58 prefix passes.
async fn new_deposit_blocks<V: View + ?Sized>(
    view: &V,
    hotkey: &Ss58Address,
    signer: AccountId,
) -> Result<Vec<String>, IntentError> {
    if can_open_deposit(view, hotkey.account(), signer).await? {
        return Ok(Vec::new());
    }
    Ok(vec![format!(
        "the hotkey {hotkey} belongs to another coldkey; use your own or an unassociated hotkey"
    )])
}

async fn can_open_deposit<V: View + ?Sized>(
    view: &V,
    hotkey: AccountId,
    coldkey: AccountId,
) -> Result<bool, IntentError> {
    let snapshot = view.pin().await?;
    let key = [CoreValue::Bytes(hotkey.0.to_vec())];
    if !snapshot
        .storage_exists("SubtensorModule", "Owner", &key)
        .await?
    {
        return Ok(true);
    }
    let owner = snapshot.storage(&st::OWNER, (hotkey,)).await?;
    Ok(owner.get().copied().unwrap_or(AccountId::ZERO) == coldkey)
}

async fn direct_gamma<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    coldkey: AccountId,
) -> Result<u64, IntentError> {
    let balance = view.storage(&st::GAMMA_BALANCES, (netuid, coldkey)).await?;
    json_u64(&balance.to_json())
        .ok_or_else(|| validation("SubtensorModule.GammaBalances: invalid gamma balance"))
}

fn amount_blocks(amount: u64, available: u64, source: &str) -> Vec<String> {
    if available == 0 || amount > available {
        return vec![format!(
            "{source} holds {}",
            gamma_text(u128::from(available))
        )];
    }
    let rest = available.saturating_sub(amount);
    if rest != 0 && amount.min(rest) < MIN_GAMMA_AMOUNT {
        return vec![format!(
            "{source} holds {}: take all of it, or at least 0.1 gamma leaving at least as much",
            gamma_text(u128::from(available))
        )];
    }
    Vec::new()
}

fn looser_cap(cap: Option<u64>, than: Option<u64>) -> bool {
    than.is_some_and(|than| cap.is_none_or(|cap| cap > than))
}

fn closes_deposit(verb: &str, deposit: &Deposit) -> String {
    let cap = deposit.cap.map_or_else(String::new, |cap| {
        format!(
            " and drops its daily spend cap of {}",
            gamma_text(u128::from(cap))
        )
    });
    format!("{verb} the entire deposit, which closes it{cap}")
}

// py: sdk/python/bittensor/intents/gamma.py:94-100
fn own_deposit_blocks(
    deposit: Option<&Deposit>,
    signer: AccountId,
    hotkey: &Ss58Address,
) -> Vec<String> {
    match deposit {
        None => vec![format!(
            "there is no gamma deposit at {hotkey} on this subnet"
        )],
        Some(deposit) if deposit.coldkey != signer => vec![format!(
            "the gamma deposit at {hotkey} belongs to another coldkey"
        )],
        Some(_) => Vec::new(),
    }
}

/// A mint quote: alpha burned, its TAO value and gamma minted, in chain units.
struct Quote {
    alpha: u64,
    value: u64,
    gamma: u128,
}

fn read_error(error: rtao_reads::ReadError) -> IntentError {
    match error {
        rtao_reads::ReadError::Client(error) => IntentError::Client(error),
        rtao_reads::ReadError::Chain { name, message } => {
            IntentError::Chain(ChainError::new(message, name))
        }
        error => IntentError::Chain(ChainError::with_code(error.to_string(), None, error.code())),
    }
}

// py: sdk/python/bittensor/intents/gamma.py:49-54
async fn quote<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    with_stake: bool,
    amount: u64,
) -> Result<Quote, IntentError> {
    let quote = rtao_reads::reads::gamma::sim_mint(view, netuid, with_stake, amount)
        .await
        .map_err(read_error)?;
    Ok(Quote {
        alpha: quote.0,
        value: quote.1,
        gamma: quote.2,
    })
}

/// The deposit-naming fields shared by both mints.
struct MintTerms<'a> {
    netuid: NetUid,
    hotkey: &'a Ss58Address,
    rate_tolerance: Ratio,
    cap: Option<u64>,
}

// py: sdk/python/bittensor/intents/gamma.py:117-159
/// A mint's preview: its quote, the deposit it credits and the hard stops
/// the chain would refuse it with.
async fn mint_preflight<V: View + ?Sized>(
    terms: &MintTerms<'_>,
    mut preview: IntentPreflight,
    view: &V,
    signer: AccountId,
    quote: Quote,
) -> Result<IntentPreflight, IntentError> {
    let deposit = deposit(view, terms.netuid, terms.hotkey.account()).await?;
    let mut cap = terms.cap;
    let hotkey = terms.hotkey;
    match &deposit {
        Some(deposit) if deposit.coldkey != signer => preview.blocks.push(format!(
            "the gamma deposit at {hotkey} belongs to another coldkey; mint to a fresh hotkey"
        )),
        Some(deposit) => {
            if cap.is_some_and(|cap| Some(cap) != deposit.cap) {
                preview.blocks.push(format!(
                    "the gamma deposit at {hotkey} has {}; mint without a cap, or set its cap first",
                    cap_text(deposit.cap)
                ));
            }
        }
        None => preview
            .blocks
            .extend(new_deposit_blocks(view, hotkey, signer).await?),
    }
    if let Some(deposit) = &deposit {
        cap = deposit.cap;
    }
    let minimum = min_out(quote.gamma, terms.rate_tolerance);
    let alpha = DynBalance::from_rao(quote.alpha, terms.netuid);
    let value = DynBalance::from_rao(quote.value, NetUid::ROOT);
    let mut facts = vec![
        ("gamma".to_owned(), format!("~{}", gamma_text(quote.gamma))),
        ("minimum".to_owned(), gamma_text(minimum)),
        ("alpha burned".to_owned(), format!("~{alpha}")),
        ("value".to_owned(), format!("~{value}")),
        (
            "deposit".to_owned(),
            deposit.as_ref().map_or_else(
                || "new".to_owned(),
                |deposit| format!("holds {}", gamma_text(u128::from(deposit.balance))),
            ),
        ),
        (
            "daily spend cap".to_owned(),
            cap.map_or_else(|| "none".to_owned(), |cap| gamma_text(u128::from(cap))),
        ),
    ];
    facts.append(&mut preview.facts);
    preview.facts = facts;
    preview.facts_title = FactsTitle::Quote;
    let mut fields = Map::new();
    fields.insert("gamma".into(), json!(gamma_from_units(quote.gamma)));
    fields.insert("minimum_gamma".into(), json!(gamma_from_units(minimum)));
    fields.insert(
        "alpha_burned".into(),
        json!(gamma_from_units(u128::from(quote.alpha))),
    );
    fields.insert(
        "tao_value".into(),
        json!(gamma_from_units(u128::from(quote.value))),
    );
    fields.insert(
        "deposit_balance_gamma".into(),
        json!(
            deposit
                .as_ref()
                .map(|deposit| gamma_from_units(u128::from(deposit.balance)))
        ),
    );
    fields.insert(
        "daily_spend_cap_gamma".into(),
        json!(cap.map(|cap| gamma_from_units(u128::from(cap)))),
    );
    preview.preview = fields;
    Ok(preview)
}

fn tolerance_text(tolerance: Ratio) -> String {
    format!("{:.2}%", tolerance.get() * 100.0)
}

async fn base_preflight<I: Intent, V: View + ?Sized>(
    intent: &I,
    cx: &PreflightCx<'_, V>,
) -> Result<IntentPreflight, IntentError> {
    Ok(IntentPreflight {
        effects: intent.effects(cx).await?,
        warnings: intent.warnings(cx).await?,
        blocks: intent.blocks(cx).await?,
        ..Default::default()
    })
}

impl MintGamma {
    fn amount(&self) -> Result<u64, IntentError> {
        Ok(crate::arguments::tao_amount(&self.amount_tao)?.rao())
    }

    fn cap(&self) -> Result<Option<u64>, IntentError> {
        daily_cap(self.daily_spend_cap_gamma.as_ref())
    }

    fn terms(&self) -> Result<MintTerms<'_>, IntentError> {
        Ok(MintTerms {
            netuid: self.netuid,
            hotkey: &self.hotkey_ss58,
            rate_tolerance: self.rate_tolerance,
            cap: self.cap()?,
        })
    }
}

// py: sdk/python/bittensor/intents/gamma.py:164-235
impl Intent for MintGamma {
    fn summary(&self) -> String {
        let amount = match self.amount_tao.resolve(NetUid::ROOT, false) {
            Ok(rtao_primitives::ResolvedAmount::Exact(amount)) => amount.to_string(),
            _ => gamma_string(&self.amount_tao),
        };
        format!(
            "mint gamma with {amount} on netuid {} to {} (fails if the quote falls >{})",
            self.netuid,
            self.hotkey_ss58,
            tolerance_text(self.rate_tolerance)
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.validate()?;
        let amount = self.amount()?;
        let quote = quote(cx.view, self.netuid, false, amount).await?;
        Ok(Built::new(
            calls::mint_gamma(
                self.hotkey_ss58.account(),
                self.netuid,
                TaoBalance(amount),
                units(min_out(quote.gamma, self.rate_tolerance)),
                self.cap()?.map(|cap| units(u128::from(cap))),
            )
            .compose(cx.runtime)?,
        ))
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        let preview = base_preflight(self, cx).await?;
        let quote = quote(cx.view, self.netuid, false, self.amount()?).await?;
        mint_preflight(&self.terms()?, preview, cx.view, cx.dispatch_origin, quote).await
    }

    fn spend(&self) -> Spend {
        crate::arguments::tao_amount(&self.amount_tao).map_or(Spend::Unbounded, Spend::Bounded)
    }

    fn validate(&self) -> Result<(), IntentError> {
        crate::arguments::tao_amount(&self.amount_tao)?;
        check_rate_tolerance(self.rate_tolerance)?;
        self.cap()?;
        Ok(())
    }
}

impl MintGammaWithStake {
    /// The requested alpha; `None` for `all`.
    fn requested(&self) -> Result<Option<u64>, IntentError> {
        match &self.amount_alpha {
            Amount::All => Ok(None),
            Amount::Exact(money) => Ok(Some(money.resolve(self.netuid)?.rao)),
        }
    }

    // py: sdk/python/bittensor/intents/gamma.py:275-277
    /// The alpha the chain burns: at most the stake held.
    fn burned(&self, staked: u64) -> Result<u64, IntentError> {
        Ok(self
            .requested()?
            .map_or(staked, |requested| requested.min(staked)))
    }

    fn cap(&self) -> Result<Option<u64>, IntentError> {
        daily_cap(self.daily_spend_cap_gamma.as_ref())
    }

    async fn staked<V: View + ?Sized>(
        &self,
        view: &V,
        coldkey: AccountId,
    ) -> Result<u64, IntentError> {
        let position = view
            .call(
                &stake_api::GET_STAKE_INFO_FOR_HOTKEY_COLDKEY_NETUID,
                (self.origin_hotkey_ss58.account(), coldkey, self.netuid),
            )
            .await?;
        Ok(position.map_or(0, |position| position.stake.0))
    }
}

// py: sdk/python/bittensor/intents/gamma.py:240-331
impl Intent for MintGammaWithStake {
    fn summary(&self) -> String {
        let amount = match self.requested() {
            Ok(None) => "all".to_owned(),
            Ok(Some(rao)) => DynBalance::from_rao(rao, self.netuid).to_string(),
            Err(_) => gamma_string(&self.amount_alpha),
        };
        format!(
            "burn {amount} of stake into gamma on netuid {} to {} (fails if the quote falls >{})",
            self.netuid,
            self.hotkey_ss58,
            tolerance_text(self.rate_tolerance)
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.validate()?;
        let staked = self.staked(cx.view, cx.coldkey_address()?).await?;
        if staked == 0 {
            return Err(validation(format!(
                "nothing to burn into gamma: no stake on {} at netuid {}",
                self.origin_hotkey_ss58, self.netuid
            )));
        }
        let quote = quote(cx.view, self.netuid, true, self.burned(staked)?).await?;
        Ok(Built::new(
            calls::mint_gamma_with_stake(
                self.origin_hotkey_ss58.account(),
                self.hotkey_ss58.account(),
                self.netuid,
                AlphaBalance(self.requested()?.unwrap_or(U64_MAX)),
                units(min_out(quote.gamma, self.rate_tolerance)),
                self.cap()?.map(|cap| units(u128::from(cap))),
            )
            .compose(cx.runtime)?,
        ))
    }

    async fn warnings<V: View + ?Sized>(
        &self,
        _cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        Ok(if matches!(self.amount_alpha, Amount::All) {
            vec!["burns the entire stake on this hotkey on this subnet".into()]
        } else {
            Vec::new()
        })
    }

    async fn preflight<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<IntentPreflight, IntentError> {
        let mut preview = base_preflight(self, cx).await?;
        let staked = self.staked(cx.view, cx.dispatch_origin).await?;
        let alpha = self.burned(staked)?;
        if self.requested()?.is_some_and(|requested| alpha < requested) {
            preview.warnings.push(format!(
                "only {} is staked; that is burned",
                DynBalance::from_rao(staked, self.netuid)
            ));
        }
        let quote = quote(cx.view, self.netuid, true, alpha).await?;
        let terms = MintTerms {
            netuid: self.netuid,
            hotkey: &self.hotkey_ss58,
            rate_tolerance: self.rate_tolerance,
            cap: self.cap()?,
        };
        mint_preflight(&terms, preview, cx.view, cx.dispatch_origin, quote).await
    }

    fn spend(&self) -> Spend {
        // Destroys stake; not TAO-denominated, so a spend cap must block it.
        Spend::Unbounded
    }

    fn validate(&self) -> Result<(), IntentError> {
        self.requested()?;
        check_rate_tolerance(self.rate_tolerance)?;
        self.cap()?;
        Ok(())
    }
}

impl MoveGamma {
    async fn deposits<V: View + ?Sized>(
        &self,
        view: &V,
    ) -> Result<(Option<Deposit>, Option<Deposit>), IntentError> {
        let snapshot = view.pin().await?;
        futures::try_join!(
            deposit(&snapshot, self.netuid, self.origin_hotkey_ss58.account()),
            deposit(
                &snapshot,
                self.netuid,
                self.destination_hotkey_ss58.account()
            ),
        )
    }
}

// py: sdk/python/bittensor/intents/gamma.py:336-430
impl Intent for MoveGamma {
    fn summary(&self) -> String {
        format!(
            "move {} gamma on netuid {} from {} to {}",
            gamma_string(&self.amount_gamma),
            self.netuid,
            self.origin_hotkey_ss58,
            self.destination_hotkey_ss58
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.validate()?;
        let amount = gamma_units(&self.amount_gamma, true)?.unwrap_or(U64_MAX);
        Ok(Built::new(
            calls::move_gamma(
                self.origin_hotkey_ss58.account(),
                self.destination_hotkey_ss58.account(),
                self.netuid,
                units(u128::from(amount)),
            )
            .compose(cx.runtime)?,
        ))
    }

    async fn blocks<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        let signer = cx.dispatch_origin;
        let (origin, destination) = self.deposits(cx.view).await?;
        let mut blocks = own_deposit_blocks(origin.as_ref(), signer, &self.origin_hotkey_ss58);
        let owned_origin = origin.as_ref().filter(|_| blocks.is_empty());
        if let Some(origin) = owned_origin {
            let amount = gamma_units(&self.amount_gamma, true)?.unwrap_or(origin.balance);
            let source = format!("the gamma deposit at {}", self.origin_hotkey_ss58);
            blocks.extend(amount_blocks(
                amount.min(origin.balance),
                origin.balance,
                &source,
            ));
        }
        if let Some(destination) = destination.as_ref() {
            let destination_blocks =
                own_deposit_blocks(Some(destination), signer, &self.destination_hotkey_ss58);
            if destination_blocks.is_empty()
                && let Some(origin) = owned_origin
                && let Some(cap) = origin.cap
                && looser_cap(destination.cap, Some(cap))
            {
                blocks.push(format!(
                    "the gamma deposit at {} has {}, looser than the origin's {}; withdraw the gamma and deposit it there, or tighten that cap first",
                    self.destination_hotkey_ss58,
                    cap_text(destination.cap),
                    gamma_text(u128::from(cap)),
                ));
            }
            blocks.extend(destination_blocks);
        } else {
            blocks
                .extend(new_deposit_blocks(cx.view, &self.destination_hotkey_ss58, signer).await?);
        }
        Ok(blocks)
    }

    async fn warnings<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        let (origin, destination) = self.deposits(cx.view).await?;
        let Some(origin) = origin else {
            return Ok(Vec::new());
        };
        let mut warnings = Vec::new();
        let amount = gamma_units(&self.amount_gamma, true)?;
        if amount.is_none_or(|amount| amount >= origin.balance) {
            warnings.push("moves the entire balance, which closes the origin deposit".into());
        }
        let Some(destination) = destination else {
            return Ok(warnings);
        };
        if looser_cap(origin.cap, destination.cap) {
            let text = |cap: Option<u64>| {
                cap.map_or_else(|| "none".to_owned(), |cap| gamma_text(u128::from(cap)))
            };
            warnings.push(format!(
                "the moved gamma falls under the destination deposit's daily spend cap, {}, instead of {}",
                text(destination.cap),
                text(origin.cap)
            ));
        }
        Ok(warnings)
    }

    fn spend(&self) -> Spend {
        // Hands the moved gamma to whoever holds the destination hotkey.
        Spend::Unbounded
    }

    fn validate(&self) -> Result<(), IntentError> {
        if self.origin_hotkey_ss58.account() == self.destination_hotkey_ss58.account() {
            return Err(validation(
                "move_gamma: the origin and destination hotkeys are the same",
            ));
        }
        if gamma_units(&self.amount_gamma, true)? == Some(0) {
            return Err(validation("move_gamma: the amount must be above 0"));
        }
        Ok(())
    }
}

// py: sdk/python/bittensor/intents/gamma.py:435-464
impl Intent for CloseGammaDeposit {
    fn summary(&self) -> String {
        format!(
            "close the gamma deposit at {} on netuid {}",
            self.hotkey_ss58, self.netuid
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        Ok(Built::new(
            calls::close_gamma_deposit(self.hotkey_ss58.account(), self.netuid)
                .compose(cx.runtime)?,
        ))
    }

    async fn blocks<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        let deposit = deposit(cx.view, self.netuid, self.hotkey_ss58.account()).await?;
        let mut blocks =
            own_deposit_blocks(deposit.as_ref(), cx.dispatch_origin, &self.hotkey_ss58);
        if let Some(deposit) = deposit.as_ref().filter(|deposit| deposit.balance != 0)
            && blocks.is_empty()
        {
            blocks.push(format!(
                "the deposit holds {}; move it out first, or close it once its hotkey has spent it",
                gamma_text(u128::from(deposit.balance))
            ));
        }
        Ok(blocks)
    }
}

impl SetGammaDepositDailySpendCap {
    fn cap(&self) -> Result<Option<u64>, IntentError> {
        daily_cap(self.daily_spend_cap_gamma.as_ref())
    }
}

// py: sdk/python/bittensor/intents/gamma.py:469-516
impl Intent for SetGammaDepositDailySpendCap {
    fn summary(&self) -> String {
        let cap = self.daily_spend_cap_gamma.as_ref().map_or_else(
            || "no cap".to_owned(),
            |cap| format!("a cap of {} gamma a day", gamma_string(cap)),
        );
        format!(
            "set {cap} on the gamma deposit at {} on netuid {}",
            self.hotkey_ss58, self.netuid
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        self.validate()?;
        Ok(Built::new(
            calls::set_gamma_deposit_daily_spend_cap(
                self.hotkey_ss58.account(),
                self.netuid,
                self.cap()?.map(|cap| units(u128::from(cap))),
            )
            .compose(cx.runtime)?,
        ))
    }

    async fn blocks<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        let deposit = deposit(cx.view, self.netuid, self.hotkey_ss58.account()).await?;
        Ok(own_deposit_blocks(
            deposit.as_ref(),
            cx.dispatch_origin,
            &self.hotkey_ss58,
        ))
    }

    fn validate(&self) -> Result<(), IntentError> {
        if self.daily_spend_cap_gamma.is_none() != self.remove_cap {
            return Err(validation(
                "set_gamma_deposit_daily_spend_cap: set exactly one of daily_spend_cap_gamma or remove_cap",
            ));
        }
        self.cap()?;
        Ok(())
    }
}

impl SpendGamma {
    fn amount_units(&self) -> Result<u64, IntentError> {
        gamma_units(&self.amount_gamma, false)?
            .filter(|amount| *amount != 0)
            .ok_or_else(|| validation("spend_gamma: the amount must be above 0"))
    }
}

// py: sdk/python/bittensor/intents/gamma.py:521-576
impl Intent for SpendGamma {
    fn summary(&self) -> String {
        format!(
            "spend {} gamma at {} on netuid {}",
            gamma_string(&self.amount_gamma),
            self.service_hotkey_ss58,
            self.netuid
        )
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let amount = self.amount_units()?;
        Ok(Built::new(
            calls::spend_gamma(
                self.service_hotkey_ss58.account(),
                self.netuid,
                units(u128::from(amount)),
            )
            .compose(cx.runtime)?,
        ))
    }

    async fn blocks<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        let amount = self.amount_units()?;
        let snapshot = cx.view.pin().await?;
        let (service, deposit) = futures::try_join!(
            snapshot.storage(
                &st::SERVICES,
                (self.netuid, self.service_hotkey_ss58.account())
            ),
            snapshot.call(
                &rtao_runtime::runtime_apis::gamma_runtime_api::GET_GAMMA_DEPOSIT,
                (self.netuid, cx.dispatch_origin),
            ),
        )?;
        if service.is_none() {
            return Ok(vec![format!(
                "{} has no service on netuid {}",
                self.service_hotkey_ss58, self.netuid
            )]);
        }
        let Some(info) = deposit else {
            return Ok(vec![format!(
                "there is no gamma deposit at {} on this subnet",
                cx.dispatch_origin
            )]);
        };
        let info = info.to_json();
        let balance = info
            .get("deposit")
            .and_then(|deposit| deposit.get("balance"))
            .and_then(json_u64)
            .ok_or_else(|| {
                validation("GammaRuntimeApi.get_gamma_deposit: invalid deposit balance")
            })?;
        let spendable = info.get("spendable").and_then(json_u64).ok_or_else(|| {
            validation("GammaRuntimeApi.get_gamma_deposit: invalid spendable amount")
        })?;
        if balance == 0 {
            return Ok(vec!["the deposit holds no gamma".into()]);
        }
        if amount < MIN_GAMMA_AMOUNT && amount != balance {
            return Ok(vec![
                "a spend takes at least 0.1 gamma, or the deposit's whole balance".into(),
            ]);
        }
        if amount > spendable {
            return Ok(vec![format!(
                "the deposit can spend {} now",
                gamma_text(u128::from(spendable))
            )]);
        }
        Ok(Vec::new())
    }

    fn spend(&self) -> Spend {
        Spend::Unbounded
    }

    fn validate(&self) -> Result<(), IntentError> {
        self.amount_units().map(|_| ())
    }
}

fn balance_move_amount(op: &str, amount: &Amount) -> Result<Option<u64>, IntentError> {
    let amount = gamma_units(amount, true)?;
    if amount == Some(0) {
        return Err(validation(format!("{op}: the amount must be above 0")));
    }
    Ok(amount)
}

fn up_to(amount: &Amount) -> String {
    match amount {
        Amount::All => "all".into(),
        Amount::Exact(_) => format!("up to {}", gamma_string(amount)),
    }
}

impl Intent for DepositGamma {
    fn summary(&self) -> String {
        format!(
            "deposit {} gamma on netuid {} from your balance into your deposit at {}",
            up_to(&self.amount_gamma),
            self.netuid,
            self.hotkey_ss58,
        )
    }

    fn validate(&self) -> Result<(), IntentError> {
        balance_move_amount("deposit_gamma", &self.amount_gamma)?;
        daily_cap(self.daily_spend_cap_gamma.as_ref())?;
        Ok(())
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let amount = balance_move_amount("deposit_gamma", &self.amount_gamma)?.unwrap_or(U64_MAX);
        let cap = daily_cap(self.daily_spend_cap_gamma.as_ref())?;
        Ok(Built::new(
            calls::deposit_gamma(
                self.hotkey_ss58.account(),
                self.netuid,
                units(u128::from(amount)),
                cap.map(|cap| units(u128::from(cap))),
            )
            .compose(cx.runtime)?,
        ))
    }

    async fn blocks<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        let amount = balance_move_amount("deposit_gamma", &self.amount_gamma)?;
        let cap = daily_cap(self.daily_spend_cap_gamma.as_ref())?;
        let snapshot = cx.view.pin().await?;
        let (balance, target) = futures::try_join!(
            direct_gamma(&snapshot, self.netuid, cx.dispatch_origin),
            deposit(&snapshot, self.netuid, self.hotkey_ss58.account()),
        )?;
        let mut blocks = amount_blocks(
            amount.unwrap_or(balance).min(balance),
            balance,
            &format!("your gamma balance on netuid {}", self.netuid),
        );
        if let Some(target) = target.as_ref() {
            let owner_blocks =
                own_deposit_blocks(Some(target), cx.dispatch_origin, &self.hotkey_ss58);
            if owner_blocks.is_empty() && cap.is_some_and(|cap| target.cap != Some(cap)) {
                blocks.push(format!(
                    "the gamma deposit at {} has {}; deposit without a cap, or set its cap first",
                    self.hotkey_ss58,
                    cap_text(target.cap),
                ));
            }
            blocks.extend(owner_blocks);
        } else {
            blocks.extend(
                new_deposit_blocks(&snapshot, &self.hotkey_ss58, cx.dispatch_origin).await?,
            );
        }
        Ok(blocks)
    }

    fn spend(&self) -> Spend {
        Spend::Unbounded
    }
}

impl Intent for WithdrawGamma {
    fn summary(&self) -> String {
        format!(
            "withdraw {} gamma on netuid {} from {} to your balance",
            up_to(&self.amount_gamma),
            self.netuid,
            self.hotkey_ss58,
        )
    }

    fn validate(&self) -> Result<(), IntentError> {
        balance_move_amount("withdraw_gamma", &self.amount_gamma).map(|_| ())
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        let amount = balance_move_amount("withdraw_gamma", &self.amount_gamma)?.unwrap_or(U64_MAX);
        Ok(Built::new(
            calls::withdraw_gamma(
                self.hotkey_ss58.account(),
                self.netuid,
                units(u128::from(amount)),
            )
            .compose(cx.runtime)?,
        ))
    }

    async fn blocks<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        let amount = balance_move_amount("withdraw_gamma", &self.amount_gamma)?;
        let current = deposit(cx.view, self.netuid, self.hotkey_ss58.account()).await?;
        let mut blocks =
            own_deposit_blocks(current.as_ref(), cx.dispatch_origin, &self.hotkey_ss58);
        if let Some(current) = current.as_ref().filter(|_| blocks.is_empty()) {
            blocks.extend(amount_blocks(
                amount.unwrap_or(current.balance).min(current.balance),
                current.balance,
                &format!("the gamma deposit at {}", self.hotkey_ss58),
            ));
        }
        Ok(blocks)
    }

    async fn warnings<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        let amount = balance_move_amount("withdraw_gamma", &self.amount_gamma)?;
        let current = deposit(cx.view, self.netuid, self.hotkey_ss58.account()).await?;
        Ok(current
            .as_ref()
            .filter(|deposit| {
                deposit.coldkey == cx.dispatch_origin
                    && amount.is_none_or(|amount| amount >= deposit.balance)
            })
            .map(|deposit| closes_deposit("withdraws", deposit))
            .into_iter()
            .collect())
    }
}

impl TransferGamma {
    fn amount_units(&self) -> Result<u64, IntentError> {
        gamma_units(&self.amount_gamma, false)?
            .filter(|amount| *amount >= MIN_GAMMA_AMOUNT)
            .ok_or_else(|| validation("transfer_gamma: the amount must be at least 0.1 gamma"))
    }

    async fn origin_blocks<V: View + ?Sized>(
        &self,
        view: &V,
        amount: u64,
        signer: AccountId,
    ) -> Result<Vec<String>, IntentError> {
        let Some(hotkey) = self.origin_hotkey_ss58.as_ref() else {
            let available = direct_gamma(view, self.netuid, signer).await?;
            return Ok(amount_blocks(
                amount,
                available,
                &format!("your gamma balance on netuid {}", self.netuid),
            ));
        };
        let origin = deposit(view, self.netuid, hotkey.account()).await?;
        let mut blocks = own_deposit_blocks(origin.as_ref(), signer, hotkey);
        if let Some(origin) = origin.as_ref().filter(|_| blocks.is_empty()) {
            blocks.extend(amount_blocks(
                amount,
                origin.balance,
                &format!("the gamma deposit at {hotkey}"),
            ));
        }
        Ok(blocks)
    }
}

impl Intent for TransferGamma {
    fn summary(&self) -> String {
        let source = self.origin_hotkey_ss58.as_ref().map_or_else(
            || "your balance".into(),
            |hotkey| format!("your deposit at {hotkey}"),
        );
        let target = self.destination_hotkey_ss58.as_ref().map_or_else(
            || format!("the balance of {}", self.dest_coldkey_ss58),
            |hotkey| format!("the deposit {} holds at {hotkey}", self.dest_coldkey_ss58),
        );
        format!(
            "send {} gamma on netuid {} from {source} to {target}",
            gamma_string(&self.amount_gamma),
            self.netuid
        )
    }

    fn validate(&self) -> Result<(), IntentError> {
        self.amount_units().map(|_| ())
    }

    async fn build<V: View + ?Sized>(&self, cx: &BuildCx<'_, V>) -> Result<Built, IntentError> {
        Ok(Built::new(
            calls::transfer_gamma(
                self.dest_coldkey_ss58.account(),
                self.origin_hotkey_ss58.as_ref().map(Ss58Address::account),
                self.destination_hotkey_ss58
                    .as_ref()
                    .map(Ss58Address::account),
                self.netuid,
                units(u128::from(self.amount_units()?)),
            )
            .compose(cx.runtime)?,
        ))
    }

    async fn blocks<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        let recipient = self.dest_coldkey_ss58.account();
        if recipient == cx.dispatch_origin {
            return Ok(vec![
                "the destination coldkey is your own: deposit, withdraw or move the gamma".into(),
            ]);
        }
        let snapshot = cx.view.pin().await?;
        let mut blocks = self
            .origin_blocks(&snapshot, self.amount_units()?, cx.dispatch_origin)
            .await?;
        if let Some(hotkey) = self.destination_hotkey_ss58.as_ref() {
            match deposit(&snapshot, self.netuid, hotkey.account()).await? {
                Some(destination) if destination.coldkey != recipient => blocks.push(format!(
                    "the gamma deposit at {hotkey} does not belong to {}", self.dest_coldkey_ss58
                )),
                None if !can_open_deposit(&snapshot, hotkey.account(), recipient).await? => blocks.push(format!(
                    "the hotkey {hotkey} does not belong to {}; use one of its hotkeys or an unassociated hotkey",
                    self.dest_coldkey_ss58
                )),
                _ => {}
            }
        }
        Ok(blocks)
    }

    async fn warnings<V: View + ?Sized>(
        &self,
        cx: &PreflightCx<'_, V>,
    ) -> Result<Vec<String>, IntentError> {
        let Some(hotkey) = self.origin_hotkey_ss58.as_ref() else {
            return Ok(Vec::new());
        };
        let amount = self.amount_units()?;
        let origin = deposit(cx.view, self.netuid, hotkey.account()).await?;
        Ok(origin
            .as_ref()
            .filter(|deposit| deposit.coldkey == cx.dispatch_origin && deposit.balance == amount)
            .map(|deposit| closes_deposit("sends", deposit))
            .into_iter()
            .collect())
    }

    fn spend(&self) -> Spend {
        Spend::Unbounded
    }
}
