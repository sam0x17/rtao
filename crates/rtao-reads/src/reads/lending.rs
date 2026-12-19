// Derived from RaoFoundation/subtensor sdk/python/bittensor/reads/lending.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
//! Pinned lending parameters, markets, positions and quotes.

use rtao_client::{ClientError, Snapshot, View, ViewExt};
use rtao_core::{DynValue, codec::Value as ScaleValue};
use rtao_primitives::{AccountId, DynBalance, IntoCoreValue, NetUid, Symbol};
use rtao_runtime::{runtime_apis::lending_runtime_api as api, storage::lending as st};
use serde_json::{Value, json};

use super::m6_staking::quote_rao;
use crate::ReadError;

const SURFACE: &str = "LendingRuntimeApi.params";

fn invalid(detail: &str) -> ReadError {
    ReadError::SurfaceChanged {
        descriptor: SURFACE,
        detail: detail.into(),
    }
}

fn group<'a>(
    record: &'a Value,
    name: &str,
) -> Result<&'a serde_json::Map<String, Value>, ReadError> {
    record[name]
        .as_object()
        .ok_or_else(|| invalid(&format!("{name} parameter group is missing")))
}

fn flag(record: &Value, name: &str) -> Result<bool, ReadError> {
    record[name]
        .as_bool()
        .ok_or_else(|| invalid(&format!("{name} is not a boolean")))
}

/// All parameter groups and switches, read at a single block.
pub async fn lending_params<V: View + ?Sized>(view: &V) -> Result<Value, ReadError> {
    let snapshot = view.pin().await?;
    let runtime = &snapshot.block().runtime;
    let (current, longs) = if runtime.runtime_api_version(API) == Some(1) {
        // Both parameter methods predate the v2 market addition.
        (
            snapshot.call_dyn(API, "params", &[]).await?.to_json(),
            snapshot.call_dyn(API, "long_params", &[]).await?.to_json(),
        )
    } else {
        (
            snapshot.call(&api::PARAMS, ()).await?.to_json(),
            snapshot.call(&api::LONG_PARAMS, ()).await?.to_json(),
        )
    };
    let funding = if runtime.storage_entry("Lending", "ShortFunding").is_some() {
        let value = snapshot.fetch(st::SHORT_FUNDING.at(())).await?.to_json();
        match value {
            Value::Null => "lift",
            value if value.as_str() == Some("Lift") || value.get("Lift").is_some() => "lift",
            value if value.as_str() == Some("Mint") || value.get("Mint").is_some() => "mint",
            _ => return Err(invalid("ShortFunding is neither Lift nor Mint")),
        }
    } else {
        "mint"
    };
    let short_yield = if runtime
        .storage_entry("Lending", "ShortYieldPerRootProportion")
        .is_some()
    {
        snapshot
            .fetch(st::SHORT_YIELD_PER_ROOT_PROPORTION.at(()))
            .await?
    } else {
        2
    };
    let long_yield = if runtime
        .storage_entry("Lending", "LongYieldPerRootProportion")
        .is_some()
    {
        snapshot
            .fetch(st::LONG_YIELD_PER_ROOT_PROPORTION.at(()))
            .await?
    } else {
        2
    };
    let mut parameters = group(&current, "lending")?.clone();
    let minimum = parameters
        .remove("min_notional")
        .and_then(|value| value.as_u64())
        .ok_or_else(|| invalid("min_notional is not an unsigned balance"))?;
    parameters.insert(
        "min_notional_tao".into(),
        json!(DynBalance::from_rao(minimum, NetUid::ROOT)),
    );
    Ok(json!({
        "shorting_enabled": flag(&current, "is_shorting_enabled")?,
        "short_funding": funding,
        "short_yield_per_root_proportion": short_yield,
        "longing_enabled": flag(&longs, "is_longing_enabled")?,
        "buy_longing_enabled": flag(&longs, "is_buy_longing_enabled")?,
        "long_yield_per_root_proportion": long_yield,
        "short": group(&current, "short")?,
        "long": group(&longs, "long")?,
        "lending": parameters,
    }))
}

