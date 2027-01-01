## [Unreleased] — Pair ordered CPU F32 MatMul rows

- Reuse right-hand values across two output rows in the profiled F32 MatMul shape envelope. Preserve ascending inner-axis order, separate rounding, and the original single-row tail.
