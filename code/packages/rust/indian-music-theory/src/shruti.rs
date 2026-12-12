//! # 22-Shruti Exact-Rational Tuning & Just Intonation (`IND01`)
//!
//! Indian classical music divides the octave (*Saptak*) into **22 microtonal intervals**
//! called *Shrutis* rather than 12 equal-tempered semitones. Each Shruti is an exact
//! just-intonation frequency ratio $p/q$ relative to the tonic *Shadja* (*Sa*):
//!
//! ```text
//! Index:  0    1       2      3     4    5      6    7    8     9    10
//! Ratio: 1/1 256/243 16/15  10/9  9/8  32/27  6/5  5/4  81/64 4/3  27/20
//! Swara: Sa   r1      r2     R1    R2   g1     g2   G1   G2    M1   M2
//!
//! Index:  11     12      13   14      15   16   17     18    19   20    21
//! Ratio: 45/32 729/512  3/2 128/81  8/5  5/3  27/16  16/9  9/5  15/8 243/128
//! Swara:  m1     m2      Pa   d1     d2   D1   D2     n1    n2   N1    N2
//! ```
//!
//! All rational arithmetic uses checked `u64`/`u128` arithmetic (`CWE-190`) and
//! iterative Euclidean GCD reduction (`CWE-674`), never floating-point approximations
//! for interval ratios.

use std::cmp::Ordering;
use std::fmt;

use crate::error::MusicTheoryError;

/// Number of canonical Shrutis in an octave (*Saptak*).
pub const SHRUTI_COUNT: usize = 22;

/// Minimum allowed tonic *Sa* frequency in Hertz (`CWE-20`).
pub const MIN_SA_HZ: f64 = 20.0;

/// Maximum allowed tonic *Sa* frequency in Hertz (`CWE-20`).
pub const MAX_SA_HZ: f64 = 2000.0;

/// Default concert tonic *Sa* frequency (C4 in equal-tempered A4=440 Hz).
pub const DEFAULT_SA_HZ: f64 = 261.625_565_300_598_6;

/// Minimum allowed octave shift relative to middle *Madhya Saptak*.
pub const MIN_OCTAVE_SHIFT: i32 = -8;

/// Maximum allowed octave shift relative to middle *Madhya Saptak*.
pub const MAX_OCTAVE_SHIFT: i32 = 8;

/// Compute the greatest common divisor of two `u64` values iteratively (`CWE-674`).
///
/// # Examples
///
/// ```
/// use indian_music_theory::shruti::gcd_u64;
/// assert_eq!(gcd_u64(54, 24), 6);
/// assert_eq!(gcd_u64(0, 15), 15);
/// ```
#[must_use]
pub const fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

/// Compute the greatest common divisor of two `u128` values iteratively (`CWE-674`).
#[must_use]
pub const fn gcd_u128(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

/// Validate that a tonic *Sa* frequency is finite and within `[MIN_SA_HZ, MAX_SA_HZ]`.
pub fn validate_sa_hz(sa_hz: f64) -> Result<f64, MusicTheoryError> {
    if !sa_hz.is_finite() || !(MIN_SA_HZ..=MAX_SA_HZ).contains(&sa_hz) {
        return Err(MusicTheoryError::invalid_input(format!(
            "sa_hz must be finite and within [{MIN_SA_HZ}, {MAX_SA_HZ}], got {sa_hz}"
        )));
    }
    Ok(sa_hz)
}

/// Exact, irreducible positive rational pitch ratio `num / den`.
///
/// Invariants:
/// - `num >= 1`
/// - `den >= 1`
/// - `gcd_u64(num, den) == 1`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RationalRatio {
    pub num: u64,
    pub den: u64,
}

impl RationalRatio {
    /// Unchecked constant constructor for canonical compile-time reduced tables.
    pub(crate) const fn from_reduced(num: u64, den: u64) -> Self {
        Self { num, den }
    }

    /// Validate that `num > 0` and `den > 0` (defends against direct struct literal construction).
    fn ensure_positive(self) -> Result<(), MusicTheoryError> {
        if self.num == 0 || self.den == 0 {
            return Err(MusicTheoryError::invalid_input(
                "rational pitch ratio numerator and denominator must both be > 0",
            ));
        }
        Ok(())
    }

