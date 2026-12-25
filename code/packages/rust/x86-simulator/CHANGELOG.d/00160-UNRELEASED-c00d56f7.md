## Unreleased

### Fixed

- `tests/lang_matrix_x86.rs` `nib_unsigned_division_runs_on_x86_sim`: NIB00 N13 removed `/` from Nib, so the checked frontend now refuses `84 / 2` as `nib.E25-not-in-v1` (#21481). Nib's lowering is still the only source of the *unsigned* `div` op, so the row asserts the refusal and then lowers the refused tree through `nib_iir_compiler::compile_typed` (new dev-dependencies `nib-type-checker`, `nib-iir-compiler`); the x86 `div` still runs from real backend output and returns 42. The harness gains `compile_module_to_x86_functions` and `run_functions_on_x86_sim` for an `IIRModule` that did not come from `compile_source_to_iir`.
- Rust 1.100 clippy (`-D warnings`) drift in `tests/python_differential.rs`: `needless_range_loop`: seed the GPRs with `iter_mut().enumerate()`; behaviour unchanged.

