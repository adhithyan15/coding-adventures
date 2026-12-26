## Unreleased - 2026-12-17 (nib: `bool` values on LLVM and WASM, #21478)

* `iir-to-llvm` and `iir-to-wasm` now agree on a `bool` at function and global
  boundaries (return, parameter, static), so the #21478 reproducers
  (`fn gt(a: u8, b: u8) -> bool { return a > b; }`, a `bool` static, a `bool`
  argument produced by a comparison, `f() + 1 == 2` returned from a `bool`
  function) and a `bool` call as an `&&` operand run on LLVM and WASM.
* `lang_matrix.rs`: six Nib rows, each on all eight columns and compared at full
  width (`if .. { return 7; } return 9;`): bool return, bool static assigned
  from a comparison, bool static with a literal initialiser, bool argument from
  a comparison, the comment's `f() + 1 == 2` form, and `big(200) && big(150)`.
  Every LLVM and WASM cell failed before the fix.
* `defects.rs`: the `#21478` rule is removed. `audit-bool-call-in-and` was
  attributed to it and was a second symptom (`mov` of an `i1`/`i32` bool into the
  `&&` result slot), now fixed too.
* The ledger and feature table are regenerated. Every `bool-value` cell on LLVM
  and WASM that carried `#21478` passes. Three programs move from
  `compile-error #21478` to `wrong-result #21473`: they now compile and run and
  are wrong only because of bcd arithmetic (`spec-example-1-bcd-digit-addition-01`,
  `spec-example-ex1-bcd-digit-addition`, `spec-n9-statics-and-consts-01`), each
  on LLVM and WASM. `gen` flags that class change as a regression and was run with
  `NIB_CONFORMANCE_ACCEPT_REGRESSIONS=1` for exactly those six cells.