const API: &str = "LendingRuntimeApi";

async fn market_at(snapshot: &Snapshot, netuid: NetUid) -> Result<Option<Value>, ReadError> {
    match snapshot.call(&api::MARKET_V2, (netuid,)).await {
        Ok(market) => Ok(market.map(|value| value.to_json())),
        Err(ClientError::RuntimeApiUnavailable { .. } | ClientError::ApiVersion { .. }) => {
            let legacy = snapshot
                .call_dyn(API, "market", &[netuid.into_core_value()])
                .await?
                .to_json();
            Ok((!legacy.is_null()).then_some(legacy))
        }
        Err(error) => Err(error.into()),
    }
}

/// Exact runtime market inputs for sizing a new position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarketSizing {
    /// Maximum additional TAO rao a position can borrow.
    pub long_cap_room: u64,
    /// Base yearly short rate, in basis points.
    pub short_base_rate_bps: u64,
    /// Base yearly long rate, in basis points.
    pub long_base_rate_bps: u64,
}

/// Read market sizing at the pinned block, or `None` for a missing subnet.
pub async fn market_sizing<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
) -> Result<Option<MarketSizing>, ReadError> {
    let snapshot = view.pin().await?;
    let market = market_at(&snapshot, netuid).await?;
    market
        .map(|market| {
            let fields = Fields::new("LendingRuntimeApi.market", &market);
            Ok(MarketSizing {
                long_cap_room: fields.uint("long_cap_room")?,
                short_base_rate_bps: fields.uint("base_rate_bps")?,
                long_base_rate_bps: fields.uint("long_base_rate_bps")?,
            })
        })
        .transpose()
}

/// One subnet's pool, open interest, remaining room and lending rates.
pub async fn lending_market<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
) -> Result<Option<Value>, ReadError> {
    let snapshot = view.pin().await?;
    let market = market_at(&snapshot, netuid).await?;
    let Some(market) = market else {
        return Ok(None);
    };
    let fields = Fields::new("LendingRuntimeApi.market", &market);
    let balances = Balances::new(&snapshot, netuid).await;
    let price = &market["spot_price"];
    let bits = price.get("bits").unwrap_or(price);
    let bits: u128 = bits
        .as_u64()
        .map(u128::from)
        .or_else(|| bits.as_str().and_then(|text| text.parse().ok()))
        .or_else(|| bits.as_number().and_then(|number| number.as_u128()))
        .ok_or_else(|| fields.invalid("spot_price", "an unsigned U64F64 value"))?;
    let short_yield = fields.uint("staker_yield_bps")?;
    let long_yield = if market.get("long_staker_yield_bps").is_some() {
        fields.uint("long_staker_yield_bps")?
    } else {
        short_yield
    };
    Ok(Some(json!({
        "netuid": netuid,
        "in_emission_set": fields.flag("in_emission_set")?,
        "is_dissolving": fields.flag("is_dissolving")?,
        "pool_tao": balances.tao(fields.uint("pool_tao")?),
        "pool_alpha": balances.alpha(fields.uint("pool_alpha")?),
        "spot_price": bits as f64 / (1u128 << 64) as f64,
        "staker_yield_bps": short_yield,
        "long_staker_yield_bps": long_yield,
        "short_base_rate_bps": fields.uint("base_rate_bps")?,
        "short_alpha_owed": balances.alpha(fields.uint("synthetic_outstanding")?),
        "short_proceeds_tao": balances.tao(fields.uint("short_proceeds_total")?),
        "short_room_tao": balances.tao(fields.uint("cap_room")?),
        "residual_alpha": balances.alpha(fields.uint("residual_alpha")?),
        "long_base_rate_bps": fields.uint("long_base_rate_bps")?,
        "long_borrowed_tao": balances.tao(fields.uint("long_lift_total")?),
        "long_room_tao": balances.tao(fields.uint("long_cap_room")?),
    })))
}

