## Unreleased — fail-closed real-to-integer narrowing

`real_to_int_trunc` and `real_to_int_floor` now trap with `udf #0xDEAD`
instead of storing a saturated integer. `fcvtzs` saturates NaN to 0 and
out-of-range values to `i64::MIN`/`MAX`. The input is rounded in place
(`frintm` for floor, the new `frintz` for trunc), converted, converted back
with `scvtf` and compared with `fcmp`. The code also traps on a result of
`i64::MAX`, because `fcvtzs` saturates `2^63` to that value, which converts
back to `2^63` exactly.

