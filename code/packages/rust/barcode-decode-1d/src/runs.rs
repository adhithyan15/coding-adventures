//! # From grey samples to run lengths
//!
//! A barcode is read as alternating widths: bar, space, bar, space. Turning
//! grey samples into those widths takes three steps.
//!
//! **1. Where is the line between black and white?** A single global threshold
//! fails as soon as a shadow falls across the label:
//!
//! ```text
//!   brightness   left side (lit)    right side (shadow)
//!   paper             230                 110
//!   ink                40                  15
//!   one threshold of 135 calls the shadowed paper "black"
//! ```
//!
//! So each sample gets its own threshold: halfway between the darkest and the
//! brightest sample nearby. Where "nearby" holds almost no contrast, there are
//! no bars, only paper (otherwise sensor noise would look like bars).
//!
//! **2. Where exactly is the edge?** If one sample sits 30 above the threshold
//! and the next 10 below it, the edge is three quarters of the way from the
//! first to the second. Keeping that fraction matters when a narrow bar is only
//! two pixels wide. Positions are integers in 1/256 of a pixel.
//!
//! **3. Subtract neighbouring edges** to get widths.

use alloc::vec;
use alloc::vec::Vec;

/// Sub-pixel units per pixel.
pub(crate) const UNIT: u32 = 256;

/// Contrast (max minus min) below which a window is certainly blank paper.
const MIN_CONTRAST: i32 = 24;

/// Widths of alternating runs, in 1/256 pixel.
///
/// The list **always** starts and ends with a space (which may have zero
/// width), so bars are exactly the odd indices, and reversing the list keeps
/// that property. `edges[i]` is where run `i` starts.
#[derive(Debug, Default)]
pub(crate) struct Runs {
    pub(crate) widths: Vec<u32>,
    pub(crate) edges: Vec<u32>,
}

impl Runs {
    pub(crate) fn from_widths(widths: Vec<u32>) -> Self {
        let mut edges = Vec::with_capacity(widths.len() + 1);
        let mut at = 0u32;
        edges.push(at);
        for width in &widths {
            at = at.saturating_add(*width);
            edges.push(at);
        }
        Self { widths, edges }
    }

    /// The same line read from the other end.
    pub(crate) fn reversed(&self) -> Self {
        Self::from_widths(self.widths.iter().rev().copied().collect())
    }

    /// Total length of the line in sub-pixel units.
    pub(crate) fn length(&self) -> u32 {
        self.edges.last().copied().unwrap_or(0)
    }
}

/// A gentle pre-filter. Trying more than one makes the decoder less dependent
/// on any single choice.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Filter {
    /// The samples as they are.
    Raw,
    /// `(a + 2b + c) / 4`: calms noise.
    Smooth,
    /// `b + (2b - a - c)`: undoes some blur on narrow elements.
    Sharpen,
}

fn filtered(line: &[u8], filter: Filter) -> Vec<u8> {
    let at = |i: usize| i32::from(line[i]);
    (0..line.len())
        .map(|i| {
            let left = at(i.saturating_sub(1));
            let right = at((i + 1).min(line.len() - 1));
            let here = at(i);
            let value = match filter {
                Filter::Raw => here,
                Filter::Smooth => (left + 2 * here + right + 2) / 4,
                Filter::Sharpen => here + (2 * here - left - right),
            };
            value.clamp(0, 255) as u8
        })
        .collect()
}

/// Sliding-window minimum or maximum in linear time (van Herk / Gil-Werman).
///
/// Cut the line into blocks as wide as the window. Any window overlaps at most
/// two blocks, so its extreme is the extreme of one block suffix and one block
/// prefix, both computed once.
fn sliding(line: &[u8], radius: usize, pick: fn(u8, u8) -> u8) -> Vec<u8> {
    sliding_with(line, radius, pick, Clipped::Exact)
}

/// What to do with a window that lies inside one block. Production has one
/// answer; the tests can ask for the old, wrong one to show they notice it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Clipped {
    Exact,
    /// Combine suffix and prefix anyway, taking in samples left of the window.
    #[cfg(test)]
    SpillsLeft,
}

fn sliding_with(line: &[u8], radius: usize, pick: fn(u8, u8) -> u8, clipped: Clipped) -> Vec<u8> {
    let n = line.len();
    let block = 2 * radius + 1;
    let mut prefix = line.to_vec();
    let mut suffix = line.to_vec();
    for i in 1..n {
        if i % block != 0 {
            prefix[i] = pick(prefix[i - 1], prefix[i]);
        }
    }
    for i in (0..n.saturating_sub(1)).rev() {
        if (i + 1) % block != 0 {
            suffix[i] = pick(suffix[i + 1], suffix[i]);
        }
    }
    (0..n)
        .map(|i| {
            let low = i.saturating_sub(radius);
            let high = (i + radius).min(n - 1);
            // A window inside a single block is either that whole block or
            // one clipped by an end of the line. Combining the two halves
            // would then reach outside it:
            //
            //   block  |. . . . . . .|      prefix[high]: block start..=high
            //   left   [=====]              starts the block: prefix is exact
            //   right          [====] end   ends the line: suffix is exact
            if low / block == high / block && clipped == Clipped::Exact {
                if low % block == 0 {
                    prefix[high]
                } else {
                    suffix[low]
                }
            } else if low == 0 && high < block {
                prefix[high]
            } else {
                pick(suffix[low], prefix[high])
            }
        })
        .collect()
}

