//! Scalar classification helpers used by checked matching.

/// Classify `value` against the closed interval `[start, end]`.
///
/// Result codes are 0 below, 1 inside, and 2 above. Below is tested first, so
/// reversed endpoints preserve the checked matcher's existing branch priority.
pub(super) fn scalar_range_relation(value: u32, start: u32, end: u32) -> u8 {
    if value < start {
        return 0u8;
    }
    if value > end {
        return 2u8;
    }
    1u8
}