    /// Construct a reduced positive rational ratio `num / den`.
    ///
    /// Rejects zero numerator or zero denominator (`CWE-20` / `CWE-369`).
    pub fn new(num: u64, den: u64) -> Result<Self, MusicTheoryError> {
        if num == 0 || den == 0 {
            return Err(MusicTheoryError::invalid_input(
                "rational pitch ratio numerator and denominator must both be > 0",
            ));
        }
        let g = gcd_u64(num, den);
        Ok(Self {
            num: num / g,
            den: den / g,
        })
    }

    /// Multiply two ratios with cross-term GCD reduction and `u128` overflow checks (`CWE-190`).
    pub fn checked_mul(self, other: Self) -> Result<Self, MusicTheoryError> {
        self.ensure_positive()?;
        other.ensure_positive()?;
        let g1 = gcd_u64(self.num, other.den);
        let g2 = gcd_u64(other.num, self.den);
        let a = (self.num / g1) as u128;
        let b = (other.num / g2) as u128;
        let c = (self.den / g2) as u128;
        let d = (other.den / g1) as u128;

        let num_wide = a
            .checked_mul(b)
            .ok_or_else(|| MusicTheoryError::overflow("rational multiplication numerator overflow"))?;
        let den_wide = c
            .checked_mul(d)
            .ok_or_else(|| MusicTheoryError::overflow("rational multiplication denominator overflow"))?;

        let g = gcd_u128(num_wide, den_wide);
        let num = u64::try_from(num_wide / g)
            .map_err(|_| MusicTheoryError::overflow("rational numerator exceeds u64"))?;
        let den = u64::try_from(den_wide / g)
            .map_err(|_| MusicTheoryError::overflow("rational denominator exceeds u64"))?;
        Ok(Self { num, den })
    }

    /// Return the reciprocal `den / num`.
    #[must_use]
    pub const fn recip(self) -> Self {
        Self {
            num: self.den,
            den: self.num,
        }
    }

    /// Divide `self` by `other` using exact checked rational multiplication.
    pub fn checked_div(self, other: Self) -> Result<Self, MusicTheoryError> {
        self.ensure_positive()?;
        other.ensure_positive()?;
        self.checked_mul(other.recip())
    }

    /// Fold any positive rational ratio by powers of 2 into the canonical octave `[1/1, 2/1)`.
    pub fn normalize_to_octave(self) -> Result<Self, MusicTheoryError> {
        self.ensure_positive()?;
        let mut num = self.num as u128;
        let mut den = self.den as u128;

        while num < den {
            num = num
                .checked_mul(2)
                .ok_or_else(|| MusicTheoryError::overflow("octave fold numerator overflow"))?;
        }
        while num >= den.saturating_mul(2) {
            den = den
                .checked_mul(2)
                .ok_or_else(|| MusicTheoryError::overflow("octave fold denominator overflow"))?;
        }

        let g = gcd_u128(num, den);
        let reduced_num = u64::try_from(num / g)
            .map_err(|_| MusicTheoryError::overflow("normalized numerator exceeds u64"))?;
        let reduced_den = u64::try_from(den / g)
            .map_err(|_| MusicTheoryError::overflow("normalized denominator exceeds u64"))?;
        Ok(Self {
            num: reduced_num,
            den: reduced_den,
        })
    }

    /// Convert this exact rational ratio to `f64` (returns `NaN` if `num == 0 || den == 0`).
    #[must_use]
    pub fn to_f64(self) -> f64 {
        if self.num == 0 || self.den == 0 {
            return f64::NAN;
        }
        (self.num as f64) / (self.den as f64)
    }

    /// Convert this ratio to cents relative to `1/1` (`1200.0 * log2(num / den)`).
    ///
    /// Returns `f64::NAN` if `num == 0 || den == 0`.
    #[must_use]
    pub fn to_cents(self) -> f64 {
        if self.num == 0 || self.den == 0 {
            return f64::NAN;
        }
        1200.0 * self.to_f64().log2()
    }

