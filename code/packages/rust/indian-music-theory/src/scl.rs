//! # Bounded Scala (`.scl`) Scale File Parser (`IND01`)
//!
//! Iterative, zero-regex (`CWE-1333`), bounded (`CWE-400`) parser for the standard
//! Scala tuning format (`.scl`):
//!
//! - Maximum document size: [`MAX_SCL_BYTES`] (`65_536` bytes = 64 KiB)
//! - Maximum scale degrees: [`MAX_SCL_DEGREES`] (`128`)
//! - Supports `!` comment lines, description line, degree count line, rational
//!   ratios (`p/q`, `p`), and decimal cents (`c.d`).
//! - Rejects `NaN`, `Inf`, zero denominators, overflow, non-positive intervals,
//!   oversized inputs, and degree-count mismatches cleanly without panicking.

use crate::error::MusicTheoryError;
use crate::shruti::{validate_sa_hz, RationalRatio};

/// Maximum accepted Scala `.scl` document length in bytes (64 KiB, `CWE-400`).
pub const MAX_SCL_BYTES: usize = 65_536;

/// Maximum accepted degree count in a Scala `.scl` document (`CWE-400`).
pub const MAX_SCL_DEGREES: usize = 128;

/// Maximum cent value accepted on a single `.scl` pitch line (10 octaves = 12,000 cents).
pub const MAX_SCL_CENTS: f64 = 12_000.0;

/// Maximum retained description byte length.
pub const MAX_SCL_DESCRIPTION_BYTES: usize = 512;

/// A single degree entry in a parsed Scala `.scl` tuning scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SclPitch {
    /// Exact rational ratio `p/q` relative to `1/1`.
    Ratio(RationalRatio),
    /// Interval in cents relative to `1/1` (strictly positive finite `f64`).
    Cents(f64),
}

impl SclPitch {
    /// Return the interval in cents relative to the scale root.
    #[must_use]
    pub fn to_cents(self) -> f64 {
        match self {
            Self::Ratio(r) => r.to_cents(),
            Self::Cents(c) => c,
        }
    }

    /// Return the linear frequency multiplier relative to the scale root.
    #[must_use]
    pub fn to_multiplier(self) -> f64 {
        match self {
            Self::Ratio(r) => r.to_f64(),
            Self::Cents(c) => 2.0_f64.powf(c / 1200.0),
        }
    }
}

/// Parsed Scala `.scl` tuning scale.
#[derive(Debug, Clone, PartialEq)]
pub struct ScalaScale {
    pub description: String,
    pub degrees: Vec<SclPitch>,
}

impl ScalaScale {
    /// Return the octave/period multiplier (the last degree, or `2.0` if empty).
    #[must_use]
    pub fn period_multiplier(&self) -> f64 {
        self.degrees
            .last()
            .map_or(2.0, |p| p.to_multiplier())
    }

    /// Compute the frequency in Hertz for a 0-based scale `degree` (wrapping across periods).
    pub fn frequency_for_degree(&self, base_hz: f64, degree: i32) -> Result<f64, MusicTheoryError> {
        let base = validate_sa_hz(base_hz)?;
        if self.degrees.is_empty() {
            if degree == 0 {
                return Ok(base);
            }
            return Err(MusicTheoryError::invalid_input(
                "0-degree Scala scale only defines degree 0",
            ));
        }
        if !(-1024..=1024).contains(&degree) {
            return Err(MusicTheoryError::invalid_input(format!(
                "degree must be within [-1024, 1024], got {degree}"
            )));
        }

        let len = self.degrees.len() as i32;
        let octave = degree.div_euclid(len);
        let step = degree.rem_euclid(len) as usize;
        let period = self.period_multiplier();
        if !period.is_finite() || period <= 0.0 {
            return Err(MusicTheoryError::invalid_input("invalid scale period"));
        }

        let step_mult = if step == 0 {
            1.0
        } else {
            self.degrees[step - 1].to_multiplier()
        };
        if !step_mult.is_finite() || step_mult <= 0.0 {
            return Err(MusicTheoryError::invalid_input("invalid scale degree multiplier"));
        }
        let hz = base * period.powi(octave) * step_mult;
        if !hz.is_finite() || hz < 1.0e-30 {
            return Err(MusicTheoryError::overflow(
                "computed Scala frequency underflowed or is non-finite",
            ));
        }
        Ok(hz)
    }
}

