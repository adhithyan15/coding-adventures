//! Unit-test helpers: build run lists directly, without pixels.

use crate::code128::PATTERNS;
use crate::runs::{Runs, UNIT};
use alloc::vec::Vec;
use barcode_layout_1d::{Barcode1DRun, Barcode1DRunColor};

const QUIET_MODULES: u32 = 12;

fn framed(modules: Vec<u32>, scale: u32) -> Runs {
    let quiet = QUIET_MODULES * scale * UNIT;
    let mut widths = alloc::vec![quiet];
    widths.extend(modules.iter().map(|m| m * scale * UNIT));
    widths.push(quiet);
    Runs::from_widths(widths)
}

/// Runs from the repository encoders, `scale` pixels per module.
pub(crate) fn runs_from_modules(encoded: &[Barcode1DRun], scale: u32) -> Runs {
    assert!(encoded.first().map(|r| r.color.clone()) == Some(Barcode1DRunColor::Bar));
    framed(encoded.iter().map(|r| r.modules).collect(), scale)
}

/// A Code 128 symbol from raw values (start first); checksum and stop added.
pub(crate) fn values_to_runs(values: &[usize], scale: u32) -> Runs {
    let check = values
        .iter()
        .enumerate()
        .skip(1)
        .fold(values[0], |sum, (i, v)| sum + i * v)
        % 103;
    let mut modules = Vec::new();
    for value in values.iter().chain([&check, &106]) {
        modules.extend(PATTERNS[*value].iter().map(|w| u32::from(*w)));
    }
    modules.push(2);
    framed(modules, scale)
}

/// EAN-8 (the repository has no encoder for it): L digits, then R digits, which
/// have the same widths.
pub(crate) fn ean8_runs(digits: &str, scale: u32) -> Runs {
    const L: [&str; 10] = [
        "3211", "2221", "2122", "1411", "1132", "1231", "1114", "1312", "1213", "3112",
    ];
    let widths = |c: char| {
        L[c.to_digit(10).unwrap() as usize]
            .chars()
            .map(|w| w.to_digit(10).unwrap())
    };
    let mut modules = alloc::vec![1, 1, 1];
    digits[..4].chars().for_each(|c| modules.extend(widths(c)));
    modules.extend([1, 1, 1, 1, 1]);
    digits[4..].chars().for_each(|c| modules.extend(widths(c)));
    modules.extend([1, 1, 1]);
    framed(modules, scale)
}
