### Fixed

- `nib-ir-compiler` / `nib-compiler` (Rust): constructs the Rust Nib compiler
  does not implement (`if`, `for`, `&`, comparisons, `-`, `+?`, unary operators,
  chained `+`, unresolvable names) were silently dropped from the IR. They are
  now a compile-time `CompileError` (`try_compile_nib`; `compile_nib` panics
  rather than dropping; `nib_compiler::compile_source` returns `Err`).
  Implementing them in Rust is out of scope.
