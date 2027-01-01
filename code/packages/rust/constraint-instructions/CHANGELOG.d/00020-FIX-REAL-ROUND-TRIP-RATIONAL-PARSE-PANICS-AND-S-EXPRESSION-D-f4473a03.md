### Fix Real round-trip, rational parse panics, and s-expression depth cap (VER39)

- `Display` on `Predicate::Real` now always emits `(/ num den)` so integer-valued rationals (`den == 1`) round-trip back as `Predicate::Real` rather than `Predicate::Int`.
- `parse_program` now returns `ParseError::BadArgs` instead of panicking on `(/ n 0)` or `i128::MIN` rational operands, and enforces `MAX_PARSE_DEPTH = 128` against stack overflow (CWE-674).
