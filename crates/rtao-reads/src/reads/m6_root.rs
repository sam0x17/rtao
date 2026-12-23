// Derived from RaoFoundation/subtensor sdk/python/bittensor/reads/{root,subnets,weights}.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/reads/root.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/reads/root.py @ 2b776f21d01eab2c6bab28d8157d764448fa9040 (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/reads/subnets.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
// Derived from RaoFoundation/subtensor sdk/python/bittensor/reads/weights.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! Basket accounting, subnet listings and pending mechanism weight commits.

use std::collections::{BTreeMap, BTreeSet};

use futures::TryStreamExt;
use rtao_client::{ReadPlan, View, ViewExt};
use rtao_core::{DynValue, codec::Value};
use rtao_primitives::datetime::{OffsetDateTime, isoformat_utc};
use rtao_primitives::{AccountId, DynBalance, MechId, NetUid, NetUidStorageIndex, Uid};
use rtao_runtime::{models, runtime_apis as api, storage::subtensor_module as st};
use serde::{Deserialize, Serialize, Serializer, de::DeserializeOwned};

use crate::{ReadError, reads::owner};

fn surface(descriptor: &'static str, detail: impl Into<String>) -> ReadError {
    ReadError::SurfaceChanged {
        descriptor,
        detail: detail.into(),
    }
}

fn model<T: DeserializeOwned>(value: DynValue, descriptor: &'static str) -> Result<T, ReadError> {
    serde_json::from_value(value.to_json()).map_err(|error| surface(descriptor, error.to_string()))
}

fn native_key(keys: &[DynValue], descriptor: &'static str) -> Result<u64, ReadError> {
    keys.last()
        .and_then(DynValue::as_u128)
        .and_then(|key| u64::try_from(key).ok())
        .ok_or_else(|| surface(descriptor, "map key is not a native unsigned integer"))
}

pub(super) fn subnet_key(keys: &[DynValue], descriptor: &'static str) -> Result<NetUid, ReadError> {
    u16::try_from(native_key(keys, descriptor)?)
        .map(NetUid)
        .map_err(|error| surface(descriptor, error.to_string()))
}

/// A staker's raw beta entitlement and its chain-computed TAO values.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BasketPosition {
    /// Validator whose fund holds this position.
    pub hotkey: AccountId,
    /// Exact beta balance in native raw units.
    pub beta_raw: u64,
    /// Exact outstanding beta supply in native raw units.
    pub beta_total_raw: u64,
    /// Beta tokens at one billion raw units per token.
    pub beta: f64,
    /// Fraction of the outstanding supply, or zero when supply is zero.
    pub fund_fraction: f64,
    /// Realizable fund NAV per beta token, or zero when supply is zero.
    pub beta_price_tao: f64,
    /// Fund's realizable TAO NAV.
    pub nav_tao: DynBalance,
    /// TAO a claim would realize at current pool depth.
    pub value_tao: DynBalance,
    /// Display-only TAO spot valuation.
    pub spot_value_tao: DynBalance,
}

fn position(row: models::BasketPosition, symbols: &BTreeMap<NetUid, String>) -> BasketPosition {
    BasketPosition {
        hotkey: row.hotkey,
        beta_raw: row.beta,
        beta_total_raw: row.beta_total,
        beta: rtao_primitives::pyfmt::rao_to_f64(row.beta),
        fund_fraction: rtao_primitives::ratio::integer_division(
            i128::from(row.beta),
            row.beta_total,
        )
        .unwrap_or(0.0),
        beta_price_tao: rtao_primitives::ratio::integer_division(
            i128::from(row.nav_tao.0),
            row.beta_total,
        )
        .unwrap_or(0.0),
        nav_tao: owner::contextual_balance(row.nav_tao.0, NetUid::ROOT, symbols),
        value_tao: owner::contextual_balance(row.value_tao.0, NetUid::ROOT, symbols),
        spot_value_tao: owner::contextual_balance(row.spot_value_tao.0, NetUid::ROOT, symbols),
    }
}

/// A staker's beta position in one validator's fund; absent when no position exists.
// py: sdk/python/bittensor/reads/root.py:212-234,246-264
pub async fn basket_position<V: View + ?Sized>(
    view: &V,
    hotkey_ss58: AccountId,
    coldkey_ss58: AccountId,
) -> Result<Option<BasketPosition>, ReadError> {
    let snapshot = view.pin().await?;
    let row: Option<models::BasketPosition> = model(
        snapshot
            .call_dyn(
                "BetaBasketRuntimeApi",
                "get_basket_position",
                &[
                    Value::Str(hotkey_ss58.to_string()),
                    Value::Str(coldkey_ss58.to_string()),
                ],
            )
            .await?,
        "get_basket_position",
    )?;
    let symbols = snapshot.client().token_symbols().await;
    Ok(row.map(|row| position(row, &symbols)))
}

