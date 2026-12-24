//! # Code 39, Codabar and ITF: narrow and wide
//!
//! These older codes use only two widths. Each element is either **narrow** or
//! **wide** (two to three times narrow), and a character is the pattern of
//! which elements are wide.
//!
//! Bars are only ever compared with bars, and spaces with spaces. Print growth
//! fattens all bars equally, so it moves the narrow bar and the wide bar
//! together and the decision between them is unaffected.
//!
//! | code    | per character          | framing             | checksum |
//! |---------|------------------------|---------------------|----------|
//! | Code 39 | 9 elements, 3 wide     | `*` ... `*`         | optional |
//! | Codabar | 7 elements             | A/B/C/D guards      | none     |
//! | ITF     | 2 digits in 10 elements| fixed start/stop    | optional |

use crate::ean::gs1_check_digit;
use crate::runs::Runs;
use crate::symbol::{quiet, similar, window, Budget, Hit, MAX_CHARACTERS};
use crate::{CheckStatus, Symbology};
use alloc::string::String;
use alloc::vec::Vec;

/// Parse `"NWNW..."` into a bit mask; bit `i` set means element `i` is wide.
const fn mask(pattern: &str) -> u16 {
    let bytes = pattern.as_bytes();
    let mut out = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'W' {
            out |= 1 << i;
        }
        i += 1;
    }
    out
}

/// Code 39's alphabet in modulo-43 order, with `*` last.
const CODE39_CHARS: &[u8; 44] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%*";

const CODE39: [u16; 44] = {
    const RAW: [&str; 44] = [
        "NNNWWNWNN",
        "WNNWNNNNW",
        "NNWWNNNNW",
        "WNWWNNNNN",
        "NNNWWNNNW",
        "WNNWWNNNN",
        "NNWWWNNNN",
        "NNNWNNWNW",
        "WNNWNNWNN",
        "NNWWNNWNN",
        "WNNNNWNNW",
        "NNWNNWNNW",
        "WNWNNWNNN",
        "NNNNWWNNW",
        "WNNNWWNNN",
        "NNWNWWNNN",
        "NNNNNWWNW",
        "WNNNNWWNN",
        "NNWNNWWNN",
        "NNNNWWWNN",
        "WNNNNNNWW",
        "NNWNNNNWW",
        "WNWNNNNWN",
        "NNNNWNNWW",
        "WNNNWNNWN",
        "NNWNWNNWN",
        "NNNNNNWWW",
        "WNNNNNWWN",
        "NNWNNNWWN",
        "NNNNWNWWN",
        "WWNNNNNNW",
        "NWWNNNNNW",
        "WWWNNNNNN",
        "NWNNWNNNW",
        "WWNNWNNNN",
        "NWWNWNNNN",
        "NWNNNNWNW",
        "WWNNNNWNN",
        "NWWNNNWNN",
        "NWNWNWNNN",
        "NWNWNNNWN",
        "NWNNNWNWN",
        "NNNWNWNWN",
        "NWNNWNWNN",
    ];
    let mut out = [0u16; 44];
    let mut i = 0;
    while i < 44 {
        out[i] = mask(RAW[i]);
        i += 1;
    }
    out
};

/// Codabar's alphabet; the last four are the guards.
const CODABAR_CHARS: &[u8; 20] = b"0123456789-$:/.+ABCD";

const CODABAR: [u16; 20] = [
    mask("NNNNNWW"),
    mask("NNNNWWN"),
    mask("NNNWNNW"),
    mask("WWNNNNN"),
    mask("NNWNNWN"),
    mask("WNNNNWN"),
    mask("NWNNNNW"),
    mask("NWNNWNN"),
    mask("NWWNNNN"),
    mask("WNNWNNN"),
    mask("NNNWWNN"),
    mask("NNWWNNN"),
    mask("WNNNWNW"),
    mask("WNWNNNW"),
    mask("WNWNWNN"),
    mask("NNWNWNW"),
    mask("NNWWNWN"),
    mask("NWNWNNW"),
    mask("NNNWNWW"),
    mask("NNNWWWN"),
];

