// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/_money.py @ b6a81d144078eac18bd25c3af7cb31579bb670f3 (Apache-2.0); modified by rtao.
//! Gamma amounts: exact decimal strings and the chain's units.
//!
//! Gamma is not a [`Balance`] unit. Python keeps a gamma amount as an exact
//! decimal string (`"1.5"`) and converts it to the chain's units,
//! [`GAMMA_UNITS`](crate::gamma::GAMMA_UNITS) per gamma, only when composing
//! a call.

use std::fmt;

use num_bigint::Sign;
use num_traits::{ToPrimitive, Zero};

use crate::python::{parse_decimal, ten_pow};

/// Chain units per gamma (`settings.GAMMA_UNITS`).
pub const GAMMA_UNITS: u128 = 1_000_000_000;

/// Sentinel accepted by opt-in gamma fields: "use everything available".
pub const ALL: &str = "all";

/// A gamma amount that is not a finite, non-negative 9-decimal number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GammaAmountError(String);

impl GammaAmountError {
    /// Python's message.
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for GammaAmountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GammaAmountError {}

// py: sdk/python/bittensor/intents/_money.py:89-103
/// Normalize a gamma amount (a number's text or a decimal string) to an exact
/// decimal string; `"all"` only when `allow_all`.
pub fn gamma_amount(value: &str, allow_all: bool) -> Result<String, GammaAmountError> {
    if allow_all && value.trim().eq_ignore_ascii_case(ALL) {
        return Ok(ALL.into());
    }
    chain_units(value).map(|units| gamma_from_units(u128::from(units)))
}

fn chain_units(value: &str) -> Result<u64, GammaAmountError> {
    if value.trim().eq_ignore_ascii_case(ALL) {
        return Err(GammaAmountError(
            "gamma amount does not accept 'all'.".into(),
        ));
    }
    let shown = crate::pyfmt::string_repr(value);
    let finite = || {
        GammaAmountError(format!(
            "gamma amount must be a finite number, got {shown}."
        ))
    };
    let lower = value.trim().to_ascii_lowercase();
    let lower = lower.trim_start_matches(['+', '-']);
    let special = matches!(lower, "inf" | "infinity" | "nan" | "snan")
        || lower.starts_with("nan")
        || lower.starts_with("snan");
    let range = || {
        GammaAmountError(format!(
            "gamma amount must be non-negative with at most 9 decimals, got {shown}."
        ))
    };
    if special {
        return Err(range());
    }
    if value.contains('_') {
        return Err(finite());
    }
    let exact = parse_decimal(value).ok_or_else(finite)?;
    // Match the shared decimal policy's exponent bound before allocating powers.
    if exact.exponent.unsigned_abs() > 1000 {
        return Err(GammaAmountError("decimal exponent out of range".into()));
    }
    if exact.coefficient.sign() == Sign::Minus {
        return Err(range());
    }
    // units = amount * 10^9 must be integral.
    let shifted = exact.exponent + 9;
    let units = if shifted >= 0 {
        exact.coefficient * ten_pow(shifted.unsigned_abs()).ok_or_else(range)?
    } else {
        let divisor = ten_pow(shifted.unsigned_abs()).ok_or_else(range)?;
        if !(&exact.coefficient % &divisor).is_zero() {
            return Err(range());
        }
        exact.coefficient / divisor
    };
    units
        .to_u64()
        .ok_or_else(|| GammaAmountError("gamma amount exceeds u64".into()))
}

/// A gamma amount for an exact JSON number or decimal string.
pub fn gamma_amount_json(
    value: &serde_json::Value,
    allow_all: bool,
) -> Result<String, GammaAmountError> {
    match value {
        serde_json::Value::String(text) => gamma_amount(text, allow_all),
        serde_json::Value::Number(number) => gamma_amount(&number.to_string(), allow_all),
        other => Err(GammaAmountError(format!(
            "gamma amount must be a finite number, got {}.",
            match other {
                serde_json::Value::Bool(true) => "True".into(),
                serde_json::Value::Bool(false) => "False".into(),
                serde_json::Value::Null => "None".into(),
                other => other.to_string(),
            }
        ))),
    }
}

// py: sdk/python/bittensor/intents/_money.py:106-108
/// A normalized gamma amount from [`gamma_amount`] in the chain's units.
pub fn gamma_units(amount: &str) -> Result<u128, GammaAmountError> {
    chain_units(amount).map(u128::from)
}

// py: sdk/python/bittensor/intents/_money.py:111-113
/// The chain's gamma units as an exact decimal string, the inverse of
/// [`gamma_units`]. Derived totals can also be formatted as `u128`.
pub fn gamma_from_units(units: u128) -> String {
    let whole = units / GAMMA_UNITS;
    let fraction = units % GAMMA_UNITS;
    if fraction == 0 {
        return whole.to_string();
    }
    let fraction = format!("{fraction:09}");
    format!("{whole}.{}", fraction.trim_end_matches('0'))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // Fixtures name exact expected results.
    use super::*;

    #[test]
    fn amounts_normalize_like_python_decimal() {
        for (input, expected) in [
            ("1", "1"),
            ("1.50", "1.5"),
            (" 0.000000001 ", "0.000000001"),
            ("1e3", "1000"),
            ("1.5E-3", "0.0015"),
            ("0", "0"),
            ("0.0", "0"),
            ("ALL", "all"),
        ] {
            assert_eq!(gamma_amount(input, true).unwrap(), expected, "{input}");
        }
        for input in ["-1", "0.0000000001", "nan", "inf", "-Infinity"] {
            assert!(
                gamma_amount(input, false)
                    .unwrap_err()
                    .message()
                    .contains("non-negative with at most 9 decimals"),
                "{input}"
            );
        }
        for input in ["", "abc", "1..2", "1_000", "_1", "1e"] {
            assert!(
                gamma_amount(input, false)
                    .unwrap_err()
                    .message()
                    .contains("finite number"),
                "{input}"
            );
        }
        assert_eq!(
            gamma_amount("all", false).unwrap_err().message(),
            "gamma amount does not accept 'all'."
        );
    }

    #[test]
    fn units_round_trip() {
        assert_eq!(gamma_units("1.5").unwrap(), 1_500_000_000);
        assert_eq!(gamma_units("0.000000001").unwrap(), 1);
        assert_eq!(gamma_from_units(1_500_000_000), "1.5");
        assert_eq!(gamma_from_units(2_000_000_000), "2");
        assert_eq!(gamma_from_units(123), "0.000000123");
        assert_eq!(gamma_from_units(0), "0");
        let maximum = "18446744073.709551615";
        assert_eq!(gamma_amount(maximum, false).unwrap(), maximum);
        assert_eq!(gamma_units(maximum).unwrap(), u128::from(u64::MAX));
        assert_eq!(gamma_from_units(u128::from(u64::MAX)), maximum);
        assert!(gamma_amount("18446744073.709551616", false).is_err());
        assert!(gamma_units("18446744073.709551616").is_err());
        assert!(gamma_amount("1e1001", false).is_err());
        assert!(gamma_amount("0e-1001", false).is_err());
        assert_eq!(
            gamma_amount_json(&serde_json::json!(0.1), false).unwrap(),
            "0.1"
        );
        assert_eq!(
            gamma_amount_json(&serde_json::json!(3), false).unwrap(),
            "3"
        );
    }
}
