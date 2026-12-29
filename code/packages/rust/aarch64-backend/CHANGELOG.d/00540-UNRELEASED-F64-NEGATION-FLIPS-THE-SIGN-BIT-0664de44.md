## Unreleased — f64 negation flips the sign bit

### Fixed

- `neg_f64` flips the sign bit (`MOV X1,#1<<63; EOR X0,X0,X1`) instead of `NEG X0,X0`. An f64 rides its stack slot as raw IEEE-754 bits, so the integer
  two's-complement negate miscompiled every non-trivial real negation:
  `LET X = 2.5: PRINT -X` printed `-1.75` (0x4004… → 0xBFFC…), and `-(+0.0)`
  stayed `+0.0`. `aot-core`'s `specialise` turns IIR `neg` with an `f64` type
  into `neg_f64`, which Dartmouth BASIC emits for every unary minus on a real.
  The only matrix row that exercised it, `ABS(-42)`, negates twice, and a
  two's-complement negate is its own inverse, so the bug round-tripped to
  the right answer. A folded `Float` operand is now materialised from its own
  bits. New unit tests pin the emitted `EOR` sequence and the absence of the
  integer `NEG` (the folded-literal path is covered by the matrix row, not a
  unit test), and a new lang-aot matrix row (`LET X = 2.5` / `PRINT -X` → `-2.5`)
  runs it on every backend.