/// Strip an optional inline `!` Scala comment and surrounding whitespace from a pitch line.
fn extract_pitch_token(line: &str) -> Result<&str, MusicTheoryError> {
    let before_comment = match line.find('!') {
        Some(idx) => &line[..idx],
        None => line,
    };
    let trimmed = before_comment.trim();
    if trimmed.is_empty() {
        return Err(MusicTheoryError::malformed_scale("empty pitch line"));
    }
    // Scala pitch lines hold a single numeric token followed optionally by whitespace/text.
    // Split on ASCII whitespace and validate the first token.
    let token = trimmed
        .split_ascii_whitespace()
        .next()
        .ok_or_else(|| MusicTheoryError::malformed_scale("missing pitch token"))?;
    Ok(token)
}

/// Parse a single Scala pitch line (either cents `c.d` or rational `p` / `p/q`).
fn parse_pitch_token(token: &str) -> Result<SclPitch, MusicTheoryError> {
    if token.contains('.') {
        // Cents form: reject anything non-finite, <= 0, or > MAX_SCL_CENTS.
        // Also reject leading '+' or exponent tricks if malformed; f64::from_str rejects junk,
        // and we explicitly forbid inf/nan/non-positive/over-cap values.
        if token.contains('/') {
            return Err(MusicTheoryError::malformed_scale(
                "pitch line cannot mix '.' cents and '/' ratio",
            ));
        }
        let cents: f64 = token
            .parse()
            .map_err(|_| MusicTheoryError::malformed_scale("invalid cents literal"))?;
        if !cents.is_finite() || cents <= 0.0 || cents > MAX_SCL_CENTS {
            return Err(MusicTheoryError::malformed_scale(format!(
                "cents must be finite and in (0, {MAX_SCL_CENTS}], got {cents}"
            )));
        }
        return Ok(SclPitch::Cents(cents));
    }

    if let Some((num_str, den_str)) = token.split_once('/') {
        if den_str.contains('/') {
            return Err(MusicTheoryError::malformed_scale(
                "ratio line contains multiple '/' separators",
            ));
        }
        let num = parse_strict_u64(num_str)?;
        let den = parse_strict_u64(den_str)?;
        let ratio = RationalRatio::new(num, den).map_err(|e| match e {
            MusicTheoryError::InvalidInput(msg) => MusicTheoryError::MalformedScale(msg),
            other => other,
        })?;
        if ratio.num <= ratio.den {
            return Err(MusicTheoryError::malformed_scale(
                "Scala pitch ratio must be > 1/1 (strictly positive cents)",
            ));
        }
        return Ok(SclPitch::Ratio(ratio));
    }

    let num = parse_strict_u64(token)?;
    let ratio = RationalRatio::new(num, 1).map_err(|e| match e {
        MusicTheoryError::InvalidInput(msg) => MusicTheoryError::MalformedScale(msg),
        other => other,
    })?;
    if ratio.num <= ratio.den {
        return Err(MusicTheoryError::malformed_scale(
            "Scala pitch ratio must be > 1/1 (strictly positive cents)",
        ));
    }
    Ok(SclPitch::Ratio(ratio))
}

/// Parse a pure ASCII unsigned decimal integer into `u64` without accepting `+` signs.
fn parse_strict_u64(raw: &str) -> Result<u64, MusicTheoryError> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(MusicTheoryError::malformed_scale(
            "expected unsigned ASCII integer in ratio",
        ));
    }
    raw.parse::<u64>()
        .map_err(|_| MusicTheoryError::malformed_scale("integer overflow in ratio"))
}

