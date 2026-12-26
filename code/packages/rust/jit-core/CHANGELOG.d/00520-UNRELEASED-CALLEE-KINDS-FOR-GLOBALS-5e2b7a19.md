## Unreleased — 2026-12-26 — `callees` knows globals and the float queries (#23695)

- A `global_load` in a callee is `Int` or a kind some `global_store` of that
  name may write, so code that reads input through the core prelude
  (`next_byte`) no longer leaves its callers interpreted.
- `f64_class`, `f64_signbit`, `f64_digits` and `f64_exp10` give an `Int`.
