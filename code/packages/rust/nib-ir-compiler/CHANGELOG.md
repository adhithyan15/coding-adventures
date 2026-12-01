# Changelog

## Unreleased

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