/// Binarise one scanline and measure its runs.
pub(crate) fn extract(line: &[u8], filter: Filter, radius: usize) -> Runs {
    let n = line.len();
    if n == 0 {
        return Runs::default();
    }
    let samples = filtered(line, filter);
    let low = sliding(&samples, radius, u8::min);
    let high = sliding(&samples, radius, u8::max);

    let strongest = (0..n)
        .map(|i| i32::from(high[i]) - i32::from(low[i]))
        .max()
        .unwrap_or(0);
    let paper_below = MIN_CONTRAST.max(strongest / 5);

    // `signed[i]` is twice the distance from the threshold: negative is ink.
    let mut signed = vec![0i32; n];
    for i in 0..n {
        let (lo, hi) = (i32::from(low[i]), i32::from(high[i]));
        let value = 2 * i32::from(samples[i]) - (lo + hi);
        signed[i] = if hi - lo < paper_below {
            value.abs().max(1)
        } else if value == 0 {
            1
        } else {
            value
        };
    }

    let mut widths = Vec::new();
    let mut last_edge = 0u32;
    let mut ink = false;
    if signed[0] < 0 {
        widths.push(0); // the mandatory leading space
        ink = true;
    }
    for i in 1..n {
        if (signed[i] < 0) != ink {
            let a = signed[i - 1].unsigned_abs();
            let b = signed[i].unsigned_abs();
            let fraction = a * UNIT / (a + b).max(1);
            let edge = (i as u32 - 1) * UNIT + UNIT / 2 + fraction;
            widths.push(edge - last_edge);
            last_edge = edge;
            ink = !ink;
        }
    }
    widths.push(n as u32 * UNIT - last_edge);
    if ink {
        widths.push(0); // the mandatory trailing space
    }
    Runs::from_widths(widths)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every window of many random lines, against a plain search of it. For
    /// windows cut off by the right end, the sample just left of the window is
    /// made more extreme than anything inside it.
    fn first_wrong_window(clipped: Clipped) -> Option<(usize, usize, usize)> {
        let mut state = 0x9E37_79B9_u32;
        let mut random = move || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            20 + ((state >> 16) % 200) as u8
        };
        type Pick = fn(u8, u8) -> u8;
        let picks: [(Pick, u8); 2] = [(u8::max, 255), (u8::min, 0)];
        for n in [1usize, 2, 7, 16, 17, 33, 64, 97, 250] {
            for radius in [0usize, 1, 2, 3, 8, 16, 50, 200] {
                let line: Vec<u8> = (0..n).map(|_| random()).collect();
                for (pick, extreme) in picks {
                    let check = |line: &[u8]| {
                        let fast = sliding_with(line, radius, pick, clipped);
                        (0..n).find(|&i| {
                            let low = i.saturating_sub(radius);
                            let high = (i + radius).min(n - 1);
                            let slow = line[low..=high].iter().copied().reduce(pick);
                            Some(fast[i]) != slow
                        })
                    };
                    if let Some(i) = check(&line) {
                        return Some((n, radius, i));
                    }
                    for first_in_window in 1..n {
                        let mut spiked = line.clone();
                        spiked[first_in_window - 1] = extreme;
                        if let Some(i) = check(&spiked) {
                            return Some((n, radius, i));
                        }
                    }
                }
            }
        }
        None
    }

    #[test]
    fn sliding_matches_brute_force() {
        assert_eq!(first_wrong_window(Clipped::Exact), None);
    }

    #[test]
    fn the_brute_force_check_catches_a_spill_past_the_left_of_a_window() {
        assert!(first_wrong_window(Clipped::SpillsLeft).is_some());
    }

    #[test]
    fn edges_are_found_between_samples() {
        let mut line = vec![255u8; 20];
        line[8..12].fill(0);
        let runs = extract(&line, Filter::Raw, 16);
        assert_eq!(runs.widths, vec![8 * UNIT, 4 * UNIT, 8 * UNIT]);
    }

    #[test]
    fn always_starts_and_ends_with_a_space() {
        let mut line = vec![255u8; 12];
        line[0..3].fill(0);
        line[9..12].fill(0);
        let runs = extract(&line, Filter::Raw, 16);
        assert_eq!(runs.widths.len() % 2, 1);
        assert_eq!(runs.widths[0], 0);
        assert_eq!(*runs.widths.last().unwrap(), 0);
        assert_eq!(runs.length(), 12 * UNIT);
    }

    #[test]
    fn flat_and_empty_lines_have_no_bars() {
        assert_eq!(extract(&[128; 30], Filter::Raw, 8).widths.len(), 1);
        assert!(extract(&[], Filter::Raw, 8).widths.is_empty());
    }
}
