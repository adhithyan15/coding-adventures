//! Every check ends in exactly one verdict (IC19 section 2.1).
//!
//! | codec \ reference | image | damaged, no picture | damaged, with picture |
//! |---|---|---|---|
//! | `Ok`, pixels agree, clean | `match` | `false-accept` | `false-accept` |
//! | `Ok`, pixels agree, flags damage | `false-refusal` | `rejected` | `rejected` |
//! | `Ok`, pixels differ | `mismatch` | (as above) | `mismatch` |
//! | refuses, mode supported | `false-refusal` | `rejected` | `rejected` |
//! | refuses, mode unsupported | `unsupported` | `rejected` | `rejected` |
//! | panics | `crash` | `crash` | `crash` |
//!
//! The two damaged columns assume the file's validity is unknown, or the case
//! is unsupported. A supported case that is known to be valid makes them
//! `inconclusive`: the reference must be wrong. Pixels are compared with a
//! damaged picture only when validity is unknown.

use crate::codec::Attempt;
use crate::compare::{compare, CompareError, Tolerance};
use crate::reference::{Reference, ReferenceError};
use gallery_corpus::Validity;

/// The outcome of one check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// Agreement.
    Match,
    /// A typed refusal of a mode we do not claim to support.
    Unsupported,
    /// A typed refusal of input the reference also rejects.
    Rejected,
    /// Wrong size or pixels.
    Mismatch,
    /// Refused, though the reference reads it and we claim to.
    FalseRefusal,
    /// Accepted as clean, though it is damaged.
    FalseAccept,
    /// A panic.
    Crash,
    /// More pixels than the run allows.
    OverBudget,
    /// The reference could not answer.
    Inconclusive,
}

const NAMES: [(Verdict, &str); 9] = [
    (Verdict::Match, "match"),
    (Verdict::Unsupported, "unsupported"),
    (Verdict::Rejected, "rejected"),
    (Verdict::Mismatch, "mismatch"),
    (Verdict::FalseRefusal, "false-refusal"),
    (Verdict::FalseAccept, "false-accept"),
    (Verdict::Crash, "crash"),
    (Verdict::OverBudget, "over-budget"),
    (Verdict::Inconclusive, "inconclusive"),
];

impl Verdict {
    /// The spelling used in reports and in the known list.
    pub fn name(self) -> &'static str {
        NAMES
            .iter()
            .find(|(verdict, _)| *verdict == self)
            .map_or("inconclusive", |(_, name)| name)
    }

    /// The inverse of [`Verdict::name`].
    pub fn parse(text: &str) -> Option<Self> {
        NAMES
            .iter()
            .find(|(_, name)| *name == text)
            .map(|(verdict, _)| *verdict)
    }

    /// Whether this verdict fails a run.
    pub fn is_failure(self) -> bool {
        !matches!(self, Self::Match | Self::Unsupported | Self::Rejected)
    }
}

/// Judges one decode against the reference.
pub fn judge(
    supported: bool,
    validity: Validity,
    attempt: &Attempt,
    reference: &Result<Reference, ReferenceError>,
    tolerance: Tolerance,
    max_pixels: u64,
) -> Verdict {
    if matches!(attempt, Attempt::Panicked) {
        return Verdict::Crash;
    }
    let Ok(reference) = reference else {
        return Verdict::Inconclusive;
    };
    match (attempt, reference) {
        // A supported case is a valid file, known to be. A reference that
        // calls it damaged is broken or is judging something else, and must
        // never turn our refusal (or our own damage flag) into a pass.
        (_, Reference::Damaged | Reference::DamagedImage(_))
            if supported && validity == Validity::Known =>
        {
            Verdict::Inconclusive
        }
        (Attempt::Ok(decoded), reference) => {
            let pixels =
                u64::from(decoded.image.width).saturating_mul(u64::from(decoded.image.height));
            if pixels > max_pixels {
                return Verdict::OverBudget;
            }
            match reference {
                Reference::Damaged if decoded.damaged => Verdict::Rejected,
                Reference::Damaged => Verdict::FalseAccept,
                // What the reference recovered from a damaged file must be
                // what we recovered, and we must say it was damaged.
                Reference::DamagedImage(theirs)
                    if validity == Validity::Unknown
                        && !compare(&decoded.image, theirs)
                            .is_ok_and(|metrics| tolerance.allows(&metrics)) =>
                {
                    Verdict::Mismatch
                }
                Reference::DamagedImage(_) if decoded.damaged => Verdict::Rejected,
                Reference::DamagedImage(_) => Verdict::FalseAccept,
                Reference::Image(theirs) => match compare(&decoded.image, theirs) {
                    Ok(metrics) if tolerance.allows(&metrics) => {
                        if decoded.damaged {
                            Verdict::FalseRefusal
                        } else {
                            Verdict::Match
                        }
                    }
                    Ok(_) | Err(CompareError::Size | CompareError::Buffer) => Verdict::Mismatch,
                },
            }
        }
        (_, Reference::Damaged | Reference::DamagedImage(_)) => Verdict::Rejected,
        (_, Reference::Image(_)) if supported => Verdict::FalseRefusal,
        (_, Reference::Image(_)) => Verdict::Unsupported,
    }
}
