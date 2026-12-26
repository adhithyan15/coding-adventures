## Unreleased

### Fixed

- `tests/jit_e2e.rs` `jit_nib_source_through_loader`: `nib_iir_compiler::compile_source` now runs the Nib checker, which refuses a program with no `main` (NIB00 E20, #21481). The test program gains an empty `fn main() { }`; it still JITs `add3` alone and checks the same results.

