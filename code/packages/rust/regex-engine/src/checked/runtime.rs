//! Bounded boolean execution for a checked pattern.
//!
//! This module is private until `checked.rs` re-exports its public types. It
//! deliberately exposes only one-result boolean operations; captures,
//! iteration, and replacement need separate cumulative accounting.

use super::CheckedPattern;
use std::fmt;

/// Whether a checked boolean operation requires the whole input or any span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchMode {
    /// Accept a match only when it starts at input position zero and ends at EOF.
    FullMatch,
    /// Accept a match at any input position using a single unanchored VM scan.
    Search,
}

/// Independent finite limits for one checked boolean operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchLimits {
    /// Maximum UTF-8 input bytes, checked before decoding any scalar.
    pub max_input_bytes: usize,
    /// Cumulative input-scalar decode operations, separate from VM work.
    pub max_decode_steps: usize,
    /// Maximum owned decoded bytes. Borrowed `&str` v0 execution allocates no
    /// decoded input storage, so this category is unused by `is_match`.
    pub max_decoded_bytes: usize,
    /// Cumulative epsilon-closure, active-thread, and class-range work.
    pub max_match_steps: usize,
    /// Maximum number of distinct live PCs in either thread list.
    pub max_live_threads: usize,
    /// Maximum logical capacity bytes for reusable VM workspace vectors.
    pub max_working_memory_bytes: usize,
}

impl Default for MatchLimits {
    fn default() -> Self {
        Self {
            max_input_bytes: 1_048_576,
            max_decode_steps: 1_048_576,
            max_decoded_bytes: 0,
            max_match_steps: 20_000_000,
            max_live_threads: 100_000,
            max_working_memory_bytes: 67_108_864,
        }
    }
}

/// A typed failure while preparing or running a checked boolean operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MatchError {
    /// Input exceeded the configured UTF-8 byte limit.
    InputTooLarge {
        actual_bytes: usize,
        limit_bytes: usize,
    },
    /// The next scalar decode would exceed its independent work limit.
    DecodeLimitExceeded { limit: usize },
    /// The next VM work unit would exceed the cumulative match limit.
    MatchLimitExceeded { limit: usize },
    /// An additional distinct PC would exceed the live-state limit.
    MatchStateLimitExceeded { limit: usize },
    /// Conservative logical VM workspace exceeds the configured byte limit.
    WorkingMemoryLimitExceeded {
        required_bytes: usize,
        limit_bytes: usize,
    },
    /// Checked arithmetic overflowed while accounting for a resource.
    CounterOverflow,
    /// A fallible allocation could not reserve the requested vector capacity.
    AllocationFailed { resource: &'static str },
}

impl fmt::Display for MatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputTooLarge {
                actual_bytes,
                limit_bytes,
            } => {
                write!(f, "input is {actual_bytes} bytes; limit is {limit_bytes}")
            }
            Self::DecodeLimitExceeded { limit } => {
                write!(f, "input decode limit exceeded ({limit})")
            }
            Self::MatchLimitExceeded { limit } => write!(f, "match work limit exceeded ({limit})"),
            Self::MatchStateLimitExceeded { limit } => {
                write!(f, "live thread limit exceeded ({limit})")
            }
            Self::WorkingMemoryLimitExceeded {
                required_bytes,
                limit_bytes,
            } => write!(
                f,
                "VM workspace requires {required_bytes} logical bytes; limit is {limit_bytes}"
            ),
            Self::CounterOverflow => write!(f, "resource accounting counter overflowed"),
            Self::AllocationFailed { resource } => write!(f, "could not reserve {resource}"),
        }
    }
}

impl std::error::Error for MatchError {}

/// Per-operation VM-work counter; never reset at a new search start position.
#[derive(Debug)]
pub(crate) struct WorkMeter {
    used: usize,
    limit: usize,
}

impl WorkMeter {
    pub(crate) fn new(limit: usize) -> Self {
        Self { used: 0, limit }
    }

    /// Charge before executing one work unit, so an exhausted budget stops first.
    pub(crate) fn charge(&mut self) -> Result<(), MatchError> {
        let next = self
            .used
            .checked_add(1)
            .ok_or(MatchError::CounterOverflow)?;
        if next > self.limit {
            return Err(MatchError::MatchLimitExceeded { limit: self.limit });
        }
        self.used = next;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn used_steps(&self) -> usize {
        self.used
    }
}

/// Per-operation scalar-decoding counter, independent from VM work.
#[derive(Debug)]
pub(crate) struct DecodeMeter {
    used: usize,
    limit: usize,
}

impl DecodeMeter {
    pub(crate) fn new(limit: usize) -> Self {
        Self { used: 0, limit }
    }