/// A coldkey's short on one subnet.
pub async fn short_position<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    coldkey_ss58: AccountId,
) -> Result<Option<Value>, ReadError> {
    position(view, netuid, coldkey_ss58, "position", short_record).await
}

/// All of a coldkey's shorts in runtime order.
pub async fn short_positions<V: View + ?Sized>(
    view: &V,
    coldkey_ss58: AccountId,
) -> Result<Vec<Value>, ReadError> {
    positions(view, coldkey_ss58, "positions_of", short_record).await
}

/// A coldkey's borrow on one subnet.
pub async fn long_position<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    coldkey_ss58: AccountId,
) -> Result<Option<Value>, ReadError> {
    position(view, netuid, coldkey_ss58, "long_position", long_record).await
}

/// All of a coldkey's borrows in runtime order.
pub async fn long_positions<V: View + ?Sized>(
    view: &V,
    coldkey_ss58: AccountId,
) -> Result<Vec<Value>, ReadError> {
    positions(view, coldkey_ss58, "longs_of", long_record).await
}

/// A coldkey's buying long on one subnet.
pub async fn buy_long_position<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    coldkey_ss58: AccountId,
) -> Result<Option<Value>, ReadError> {
    position(view, netuid, coldkey_ss58, "buy_long_position", long_record).await
}

/// All of a coldkey's buying longs in runtime order.
pub async fn buy_long_positions<V: View + ?Sized>(
    view: &V,
    coldkey_ss58: AccountId,
) -> Result<Vec<Value>, ReadError> {
    positions(view, coldkey_ss58, "buy_longs_of", long_record).await
}

type PositionProjector = fn(&Fields<'_>, &Balances) -> Result<Value, ReadError>;

async fn position<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    coldkey: AccountId,
    method: &'static str,
    project: PositionProjector,
) -> Result<Option<Value>, ReadError> {
    let snapshot = view.pin().await?;
    // Old short layouts omit the funding fields. Decode with the pinned metadata.
    let info = snapshot
        .call_dyn(
            API,
            method,
            &[coldkey.into_core_value(), netuid.into_core_value()],
        )
        .await?
        .to_json();
    if info.is_null() {
        return Ok(None);
    }
    Ok(Some(
        position_record(&snapshot, coldkey, method, &info, project).await?,
    ))
}

async fn positions<V: View + ?Sized>(
    view: &V,
    coldkey: AccountId,
    method: &'static str,
    project: PositionProjector,
) -> Result<Vec<Value>, ReadError> {
    let snapshot = view.pin().await?;
    let infos = snapshot
        .call_dyn(API, method, &[coldkey.into_core_value()])
        .await?
        .to_json();
    let list = infos
        .as_array()
        .ok_or_else(|| Fields::new(method, &infos).invalid("positions", "a list"))?;
    let mut records = Vec::with_capacity(list.len());
    for info in list {
        records.push(position_record(&snapshot, coldkey, method, info, project).await?);
    }
    Ok(records)
}

async fn position_record(
    snapshot: &Snapshot,
    coldkey: AccountId,
    method: &'static str,
    info: &Value,
    project: PositionProjector,
) -> Result<Value, ReadError> {
    let info = Fields::new(method, info);
    let position = Fields::new(method, &info.value["position"]);
    let netuid = u16::try_from(info.uint("netuid")?)
        .map(NetUid)
        .map_err(|_| info.invalid("netuid", "a subnet index"))?;
    let balances = Balances::new(snapshot, netuid).await;
    let mut record = project(&info, &balances)?;
    record["netuid"] = json!(netuid);
    record["coldkey"] = json!(coldkey);
    record["rate_bps"] = json!(info.uint("rate_bps")?);
    record["opened_at"] = json!(position.uint("opened_at")?);
    record["charge_by"] = json!(position.uint("charge_by")?);
    record["ends_from"] = json!(info.uint("ends_from")?);
    record["ends_by"] = json!(info.uint("ends_by")?);
    Ok(record)
}