    /// Compute frequency in Hertz for a given tonic `sa_hz` and `octave_shift` in `[-8, 8]`.
    pub fn to_frequency_hz(self, sa_hz: f64, octave_shift: i32) -> Result<f64, MusicTheoryError> {
        self.ensure_positive()?;
        let sa = validate_sa_hz(sa_hz)?;
        if !(MIN_OCTAVE_SHIFT..=MAX_OCTAVE_SHIFT).contains(&octave_shift) {
            return Err(MusicTheoryError::invalid_input(format!(
                "octave_shift must be within [{MIN_OCTAVE_SHIFT}, {MAX_OCTAVE_SHIFT}], got {octave_shift}"
            )));
        }
        let hz = sa * self.to_f64() * 2.0_f64.powi(octave_shift);
        if !hz.is_finite() || hz < 1.0e-30 {
            return Err(MusicTheoryError::overflow(
                "computed frequency is non-finite or underflowed",
            ));
        }
        Ok(hz)
    }
}

impl Ord for RationalRatio {
    fn cmp(&self, other: &Self) -> Ordering {
        let lhs = (self.num as u128) * (other.den as u128);
        let rhs = (other.num as u128) * (self.den as u128);
        lhs.cmp(&rhs)
            .then_with(|| self.num.cmp(&other.num))
            .then_with(|| self.den.cmp(&other.den))
    }
}

impl PartialOrd for RationalRatio {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for RationalRatio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.num, self.den)
    }
}

/// Metadata for one of the 22 canonical Shrutis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShrutiInfo {
    pub index: u8,
    pub name: &'static str,
    pub swara_symbol: &'static str,
    pub ratio: RationalRatio,
}

/// Canonical 22-Shruti just-intonation table (Bharata / Daniélou / Chandraguptan ratios).
pub const SHRUTI_TABLE: [ShrutiInfo; SHRUTI_COUNT] = [
    ShrutiInfo { index: 0,  name: "Shadja (Sa)",                swara_symbol: "S",  ratio: RationalRatio::from_reduced(1, 1) },
    ShrutiInfo { index: 1,  name: "Ekashruti Rishabh",          swara_symbol: "r1", ratio: RationalRatio::from_reduced(256, 243) },
    ShrutiInfo { index: 2,  name: "Dvishruti Rishabh",          swara_symbol: "r2", ratio: RationalRatio::from_reduced(16, 15) },
    ShrutiInfo { index: 3,  name: "Trishruti Rishabh",          swara_symbol: "R1", ratio: RationalRatio::from_reduced(10, 9) },
    ShrutiInfo { index: 4,  name: "Chatushruti Rishabh",        swara_symbol: "R2", ratio: RationalRatio::from_reduced(9, 8) },
    ShrutiInfo { index: 5,  name: "Ekashruti Gandhar",          swara_symbol: "g1", ratio: RationalRatio::from_reduced(32, 27) },
    ShrutiInfo { index: 6,  name: "Sadharana Gandhar",          swara_symbol: "g2", ratio: RationalRatio::from_reduced(6, 5) },
    ShrutiInfo { index: 7,  name: "Antara Gandhar",             swara_symbol: "G1", ratio: RationalRatio::from_reduced(5, 4) },
    ShrutiInfo { index: 8,  name: "Chyuta Madhyama Gandhar",    swara_symbol: "G2", ratio: RationalRatio::from_reduced(81, 64) },
    ShrutiInfo { index: 9,  name: "Shuddha Madhyama",           swara_symbol: "M1", ratio: RationalRatio::from_reduced(4, 3) },
    ShrutiInfo { index: 10, name: "Ekashruti Madhyama",         swara_symbol: "M2", ratio: RationalRatio::from_reduced(27, 20) },
    ShrutiInfo { index: 11, name: "Prati Madhyama",             swara_symbol: "m1", ratio: RationalRatio::from_reduced(45, 32) },
    ShrutiInfo { index: 12, name: "Tivra Madhyama",             swara_symbol: "m2", ratio: RationalRatio::from_reduced(729, 512) },
    ShrutiInfo { index: 13, name: "Panchama (Pa)",              swara_symbol: "P",  ratio: RationalRatio::from_reduced(3, 2) },
    ShrutiInfo { index: 14, name: "Ekashruti Dhaivat",          swara_symbol: "d1", ratio: RationalRatio::from_reduced(128, 81) },
    ShrutiInfo { index: 15, name: "Dvishruti Dhaivat",          swara_symbol: "d2", ratio: RationalRatio::from_reduced(8, 5) },
    ShrutiInfo { index: 16, name: "Trishruti Dhaivat",          swara_symbol: "D1", ratio: RationalRatio::from_reduced(5, 3) },
    ShrutiInfo { index: 17, name: "Chatushruti Dhaivat",        swara_symbol: "D2", ratio: RationalRatio::from_reduced(27, 16) },
    ShrutiInfo { index: 18, name: "Kaishiki Nishad",            swara_symbol: "n1", ratio: RationalRatio::from_reduced(16, 9) },
    ShrutiInfo { index: 19, name: "Komal Nishad",               swara_symbol: "n2", ratio: RationalRatio::from_reduced(9, 5) },
    ShrutiInfo { index: 20, name: "Kakali Nishad",              swara_symbol: "N1", ratio: RationalRatio::from_reduced(15, 8) },
    ShrutiInfo { index: 21, name: "Chyuta Shadja Nishad",       swara_symbol: "N2", ratio: RationalRatio::from_reduced(243, 128) },
];