    /// Charge before decoding the next scalar from the borrowed input.
    pub(crate) fn charge(&mut self) -> Result<(), MatchError> {
        let next = self
            .used
            .checked_add(1)
            .ok_or(MatchError::CounterOverflow)?;
        if next > self.limit {
            return Err(MatchError::DecodeLimitExceeded { limit: self.limit });
        }
        self.used = next;
        Ok(())
    }
}

impl CheckedPattern {
    /// Run a bounded full-match or single-pass unanchored search.
    ///
    /// `Ok(false)` is a completed no-match. Every limit and allocation failure
    /// remains an error; this method never falls back to the legacy regex API.
    pub fn is_match(
        &self,
        text: &str,
        mode: MatchMode,
        limits: MatchLimits,
    ) -> Result<bool, MatchError> {
        if text.len() > limits.max_input_bytes {
            return Err(MatchError::InputTooLarge {
                actual_bytes: text.len(),
                limit_bytes: limits.max_input_bytes,
            });
        }
        let mut decode_meter = DecodeMeter::new(limits.max_decode_steps);
        let mut work_meter = WorkMeter::new(limits.max_match_steps);
        self.program
            .is_match_checked(text, mode, limits, &mut decode_meter, &mut work_meter)
    }
}

#[cfg(test)]
mod tests {
    use super::{CheckedPattern, DecodeMeter, MatchError, MatchLimits, MatchMode, WorkMeter};
    use crate::checked::CompileLimits;

    fn checked(source: &str) -> CheckedPattern {
        CheckedPattern::compile(source, CompileLimits::default()).expect("valid checked v0 pattern")
    }

    fn limits_with(
        max_input_bytes: usize,
        max_decode_steps: usize,
        max_match_steps: usize,
        max_live_threads: usize,
        max_working_memory_bytes: usize,
    ) -> MatchLimits {
        MatchLimits {
            max_input_bytes,
            max_decode_steps,
            max_decoded_bytes: 0,
            max_match_steps,
            max_live_threads,
            max_working_memory_bytes,
        }
    }

    #[test]
    fn full_match_and_search_have_distinct_semantics() {
        let pattern = checked("a");
        assert!(pattern
            .is_match("ba", MatchMode::Search, MatchLimits::default())
            .unwrap());
        assert!(!pattern
            .is_match("ba", MatchMode::FullMatch, MatchLimits::default())
            .unwrap());
        assert!(pattern
            .is_match("a", MatchMode::FullMatch, MatchLimits::default())
            .unwrap());

        let anchored = checked("^a$");
        assert!(!anchored
            .is_match("ba", MatchMode::Search, MatchLimits::default())
            .unwrap());
        assert!(anchored
            .is_match("a", MatchMode::Search, MatchLimits::default())
            .unwrap());
        assert!(checked("$")
            .is_match("a", MatchMode::Search, MatchLimits::default())
            .unwrap());
        assert!(!checked("^$")
            .is_match("a", MatchMode::Search, MatchLimits::default())
            .unwrap());
    }

    #[test]
    fn empty_patterns_input_and_unicode_scalars_are_bounded() {
        let empty = checked("");
        let exact_empty = MatchLimits {
            max_decode_steps: 0,
            max_match_steps: 4,
            ..MatchLimits::default()
        };
        assert!(empty
            .is_match("", MatchMode::FullMatch, exact_empty)
            .unwrap());
        assert_eq!(
            empty.is_match(
                "",
                MatchMode::Search,
                MatchLimits {
                    max_match_steps: 3,
                    ..exact_empty
                }
            ),
            Err(MatchError::MatchLimitExceeded { limit: 3 }),
        );

        let scalar = checked("^.$");
        let limits = MatchLimits {
            max_input_bytes: 2,
            max_decode_steps: 1,
            ..MatchLimits::default()
        };
        assert!(scalar.is_match("é", MatchMode::FullMatch, limits).unwrap());
        assert!(checked(".")
            .is_match("éx", MatchMode::Search, MatchLimits::default())
            .unwrap());
        assert!(!scalar
            .is_match("éx", MatchMode::FullMatch, MatchLimits::default())
            .unwrap());
    }

    #[test]
    fn input_byte_limit_is_checked_before_decoding() {
        let pattern = checked("a");
        assert_eq!(
            pattern.is_match("a", MatchMode::Search, limits_with(0, 10, 100, 10, 10_000)),
            Err(MatchError::InputTooLarge {
                actual_bytes: 1,
                limit_bytes: 0
            }),
        );
        assert!(pattern
            .is_match("a", MatchMode::Search, limits_with(1, 1, 100, 10, 10_000))
            .unwrap());
    }

    #[test]
    fn decode_work_is_independent_from_vm_work() {
        let pattern = checked("a");
        let limits = limits_with(1, 0, 100, 10, 10_000);
        assert_eq!(
            pattern.is_match("a", MatchMode::FullMatch, limits),
            Err(MatchError::DecodeLimitExceeded { limit: 0 }),
        );
        // The empty pattern can accept at position zero without decoding any
        // scalar, even when its separate decode budget is zero.
        assert!(checked("")
            .is_match("a", MatchMode::Search, limits)
            .unwrap());
    }

