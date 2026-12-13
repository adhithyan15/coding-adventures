---
category: Testing & coverage
---

# Smoke tests that return early on a recognised error hide regressions as passes

The GE-225 smoke tests in `lang-aot/tests/end_to_end_smoke.rs` matched the
error text (`invalid operand`, `unsupported op`, ...) with `is_ge225_lowering_gap`
and `return`ed early, printing "skipping". When the unified BASIC frontend began
emitting `const_f64`, `lang-aot --emit=ge225` on `10 LET A = 5` broke
(`const_* srcs[0] must be Int or Bool`) and CI stayed green for a long time:
the error was classed as an "expected gap". Even the Brainfuck test, which can
never succeed, reported a pass.

### What to do instead

- Never `return` on an error in a test. Assert the success output, or list the
  known gap in an explicit table (name, input, required error fragment) and
  assert the failure; closing the gap then fails the test until the row is removed.
- Do not classify errors by broad category (`invalid operand`); a category match
  turns every new bug in that category into a "known gap".
- Run the CLI path by hand when a smoke test prints "skipping" in CI logs.
