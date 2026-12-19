// Derived from RaoFoundation/subtensor sdk/python/bittensor/intents/lending.py @ 2ef149c0960e9e5495af2833b35574cb4e69ee8a (Apache-2.0); modified by rtao.

use rtao_client::View;
use rtao_primitives::{Ratio, drand::format_duration, pyfmt};
use rtao_reads::reads::{chain::block_time, lending::lending_params};
use rtao_tx::IntentError;

/// A decimal collateral cushion and the matching quote price tolerance.
#[derive(Clone, Copy)]
pub(crate) struct Tolerance {
    fraction: f64,
    numerator: u128,
    denominator: Option<u128>,
}

impl Tolerance {
    pub(crate) fn new(rate: Ratio) -> Result<Self, IntentError> {
        let fraction = rate.get();
        if !(0.0..1.0).contains(&fraction) {
            return Err(IntentError::validation(format!(
                "rate_tolerance must be a fraction in [0, 1), got {} (0.05 = 5%).",
                pyfmt::float_repr(fraction),
            )));
        }
        let text = pyfmt::float_repr(fraction.abs());
        let (mantissa, exponent) = match text.split_once('e') {
            Some((mantissa, exponent)) => (
                mantissa,
                exponent.parse::<i32>().map_err(|_| invalid_tolerance())?,
            ),
            None => (text.as_str(), 0),
        };
        let (whole, tail) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let numerator = format!("{whole}{tail}")
            .parse::<u128>()
            .map_err(|_| invalid_tolerance())?;
        let places =
            u32::try_from(i32::try_from(tail.len()).map_err(|_| invalid_tolerance())? - exponent)
                .map_err(|_| invalid_tolerance())?;
        let denominator = 10u128.checked_pow(places);
        Ok(Self {
            fraction,
            numerator,
            denominator,
        })
    }

    pub(crate) fn percent(self) -> String {
        format!("{:.2}%", self.fraction * 100.0)
    }

    pub(crate) fn with_cushion(self, amount: u64) -> u128 {
        u128::from(amount) + self.cushion_delta(amount, false)
    }

    pub(crate) fn without_cushion(self, amount: u64) -> u64 {
        // floor(x / (1 + t)) = x - ceil(x * t / (1 + t)).
        (u128::from(amount) - self.cushion_delta(amount, true)) as u64
    }

    fn cushion_delta(self, amount: u64, inverse: bool) -> u128 {
        // Python's shortest binary64 decimal has at most 17 significant digits.
        // Its product with u64 fits in u128 even when the divisor does not.
        let product = u128::from(amount) * self.numerator;
        self.denominator
            .map_or(u128::from(product > 0), |denominator| {
                let divisor = denominator + if inverse { self.numerator } else { 0 };
                product.div_ceil(divisor)
            })
    }

    pub(crate) fn minimum_output(self, amount: u64) -> Result<u64, IntentError> {
        let minimum = amount as f64 * (1.0 - self.fraction);
        if minimum >= (1u128 << 64) as f64 {
            return Err(IntentError::validation(
                "the minimum output exceeds native u64 chain units",
            ));
        }
        Ok(minimum as u64)
    }
}

fn invalid_tolerance() -> IntentError {
    IntentError::validation("rate_tolerance does not have a valid decimal representation")
}

pub(crate) fn rate_fact(rate: Option<u64>, paid_from: &str) -> Vec<(&'static str, String)> {
    rate.map(|rate| {
        (
            "interest",
            format!("from {:.2}% a year, {paid_from}", rate as f64 / 100.0),
        )
    })
    .into_iter()
    .collect()
}

pub(crate) async fn term_facts<V: View + ?Sized>(
    view: &V,
    short: bool,
) -> Vec<(&'static str, String)> {
    let Ok(params) = lending_params(view).await else {
        return Vec::new();
    };
    let Ok(seconds) = block_time(view).await else {
        return Vec::new();
    };
    let duration = if short {
        params["short"]["max_short_duration_blocks"].as_u64()
    } else {
        params["long"]["max_long_duration_blocks"].as_u64()
    };
    let (Some(duration), Some(interval), Some(cap)) = (
        duration,
        params["lending"]["charge_interval_blocks"].as_u64(),
        params["lending"]["rate_cap_bps"].as_u64(),
    ) else {
        return Vec::new();
    };
    let approximate = |blocks| {
        let rendered = format_duration(blocks as f64 * seconds).ok()?;
        Some(
            rendered
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>()
                .join(" "),
        )
    };
    let (Some(total), Some(charge)) = (approximate(duration), approximate(interval)) else {
        return Vec::new();
    };
    let ending = if short { "closes it" } else { "ends it" };
    vec![
        (
            "longest duration",
            format!(
                "{duration} blocks (about {total}); after that the chain {ending} at a random block within the next day"
            ),
        ),
        (
            "interest charged",
            format!(
                "every {interval} blocks (about {charge}); the rate can rise to at most {:.2}% a year",
                cap as f64 / 100.0
            ),
        ),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn cushion_retains_the_exact_decimal_at_chain_unit_boundaries() {
        let five_percent = Tolerance::new(Ratio::new(0.05).unwrap()).unwrap();
        assert_eq!(five_percent.with_cushion(101), 107);
        assert_eq!(five_percent.without_cushion(106), 100);
        assert_eq!(five_percent.without_cushion(105), 100);
        assert_eq!(
            five_percent.with_cushion(u64::MAX),
            19_369_081_277_395_029_196
        );

        let tiny = Tolerance::new(Ratio::new(f64::from_bits(1)).unwrap()).unwrap();
        assert_eq!(tiny.with_cushion(u64::MAX), u128::from(u64::MAX) + 1);
        assert_eq!(tiny.without_cushion(u64::MAX), u64::MAX - 1);
        assert_eq!(tiny.with_cushion(0), 0);
        assert_eq!(tiny.without_cushion(0), 0);
    }
}