/// Every held beta position, sorted stably by realizable TAO value descending.
// py: sdk/python/bittensor/reads/root.py:273-286
pub async fn root_basket_portfolio<V: View + ?Sized>(
    view: &V,
    coldkey_ss58: AccountId,
) -> Result<Vec<BasketPosition>, ReadError> {
    let snapshot = view.pin().await?;
    let rows: Vec<models::BasketPosition> = model(
        snapshot
            .call_dyn(
                "BetaBasketRuntimeApi",
                "get_root_basket_portfolio",
                &[Value::Str(coldkey_ss58.to_string())],
            )
            .await?,
        "get_root_basket_portfolio",
    )?;
    let symbols = snapshot.client().token_symbols().await;
    let mut records: Vec<_> = rows
        .into_iter()
        .map(|row| position(row, &symbols))
        .collect();
    records.sort_by_key(|record| std::cmp::Reverse(record.value_tao.rao));
    Ok(records)
}

/// One validator's pending root dividend payout for the queried coldkey.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BasketOwed {
    /// Validator hotkey.
    pub hotkey: AccountId,
    /// Realizable pending TAO, including values below the claim threshold.
    pub owed_tao: DynBalance,
}

/// Root dividends by validator, sorted stably by payout descending.
///
/// The runtime determines which positions are omitted; this projection keeps
/// every returned row, as Python does, including a zero if the runtime returns one.
// py: sdk/python/bittensor/reads/root.py:193-209
pub async fn root_basket_owed_breakdown<V: View + ?Sized>(
    view: &V,
    coldkey_ss58: AccountId,
) -> Result<Vec<BasketOwed>, ReadError> {
    let snapshot = view.pin().await?;
    let rows: Vec<(AccountId, u64, u64)> = model(
        snapshot
            .call_dyn(
                "BetaBasketRuntimeApi",
                "get_root_basket_positions",
                &[Value::Str(coldkey_ss58.to_string())],
            )
            .await?,
        "get_root_basket_positions",
    )?;
    let symbols = snapshot.client().token_symbols().await;
    let mut records: Vec<_> = rows
        .into_iter()
        .map(|(hotkey, _, payout)| BasketOwed {
            hotkey,
            owed_tao: owner::contextual_balance(payout, NetUid::ROOT, &symbols),
        })
        .collect();
    records.sort_by_key(|record| std::cmp::Reverse(record.owed_tao.rao));
    Ok(records)
}

/// One validator basket holding with the subnet's own currency and TAO quote.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ValidatorBasketHolding {
    /// Subnet holding the alpha, or root for TAO cash.
    pub netuid: NetUid,
    /// Native alpha amount, or TAO when `netuid` is root.
    pub alpha: DynBalance,
    /// Realizable TAO value, rather than a spot mark.
    pub value_tao: DynBalance,
}

/// Validator basket holdings in runtime order, retaining root's cash slot.
// py: sdk/python/bittensor/reads/root.py:295-310
pub async fn validator_basket<V: View + ?Sized>(
    view: &V,
    hotkey_ss58: AccountId,
) -> Result<Vec<ValidatorBasketHolding>, ReadError> {
    let snapshot = view.pin().await?;
    let rows: Vec<(NetUid, u64, u64)> = model(
        snapshot
            .call_dyn(
                "BetaBasketRuntimeApi",
                "get_validator_basket",
                &[Value::Str(hotkey_ss58.to_string())],
            )
            .await?,
        "get_validator_basket",
    )?;
    let symbols = snapshot.client().token_symbols().await;
    Ok(rows
        .into_iter()
        .map(|(netuid, alpha, tao)| ValidatorBasketHolding {
            netuid,
            alpha: owner::contextual_balance(alpha, netuid, &symbols),
            value_tao: owner::contextual_balance(tao, NetUid::ROOT, &symbols),
        })
        .collect())
}

/// Realizable TAO net asset value of a validator's fund.
// py: sdk/python/bittensor/reads/root.py:383-386
pub async fn validator_basket_nav<V: View + ?Sized>(
    view: &V,
    hotkey_ss58: AccountId,
) -> Result<DynBalance, ReadError> {
    let snapshot = view.pin().await?;
    let amount: u64 = model(
        snapshot
            .call_dyn(
                "BetaBasketRuntimeApi",
                "get_validator_basket_nav",
                &[Value::Str(hotkey_ss58.to_string())],
            )
            .await?,
        "get_validator_basket_nav",
    )?;
    Ok(owner::contextual_balance(
        amount,
        NetUid::ROOT,
        &snapshot.client().token_symbols().await,
    ))
}