fn short_record(info: &Fields<'_>, balances: &Balances) -> Result<Value, ReadError> {
    let position = Fields::new(info.method, &info.value["position"]);
    let kind = match &position.value["kind"] {
        Value::Null => "mint",
        value if value.as_str() == Some("Mint") || value.get("Mint").is_some() => "mint",
        value if value.as_str() == Some("Lift") || value.get("Lift").is_some() => "lift",
        _ => return Err(position.invalid("kind", "Lift or Mint")),
    };
    let lifted = if position.value["lifted_tao"].is_null() {
        0
    } else {
        position.uint("lifted_tao")?
    };
    Ok(json!({
        "kind": kind,
        "amount_alpha": balances.alpha(position.uint("q")?),
        "proceeds_tao": balances.tao(position.uint("proceeds")?),
        "lifted_tao": balances.tao(lifted),
        "collateral_tao": balances.tao(position.uint("collateral")?),
        "debt_value_tao": balances.tao(info.uint("notional")?),
        "custody": info.text("custody")?,
    }))
}

fn long_record(info: &Fields<'_>, balances: &Balances) -> Result<Value, ReadError> {
    let position = Fields::new(info.method, &info.value["position"]);
    Ok(json!({
        "hotkey": position.text("hotkey")?,
        "amount_tao": balances.tao(position.uint("lifted_tao")?),
        "lifted_alpha": balances.alpha(position.uint("lifted_alpha")?),
        "collateral_alpha": balances.alpha(position.uint("collateral")?),
        "collateral_value_tao": balances.tao(info.uint("sale_value")?),
    }))
}

/// A short opening quote in native TAO rao.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenShortAmounts {
    /// Proceeds from selling the borrowed alpha.
    pub proceeds: u64,
    /// Value of the borrowed alpha at the pre-sale price.
    pub notional: u64,
    /// TAO required from the sale and collateral combined.
    pub cover: u64,
    /// Minimum TAO collateral at the current pool price.
    pub min_collateral: u64,
}

/// Simulate opening a short of an exact chain-unit alpha amount.
pub async fn simulate_open_short<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    amount_alpha: u64,
) -> Result<OpenShortAmounts, ReadError> {
    let snapshot = view.pin().await?;
    let method = "quote_open_short";
    let quote = quote_at(
        &snapshot,
        method,
        &[netuid.into_core_value(), amount_alpha.into_core_value()],
    )
    .await?;
    let fields = Fields::new(method, &quote);
    Ok(OpenShortAmounts {
        proceeds: fields.uint("proceeds")?,
        notional: fields.uint("notional")?,
        cover: fields.uint("cover")?,
        min_collateral: fields.uint("min_collateral")?,
    })
}

/// Quote a new short and its minimum TAO collateral.
pub async fn quote_open_short<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    amount_alpha: f64,
) -> Result<Value, ReadError> {
    let amount = quote_rao(amount_alpha, "amount_alpha")?;
    let snapshot = view.pin().await?;
    let quote = simulate_open_short(&snapshot, netuid, amount).await?;
    let balances = Balances::new(&snapshot, netuid).await;
    Ok(json!({
        "netuid": netuid,
        "amount_alpha": balances.alpha(amount),
        "proceeds_tao": balances.tao(quote.proceeds),
        "debt_value_tao": balances.tao(quote.notional),
        "cover_tao": balances.tao(quote.cover),
        "min_collateral_tao": balances.tao(quote.min_collateral),
    }))
}

/// A short settlement in native rao, before applying a buyback limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloseShortAmounts {
    /// Interest burned from the locked collateral.
    pub interest: u64,
    /// TAO needed to buy back the shorted alpha.
    pub buyback_cost: u64,
    /// TAO refunded to the holder.
    pub refund: u64,
}

