# Changelog

## Unreleased

- `+%` now wraps at the width of its operand type: `u4` masks with 15, `u8` and
  `bcd` with 255. It was masked with 15 for every type, so `200 +% 100` was 12
  instead of 44. The compiler tracks variable, parameter and return types itself
  (the checker's `TypedAst::types` is keyed by node address and breaks when the
  AST is cloned); two bare literals take the type of the surrounding `let`,
  assignment or `return`.
- The right-hand operand of `+` is evaluated in R12, not the non-existent R34.

- Fail closed: `if`, `for`, `&`, comparisons, `-`, `+?`, `!`/`~`, `*`/shifts,
  chained `+`, and unresolvable names used to be silently dropped (the program
  compiled to IR that did something else). They are now a `CompileError`.
  Added `try_compile_nib` returning `Result`; `compile_nib` panics with the same
  message instead of dropping. Implementing these constructs is deliberately
  not part of this change.

- Initial Rust port of the Nib IR compiler.
- Added function labels, parameter register setup, returns, function calls, and
  wrapping-add masking so the Rust Nib-to-Wasm orchestrator can execute useful
  exported functions through the Wasm runtime.
