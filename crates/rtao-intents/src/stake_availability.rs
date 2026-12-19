// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/staking.py @ 850f2755bb05a3851f948489f0ab27b0645cebce (Apache-2.0); modified by rtao.
//! Decode the runtime's coldkey-wide stake availability.

#[cfg(any(feature = "collateral", feature = "staking"))]
use rtao_client::{View, ViewExt};
use rtao_core::{codec::Value, value_ext::ValueExt};
#[cfg(any(feature = "collateral", feature = "staking"))]
use rtao_primitives::AccountId;
use rtao_primitives::{NetUid, UnitError};
#[cfg(any(feature = "collateral", feature = "staking"))]
use rtao_runtime::runtime_apis::stake_info_runtime_api::GET_STAKE_AVAILABILITY_FOR_COLDKEYS;
use rtao_tx::IntentError;

fn entry<'a>(raw: &'a Value, coldkey: &str, netuid: NetUid) -> Option<&'a Value> {
    let rows = raw.field(coldkey)?;
    let Value::Dict(entries) = rows else {
        return None;
    };
    entries
        .iter()
        .find(|(key, _)| key.as_u128() == Some(u128::from(netuid.0)))
        .map(|(_, row)| row)
        .filter(|row| {
            !matches!(row, Value::Null) && !matches!(row, Value::Dict(fields) if fields.is_empty())
        })
        .or_else(|| rows.field(&netuid.to_string()))
}

fn amount(row: Option<&Value>, name: &str) -> Result<u64, IntentError> {
    match row.and_then(|row| row.field(name)) {
        None | Some(Value::Null) => Ok(0),
        Some(value) => value
            .as_u128()
            .and_then(|value| u64::try_from(value).ok())
            .ok_or_else(|| UnitError::Overflow.into()),
    }
}

#[cfg(feature = "lock")]
pub(crate) fn available_rao(
    raw: &Value,
    coldkey: &str,
    netuid: NetUid,
) -> Result<u64, IntentError> {
    amount(entry(raw, coldkey, netuid), "available")
}

#[cfg(any(feature = "collateral", feature = "staking"))]
pub(crate) fn availability_row(
    raw: &Value,
    coldkey: &str,
    netuid: NetUid,
) -> Result<(u64, u64, u64), IntentError> {
    let row = entry(raw, coldkey, netuid);
    Ok((
        amount(row, "total")?,
        amount(row, "locked")?,
        amount(row, "available")?,
    ))
}

#[cfg(any(feature = "collateral", feature = "staking"))]
pub(crate) async fn availability_rao<V: View + ?Sized>(
    view: &V,
    coldkey: AccountId,
    netuid: NetUid,
    prefix: u16,
) -> Result<(u64, u64, u64), IntentError> {
    let raw = view
        .call(
            &GET_STAKE_AVAILABILITY_FOR_COLDKEYS,
            (vec![coldkey], Some(vec![netuid])),
        )
        .await?;
    availability_row(raw.as_core(), &coldkey.to_ss58(prefix), netuid)
}
