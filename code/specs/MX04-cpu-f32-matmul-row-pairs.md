# MX04 — Ordered row pairs for selected CPU F32 matrix products

For CPU F32 MatMul with 40 through 160 output rows and an inner/column
pair of (336, 1344) or (1344, 336), evaluate two output rows together.
Read each right-hand value once for both row accumulators. After the last
complete pair, evaluate an odd remaining row with the existing per-row
loop. All other shapes select their previous evaluator.

Each output starts at positive zero and accumulates the inner axis in its
original ascending order. Multiply and add round separately at each step.
The two rows remain independent. Existing byte decoding, output staging,
dtype dispatch and shape paths continue to apply.

The initial envelope is bounded by four qualified typed-loop shape endpoints.
Verify the neighboring row and width selectors, odd output rows and zero
dimensions. Check result bits against the unchanged one-row path, including
subnormal and signed-zero values and cancellation that distinguishes inner
order or fused rounding. Check IEEE nonfinite behavior and a short-operand
refusal before publication. The paired typed-loop measurement is separate
from end-to-end actor performance.