/// Network-wide realizable basket NAV, denominated in TAO.
// py: sdk/python/bittensor/reads/root.py:428-434
pub async fn root_basket_total_nav<V: View + ?Sized>(view: &V) -> Result<DynBalance, ReadError> {
    let snapshot = view.pin().await?;
    let amount: u64 = model(
        snapshot
            .call_dyn("BetaBasketRuntimeApi", "get_root_basket_total_nav", &[])
            .await?,
        "get_root_basket_total_nav",
    )?;
    Ok(owner::contextual_balance(
        amount,
        NetUid::ROOT,
        &snapshot.client().token_symbols().await,
    ))
}

#[derive(Deserialize)]
struct PricingPage {
    #[serde(default)]
    pricing: Option<Vec<serde_json::Value>>,
    next: Option<AccountId>,
}

// Only fields Python presents are projected. In particular, a historical
// pricing record need not contain the unused spot_nav_tao or shares fields.
fn pricing_fixed_value<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<rtao_primitives::U64F64, D::Error> {
    // Older metadata may expose raw integer bits rather than a newtype
    // record. Python treats a missing/null record payload as zero.
    let value = serde_json::Value::deserialize(deserializer)?;
    let value = match value {
        serde_json::Value::Object(mut fields) => {
            fields.remove("bits").unwrap_or(serde_json::Value::Null)
        }
        value => value,
    };
    let bits = match value {
        serde_json::Value::Null => 0,
        serde_json::Value::Number(number) => number.as_u128().ok_or_else(|| {
            <D::Error as serde::de::Error>::custom(
                "pricing fixed-point bits must be a native u128 integer",
            )
        })?,
        _ => {
            return Err(<D::Error as serde::de::Error>::custom(
                "pricing fixed-point bits must be a native u128 integer",
            ));
        }
    };
    Ok(rtao_primitives::U64F64::from_bits(bits))
}

#[derive(Deserialize)]
pub(crate) struct PricingRow {
    hotkey: AccountId,
    #[serde(default, deserialize_with = "pricing_fixed_value")]
    spot_price: rtao_primitives::U64F64,
    #[serde(default, deserialize_with = "pricing_fixed_value")]
    display_price: rtao_primitives::U64F64,
    #[serde(default, deserialize_with = "pricing_fixed_value")]
    stake_price: rtao_primitives::U64F64,
    #[serde(default, deserialize_with = "pricing_fixed_value")]
    staker_yield: rtao_primitives::U64F64,
    #[serde(default, deserialize_with = "pricing_fixed_value")]
    staker_twr: rtao_primitives::U64F64,
    #[serde(default, deserialize_with = "pricing_fixed_value")]
    bag_index: rtao_primitives::U64F64,
    #[serde(default, deserialize_with = "pricing_fixed_value")]
    stake_index: rtao_primitives::U64F64,
    #[serde(default)]
    first_block: u64,
    #[serde(default)]
    provisional: bool,
    #[serde(default, deserialize_with = "pricing_fixed_value")]
    display_shares: rtao_primitives::U64F64,
}

impl From<PricingRow> for owner::ChainPricing {
    fn from(row: PricingRow) -> Self {
        Self {
            hotkey: row.hotkey,
            spot_price: row.spot_price.to_f64(),
            display_price: row.display_price.to_f64(),
            stake_price: row.stake_price.to_f64(),
            staker_yield: row.staker_yield.to_f64(),
            staker_twr: row.staker_twr.to_f64(),
            bag_index: row.bag_index.to_f64(),
            stake_index: row.stake_index.to_f64(),
            first_block: row.first_block,
            provisional: row.provisional,
            display_shares: row.display_shares.to_f64(),
        }
    }
}

fn project_pricing_rows(
    rows: Vec<serde_json::Value>,
) -> Result<BTreeMap<AccountId, owner::ChainPricing>, ReadError> {
    rows.into_iter()
        .map(|value| {
            let row: PricingRow = serde_json::from_value(value)
                .map_err(|error| surface("get_all_beta_pricing", error.to_string()))?;
            Ok((row.hotkey, owner::ChainPricing::from(row)))
        })
        .collect()
}

async fn pricing<V: View + ?Sized>(
    view: &V,
) -> Result<BTreeMap<AccountId, owner::ChainPricing>, ReadError> {
    let mut cursor = None;
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    loop {
        let value = match view
            .call_dyn(
                "BetaBasketRuntimeApi",
                "get_all_beta_pricing",
                &[
                    cursor.map_or(Value::Null, |key: AccountId| Value::Str(key.to_string())),
                    Value::Uint(0),
                ],
            )
            .await
        {
            Ok(value) => value,
            Err(_) => return Ok(BTreeMap::new()),
        };
        // Python catches failures while requesting/collecting whole pages,
        // then projects row fields outside that fallback block.
        let page: PricingPage = match model(value, "get_all_beta_pricing") {
            Ok(page) => page,
            Err(_) => return Ok(BTreeMap::new()),
        };
        rows.extend(page.pricing.unwrap_or_default());
        cursor = page.next;
        let Some(next) = cursor else {
            break;
        };
        if !seen.insert(next) {
            return Ok(BTreeMap::new());
        }
    }
    project_pricing_rows(rows)
}

