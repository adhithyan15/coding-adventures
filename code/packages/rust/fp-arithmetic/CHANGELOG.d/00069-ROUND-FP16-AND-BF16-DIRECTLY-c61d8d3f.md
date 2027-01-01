## [Unreleased] — Round FP16 and BF16 directly

Round canonical FP16 and BF16 values to nearest with ties to even
directly from binary64. Cover signed zero, subnormal and exponent carry,
and overflow while retaining the existing FP32 and same-format behavior.
