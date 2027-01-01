# MX04 — Ordered CPU layout kernels

The CPU executor may specialize two row-major operations while retaining the
existing MatrixIR and ComputeIR wire formats and device profile.

## Trailing-axis transpose

For a tensor of rank at least two and a permutation equal to an unchanged
prefix followed by the final two axes in reverse order, transpose each
contiguous trailing matrix independently. In a plane of `R` rows and `C`
columns, the element at `row*C + column` goes to `column*R + row`. The
leading plane order, element byte width, and complete element bytes are
preserved. The implementation may tile this byte copy. An empty input
produces the corresponding permuted shape and zero bytes.

The evaluator selects the specialization only after recognizing the exact
permutation. Other permutations and raw operations outside this pattern go
through the existing coordinate evaluator.

## Single-axis binary32 reduction

For one in-range axis, interpret the input as `[outer, axis_length, inner]`.
Traverse it in that order and fold each input into accumulator
`outer_index*inner + inner_index`. Each accumulator uses the original
initial value and visits increasing axis indices. Preserve the existing
output extent and shape, including kept dimensions, the empty reduction
result, and the final mean divisor. Preserve signed zeros and the original
binary32 order for each finite result. Existing floating-point rules govern
NaN results.

The general reduction evaluator continues to handle empty, multiple, and
other unrecognized axis lists. The specialization applies only to F32.

## Placed input

A placed request can reach CPU execution without a logical MatrixIR
validation pass. Specialization guards use the tensor's actual dimensions
and operation fields. Existing CPU tensor limits and typed input and output
handling apply. The changes preserve graph order, buffer ownership, request
semantics, and scalar or generic evaluation paths.