/// ITF digit patterns (five elements, two wide).
const ITF: [u16; 10] = [
    mask("NNWWN"),
    mask("WNNNW"),
    mask("NWNNW"),
    mask("WWNNN"),
    mask("NNWNW"),
    mask("WNWNN"),
    mask("NWWNN"),
    mask("NNNWW"),
    mask("WNNWN"),
    mask("NWNWN"),
];

/// Typical narrow and wide widths, for bars (index 0) and spaces (index 1).
#[derive(Clone, Copy)]
struct Widths {
    narrow: [u32; 2],
    wide: [u32; 2],
}

impl Widths {
    /// Learn the widths from a character whose pattern we believe we know, and
    /// check that it really looks like that pattern.
    fn learn<const N: usize>(elements: &[u32; N], pattern: u16) -> Option<Self> {
        let mut sum = [[0u64; 2]; 2];
        let mut count = [[0u64; 2]; 2];
        for (i, width) in elements.iter().enumerate() {
            let wide = usize::from(pattern >> i & 1);
            sum[i % 2][wide] += u64::from(*width);
            count[i % 2][wide] += 1;
        }
        let mean = |color: usize, wide: usize| {
            sum[color][wide]
                .checked_div(count[color][wide])
                .map(|v| v as u32)
        };
        let widths = Self {
            narrow: [mean(0, 0)?, mean(1, 0)?],
            wide: [mean(0, 1)?, mean(1, 1)?],
        };
        let proportionate = (0..2).all(|c| {
            let (n, w) = (u64::from(widths.narrow[c]), u64::from(widths.wide[c]));
            n > 0 && w * 2 >= n * 3 && w <= n * 5
        });
        (proportionate && widths.classify(elements) == Some(pattern)).then_some(widths)
    }

    /// The narrow unit with growth cancelled out.
    fn unit(&self) -> u32 {
        (self.narrow[0] + self.narrow[1]) / 2
    }

    /// Which elements are wide? `None` if one is implausibly thin or fat.
    fn classify<const N: usize>(&self, elements: &[u32; N]) -> Option<u16> {
        let mut pattern = 0u16;
        for (i, width) in elements.iter().enumerate() {
            let (narrow, wide) = (self.narrow[i % 2], self.wide[i % 2]);
            if u64::from(*width) * 5 < u64::from(narrow) * 2
                || u64::from(*width) * 5 > u64::from(wide) * 8
            {
                return None;
            }
            if *width > (narrow + wide) / 2 {
                pattern |= 1 << i;
            }
        }
        Some(pattern)
    }
}

/// Quiet zone for Code 39 and Codabar, in narrow elements.
const QUIET: u32 = 5;

/// The shared shape of Code 39 and Codabar: `N`-element characters separated by
/// a narrow space, between a start and a stop character.
///
/// Returns the table indices of all characters and the run past the last bar.
fn characters<const N: usize>(
    runs: &Runs,
    at: usize,
    table: &[u16],
    widths: Widths,
    is_stop: impl Fn(usize) -> bool,
    budget: &mut Budget,
) -> Option<(Vec<usize>, usize)> {
    let mut found = Vec::new();
    let mut previous: u32 = window::<N>(runs, at)?.iter().sum();
    let mut position = at + N;
    loop {
        budget.step()?;
        let gap = *runs.widths.get(position)?;
        // A gap wider than a generous wide space means the symbol has ended
        // without a stop character.
        if gap > widths.wide[1] + widths.wide[1] / 2 || gap * 3 < widths.narrow[1] {
            return None;
        }
        let elements: [u32; N] = window(runs, position + 1)?;
        let total: u32 = elements.iter().sum();
        let pattern = widths.classify(&elements)?;
        let index = table.iter().position(|p| *p == pattern)?;
        // Codabar characters differ in width by one module, so allow that.
        if !similar(previous, total) {
            return None;
        }
        previous = total;
        found.push(index);
        position += 1 + N;
        if is_stop(index) {
            return quiet(runs, position, widths.unit() * QUIET).then_some((found, position));
        }
        if found.len() > MAX_CHARACTERS {
            return None;
        }
    }
}