/// Every active validator fund with batched rates and optional paginated pricing.
///
/// Pricing RPC/page failures discard partial enrichment, matching Python's
/// compatibility path for older nodes. Malformed presented row fields fail.
// py: sdk/python/bittensor/reads/root.py:97-128,352-374
pub async fn root_baskets<V: View + ?Sized>(
    view: &V,
) -> Result<Vec<owner::ValidatorBasketSummary>, ReadError> {
    let snapshot = view.pin().await?;
    let rows: Vec<models::BasketSummary> = model(
        snapshot
            .call_dyn("BetaBasketRuntimeApi", "get_all_validator_baskets", &[])
            .await?,
        "get_all_validator_baskets",
    )?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let symbols = snapshot.client().token_symbols().await;
    let mut records: Vec<_> = rows
        .into_iter()
        .map(|row| owner::basket_summary(row, &symbols))
        .collect();
    let mut plan = ReadPlan::new();
    for record in &records {
        plan.push(
            st::BASKET_RATE.surface(),
            vec![Value::Str(record.hotkey.to_string())],
        );
    }
    for (record, rate) in records.iter_mut().zip(snapshot.fetch(plan).await?) {
        let rate: rtao_primitives::I96F32 = model(rate, "SubtensorModule.BasketRate")?;
        record.basket_rate = rate.to_f64();
    }
    let pricing = pricing(&snapshot).await?;
    for record in &mut records {
        record.chain_pricing = pricing.get(&record.hotkey).cloned();
    }
    records.sort_by_key(|record| std::cmp::Reverse(record.nav_tao.rao));
    Ok(records)
}

/// Trading gates and the validator fund's guarded-NAV turnover bucket.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BasketTradingStatus {
    /// Network-wide trading gate.
    pub enabled: bool,
    /// Per-validator governance freeze.
    pub frozen: bool,
    /// Number of blocks required to refill an empty bucket.
    pub refill_blocks: u64,
    /// Whole rao replenished each block; zero when refill duration is zero.
    pub refill_per_block_tao: DynBalance,
    /// Capacity less availability, saturated at zero.
    pub used_tao: DynBalance,
    /// Bucket capacity in TAO.
    pub budget_tao: DynBalance,
    /// Availability capped at capacity.
    pub remaining_tao: DynBalance,
}

#[derive(Deserialize)]
struct TradingRow {
    enabled: bool,
    frozen: bool,
    refill_blocks: u64,
    tao_available: u64,
    budget_tao: u64,
}

/// Trading gate status, used budget and clamped availability in exact TAO rao.
// py: sdk/python/bittensor/reads/root.py:395-420
pub async fn basket_trading_status<V: View + ?Sized>(
    view: &V,
    hotkey_ss58: AccountId,
) -> Result<BasketTradingStatus, ReadError> {
    let snapshot = view.pin().await?;
    let row: TradingRow = model(
        snapshot
            .call_dyn(
                "BetaBasketRuntimeApi",
                "get_basket_trading_status",
                &[Value::Str(hotkey_ss58.to_string())],
            )
            .await?,
        "get_basket_trading_status",
    )?;
    let symbols = snapshot.client().token_symbols().await;
    let amount = |rao| owner::contextual_balance(rao, NetUid::ROOT, &symbols);
    Ok(BasketTradingStatus {
        enabled: row.enabled,
        frozen: row.frozen,
        refill_blocks: row.refill_blocks,
        refill_per_block_tao: amount(row.budget_tao.checked_div(row.refill_blocks).unwrap_or(0)),
        used_tao: amount(row.budget_tao.saturating_sub(row.tao_available)),
        budget_tao: amount(row.budget_tao),
        remaining_tao: amount(row.tao_available.min(row.budget_tao)),
    })
}