    #[test]
    fn match_limit_covers_closure_and_active_scans_without_decode_work() {
        let pattern = checked("a");
        let base = MatchLimits {
            max_decode_steps: 1,
            ..MatchLimits::default()
        };
        for steps in [0, 2, 4] {
            assert_eq!(
                pattern.is_match(
                    "a",
                    MatchMode::FullMatch,
                    MatchLimits {
                        max_match_steps: steps,
                        ..base
                    }
                ),
                Err(MatchError::MatchLimitExceeded { limit: steps }),
                "budget {steps} must stop before the next VM work unit",
            );
        }
        // Two initial closure pops, one active scan, two transition-closure
        // pops, and one final Match inspection = six VM units.
        assert!(pattern
            .is_match(
                "a",
                MatchMode::FullMatch,
                MatchLimits {
                    max_match_steps: 6,
                    ..base
                }
            )
            .unwrap());
        assert_eq!(
            pattern.is_match(
                "a",
                MatchMode::FullMatch,
                MatchLimits {
                    max_match_steps: 5,
                    ..base
                }
            ),
            Err(MatchError::MatchLimitExceeded { limit: 5 }),
        );
    }

    #[test]
    fn live_thread_limit_is_checked_before_adding_an_active_pc() {
        let pattern = checked("a|b");
        let base = MatchLimits::default();
        assert_eq!(
            pattern.is_match(
                "a",
                MatchMode::Search,
                MatchLimits {
                    max_live_threads: 1,
                    ..base
                }
            ),
            Err(MatchError::MatchStateLimitExceeded { limit: 1 }),
        );
        // At the final input position, a Match thread and two lower-priority
        // fresh search-start PCs coexist, so the exact peak is three.
        assert!(pattern
            .is_match(
                "a",
                MatchMode::Search,
                MatchLimits {
                    max_live_threads: 3,
                    ..base
                }
            )
            .unwrap());
    }

    #[test]
    fn workspace_limit_checks_vm_vector_capacity_before_reserve() {
        let pattern = checked("a");
        // Four instructions: 32 seen bytes, 64 active-PC capacity, 72 stack bytes.
        let exact_bytes = 168;
        assert!(pattern
            .is_match(
                "a",
                MatchMode::FullMatch,
                limits_with(1, 1, 7, 100, exact_bytes)
            )
            .unwrap());
        assert_eq!(
            pattern.is_match(
                "a",
                MatchMode::FullMatch,
                limits_with(1, 1, 7, 100, exact_bytes - 1)
            ),
            Err(MatchError::WorkingMemoryLimitExceeded {
                required_bytes: exact_bytes,
                limit_bytes: exact_bytes - 1
            }),
        );
    }

    #[test]
    fn nested_repetition_and_failed_search_finish_with_the_same_vm() {
        let pattern = checked("^((a|aa)*)b$");
        assert!(pattern
            .is_match("aaaaab", MatchMode::FullMatch, MatchLimits::default())
            .unwrap());
        assert!(!pattern
            .is_match("aaaaaaaaac", MatchMode::Search, MatchLimits::default())
            .unwrap());
    }

    #[test]
    fn explicit_scalar_class_probes_consume_match_work() {
        let pattern = checked("^[a-z]$");
        let base = MatchLimits {
            max_decode_steps: 1,
            ..MatchLimits::default()
        };
        // Initial closure (3), active Class inspection (1), one range probe (1),
        // transition closure (3), final Match inspection (1) = nine VM units.
        assert_eq!(
            pattern.is_match(
                "m",
                MatchMode::FullMatch,
                MatchLimits {
                    max_match_steps: 8,
                    ..base
                }
            ),
            Err(MatchError::MatchLimitExceeded { limit: 8 }),
        );
        assert!(pattern
            .is_match(
                "m",
                MatchMode::FullMatch,
                MatchLimits {
                    max_match_steps: 9,
                    ..base
                }
            )
            .unwrap());
        assert!(!pattern
            .is_match("0", MatchMode::FullMatch, MatchLimits::default())
            .unwrap());
    }

    #[test]
    fn checked_multi_range_classes_preserve_binary_search_transitions() {
        let positive = checked("^[a-cx-z]$");
        for matched in ["a", "b", "c", "x", "y", "z"] {
            assert!(positive
                .is_match(matched, MatchMode::FullMatch, MatchLimits::default())
                .unwrap());
        }
        for unmatched in ["0", "d", "w", "é"] {
            assert!(!positive
                .is_match(unmatched, MatchMode::FullMatch, MatchLimits::default())
                .unwrap());
        }

        let negative = checked("^[^a-cx-z]$");
        assert!(negative
            .is_match("d", MatchMode::FullMatch, MatchLimits::default())
            .unwrap());
        assert!(!negative
            .is_match("x", MatchMode::FullMatch, MatchLimits::default())
            .unwrap());
    }

    #[test]
    fn work_counters_report_checked_overflow() {
        let mut match_meter = WorkMeter {
            used: usize::MAX,
            limit: usize::MAX,
        };
        assert_eq!(match_meter.charge(), Err(MatchError::CounterOverflow));
        let mut decode_meter = DecodeMeter {
            used: usize::MAX,
            limit: usize::MAX,
        };
        assert_eq!(decode_meter.charge(), Err(MatchError::CounterOverflow));
    }
}