pub(crate) fn decode_code39(runs: &Runs, at: usize, budget: &mut Budget) -> Option<Hit> {
    let star = CODE39[43];
    let start: [u32; 9] = window(runs, at)?;
    let widths = Widths::learn(&start, star)?;
    if !quiet(runs, at - 1, widths.unit() * QUIET) {
        return None;
    }
    let (mut indices, end) = characters::<9>(runs, at, &CODE39, widths, |i| i == 43, budget)?;
    indices.pop();
    let text: String = indices
        .iter()
        .map(|i| char::from(CODE39_CHARS[*i]))
        .collect();
    let (last, rest) = indices.split_last()?;
    let consistent = !rest.is_empty() && rest.iter().sum::<usize>() % 43 == *last;
    Some(Hit {
        symbology: Symbology::Code39,
        text,
        check: if consistent {
            CheckStatus::ConsistentOptional
        } else {
            CheckStatus::Unchecked
        },
        gs1: false,
        first_run: at,
        end_run: end,
    })
}

pub(crate) fn decode_codabar(runs: &Runs, at: usize, budget: &mut Budget) -> Option<Hit> {
    let start: [u32; 7] = window(runs, at)?;
    let (guard, widths) = (16..20).find_map(|i| Some((i, Widths::learn(&start, CODABAR[i])?)))?;
    if !quiet(runs, at - 1, widths.unit() * QUIET) {
        return None;
    }
    let (indices, end) = characters::<7>(runs, at, &CODABAR, widths, |i| i >= 16, budget)?;
    // At least one data character between the guards.
    if indices.len() < 2 {
        return None;
    }
    let text = core::iter::once(guard)
        .chain(indices.iter().copied())
        .map(|i| char::from(CODABAR_CHARS[i]))
        .collect();
    Some(Hit {
        symbology: Symbology::Codabar,
        text,
        check: CheckStatus::Unchecked,
        gs1: false,
        first_run: at,
        end_run: end,
    })
}

/// Quiet zone for ITF, in narrow elements. Stricter than the others because ITF
/// has no checksum.
const ITF_QUIET: u32 = 6;

/// The digit encoded by five elements: exactly the two widest are wide, and
/// they must be clearly wider than the other three.
fn itf_digit(elements: [u32; 5], unit: u32) -> Option<u8> {
    let mut sorted = elements;
    sorted.sort_unstable();
    let (widest_narrow, thinnest_wide) = (sorted[2], sorted[3]);
    if u64::from(thinnest_wide) * 4 < u64::from(widest_narrow) * 5
        || sorted[0] * 5 < unit
        || sorted[4] > unit * 5
    {
        return None;
    }
    let pattern = elements
        .iter()
        .enumerate()
        .filter(|(_, w)| **w > widest_narrow)
        .fold(0u16, |mask, (i, _)| mask | 1 << i);
    ITF.iter().position(|p| *p == pattern).map(|d| d as u8)
}

