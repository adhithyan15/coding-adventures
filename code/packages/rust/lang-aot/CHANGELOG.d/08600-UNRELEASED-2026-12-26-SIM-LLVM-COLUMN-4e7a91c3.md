## [Unreleased] - 2026-12-26 - sim/llvm column

### Added

- `op_conformance` runs every case LLVM lowers on the strict LLVM IR machine
  (`llvm-ir-machine`, LANG110 M5, #23611) from the text emitted for the pinned
  triple: 129 pass, and the seven C-library math cases are an exact
  `unmodelled` list. A second test pins which machine forms the corpus never
  makes the back end emit.
- `llvm_ir_machine_differential`: the machine against real `clang` on the same
  text, with a visible `not-run` line where `clang` cannot run the pinned
  triple, a negative control, and the listed expected disagreement #23613
  (float `ne` of two NaNs).
