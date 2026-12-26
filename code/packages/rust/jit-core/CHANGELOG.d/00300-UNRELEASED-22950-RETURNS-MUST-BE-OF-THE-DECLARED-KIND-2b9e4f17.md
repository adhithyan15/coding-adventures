## Unreleased — #22950 — a compiled return is of the declared kind, or not compiled

- Fix: compiled code converts what it returns, so an `i64` function returning a
  comparison gave `Int(1)` where the interpreter gives `Bool(true)`. A function
  is now compiled only if every `ret` provably returns the declared kind
  (`ReturnKindMismatch`).
- `FunctionReport` is `#[non_exhaustive]`, like the report's enums.
- Invalidating a function clears its `entry_fallback`.
