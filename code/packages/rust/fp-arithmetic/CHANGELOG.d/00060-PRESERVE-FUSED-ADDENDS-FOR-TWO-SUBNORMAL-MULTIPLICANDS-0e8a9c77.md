## Preserve fused addends for two subnormal multiplicands

The direct and pipelined fused multiply-add paths preserve the addend
when both multiplicands are nonzero subnormals and the addend is finite
and nonzero. A zero addend now yields a zero with the exact product's
sign in this case. This applies to FP32, FP16, and BF16.