/// Look up the exact rational ratio for Shruti `index` in `0..22` (Warrant-bound).
///
/// # Examples
///
/// ```
/// use indian_music_theory::shruti::{shruti_ratio, RationalRatio};
/// assert_eq!(shruti_ratio(0).unwrap(), RationalRatio::new(1, 1).unwrap());
/// assert_eq!(shruti_ratio(13).unwrap(), RationalRatio::new(3, 2).unwrap());
/// assert!(shruti_ratio(22).is_err());
/// ```
pub fn shruti_ratio(index: u8) -> Result<RationalRatio, MusicTheoryError> {
    SHRUTI_TABLE
        .get(index as usize)
        .map(|info| info.ratio)
        .ok_or_else(|| {
            MusicTheoryError::invalid_input(format!(
                "shruti index must be in 0..{SHRUTI_COUNT}, got {index}"
            ))
        })
}

/// Look up full metadata for Shruti `index` in `0..22`.
pub fn shruti_info(index: u8) -> Result<ShrutiInfo, MusicTheoryError> {
    SHRUTI_TABLE
        .get(index as usize)
        .copied()
        .ok_or_else(|| {
            MusicTheoryError::invalid_input(format!(
                "shruti index must be in 0..{SHRUTI_COUNT}, got {index}"
            ))
        })
}

/// Compute the frequency in Hertz of Shruti `index` relative to `sa_hz` and `octave_shift`.
pub fn shruti_frequency_hz(
    index: u8,
    sa_hz: f64,
    octave_shift: i32,
) -> Result<f64, MusicTheoryError> {
    let ratio = shruti_ratio(index)?;
    ratio.to_frequency_hz(sa_hz, octave_shift)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shruti_table_is_strictly_ascending_and_reduced() {
        for (idx, info) in SHRUTI_TABLE.iter().enumerate() {
            assert_eq!(info.index as usize, idx);
            assert_eq!(gcd_u64(info.ratio.num, info.ratio.den), 1);
            assert!(info.ratio.num >= info.ratio.den);
            assert!(info.ratio.num < 2 * info.ratio.den);
            if idx > 0 {
                assert!(SHRUTI_TABLE[idx - 1].ratio < info.ratio);
            }
        }
    }

    #[test]
    fn rational_arithmetic_and_folding() {
        let g = RationalRatio::new(5, 4).unwrap();
        let p = RationalRatio::new(3, 2).unwrap();
        let n = g.checked_mul(p).unwrap();
        assert_eq!(n, RationalRatio::new(15, 8).unwrap());
        let octave_up = RationalRatio::new(9, 4).unwrap().normalize_to_octave().unwrap();
        assert_eq!(octave_up, RationalRatio::new(9, 8).unwrap());
        assert_eq!(p.checked_div(g).unwrap(), RationalRatio::new(6, 5).unwrap());
    }

    #[test]
    fn shruti_frequency_transposition() {
        let pa = shruti_frequency_hz(13, 240.0, 0).unwrap();
        assert!((pa - 360.0).abs() < 1e-12);
        let sa_upper = shruti_frequency_hz(0, 240.0, 1).unwrap();
        assert!((sa_upper - 480.0).abs() < 1e-12);
    }
}
