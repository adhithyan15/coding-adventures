---
category: Security boundaries
---

# Preserve exact decimal tokens before treating JSON evidence numbers as integers

During VOS-D168 review, the report parser converted numeric tokens to `f64`
before deciding whether they were integer counts. The actual module accepted
`9007199254740993` as `9007199254740992`, a tiny fraction above one as `1`,
and `1e-999` as `0`; rendering then erased the original discrepancy.

Keep the raw numeric token when floating-point rounding loses integer-relevant
detail. Recover integer values from the exact decimal coefficient and exponent,
then apply the evidence count ceiling. Preserve retained tokens in both JSON
renderers, and keep the raw payload opaque to programmatic callers. Bound work
by token length rather than exponent magnitude; account for coefficient zeros
before clamping an exponent. Use an exclusive `2^63` upper bound for direct
floating-point-to-`i64` conversion, since `i64::MAX as f64` rounds up.