/// Simulate a short close at the supplied view and retain the exact chain amounts.
pub async fn simulate_close_short<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    coldkey: AccountId,
) -> Result<CloseShortAmounts, ReadError> {
    let snapshot = view.pin().await?;
    let method = "quote_close_short";
    let quote = close_quote(&snapshot, method, netuid, coldkey).await?;
    let fields = Fields::new(method, &quote);
    Ok(CloseShortAmounts {
        interest: fields.uint("interest")?,
        buyback_cost: fields.uint("cost")?,
        refund: fields.uint("refund")?,
    })
}

/// Quote the interest, buyback and refund for a short.
pub async fn quote_close_short<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    coldkey_ss58: AccountId,
) -> Result<Value, ReadError> {
    let quote = simulate_close_short(view, netuid, coldkey_ss58).await?;
    Ok(json!({
        "netuid": netuid,
        "interest_tao": DynBalance::from_rao(quote.interest, NetUid::ROOT),
        "buyback_cost_tao": DynBalance::from_rao(quote.buyback_cost, NetUid::ROOT),
        "refund_tao": DynBalance::from_rao(quote.refund, NetUid::ROOT),
    }))
}

/// Quote a borrow and its alpha collateral requirement.
pub async fn quote_open_long<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    amount_tao: f64,
    collateral_alpha: f64,
) -> Result<Value, ReadError> {
    open_long_quote(view, netuid, amount_tao, collateral_alpha, false).await
}

/// Quote a buying long and its alpha collateral requirement.
pub async fn quote_open_buy_long<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    amount_tao: f64,
    collateral_alpha: f64,
) -> Result<Value, ReadError> {
    open_long_quote(view, netuid, amount_tao, collateral_alpha, true).await
}

/// A borrow or buying-long opening quote in chain units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenLongAmounts {
    /// Alpha taken out of the pool with the borrowed TAO.
    pub lifted_alpha: u64,
    /// Required combined alpha cover. `u64::MAX` means no cover can suffice.
    pub required_alpha: u64,
    /// Alpha bought with the borrowed TAO, for buying longs.
    pub bought_alpha: Option<u64>,
}

impl OpenLongAmounts {
    /// Whether the supplied collateral and lifted alpha meet the cover.
    pub fn covered(&self, collateral: u64) -> bool {
        self.required_alpha != u64::MAX
            && u128::from(collateral) + u128::from(self.lifted_alpha)
                >= u128::from(self.required_alpha)
    }
}

/// Simulate opening a borrow or buying long using exact chain-unit amounts.
pub async fn simulate_open_long<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    amount_tao: u64,
    collateral_alpha: u64,
    buying: bool,
) -> Result<OpenLongAmounts, ReadError> {
    let snapshot = view.pin().await?;
    let method = if buying {
        "quote_open_buy_long"
    } else {
        "quote_open_long"
    };
    let quote = quote_at(
        &snapshot,
        method,
        &[
            netuid.into_core_value(),
            amount_tao.into_core_value(),
            collateral_alpha.into_core_value(),
        ],
    )
    .await?;
    let fields = Fields::new(method, &quote);
    Ok(OpenLongAmounts {
        lifted_alpha: fields.uint("lifted_alpha")?,
        required_alpha: fields.uint("required_alpha")?,
        bought_alpha: buying.then(|| fields.uint("alpha_bought")).transpose()?,
    })
}

