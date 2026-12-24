//! # Code 128
//!
//! Every character is 11 modules: three bars and three spaces.
//!
//! ```text
//!   quiet | start | data ... | checksum | stop | quiet
//! ```
//!
//! The start character picks one of three alphabets ("code sets"), and special
//! characters switch between them in mid-symbol:
//!
//! | value  | set A          | set B          | set C       |
//! |--------|----------------|----------------|-------------|
//! | 0..=63 | ASCII 32..=95  | ASCII 32..=95  | "00".."63"  |
//! | 64..=95| control 0..=31 | ASCII 96..=127 | "64".."95"  |
//! | 98     | shift to B     | shift to A     | "98"        |
//! | 99     | to C           | to C           | "99"        |
//! | 100    | to B           | FNC4           | to B        |
//! | 101    | FNC4           | to A           | to A        |
//! | 102    | FNC1           | FNC1           | FNC1        |
//!
//! The checksum is `(start + 1*d1 + 2*d2 + ...) mod 103`.

use crate::pattern::{corrected, distance};
use crate::runs::Runs;
use crate::symbol::{quiet, similar, window, Budget, Hit, MAX_CHARACTERS};
use crate::{CheckStatus, Symbology};
use alloc::string::String;
use alloc::vec::Vec;

/// Bar/space widths of values 0..=105, then the first six elements of the stop
/// character (which is followed by one more two-module bar).
pub(crate) const PATTERNS: [[u8; 6]; 107] = {
    const RAW: [&[u8; 6]; 107] = [
        b"212222", b"222122", b"222221", b"121223", b"121322", b"131222", b"122213", b"122312",
        b"132212", b"221213", b"221312", b"231212", b"112232", b"122132", b"122231", b"113222",
        b"123122", b"123221", b"223211", b"221132", b"221231", b"213212", b"223112", b"312131",
        b"311222", b"321122", b"321221", b"312212", b"322112", b"322211", b"212123", b"212321",
        b"232121", b"111323", b"131123", b"131321", b"112313", b"132113", b"132311", b"211313",
        b"231113", b"231311", b"112133", b"112331", b"132131", b"113123", b"113321", b"133121",
        b"313121", b"211331", b"231131", b"213113", b"213311", b"213131", b"311123", b"311321",
        b"331121", b"312113", b"312311", b"332111", b"314111", b"221411", b"431111", b"111224",
        b"111422", b"121124", b"121421", b"141122", b"141221", b"112214", b"112412", b"122114",
        b"122411", b"142112", b"142211", b"241211", b"221114", b"413111", b"241112", b"134111",
        b"111242", b"121142", b"121241", b"114212", b"124112", b"124211", b"411212", b"421112",
        b"421211", b"212141", b"214121", b"412121", b"111143", b"111341", b"131141", b"114113",
        b"114311", b"411113", b"411311", b"113141", b"114131", b"311141", b"411131", b"211412",
        b"211214", b"211232", b"233111",
    ];
    let mut out = [[0u8; 6]; 107];
    let mut i = 0;
    while i < 107 {
        let mut j = 0;
        while j < 6 {
            out[i][j] = RAW[i][j] - b'0';
            j += 1;
        }
        i += 1;
    }
    out
};

const START_A: usize = 103;
const START_C: usize = 105;
const STOP: usize = 106;

/// Largest error allowed on one element, in thousandths of a module.
const LIMIT: u64 = 600;
/// Largest summed error over the six elements.
const TOTAL_LIMIT: u64 = 1800;
/// Quiet zone, in modules.
const QUIET: u32 = 5;

/// The closest table value to six corrected widths.
fn closest(widths: &[u32; 6]) -> Option<usize> {
    PATTERNS
        .iter()
        .enumerate()
        .filter_map(|(value, pattern)| Some((distance(widths, pattern, 11, LIMIT)?, value)))
        .min()
        .filter(|(error, _)| *error <= TOTAL_LIMIT)
        .map(|(_, value)| value)
}