/// Chain-computed payout for redeeming beta shares directly to free TAO.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BasketRedeemPreview {
    /// Validator whose fund holds the beta.
    pub hotkey: AccountId,
    /// All shares owed to the holder in native raw units.
    pub owed_shares_raw: u64,
    /// All shares owed to the holder as beta tokens.
    pub owed_beta: f64,
    /// Shares included in this preview in native raw units.
    pub shares_raw: u64,
    /// Shares included in this preview as beta tokens.
    pub beta: f64,
    /// Shares the holder would keep in native raw units.
    pub remaining_shares_raw: u64,
    /// Shares the holder would keep as beta tokens.
    pub remaining_beta: f64,
    /// Pro-rata entitlement before skipping dust.
    pub gross_tao: DynBalance,
    /// TAO the redemption would credit to free balance.
    pub redeemable_tao: DynBalance,
    /// Estimated TAO left behind because a slice is too small to sell.
    pub forfeited_tao_est: DynBalance,
    /// Fund rows scanned.
    pub rows: u32,
    /// Rows redeemed or written off.
    pub rows_to_sell: u32,
    /// Rows skipped as dust.
    pub dust_rows: u32,
    /// Rows consolidated into root cash before redemption.
    pub swept: u32,
}

#[derive(Deserialize)]
struct RedeemPreviewRow {
    hotkey: AccountId,
    owed_shares: u64,
    shares: u64,
    gross_tao: u64,
    redeemable_tao: u64,
    forfeited_tao_est: u64,
    rows: u32,
    rows_to_sell: u32,
    dust_rows: u32,
    swept: u32,
}

/// Preview a redemption at one block. Omit the share count to quote all owed shares.
// py: sdk/python/bittensor/reads/root.py:423-471
pub async fn basket_redeem_preview<V: View + ?Sized>(
    view: &V,
    hotkey_ss58: AccountId,
    coldkey_ss58: AccountId,
    shares_raw: Option<u64>,
) -> Result<Option<BasketRedeemPreview>, ReadError> {
    let snapshot = view.pin().await?;
    let Some(value) = snapshot
        .call(
            &api::beta_basket_runtime_api::GET_BASKET_REDEEM_PREVIEW,
            (hotkey_ss58, coldkey_ss58, shares_raw),
        )
        .await?
    else {
        return Ok(None);
    };
    let row: RedeemPreviewRow = model(value, "get_basket_redeem_preview")?;
    let remaining_shares_raw = row.owed_shares.saturating_sub(row.shares);
    let symbols = snapshot.client().token_symbols().await;
    let tao = |rao| owner::contextual_balance(rao, NetUid::ROOT, &symbols);
    let beta = rtao_primitives::pyfmt::rao_to_f64;
    Ok(Some(BasketRedeemPreview {
        hotkey: row.hotkey,
        owed_shares_raw: row.owed_shares,
        owed_beta: beta(row.owed_shares),
        shares_raw: row.shares,
        beta: beta(row.shares),
        remaining_shares_raw,
        remaining_beta: beta(remaining_shares_raw),
        gross_tao: tao(row.gross_tao),
        redeemable_tao: tao(row.redeemable_tao),
        forfeited_tao_est: tao(row.forfeited_tao_est),
        rows: row.rows,
        rows_to_sell: row.rows_to_sell,
        dust_rows: row.dust_rows,
        swept: row.swept,
    }))
}

/// Minimal subnet listing record with a TAO-denominated registration burn.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SubnetInfo {
    /// Native subnet identity.
    pub netuid: NetUid,
    /// Blocks per epoch.
    pub tempo: u16,
    /// TAO burned to register a neuron.
    pub burn: DynBalance,
    /// Current number of neurons.
    pub neuron_count: u16,
    /// Reporting lifecycle, including deferred dissolution.
    pub state: Option<crate::SubnetLifecycleState>,
    /// Whether the pool receives emissions, independent of lifecycle.
    pub pool_emission_enabled: bool,
}

/// Tempo, burn and neuron count fetched together at one immutable block.
// py: sdk/python/bittensor/reads/subnets.py:138-161
pub async fn subnet<V: View + ?Sized>(view: &V, netuid: NetUid) -> Result<SubnetInfo, ReadError> {
    let snapshot = view.pin().await?;
    let state = super::lifecycle::subnet_state(&snapshot, netuid).await?;
    let (tempo, burn, neuron_count, pool_emission_enabled) = snapshot
        .fetch((
            st::TEMPO.at((netuid,)),
            st::BURN.at((netuid,)),
            st::SUBNETWORK_N.at((netuid,)),
            st::SUBNET_EMISSION_ENABLED.at((netuid,)),
        ))
        .await?;
    Ok(SubnetInfo {
        netuid,
        tempo,
        burn: DynBalance::from_rao(burn.0, NetUid::ROOT),
        neuron_count,
        state,
        pool_emission_enabled,
    })
}