async fn open_long_quote<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    amount_tao: f64,
    collateral_alpha: f64,
    buying: bool,
) -> Result<Value, ReadError> {
    let amount = quote_rao(amount_tao, "amount_tao")?;
    let collateral = quote_rao(collateral_alpha, "collateral_alpha")?;
    let snapshot = view.pin().await?;
    let quote = simulate_open_long(&snapshot, netuid, amount, collateral, buying).await?;
    let balances = Balances::new(&snapshot, netuid).await;
    let coverable = quote.required_alpha != u64::MAX;
    let mut result = json!({
        "netuid": netuid,
        "amount_tao": balances.tao(amount),
        "lifted_alpha": balances.alpha(quote.lifted_alpha),
        "required_alpha": coverable.then(|| balances.alpha(quote.required_alpha)),
        "min_collateral_alpha": coverable.then(|| balances.alpha(quote.required_alpha.saturating_sub(quote.lifted_alpha))),
        "covered": quote.covered(collateral),
    });
    if let Some(bought) = quote.bought_alpha {
        result["bought_alpha"] = json!(balances.alpha(bought));
    }
    Ok(result)
}

/// Quote closing a borrow and the amount repaid from free TAO.
pub async fn quote_close_long<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    coldkey_ss58: AccountId,
) -> Result<Value, ReadError> {
    close_long_quote(view, netuid, coldkey_ss58, false).await
}

/// Quote closing a buying long and the locked alpha sold for repayment.
pub async fn quote_close_buy_long<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    coldkey_ss58: AccountId,
) -> Result<Value, ReadError> {
    close_long_quote(view, netuid, coldkey_ss58, true).await
}

/// A borrow or buying-long settlement in native chain units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloseLongAmounts {
    /// Interest burned in TAO rao.
    pub interest_tao: u64,
    /// Locked alpha sold to pay interest.
    pub interest_alpha_sold: u64,
    /// Borrowed TAO rao paid back to the pool.
    pub repay_tao: u64,
    /// Alpha returned to the original stake.
    pub collateral_returned_alpha: u64,
    /// Alpha put back into the pool with the borrowed TAO.
    pub lifted_alpha: u64,
    /// Alpha sold to repay a buying long. A borrow pays from free TAO.
    pub repay_alpha_sold: Option<u64>,
}

/// Simulate a borrow or buying-long close and retain the exact chain amounts.
pub async fn simulate_close_long<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    coldkey: AccountId,
    buying: bool,
) -> Result<CloseLongAmounts, ReadError> {
    let snapshot = view.pin().await?;
    let method = if buying {
        "quote_close_buy_long"
    } else {
        "quote_close_long"
    };
    let quote = close_quote(&snapshot, method, netuid, coldkey).await?;
    let fields = Fields::new(method, &quote);
    Ok(CloseLongAmounts {
        interest_tao: fields.uint("interest_burned")?,
        interest_alpha_sold: fields.uint(if buying {
            "interest_alpha_sold"
        } else {
            "alpha_sold"
        })?,
        repay_tao: fields.uint("lifted_tao")?,
        collateral_returned_alpha: fields.uint("collateral_returned")?,
        lifted_alpha: fields.uint("lifted_alpha")?,
        repay_alpha_sold: buying.then(|| fields.uint("alpha_sold")).transpose()?,
    })
}

async fn close_long_quote<V: View + ?Sized>(
    view: &V,
    netuid: NetUid,
    coldkey: AccountId,
    buying: bool,
) -> Result<Value, ReadError> {
    let snapshot = view.pin().await?;
    let quote = simulate_close_long(&snapshot, netuid, coldkey, buying).await?;
    let balances = Balances::new(&snapshot, netuid).await;
    let mut result = json!({
        "netuid": netuid,
        "interest_tao": balances.tao(quote.interest_tao),
        "interest_alpha_sold": balances.alpha(quote.interest_alpha_sold),
        "repay_tao": balances.tao(quote.repay_tao),
        "collateral_returned_alpha": balances.alpha(quote.collateral_returned_alpha),
        "lifted_alpha": balances.alpha(quote.lifted_alpha),
    });
    if let Some(sold) = quote.repay_alpha_sold {
        result["repay_alpha_sold"] = json!(balances.alpha(sold));
    }
    Ok(result)
}

async fn close_quote(
    snapshot: &Snapshot,
    method: &'static str,
    netuid: NetUid,
    coldkey: AccountId,
) -> Result<Value, ReadError> {
    quote_at(
        snapshot,
        method,
        &[coldkey.into_core_value(), netuid.into_core_value()],
    )
    .await
}