/// Identify the start character at bar `at`, and estimate print growth from it.
fn start(runs: &Runs, at: usize) -> Option<(usize, i64, u32)> {
    let widths: [u32; 6] = window(runs, at)?;
    let total: u32 = widths.iter().sum();
    let module = total / 11;
    if module == 0 || !quiet(runs, at - 1, module * QUIET) {
        return None;
    }
    let bars = i64::from(widths[0] + widths[2] + widths[4]);
    (START_A..=START_C).find_map(|value| {
        let pattern = &PATTERNS[value];
        let bar_modules = i64::from(pattern[0] + pattern[2] + pattern[4]);
        // Three bars and three spaces: growth cancels in the total, so the
        // module is exact and the excess bar width is three times `delta`.
        let delta = (bars - bar_modules * i64::from(total) / 11) / 3;
        if delta.abs() * 10 > i64::from(module) * 7 {
            return None;
        }
        let fixed = corrected(widths, delta, true)?;
        let error = distance(&fixed, pattern, 11, LIMIT)?;
        (error <= TOTAL_LIMIT && closest(&fixed) == Some(value)).then_some((value, delta, total))
    })
}

/// Turn the checked data values into text.
fn interpret(start_value: usize, values: &[usize]) -> Option<(String, bool)> {
    #[derive(Clone, Copy, PartialEq)]
    enum Set {
        A,
        B,
        C,
    }
    let mut set = match start_value - START_A {
        0 => Set::A,
        1 => Set::B,
        _ => Set::C,
    };
    let mut shifted = false;
    let mut gs1 = false;
    let mut text = String::new();

    for (index, &value) in values.iter().enumerate() {
        let current = match (shifted, set) {
            (true, Set::A) => Set::B,
            (true, Set::B) => Set::A,
            _ => set,
        };
        shifted = false;
        match (current, value) {
            (_, 102) if index == 0 => gs1 = true,
            (_, 102) => text.push('\u{1d}'),
            (Set::C, 0..=99) => {
                text.push(char::from(b'0' + (value / 10) as u8));
                text.push(char::from(b'0' + (value % 10) as u8));
            }
            (Set::C, 100) => set = Set::B,
            (Set::C, 101) => set = Set::A,
            (Set::A, 0..=63) | (Set::B, 0..=95) => text.push(char::from(32 + value as u8)),
            (Set::A, 64..=95) => text.push(char::from(value as u8 - 64)),
            (Set::A | Set::B, 98) => shifted = true,
            (Set::A | Set::B, 99) => set = Set::C,
            (Set::A, 100) => set = Set::B,
            (Set::B, 101) => set = Set::A,
            // FNC2, FNC3 and FNC4 change the meaning of the data in ways this
            // decoder does not implement; reporting nothing is safer.
            _ => return None,
        }
    }
    (!text.is_empty()).then_some((text, gs1))
}

