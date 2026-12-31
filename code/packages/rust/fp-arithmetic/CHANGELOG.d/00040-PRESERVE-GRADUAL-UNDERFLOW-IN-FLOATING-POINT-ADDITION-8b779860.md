## Preserve gradual underflow in floating point addition

The direct and pipelined FP32, FP16, and BF16 adders keep the effective
exponent through rounding, then encode subnormal fractions in their original
units. Cancellation at the normal boundary and sums of tiny subnormals no
longer lose one bit when packed.
