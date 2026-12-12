## Unreleased — BASIC compiles to the GE-225 again; GE-225 smoke tests stop skipping

`lang-aot --emit=ge225` on `10 LET A = 5` failed with `const_* srcs[0] must be
Int or Bool` because the unified BASIC frontend emits `const_f64` while
ge225-backend only took integers; the smoke tests swallowed that error via
`is_ge225_lowering_gap`. Fixed in ge225-backend (integral floats accepted,
fractional rejected explicitly). The smoke tests now assert real output; the
remaining gaps (fractional literals, PRINT's cross-function `call`, Brainfuck's
`alloc_bytes`) are named, tested expectations, not silent early returns.

Follow-up: `LET A = 7 / 2` and `LET A = 2 * 3` are asserted rows in the expected-unsupported list, failing with `f64 <op> is not supported on the integer-only GE-225 lane` (no silent integer miscompile).