/// Parse a Scala (`.scl`) tuning file iteratively with strict size and degree caps.
///
/// # Examples
///
/// ```
/// use indian_music_theory::scl::{parse_scl, SclPitch};
/// use indian_music_theory::shruti::RationalRatio;
///
/// let doc = "! 5-limit pentatonic\nPentatonic\n5\n!\n9/8\n5/4\n3/2\n5/3\n2/1\n";
/// let scale = parse_scl(doc).unwrap();
/// assert_eq!(scale.description, "Pentatonic");
/// assert_eq!(scale.degrees.len(), 5);
/// assert_eq!(scale.degrees[0], SclPitch::Ratio(RationalRatio::new(9, 8).unwrap()));
/// ```
pub fn parse_scl(input: &str) -> Result<ScalaScale, MusicTheoryError> {
    if input.len() > MAX_SCL_BYTES {
        return Err(MusicTheoryError::capacity_exceeded(format!(
            "Scala .scl input exceeds {MAX_SCL_BYTES} bytes (got {})",
            input.len()
        )));
    }
    if input.is_empty() {
        return Err(MusicTheoryError::malformed_scale("empty Scala .scl input"));
    }

    let mut description: Option<String> = None;
    let mut expected_degrees: Option<usize> = None;
    let mut degrees: Vec<SclPitch> = Vec::new();

    for raw_line in input.lines() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed_start = line.trim_start();
        if trimmed_start.starts_with('!') {
            continue;
        }

        if description.is_none() {
            let desc = line.trim();
            let capped = if desc.len() <= MAX_SCL_DESCRIPTION_BYTES {
                desc.to_string()
            } else {
                let mut end = MAX_SCL_DESCRIPTION_BYTES;
                while end > 0 && !desc.is_char_boundary(end) {
                    end -= 1;
                }
                desc[..end].to_string()
            };
            description = Some(capped);
            continue;
        }

        if expected_degrees.is_none() {
            let count_str = line.trim();
            let count_u64 = parse_strict_u64(count_str)?;
            let count = usize::try_from(count_u64).map_err(|_| {
                MusicTheoryError::capacity_exceeded("Scala degree count exceeds usize")
            })?;
            if count > MAX_SCL_DEGREES {
                return Err(MusicTheoryError::capacity_exceeded(format!(
                    "Scala degree count {count} exceeds MAX_SCL_DEGREES ({MAX_SCL_DEGREES})"
                )));
            }
            degrees.reserve(count);
            expected_degrees = Some(count);
            continue;
        }

        let target = expected_degrees.unwrap_or(0);
        if degrees.len() >= target {
            // Trailing blank lines after all expected degrees are tolerated only if empty.
            if line.trim().is_empty() {
                continue;
            }
            return Err(MusicTheoryError::malformed_scale(format!(
                "extra pitch line beyond declared {target} degrees"
            )));
        }

        let token = extract_pitch_token(line)?;
        let pitch = parse_pitch_token(token)?;
        degrees.push(pitch);
    }

    let desc = description.ok_or_else(|| {
        MusicTheoryError::malformed_scale("missing description line in Scala .scl file")
    })?;
    let expected = expected_degrees.ok_or_else(|| {
        MusicTheoryError::malformed_scale("missing degree count line in Scala .scl file")
    })?;
    if degrees.len() != expected {
        return Err(MusicTheoryError::malformed_scale(format!(
            "declared {expected} degrees, but parsed {}",
            degrees.len()
        )));
    }

    Ok(ScalaScale {
        description: desc,
        degrees,
    })
}

/// Export a canonical 22-Shruti scale as a valid Scala `.scl` string.
#[must_use]
pub fn export_22_shruti_scl() -> String {
    let mut out = String::from("! Canonical 22-Shruti Just Intonation Scale (IND01)\n22-Shruti\n22\n!\n");
    for info in crate::shruti::SHRUTI_TABLE.iter().skip(1) {
        out.push_str(&format!("{}/{} ! {}\n", info.ratio.num, info.ratio.den, info.name));
    }
    out.push_str("2/1 ! Tara Shadja\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_22_shruti_scl() {
        let scl_text = export_22_shruti_scl();
        let scale = parse_scl(&scl_text).unwrap();
        assert_eq!(scale.description, "22-Shruti");
        assert_eq!(scale.degrees.len(), 22);
        assert_eq!(
            scale.degrees[0],
            SclPitch::Ratio(RationalRatio::new(256, 243).unwrap())
        );
        assert_eq!(
            scale.degrees[21],
            SclPitch::Ratio(RationalRatio::new(2, 1).unwrap())
        );
        let hz = scale.frequency_for_degree(240.0, 13).unwrap();
        assert!((hz - 360.0).abs() < 1e-10);
    }

    #[test]
    fn parses_cents_and_integers_with_comments() {
        let doc = "! 12-TET\n12-tone equal\n3\n100.0 ! m2\n200.0\n2\n";
        let scale = parse_scl(doc).unwrap();
        assert_eq!(scale.degrees.len(), 3);
        assert_eq!(scale.degrees[0], SclPitch::Cents(100.0));
        assert_eq!(scale.degrees[1], SclPitch::Cents(200.0));
        assert_eq!(
            scale.degrees[2],
            SclPitch::Ratio(RationalRatio::new(2, 1).unwrap())
        );
    }
}
