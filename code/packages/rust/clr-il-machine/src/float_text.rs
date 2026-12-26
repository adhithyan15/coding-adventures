//! `double.ToString("R", CultureInfo.InvariantCulture)` as .NET Core 3.0+
//! does it: the shortest digits that read back as the same value, laid out in
//! fixed notation unless the exponent is large or small.
//!
//! ## Shortest round-trip digits
//!
//! For each length `p` from 1 to 17, take the correctly rounded `p`-digit
//! decimal of the value and its two neighbours in the last place. The first
//! length at which one of them parses back to the same bits wins, preferring
//! the correctly rounded one. The neighbours matter at powers of two, where
//! the interval of decimals that read back is lopsided.
//!
//! ## Layout
//!
//! With `n` digits and `e` the exponent of the first digit:
//!
//! | condition             | example    |
//! |-----------------------|------------|
//! | `e < -4`              | `1E-05`    |
//! | `e >= 17`             | `1E+17`    |
//! | otherwise             | `123.456`, `10000000000000000`, `0.0001` |
//!
//! The threshold is 17 whatever `n` is (`"R"` formats as `"G17"` would).
//! `lang-aot`'s differential test checks this table against real `dotnet`.

/// The text .NET would print.
pub fn dotnet_round_trip(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    let sign = if x.is_sign_negative() { "-" } else { "" };
    if x.is_infinite() {
        return format!("{sign}Infinity");
    }
    if x == 0.0 {
        return format!("{sign}0");
    }
    let (digits, exp) = shortest(x.abs());
    let n = digits.len() as i32;
    let body = if !(-4..17).contains(&exp) {
        let tail = if n > 1 {
            format!(".{}", &digits[1..])
        } else {
            String::new()
        };
        let esign = if exp < 0 { '-' } else { '+' };
        format!("{}{tail}E{esign}{:02}", &digits[..1], exp.unsigned_abs())
    } else if exp < 0 {
        format!("0.{}{digits}", "0".repeat((-exp - 1) as usize))
    } else if n > exp + 1 {
        let cut = (exp + 1) as usize;
        format!("{}.{}", &digits[..cut], &digits[cut..])
    } else {
        format!("{digits}{}", "0".repeat((exp + 1 - n) as usize))
    };
    format!("{sign}{body}")
}

/// The digits (no leading or trailing zeros) and the exponent of the first.
fn shortest(x: f64) -> (String, i32) {
    for precision in 0..17usize {
        // `{:.*e}` rounds the exact binary value to `precision + 1` digits.
        let text = format!("{x:.precision$e}");
        let Some((mantissa, exponent)) = text.split_once('e') else {
            continue;
        };
        let exponent: i32 = exponent.parse().unwrap_or(0);
        let all: String = mantissa.chars().filter(char::is_ascii_digit).collect();
        let Ok(rounded) = all.parse::<u64>() else {
            continue;
        };
        let scale = exponent - precision as i32;
        for candidate in [rounded, rounded + 1, rounded.saturating_sub(1)] {
            let back: f64 = format!("{candidate}e{scale}").parse().unwrap_or(f64::NAN);
            if back.to_bits() == x.to_bits() {
                let text = candidate.to_string();
                let first = scale + text.len() as i32 - 1;
                return (text.trim_end_matches('0').to_string(), first);
            }
        }
    }
    // Unreachable for finite non-zero doubles: 17 digits always round-trip.
    ("0".into(), 0)
}
