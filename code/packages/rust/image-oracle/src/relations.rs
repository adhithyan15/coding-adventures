//! Checks that need no reference (IC19 section 3b): they compare a decoder
//! with itself on related inputs.
//!
//! - **M7, prefixes.** For every proper prefix `p` of a file `f`, decoding `p`
//!   must refuse, or flag damage, or give exactly what `f` gives. A clean
//!   success with other pixels is silent corruption.
//! - **M9, restarts.** Restart markers change how a JPEG is chopped up, not
//!   what it shows, so a file and its restart-free twin decode identically.
//! - **Determinism.** The same bytes give the same result twice.

use crate::codec::{attempt, Attempt, CodecUnderTest};
use crate::compare::compare;
use crate::verdict::Verdict;

/// What M7 found over all the prefixes of one file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrefixFinding {
    /// The worst verdict of any prefix.
    pub verdict: Verdict,
    /// How many of the prefixes tried failed.
    pub bad: u64,
    /// The largest channel difference between a failing prefix that succeeded
    /// and the full file. 255 when the sizes differ.
    pub max: u8,
    /// The sum of all channel differences over those prefixes.
    pub sum: u64,
}

impl PrefixFinding {
    /// The text a known-list row pins.
    pub fn detail(&self) -> String {
        format!("bad={} max={} sum={}", self.bad, self.max, self.sum)
    }
}

/// Worse failures must not hide behind milder ones: a crash, then other
/// pixels than the file holds, then a truncated file accepted.
fn rank(verdict: Verdict) -> u8 {
    match verdict {
        Verdict::Crash => 3,
        Verdict::Mismatch => 2,
        Verdict::FalseAccept => 1,
        _ => 0,
    }
}

/// M7 over the prefixes of length `0, step, 2*step, ...` and `len - 1`.
///
/// Every prefix is tried, so the finding counts and measures all of them. A
/// flagged result must still have the full file's size.
pub fn prefixes(codec: &dyn CodecUnderTest, input: &[u8], step: usize) -> PrefixFinding {
    let mut found = PrefixFinding {
        verdict: Verdict::Match,
        bad: 0,
        max: 0,
        sum: 0,
    };
    let full = match attempt(codec, input) {
        Attempt::Ok(decoded) => Some(decoded.image),
        Attempt::Refused(_) => None,
        Attempt::Panicked => {
            found.verdict = Verdict::Crash;
            found.bad = 1;
            return found;
        }
    };
    let step = step.max(1);
    // The last proper prefix is always tried, and counted once.
    let last = input
        .len()
        .checked_sub(1)
        .filter(|last| last.checked_rem(step) != Some(0));
    let lengths = (0..input.len()).step_by(step).chain(last);
    for length in lengths {
        let prefix = input.get(..length).unwrap_or_default();
        let (verdict, image) = match attempt(codec, prefix) {
            Attempt::Refused(_) => (Verdict::Match, None),
            Attempt::Panicked => (Verdict::Crash, None),
            Attempt::Ok(decoded) => {
                let size = (decoded.image.width, decoded.image.height);
                let verdict = match &full {
                    Some(image) if decoded.damaged && size == (image.width, image.height) => {
                        Verdict::Match
                    }
                    Some(_) if decoded.damaged => Verdict::Mismatch,
                    Some(image) if decoded.image == *image => Verdict::Match,
                    Some(_) => Verdict::FalseAccept,
                    None if decoded.damaged => Verdict::Match,
                    None => Verdict::FalseAccept,
                };
                (verdict, Some(decoded.image))
            }
        };
        if verdict == Verdict::Match {
            continue;
        }
        found.bad = found.bad.saturating_add(1);
        if rank(verdict) > rank(found.verdict) {
            found.verdict = verdict;
        }
        if let (Some(theirs), Some(ours)) = (&full, &image) {
            match compare(ours, theirs) {
                Ok(metrics) => {
                    found.max = found.max.max(metrics.max);
                    found.sum = found.sum.saturating_add(metrics.sum);
                }
                Err(_) => found.max = u8::MAX,
            }
        }
    }
    found
}

/// M9: `file` (with restart markers) against `twin` (without).
///
/// Returns the verdict and the text a known-list row pins. A codec that
/// refuses both is not judged here; the oracle check reports it.
pub fn restart_twin(codec: &dyn CodecUnderTest, file: &[u8], twin: &[u8]) -> (Verdict, String) {
    match (attempt(codec, file), attempt(codec, twin)) {
        (Attempt::Panicked, _) | (_, Attempt::Panicked) => (Verdict::Crash, String::new()),
        (Attempt::Ok(a), Attempt::Ok(b)) if a.image == b.image => (Verdict::Match, String::new()),
        (Attempt::Ok(a), Attempt::Ok(b)) => {
            let detail = match compare(&a.image, &b.image) {
                Ok(m) => format!("max={} sum={} samples={}", m.max, m.sum, m.samples),
                Err(error) => format!("{error:?}"),
            };
            (Verdict::Mismatch, detail)
        }
        (Attempt::Refused(refusal), Attempt::Ok(_)) => {
            let detail = format!("only the restart file is refused: {}", refusal.message());
            (Verdict::Mismatch, detail)
        }
        (Attempt::Ok(_), Attempt::Refused(refusal)) => {
            let detail = format!("only the twin is refused: {}", refusal.message());
            (Verdict::Mismatch, detail)
        }
        (Attempt::Refused(_), Attempt::Refused(_)) => (Verdict::Match, String::new()),
    }
}

/// Decodes twice and requires the same answer.
pub fn determinism(codec: &dyn CodecUnderTest, input: &[u8]) -> Verdict {
    match (attempt(codec, input), attempt(codec, input)) {
        (Attempt::Panicked, _) | (_, Attempt::Panicked) => Verdict::Crash,
        (first, second) if first == second => Verdict::Match,
        _ => Verdict::Mismatch,
    }
}
