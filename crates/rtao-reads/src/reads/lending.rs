// Derived from RaoFoundation/subtensor sdk/python/bittensor/reads/lending.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.
//! Pinned lending parameters and the switches that govern new positions.

use rtao_client::{View, ViewExt};
use rtao_primitives::{DynBalance, NetUid};
use rtao_runtime::{runtime_apis::lending_runtime_api as api, storage::lending as st};
use serde_json::{Value, json};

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
    let current = snapshot.call(&api::PARAMS, ()).await?.to_json();
    let longs = snapshot.call(&api::LONG_PARAMS, ()).await?.to_json();
    let runtime = &snapshot.block().runtime;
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