/// All reportable subnets in native netuid order, using lifecycle and four map scans.
///
/// Missing entries in the tempo, burn and count maps produce zero, rather than
/// a storage metadata default. Old runtimes use per-subnet lifecycle fallback.
// py: sdk/python/bittensor/reads/subnets.py:164-192
pub async fn subnets<V: View + ?Sized>(view: &V) -> Result<Vec<SubnetInfo>, ReadError> {
    let snapshot = view.pin().await?;
    let states = super::lifecycle::subnet_states(&snapshot).await?;
    let (emission, tempos, burns, counts) = futures::try_join!(
        snapshot
            .storage_iter(&st::SUBNET_EMISSION_ENABLED, ())
            .try_collect::<Vec<_>>(),
        snapshot
            .storage_iter(&st::TEMPO, ())
            .try_collect::<Vec<_>>(),
        snapshot.storage_iter(&st::BURN, ()).try_collect::<Vec<_>>(),
        snapshot
            .storage_iter(&st::SUBNETWORK_N, ())
            .try_collect::<Vec<_>>(),
    )?;
    let netuids: BTreeSet<_> = states.keys().copied().collect();
    let emission = emission
        .into_iter()
        .map(|(keys, value)| {
            Ok((
                subnet_key(&keys, "SubtensorModule.SubnetEmissionEnabled")?,
                value,
            ))
        })
        .collect::<Result<BTreeMap<_, _>, ReadError>>()?;
    let tempos = tempos
        .into_iter()
        .map(|(keys, value)| Ok((subnet_key(&keys, "SubtensorModule.Tempo")?, value)))
        .collect::<Result<BTreeMap<_, _>, ReadError>>()?;
    let burns = burns
        .into_iter()
        .map(|(keys, value)| Ok((subnet_key(&keys, "SubtensorModule.Burn")?, value.0)))
        .collect::<Result<BTreeMap<_, _>, ReadError>>()?;
    let counts = counts
        .into_iter()
        .map(|(keys, value)| Ok((subnet_key(&keys, "SubtensorModule.SubnetworkN")?, value)))
        .collect::<Result<BTreeMap<_, _>, ReadError>>()?;
    Ok(netuids
        .into_iter()
        .map(|netuid| SubnetInfo {
            netuid,
            tempo: tempos.get(&netuid).copied().unwrap_or(0),
            burn: DynBalance::from_rao(burns.get(&netuid).copied().unwrap_or(0), NetUid::ROOT),
            neuron_count: counts.get(&netuid).copied().unwrap_or(0),
            state: states.get(&netuid).copied(),
            pool_emission_enabled: emission.get(&netuid).copied().unwrap_or(true),
        })
        .collect())
}

/// Everything the subnet listing shows, keyed by subnet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubnetListing {
    /// Added subnets in native order, as [`subnets`] returns them.
    pub subnets: Vec<SubnetInfo>,
    /// Non-empty identity names, as [`owner::subnet_names`] returns them.
    pub names: BTreeMap<NetUid, String>,
    /// Neuron capacity of each subnet that records one.
    pub max_uids: BTreeMap<NetUid, u16>,
    /// TAO injected per block, in rao, for each subnet that records it.
    pub tao_in_emission: BTreeMap<NetUid, u64>,
    /// Recorded EMA TAO flows, as [`subnet_tao_flows`] returns them.
    pub tao_flows: BTreeMap<NetUid, f64>,
}

