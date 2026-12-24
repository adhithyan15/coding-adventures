//! # EAN-13, UPC-A and EAN-8
//!
//! ```text
//!   quiet | 101 | 6 left digits | 01010 | 6 right digits | 101 | quiet
//! ```
//!
//! Each digit is 7 modules in 2 bars and 2 spaces. Left digits use one of two
//! alphabets, **L** (odd) or **G** (even); right digits use **R**. The three are
//! relatives: R is L with bars and spaces swapped (so the same widths), and G is
//! R written backwards. One width table therefore covers all of them.
//!
//! EAN-13 has twelve digit slots but thirteen digits: the first is hidden in
//! *which* left digits use G. `LLGLGG`, for example, means 1.
//!
//! UPC-A is EAN-13 whose hidden digit is 0. EAN-8 has four digits a side, all
//! L and R.

use crate::pattern::{corrected, distance};
use crate::runs::Runs;
use crate::symbol::{quiet, window, Budget, Hit};
use crate::{CheckStatus, Symbology};
use alloc::string::String;
use alloc::vec::Vec;

/// L-code widths, space-bar-space-bar, for digits 0..=9.
const DIGITS: [[u8; 4]; 10] = [
    [3, 2, 1, 1],
    [2, 2, 2, 1],
    [2, 1, 2, 2],
    [1, 4, 1, 1],
    [1, 1, 3, 2],
    [1, 2, 3, 1],
    [1, 1, 1, 4],
    [1, 3, 1, 2],
    [1, 2, 1, 3],
    [3, 1, 1, 2],
];

/// Which left slots use G, per leading digit; bit 5 is the first slot.
const PARITY: [u8; 10] = [
    0b000000, 0b001011, 0b001101, 0b001110, 0b010011, 0b011001, 0b011100, 0b010101, 0b010110,
    0b011010,
];

const LIMIT: u64 = 650;
const TOTAL_LIMIT: u64 = 1600;
const QUIET: u32 = 5;

/// Read one digit; returns `(digit, used_g)`.
fn digit(widths: [u32; 4], delta: i64, first_is_bar: bool, module: u32) -> Option<(u8, bool)> {
    let total: u32 = widths.iter().sum();
    // Seven modules, give or take a third.
    if total * 3 < module * 14 || total * 3 > module * 28 {
        return None;
    }
    let fixed = corrected(widths, delta, first_is_bar)?;
    let mut best: Option<(u64, u8, bool)> = None;
    for (value, pattern) in DIGITS.iter().enumerate() {
        let mut backwards = *pattern;
        backwards.reverse();
        // Only left digits (which start with a space) can be G.
        let candidates = [(*pattern, false), (backwards, true)];
        for (candidate, is_g) in candidates.iter().take(if first_is_bar { 1 } else { 2 }) {
            if let Some(error) = distance(&fixed, candidate, 7, LIMIT) {
                if best.is_none_or(|(e, _, _)| error < e) {
                    best = Some((error, value as u8, *is_g));
                }
            }
        }
    }
    best.filter(|(error, _, _)| *error <= TOTAL_LIMIT)
        .map(|(_, value, is_g)| (value, is_g))
}

/// The GS1 modulo-10 check: from the right, weights 3, 1, 3, 1, ...
pub(crate) fn gs1_check_digit(payload: &[u8]) -> u8 {
    let sum: u32 = payload
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| u32::from(*d) * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    ((10 - sum % 10) % 10) as u8
}

