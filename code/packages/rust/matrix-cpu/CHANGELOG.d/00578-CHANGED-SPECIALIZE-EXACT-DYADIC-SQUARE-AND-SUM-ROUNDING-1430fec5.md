### Changed — specialize exact dyadic square and sum rounding

Square and sum rounding use the leading bit and discarded bits of the
dyadic numerator. This removes quotient reconstruction from the
inner loop and preserves nearest-even rounding, gradual underflow,
and the existing final division.

---
