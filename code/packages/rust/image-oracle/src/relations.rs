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
use crate::verdict::Verdict;

/// M7 over the prefixes of length `0, step, 2*step, ...` and `len - 1`.
///
/// Returns the worst verdict and the length of the first prefix that earned
/// it. A flagged result must still have the full file's size.
pub fn prefixes(codec: &dyn CodecUnderTest, input: &[u8], step: usize) -> (Verdict, Option<usize>) {
    let full = match attempt(codec, input) {
        Attempt::Ok(decoded) => Some(decoded.image),
        Attempt::Refused(_) => None,
        Attempt::Panicked => return (Verdict::Crash, Some(input.len())),
    };
    let lengths = (0..input.len())
        .step_by(step.max(1))
        .chain(input.len().checked_sub(1));
    let mut worst = (Verdict::Match, None);
    for length in lengths {
        let prefix = input.get(..length).unwrap_or_default();
        let verdict = match attempt(codec, prefix) {
            Attempt::Refused(_) => Verdict::Match,
            Attempt::Panicked => Verdict::Crash,
            Attempt::Ok(decoded) => match &full {
                Some(image) if decoded.damaged => {
                    if (decoded.image.width, decoded.image.height) == (image.width, image.height) {
                        Verdict::Match
                    } else {
                        Verdict::Mismatch
                    }
                }
                Some(image) if decoded.image == *image => Verdict::Match,
                None if decoded.damaged => Verdict::Match,
                Some(_) | None => Verdict::FalseAccept,
            },
        };
        // A crash outranks everything; otherwise the first failure stands.
        if verdict == Verdict::Crash {
            return (verdict, Some(length));
        }
        if worst.0 == Verdict::Match && verdict != Verdict::Match {
            worst = (verdict, Some(length));
        }
    }
    worst
}

/// M9: `file` (with restart markers) against `twin` (without).
///
/// A codec that refuses both is not judged here; the oracle check reports it.
pub fn restart_twin(codec: &dyn CodecUnderTest, file: &[u8], twin: &[u8]) -> Verdict {
    match (attempt(codec, file), attempt(codec, twin)) {
        (Attempt::Panicked, _) | (_, Attempt::Panicked) => Verdict::Crash,
        (Attempt::Ok(a), Attempt::Ok(b)) if a.image == b.image => Verdict::Match,
        (Attempt::Ok(_), _) | (_, Attempt::Ok(_)) => Verdict::Mismatch,
        (Attempt::Refused(_), Attempt::Refused(_)) => Verdict::Match,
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
