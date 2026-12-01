---
category: Testing & coverage
---

# Widen Go byte operands before calculating test expectations

In the HWEB39 source probe, an expected decimal value was computed as
`int64(101*(b-'0') + 70)`. Since `b` has type `byte`, the multiplication and
addition happened in the byte type and wrapped before the conversion to
`int64`; for digit `2`, the test expected 16 instead of 272. The parser was
correct, but the probe's oracle was wrong.

Convert the byte-derived digit before doing arithmetic:

```go
digit := int(b - '0')
want := int64(101*digit + 70)
```

When test expectations perform arithmetic with `byte` values, widen each
operand before the first multiply or add. A cast around the final expression
cannot recover bits already lost to fixed-width arithmetic. Include a case
whose intermediate value exceeds 255 so the oracle itself exercises widening.
