//! PWG 5101.1 self-describing size names: `class_name_WxHunit`.
//!
//! ```text
//!   iso_a4_210x297mm         class "iso", name "a4", 210 by 297 millimetres
//!   na_letter_8.5x11in       8.5 by 11 inches
//! ```
//!
//! The arithmetic is all integer: `8.5in` is `85 * 2540 / 10` hundredths of a
//! millimetre.

use crate::units::{Hmm, MediaError, MediaName};
use crate::Switches;

/// Fraction digits read; more are refused rather than silently rounded away.
const MAX_FRACTION: usize = 6;

/// Splits a PWG name into its (checked) name, width and length.
pub fn parse_pwg_name(name: &str) -> Result<(MediaName, Hmm, Hmm), MediaError> {
    parse_with(name, Switches::SOUND)
}

pub(crate) fn parse_with(name: &str, s: Switches) -> Result<(MediaName, Hmm, Hmm), MediaError> {
    let checked = MediaName::new(name)?;
    let bad = MediaError::BadPwgName;
    // The size is after the last '_'; before it there must be a class and a
    // name, both non-empty.
    let (head, size) = name.rsplit_once('_').ok_or(bad)?;
    let (class, rest) = head.split_once('_').ok_or(bad)?;
    if class.is_empty() || rest.is_empty() {
        return Err(bad);
    }
    let (digits, unit) = if let Some(d) = size.strip_suffix("mm") {
        (d, 100)
    } else if let Some(d) = size.strip_suffix("in") {
        (d, if s.inches_as_mm { 100 } else { Hmm::PER_INCH })
    } else {
        return Err(bad);
    };
    let (width, length) = digits.split_once('x').ok_or(bad)?;
    Ok((checked, decimal(width, unit)?, decimal(length, unit)?))
}

/// `text * unit`, rounded half up, where `text` is `digits[.digits]`.
fn decimal(text: &str, unit: u32) -> Result<Hmm, MediaError> {
    let bad = MediaError::BadPwgName;
    let (whole, fraction) = match text.split_once('.') {
        Some((w, f)) if !f.is_empty() && f.len() <= MAX_FRACTION => (w, f),
        Some(_) => return Err(bad),
        None => (text, ""),
    };
    if whole.is_empty() {
        return Err(bad);
    }
    let mut value: u64 = 0;
    for b in whole.bytes().chain(fraction.bytes()) {
        if !b.is_ascii_digit() {
            return Err(bad);
        }
        // Saturate: anything this large is refused as TooLarge below.
        value = value.saturating_mul(10).saturating_add(u64::from(b - b'0'));
    }
    let scale = 10u64.pow(fraction.len() as u32);
    let hmm = value
        .saturating_mul(u64::from(unit))
        .saturating_add(scale / 2)
        / scale;
    match Hmm::bounded(hmm)? {
        Hmm(0) => Err(MediaError::ZeroSize),
        h => Ok(h),
    }
}
