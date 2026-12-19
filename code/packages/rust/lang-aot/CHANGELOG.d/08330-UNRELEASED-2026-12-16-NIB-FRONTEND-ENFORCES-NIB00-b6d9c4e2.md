## Unreleased - 2026-12-16 (the Nib frontend enforces NIB00; Nib test programs follow, #21481)

* The Nib frontend now refuses every program of the #21481 audit with its NIB00
  id (return types, missing return, duplicates, scopes, `const`/`for`-variable
  assignment, static RAM over 128 bytes, non-constant `for` bounds, `main`
  shape, the empty program, and the forms outside v1: `while`, `*`, `/`, `%`,
  `print`). The nib-conformance ledger is regenerated: every changed cell is a
  refusal row moving to `refused-ok`, and the lexical-error rows (E26) stop
  being `crash` because `parse_nib` no longer panics.
* Test programs that NIB00 v1 refuses were fixed, with the backend coverage kept:
  the matrix rows `6 * 7`, `84 / 2`, the `u8`-wrap guard and the const-fold row
  are literal sums with the same exit code; the two short-circuit rows use a
  static side effect as the witness instead of `84 / 0`; the `end_to_end_smoke`
  `while` tests count with a constant-bound `for`; the RV32 static test returns
  the counter instead of printing it; the Nib `print` tests now pin the
  `nib.E10-unknown-function` refusal (the host print ABI is covered by the BASIC
  tests); the RV32M multiply, divide and remainder tests lower the refused
  program through `nib_iir_compiler::compile_typed` and pin the refusal beside
  it (new dev-dependency `nib-type-checker`); the CIL remainder test uses
  ALGOL 60 `mod`; the CLR narrow-boundary refusal row uses `+` for `%`.