/// The subnet listing from one map scan plus one coalesced lookup (rtao addition).
///
/// Python scans each per-subnet map completely, which on a paced public
/// endpoint costs a key page and a value query per map. Here only
/// reporting lifecycle is scanned; every other column is looked up by netuid in a
/// single coalesced query at the same block. Values match the scans exactly:
/// an absent entry stays absent rather than taking the storage default.
pub async fn subnet_listing<V: View + ?Sized>(view: &V) -> Result<SubnetListing, ReadError> {
    let snapshot = view.pin().await?;
    let states = super::lifecycle::subnet_states(&snapshot).await?;
    let netuids: BTreeSet<_> = states.keys().copied().collect();
    const COLUMNS: usize = 8;
    let mut plan = rtao_client::PresencePlan::new();
    for &netuid in &netuids {
        plan.push(st::TEMPO.at((netuid,)));
        plan.push(st::BURN.at((netuid,)));
        plan.push(st::SUBNETWORK_N.at((netuid,)));
        plan.push(st::MAX_ALLOWED_UIDS.at((netuid,)));
        plan.push(st::SUBNET_TAO_IN_EMISSION.at((netuid,)));
        plan.push(st::SUBNET_EMA_TAO_FLOW.at((netuid,)));
        plan.push(st::SUBNET_IDENTITIES_V3.at((netuid,)));
        plan.push(st::SUBNET_EMISSION_ENABLED.at((netuid,)));
    }
    let raw = snapshot.fetch(plan).await?;
    let runtime = &snapshot.block().runtime;
    let mut listing = SubnetListing::default();
    for (&netuid, row) in netuids.iter().zip(raw.chunks(COLUMNS)) {
        let [
            tempo,
            burn,
            count,
            max,
            emission,
            flow,
            identity,
            pool_enabled,
        ] = row
        else {
            return Err(surface("SubnetListing", "coalesced row is incomplete"));
        };
        let tempo = tempo
            .as_deref()
            .map(|raw| rtao_client::decode_present(runtime, &st::TEMPO, raw))
            .transpose()?;
        let burn = burn
            .as_deref()
            .map(|raw| rtao_client::decode_present(runtime, &st::BURN, raw))
            .transpose()?;
        let count = count
            .as_deref()
            .map(|raw| rtao_client::decode_present(runtime, &st::SUBNETWORK_N, raw))
            .transpose()?;
        if let Some(raw) = max.as_deref() {
            listing.max_uids.insert(
                netuid,
                rtao_client::decode_present(runtime, &st::MAX_ALLOWED_UIDS, raw)?,
            );
        }
        if let Some(raw) = emission.as_deref() {
            let value = rtao_client::decode_present(runtime, &st::SUBNET_TAO_IN_EMISSION, raw)?;
            listing.tao_in_emission.insert(netuid, value.0);
        }
        if let Some(raw) = flow.as_deref() {
            let (_, ema) = rtao_client::decode_present(runtime, &st::SUBNET_EMA_TAO_FLOW, raw)?;
            listing.tao_flows.insert(netuid, ema.to_f64());
        }
        if let Some(raw) = identity.as_deref() {
            let record = owner::normalize_identity(rtao_client::decode_present(
                runtime,
                &st::SUBNET_IDENTITIES_V3,
                raw,
            )?)?;
            if let Some(name) = record
                .get("subnet_name")
                .and_then(serde_json::Value::as_str)
                .filter(|name| !name.is_empty())
            {
                listing.names.insert(netuid, name.to_owned());
            }
        }
        listing.subnets.push(SubnetInfo {
            netuid,
            tempo: tempo.unwrap_or(0),
            burn: DynBalance::from_rao(burn.map_or(0, |burn| burn.0), NetUid::ROOT),
            neuron_count: count.unwrap_or(0),
            state: states.get(&netuid).copied(),
            pool_emission_enabled: pool_enabled
                .as_deref()
                .map(|raw| rtao_client::decode_present(runtime, &st::SUBNET_EMISSION_ENABLED, raw))
                .transpose()?
                .unwrap_or(true),
        });
    }
    Ok(listing)
}

/// Recorded signed EMA TAO flows in rao per block, retaining fractional rao.
// py: sdk/python/bittensor/reads/subnets.py:214-233
pub async fn subnet_tao_flows<V: View + ?Sized>(
    view: &V,
) -> Result<BTreeMap<NetUid, f64>, ReadError> {
    let snapshot = view.pin().await?;
    let rows = snapshot
        .storage_iter(&st::SUBNET_EMA_TAO_FLOW, ())
        .try_collect::<Vec<_>>()
        .await?;
    let mut flows = BTreeMap::new();
    for (keys, (_, ema)) in rows {
        flows.insert(
            subnet_key(&keys, "SubtensorModule.SubnetEmaTaoFlow")?,
            ema.to_f64(),
        );
    }
    Ok(flows)
}

/// Current dynamic TAO cost to register a new subnet.
// py: sdk/python/bittensor/reads/subnets.py:547-555
pub async fn subnet_registration_cost<V: View + ?Sized>(view: &V) -> Result<DynBalance, ReadError> {
    let amount = view
        .call(
            &api::subnet_registration_runtime_api::GET_NETWORK_REGISTRATION_COST,
            (),
        )
        .await?;
    Ok(DynBalance::from_rao(amount.0, NetUid::ROOT))
}

/// Sparse validator bond matrix with PerU16 fractions, rather than row normalization.
pub type BondMatrix = BTreeMap<Uid, BTreeMap<Uid, f64>>;

fn mechanism_index(netuid: NetUid, mechid: MechId) -> Result<NetUidStorageIndex, ReadError> {
    NetUidStorageIndex::new(netuid, mechid).map_err(|error| ReadError::InvalidParam {
        name: "netuid/mechid".into(),
        reason: error.to_string(),
    })
}

/// Bond fractions in sorted validator order, keeping empty rows and last duplicate targets.
// py: sdk/python/bittensor/reads/weights.py:59-76
pub async fn bonds<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    mechid: MechId,
) -> Result<BondMatrix, ReadError> {
    let index = mechanism_index(netuid, mechid)?;
    let snapshot = view.pin().await?;
    let rows = snapshot
        .storage_iter(&st::BONDS, (index,))
        .try_collect::<Vec<_>>()
        .await?;
    let mut matrix = BTreeMap::new();
    for (keys, row) in rows {
        let uid = u16::try_from(native_key(&keys, "SubtensorModule.Bonds")?)
            .map_err(|error| surface("SubtensorModule.Bonds", error.to_string()))?;
        matrix.insert(
            Uid(uid),
            row.into_iter()
                .map(|(target, value)| {
                    (
                        Uid(target),
                        rtao_primitives::ratio::ratio_fraction("PerU16", i128::from(value))
                            .unwrap_or(0.0),
                    )
                })
                .collect(),
        );
    }
    Ok(matrix)
}