/// Try to read a Code 128 symbol whose first bar is run `at`.
pub(crate) fn decode(runs: &Runs, at: usize, budget: &mut Budget) -> Option<Hit> {
    let (start_value, delta, mut previous) = start(runs, at)?;
    let mut values = Vec::new();
    let mut position = at + 6;

    loop {
        budget.step()?;
        let widths: [u32; 6] = window(runs, position)?;
        let total: u32 = widths.iter().sum();
        if !similar(previous, total) {
            return None;
        }
        previous = total;
        let value = closest(&corrected(widths, delta, true)?)?;
        if value == STOP {
            break;
        }
        // One extra slot for the checksum itself.
        if (START_A..=START_C).contains(&value) || values.len() > MAX_CHARACTERS {
            return None;
        }
        values.push(value);
        position += 6;
    }

    // The stop character has a seventh element: a two-module bar.
    let module = previous / 11;
    let last_bar = i64::from(*runs.widths.get(position + 6)?) - delta;
    if last_bar * 2 < i64::from(module) * 3
        || last_bar * 2 > i64::from(module) * 5
        || !quiet(runs, position + 7, module * QUIET)
    {
        return None;
    }

    let check = values.pop()?;
    let sum = values
        .iter()
        .enumerate()
        .fold(start_value, |sum, (i, v)| (sum + (i + 1) * v) % 103);
    if sum % 103 != check {
        return None;
    }
    let (text, gs1) = interpret(start_value, &values)?;
    Some(Hit {
        symbology: Symbology::Code128,
        text,
        check: CheckStatus::Verified,
        gs1,
        first_run: at,
        end_run: position + 7,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{runs_from_modules, values_to_runs};

    fn read(runs: &Runs) -> Option<Hit> {
        decode(runs, 1, &mut Budget { remaining: 1000 })
    }

    #[test]
    fn every_pattern_is_eleven_modules_and_unique() {
        for (i, pattern) in PATTERNS.iter().enumerate() {
            assert_eq!(pattern.iter().map(|w| u32::from(*w)).sum::<u32>(), 11);
            assert!(!PATTERNS[..i].contains(pattern));
        }
    }

    #[test]
    fn table_agrees_with_the_repository_encoder_for_all_of_set_b() {
        let all: String = (32u8..127).map(char::from).collect();
        for chunk in all.as_bytes().chunks(16) {
            let text = core::str::from_utf8(chunk).unwrap();
            let runs = runs_from_modules(&code128::expand_code128_runs(text).unwrap(), 3);
            let hit = read(&runs).expect("decodes");
            assert_eq!(hit.text, text);
            assert!(!hit.gs1);
        }
    }

    #[test]
    fn set_c_reads_digit_pairs_and_switches() {
        // Start C, "12", "34", to B, "x".
        let runs = values_to_runs(&[105, 12, 34, 100, 88], 3);
        assert_eq!(read(&runs).unwrap().text, "1234x");
        // Start B, to C, "07", to A, "Z".
        let runs = values_to_runs(&[104, 99, 7, 101, 58], 3);
        assert_eq!(read(&runs).unwrap().text, "07Z");
    }

    #[test]
    fn set_a_control_characters_and_shift() {
        // Start A: "A", control-A, shift -> "a" (from B), back to A: "B".
        let runs = values_to_runs(&[103, 33, 65, 98, 65, 34], 3);
        assert_eq!(read(&runs).unwrap().text, "A\u{1}aB");
        // Start B, shift to A for one control character.
        let runs = values_to_runs(&[104, 98, 73, 65], 3);
        assert_eq!(read(&runs).unwrap().text, "\ta");
        // A to B and A to C switches.
        let runs = values_to_runs(&[103, 100, 65, 99, 42], 3);
        assert_eq!(read(&runs).unwrap().text, "a42");
    }

    #[test]
    fn fnc1_marks_gs1_and_separates_fields() {
        let hit = read(&values_to_runs(&[105, 102, 10, 102, 20], 3)).unwrap();
        assert!(hit.gs1);
        assert_eq!(hit.text, "10\u{1d}20");
    }

    #[test]
    fn unsupported_functions_and_empty_payloads_are_not_reported() {
        for values in [&[104, 96, 1][..], &[104, 100, 1], &[103, 101, 1], &[104]] {
            assert!(read(&values_to_runs(values, 3)).is_none());
        }
    }

    #[test]
    fn a_wrong_checksum_is_rejected() {
        let mut runs = values_to_runs(&[104, 33, 34, 35], 3).widths;
        // Replace the checksum character with value 0.
        let at = runs.len() - 8 - 6;
        for (slot, width) in runs[at..at + 6].iter_mut().zip(PATTERNS[0]) {
            *slot = u32::from(width) * 3 * crate::runs::UNIT;
        }
        assert!(read(&Runs::from_widths(runs)).is_none());
    }
}