pub(crate) fn decode_itf(
    runs: &Runs,
    at: usize,
    min_digits: usize,
    budget: &mut Budget,
) -> Option<Hit> {
    // Start: four narrow elements.
    let start: [u32; 4] = window(runs, at)?;
    let unit = start.iter().sum::<u32>() / 4;
    if unit == 0
        || start.iter().any(|w| *w * 5 < unit * 2 || *w * 5 > unit * 8)
        || !quiet(runs, at - 1, unit * ITF_QUIET)
    {
        return None;
    }

    let mut digits: Vec<u8> = Vec::new();
    let mut position = at + 4;
    loop {
        budget.step()?;
        // Stop: wide bar, narrow space, narrow bar, then paper.
        let [bar, space, tail]: [u32; 3] = window(runs, position)?;
        if quiet(runs, position + 3, unit * ITF_QUIET)
            && u64::from(bar) * 2 >= u64::from(tail) * 3
            && u64::from(bar) * 2 >= u64::from(space) * 3
            && tail * 5 <= unit * 8
            && space * 5 <= unit * 8
        {
            break;
        }
        let pair: [u32; 10] = window(runs, position)?;
        let bars = [pair[0], pair[2], pair[4], pair[6], pair[8]];
        let spaces = [pair[1], pair[3], pair[5], pair[7], pair[9]];
        digits.push(itf_digit(bars, unit)?);
        digits.push(itf_digit(spaces, unit)?);
        if digits.len() > MAX_CHARACTERS {
            return None;
        }
        position += 10;
    }

    if digits.len() < min_digits {
        return None;
    }
    let (last, rest) = digits.split_last()?;
    let consistent = gs1_check_digit(rest) == *last;
    Some(Hit {
        symbology: Symbology::Itf,
        text: digits.iter().map(|d| char::from(b'0' + d)).collect(),
        check: if consistent {
            CheckStatus::ConsistentOptional
        } else {
            CheckStatus::Unchecked
        },
        gs1: false,
        first_run: at,
        end_run: position + 3,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::runs_from_modules;

    fn budget() -> Budget {
        Budget { remaining: 1000 }
    }

    #[test]
    fn code39_reads_its_whole_alphabet() {
        for chunk in CODE39_CHARS[..43].chunks(11) {
            let text = core::str::from_utf8(chunk).unwrap();
            let runs = runs_from_modules(&code39::expand_code39_runs(text).unwrap(), 2);
            assert_eq!(decode_code39(&runs, 1, &mut budget()).unwrap().text, text);
        }
    }

    #[test]
    fn code39_reports_a_consistent_optional_check_character() {
        // "AB" has values 10 + 11 = 21 = 'L'.
        let runs = runs_from_modules(&code39::expand_code39_runs("ABL").unwrap(), 2);
        let found = decode_code39(&runs, 1, &mut budget()).unwrap();
        assert_eq!(found.check, CheckStatus::ConsistentOptional);
        let runs = runs_from_modules(&code39::expand_code39_runs("ABM").unwrap(), 2);
        let found = decode_code39(&runs, 1, &mut budget()).unwrap();
        assert_eq!(found.check, CheckStatus::Unchecked);
    }

    #[test]
    fn codabar_reads_its_whole_alphabet_and_every_guard() {
        for (start, stop) in [("A", "B"), ("B", "C"), ("C", "D"), ("D", "A")] {
            for body in ["0123456789", "-$:/.+"] {
                let encoded = codabar::expand_codabar_runs(body, Some(start), Some(stop)).unwrap();
                let runs = runs_from_modules(&encoded, 3);
                let found = decode_codabar(&runs, 1, &mut budget()).unwrap();
                assert_eq!(found.text, alloc::format!("{start}{body}{stop}"));
            }
        }
    }

    #[test]
    fn codabar_needs_a_data_character() {
        let encoded = codabar::expand_codabar_runs("", None, None).unwrap();
        assert!(decode_codabar(&runs_from_modules(&encoded, 3), 1, &mut budget()).is_none());
    }

    #[test]
    fn itf_reads_every_digit_in_both_positions() {
        let text = "00112233445566778899";
        let runs = runs_from_modules(&itf::expand_itf_runs(text).unwrap(), 2);
        assert_eq!(decode_itf(&runs, 1, 4, &mut budget()).unwrap().text, text);
    }

    #[test]
    fn itf_minimum_length_and_optional_check() {
        let runs = runs_from_modules(&itf::expand_itf_runs("12").unwrap(), 2);
        assert!(decode_itf(&runs, 1, 4, &mut budget()).is_none());
        assert_eq!(decode_itf(&runs, 1, 2, &mut budget()).unwrap().text, "12");
        let runs = runs_from_modules(&itf::expand_itf_runs("123457").unwrap(), 2);
        let found = decode_itf(&runs, 1, 4, &mut budget()).unwrap();
        assert_eq!(found.check, CheckStatus::ConsistentOptional);
    }
}
