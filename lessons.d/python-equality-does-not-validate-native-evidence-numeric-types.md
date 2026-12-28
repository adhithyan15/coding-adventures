---
category: Testing & coverage
---

# Python equality does not validate native evidence numeric types

An independent audit review found that `[4.0, 6.0] == [4, 6]` let floating-point
span coordinates pass a native benchmark output check. A separate elapsed field
accepted an arbitrarily large Python integer beyond Rust's emitted `u128` range.
The native harness had not been executed, so neither was a measured result.

Check exact JSON numeric types, shape and source-language bounds before comparing
values or dividing. In Python, explicitly reject booleans as integer coordinates
or counters. Add failing controls for plausible equal-valued floats as well as
out-of-range integers; ordinary wrong-value tests do not expose these cases.