/// Read a symbol with `half` digits on each side (6 for EAN-13, 4 for EAN-8).
/// Returns the digits (including the hidden one for EAN-13) and the run past
/// the last bar.
fn read(runs: &Runs, at: usize, half: usize, budget: &mut Budget) -> Option<(Vec<u8>, usize)> {
    let left = at + 3;
    let centre = left + half * 4;
    let right = centre + 5;
    let end_guard = right + half * 4;
    let end = end_guard + 3;

    // Cheap rejection first: the start guard is three equal elements.
    let [a, b, c]: [u32; 3] = window(runs, at)?;
    let rough = (a + b + c) / 3;
    if rough == 0 || !quiet(runs, at - 1, rough * (QUIET - 1)) {
        return None;
    }
    if [a, b, c]
        .iter()
        .any(|w| *w * 5 < rough * 2 || *w * 5 > rough * 9)
    {
        return None;
    }
    budget.step()?;

    let modules = 3 + half as u32 * 7 + 5 + half as u32 * 7 + 3;
    let total = runs.edges.get(end)?.checked_sub(runs.edges[at])?;
    let module = total / modules;
    if module == 0 || !quiet(runs, at - 1, module * QUIET) || !quiet(runs, end, module * QUIET) {
        return None;
    }

    // Guard bars and spaces are all one module, so their difference is growth.
    let widths = &runs.widths;
    let guard_bars = [at, at + 2, centre + 1, centre + 3, end_guard, end_guard + 2];
    let guard_spaces = [at + 1, centre, centre + 2, centre + 4, end_guard + 1];
    let mean = |indices: &[usize]| {
        indices.iter().map(|i| i64::from(widths[*i])).sum::<i64>() / indices.len() as i64
    };
    let delta = (mean(&guard_bars) - mean(&guard_spaces)) / 2;
    if delta.abs() * 10 > i64::from(module) * 7 {
        return None;
    }
    let guard_is_wrong = |index: &usize, bar: bool| {
        let value = i64::from(widths[*index]) + if bar { -delta } else { delta };
        value * 2 < i64::from(module) || value * 5 > i64::from(module) * 9
    };
    if guard_bars.iter().any(|i| guard_is_wrong(i, true))
        || guard_spaces.iter().any(|i| guard_is_wrong(i, false))
    {
        return None;
    }

    let mut digits = Vec::with_capacity(13);
    let mut parity = 0u8;
    for slot in 0..half {
        budget.step()?;
        let (value, is_g) = digit(window(runs, left + slot * 4)?, delta, false, module)?;
        parity = (parity << 1) | u8::from(is_g);
        digits.push(value);
    }
    if half == 6 {
        let first = PARITY.iter().position(|p| *p == parity)?;
        digits.insert(0, first as u8);
    } else if parity != 0 {
        return None;
    }
    for slot in 0..half {
        budget.step()?;
        let (value, _) = digit(window(runs, right + slot * 4)?, delta, true, module)?;
        digits.push(value);
    }

    let (check, payload) = digits.split_last()?;
    (gs1_check_digit(payload) == *check).then_some((digits, end))
}

fn hit(symbology: Symbology, digits: &[u8], at: usize, end: usize) -> Hit {
    Hit {
        symbology,
        text: digits
            .iter()
            .map(|d| char::from(b'0' + d))
            .collect::<String>(),
        check: CheckStatus::Verified,
        gs1: false,
        first_run: at,
        end_run: end,
    }
}

/// EAN-13, reported as UPC-A when the hidden digit is 0 and `upc` is enabled.
pub(crate) fn decode_13(
    runs: &Runs,
    at: usize,
    ean: bool,
    upc: bool,
    budget: &mut Budget,
) -> Option<Hit> {
    let (digits, end) = read(runs, at, 6, budget)?;
    if upc && digits[0] == 0 {
        Some(hit(Symbology::UpcA, &digits[1..], at, end))
    } else {
        ean.then(|| hit(Symbology::Ean13, &digits, at, end))
    }
}

pub(crate) fn decode_8(runs: &Runs, at: usize, budget: &mut Budget) -> Option<Hit> {
    let (digits, end) = read(runs, at, 4, budget)?;
    Some(hit(Symbology::Ean8, &digits, at, end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{ean8_runs, runs_from_modules};

    fn budget() -> Budget {
        Budget { remaining: 1000 }
    }

    #[test]
    fn check_digit_agrees_with_the_published_examples() {
        assert_eq!(gs1_check_digit(&[4, 0, 0, 6, 3, 8, 1, 3, 3, 3, 9, 3]), 1);
        assert_eq!(gs1_check_digit(&[9, 6, 3, 8, 5, 0, 7]), 4);
    }

    #[test]
    fn every_leading_digit_and_every_digit_round_trips() {
        for first in 0..10u32 {
            let payload = alloc::format!("{first}12345678906");
            let full = ean_13::normalize_ean13(&payload).unwrap();
            let runs = runs_from_modules(&ean_13::expand_ean13_runs(&full).unwrap(), 3);
            let found = decode_13(&runs, 1, true, false, &mut budget()).unwrap();
            assert_eq!(found.text, full);
        }
    }

    #[test]
    fn leading_zero_is_upc_a_only_when_enabled() {
        let runs = runs_from_modules(&upc_a::expand_upc_a_runs("03600029145").unwrap(), 2);
        let as_upc = decode_13(&runs, 1, true, true, &mut budget()).unwrap();
        assert_eq!(
            (as_upc.symbology, &*as_upc.text),
            (Symbology::UpcA, "036000291452")
        );
        let as_ean = decode_13(&runs, 1, true, false, &mut budget()).unwrap();
        assert_eq!(as_ean.text, "0036000291452");
        assert!(decode_13(&runs, 1, false, false, &mut budget()).is_none());
    }

    #[test]
    fn ean8_round_trips_and_rejects_a_bad_check_digit() {
        let found = decode_8(&ean8_runs("96385074", 3), 1, &mut budget()).unwrap();
        assert_eq!(found.text, "96385074");
        assert!(decode_8(&ean8_runs("96385075", 3), 1, &mut budget()).is_none());
    }
}