async fn quote_at(
    snapshot: &Snapshot,
    method: &'static str,
    args: &[ScaleValue],
) -> Result<Value, ReadError> {
    let quote = snapshot.call_dyn(API, method, args).await?;
    let fields = Fields::new(method, &Value::Null);
    if let ScaleValue::Dict(entries) = quote.as_core() {
        for (key, value) in entries {
            match key {
                ScaleValue::Str(key) if key == "Ok" => {
                    return Ok(DynValue::new(value.clone()).to_json());
                }
                ScaleValue::Str(key) if key == "Err" => {
                    let decode = |detail: String| ReadError::SurfaceChanged {
                        descriptor: method,
                        detail,
                    };
                    let decoded = rtao_core::ops::dispatch_error::decode(
                        snapshot.block().runtime.core(),
                        value,
                    )
                    .map_err(|error| decode(error.to_string()))?;
                    let Some(info) = decoded else {
                        return Err(ReadError::Chain {
                            name: None,
                            message: "dispatch error".to_owned(),
                        });
                    };
                    let message = info
                        .result_message()
                        .map_err(|error| decode(error.to_string()))?;
                    let name = info.name;
                    return Err(match info.pallet {
                        Some(pallet) => ReadError::ModuleDispatch {
                            pallet,
                            name,
                            message,
                        },
                        None => ReadError::Chain {
                            name: Some(name),
                            message,
                        },
                    });
                }
                _ => {}
            }
        }
    }
    Err(fields.invalid("quote", "a dispatch result"))
}

struct Fields<'a> {
    method: &'static str,
    value: &'a Value,
}

impl<'a> Fields<'a> {
    fn new(method: &'static str, value: &'a Value) -> Self {
        Self { method, value }
    }

    fn invalid(&self, field: &str, expected: &str) -> ReadError {
        ReadError::SurfaceChanged {
            descriptor: self.method,
            detail: format!("{field} is not {expected}"),
        }
    }

    fn uint(&self, name: &str) -> Result<u64, ReadError> {
        self.value[name]
            .as_u64()
            .ok_or_else(|| self.invalid(name, "an unsigned integer"))
    }

    fn flag(&self, name: &str) -> Result<bool, ReadError> {
        self.value[name]
            .as_bool()
            .ok_or_else(|| self.invalid(name, "a boolean"))
    }

    fn text(&self, name: &str) -> Result<&'a str, ReadError> {
        self.value[name]
            .as_str()
            .ok_or_else(|| self.invalid(name, "a string"))
    }
}

struct Balances {
    netuid: NetUid,
    symbol: Option<Symbol>,
}

impl Balances {
    async fn new(snapshot: &Snapshot, netuid: NetUid) -> Self {
        let symbol = snapshot.balance(0, netuid).await.symbol;
        Self { netuid, symbol }
    }

    fn alpha(&self, rao: u64) -> DynBalance {
        let mut balance = DynBalance::from_rao(rao, self.netuid);
        balance.symbol.clone_from(&self.symbol);
        balance
    }

    fn tao(&self, rao: u64) -> DynBalance {
        DynBalance::from_rao(rao, NetUid::ROOT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_short_defaults_to_mint_with_zero_lifted_tao() -> Result<(), ReadError> {
        let info = json!({
            "position": { "q": 12, "proceeds": 14, "collateral": 15 },
            "notional": 18,
            "custody": "custody",
        });
        let fields = Fields::new("position", &info);
        let balances = Balances {
            netuid: NetUid(7),
            symbol: None,
        };
        let position = short_record(&fields, &balances)?;
        assert_eq!(position["kind"], "mint");
        assert_eq!(
            position["lifted_tao"],
            json!(DynBalance::from_rao(0, NetUid::ROOT))
        );
        Ok(())
    }
}
