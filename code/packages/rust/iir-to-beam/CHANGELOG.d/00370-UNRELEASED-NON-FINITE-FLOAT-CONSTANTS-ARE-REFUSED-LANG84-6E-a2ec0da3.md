## Unreleased — non-finite float constants are refused (LANG84 6e review)

- `validate_for_beam` rejects an `f64` `const` whose value is `±Infinity` or
  `NaN`, with an `UnsupportedType` error. Erlang floats are always finite, so
  such a literal used to pass validation and lowering, and then fail when the
  BEAM loader read the literal table. JavaScript's `console.log(1e999)`
  produces exactly that: a constant with no `f64_*` op beside it. BEAM now
  refuses it at compile time, like every other program it cannot run.

