//! UTC conversions for timestamps exposed through the Python-compatible SDK.

pub use time::{Duration as SignedDuration, OffsetDateTime, PrimitiveDateTime, UtcOffset};

/// Construct a UTC datetime using Python's binary64-to-microsecond rounding.
pub fn from_python_seconds(seconds: f64) -> Option<OffsetDateTime> {
    if !seconds.is_finite() {
        return None;
    }
    // Keep the fractional part signed, as Python's modf does. Moving a tiny
    // negative fraction close to one before scaling can erase its distance
    // from a half-microsecond tie.
    let whole = seconds.trunc();
    let micros = ((seconds - whole) * 1_000_000.0).round_ties_even() as i128;
    let unix_micros = i128::from(whole as i64) * 1_000_000 + micros;
    OffsetDateTime::from_unix_timestamp_nanos(unix_micros * 1_000)
        .ok()
        .filter(|value| (1..=9999).contains(&value.year()))
}

/// Convert a datetime to Unix seconds, retaining Python's microsecond precision.
pub fn python_seconds(value: OffsetDateTime) -> f64 {
    crate::python::int_div_to_f64(value.unix_timestamp_nanos().div_euclid(1_000), 1_000_000)
}

/// Render a UTC datetime with Python's ISO-8601 offset and precision.
///
/// Panics if an instant at the edge of the date-time range cannot be represented in UTC.
pub fn isoformat_utc(value: OffsetDateTime) -> String {
    let value = value.to_offset(UtcOffset::UTC);
    let (year, month, day) = value.to_calendar_date();
    let (hour, minute, second, micros) = value.to_hms_micro();
    let month = u8::from(month);
    let mut text = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}");
    if micros != 0 {
        use std::fmt::Write;
        let _ = write!(text, ".{micros:06}");
    }
    text.push_str("+00:00");
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_timestamp_rounding_preserves_signed_half_microsecond_boundaries() {
        // Expected values from datetime.fromtimestamp(value, timezone.utc).
        for (seconds, micros) in [
            (0.000_000_5, 0),
            (-0.000_000_5, 0),
            (0.000_000_500_000_000_01, 1),
            (-0.000_000_500_000_000_01, -1),
            (0.000_001_5, 2),
            (-0.000_001_5, -2),
            (0.999_999_6, 1_000_000),
            (-0.999_999_6, -1_000_000),
        ] {
            assert_eq!(
                from_python_seconds(seconds).map(OffsetDateTime::unix_timestamp_nanos),
                Some(micros * 1_000),
                "{seconds:?}"
            );
        }
    }
}