/// One pending encrypted weight commit with its locally computed UTC reveal time.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TimelockedWeightCommit {
    /// Committing validator hotkey.
    pub hotkey: AccountId,
    /// Chain block that accepted the commit.
    pub commit_block: u64,
    /// Native drand reveal round.
    pub reveal_round: u64,
    /// UTC publication time of the positive reveal round.
    #[serde(serialize_with = "serialize_reveal_time")]
    pub reveals_at: OffsetDateTime,
    /// Python-compatible `0x` ciphertext string.
    pub ciphertext: String,
}

fn serialize_reveal_time<S: Serializer>(
    value: &OffsetDateTime,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&isoformat_utc(*value))
}

/// Pending commit rows grouped by sorted epoch, preserving commit order within each row.
// py: sdk/python/bittensor/reads/weights.py:89-113
pub async fn timelocked_weight_commits<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    mechid: MechId,
) -> Result<BTreeMap<u64, Vec<TimelockedWeightCommit>>, ReadError> {
    let index = mechanism_index(netuid, mechid)?;
    let snapshot = view.pin().await?;
    let rows = snapshot
        .storage_iter(&st::TIMELOCKED_WEIGHT_COMMITS, (index,))
        .try_collect::<Vec<_>>()
        .await?;
    let mut out = BTreeMap::new();
    for (keys, commits) in rows {
        let epoch = native_key(&keys, "SubtensorModule.TimelockedWeightCommits")?;
        let records = commits
            .into_iter()
            .map(|(hotkey, commit_block, ciphertext, reveal_round)| {
                Ok(TimelockedWeightCommit {
                    hotkey,
                    commit_block,
                    reveal_round,
                    reveals_at: rtao_primitives::drand::reveal_time(reveal_round).map_err(
                        |error| {
                            surface("SubtensorModule.TimelockedWeightCommits", error.to_string())
                        },
                    )?,
                    ciphertext: format!("0x{}", hex::encode(ciphertext)),
                })
            })
            .collect::<Result<Vec<_>, ReadError>>()?;
        out.insert(epoch, records);
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // Invalid historical model fixtures must fail these assertions.
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pricing_projection_accepts_missing_historical_fields_and_full_native_bits() {
        let page: PricingPage = serde_json::from_value(json!({
            "pricing": [{"hotkey": AccountId([8; 32]), "spot_price": {"bits": u128::MAX}}],
            "next": null,
        }))
        .unwrap();
        let rows: Vec<_> = project_pricing_rows(page.pricing.unwrap_or_default())
            .unwrap()
            .into_values()
            .collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].spot_price,
            u128::MAX as f64 / 18446744073709551616.0
        );
        assert_eq!(rows[0].display_price, 0.0);
        assert_eq!(rows[0].display_shares, 0.0);
        assert_eq!(rows[0].first_block, 0);
        assert!(!rows[0].provisional);
        assert!(page.next.is_none());
    }

    #[test]
    fn pricing_pages_keep_prior_rows_when_later_arrays_are_null_or_missing() {
        let hotkey = AccountId([8; 32]);
        let pages = [
            json!({"pricing": [{"hotkey": hotkey, "spot_price": 1u128 << 63}], "next": hotkey}),
            json!({"pricing": null, "next": AccountId([9; 32])}),
            json!({"next": null}),
        ];
        let mut rows = Vec::new();
        for page in pages {
            let page: PricingPage = serde_json::from_value(page).unwrap();
            rows.extend(page.pricing.unwrap_or_default());
        }
        let pricing = project_pricing_rows(rows).unwrap();
        assert_eq!(pricing.len(), 1);
        assert_eq!(pricing[&hotkey].spot_price, 0.5);
    }

    #[test]
    fn pricing_projection_refuses_malformed_presented_rows_without_returning_partial_pricing() {
        let rows = vec![
            json!({"hotkey": AccountId([8; 32]), "spot_price": {"bits": 1u128 << 63}}),
            json!({"hotkey": AccountId([9; 32]), "spot_price": "not fixed point"}),
        ];
        assert!(matches!(
            project_pricing_rows(rows),
            Err(ReadError::SurfaceChanged {
                descriptor: "get_all_beta_pricing",
                ..
            })
        ));
    }
}
