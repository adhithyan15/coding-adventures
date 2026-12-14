---
category: Testing & coverage
---

# Normalization scalar bounds must be checked on both sides of binary64 conversion

The initial normalization constructor called math.isfinite on arbitrary Real
values before validating the supported binary64 domain. Huge integers escaped
as OverflowError, while a positive Fraction that rounded to zero defeated the
epsilon stabilizer and caused constant-input division by zero.

Convert epsilon with bounded error handling, then require a finite strictly
positive float. Check momentum against its original exact [0,1] interval before
conversion: rounding can otherwise hide a tiny negative or a value just above
one. Keep representable fractions and boundary values working, and preserve
constructor REDs plus targeted underflow and rounding negative controls.
