## 0.46.0 - 2026-07-31 - boolean array elements

`array<bool>` now loads and stores LLVM `i1` elements. Boolean array reads
also retain their `i1` companion value so ALGOL `not` and boolean branches do
not widen the loaded bit to an invalid `i64` comparison.

