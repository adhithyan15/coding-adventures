### Added - Lattice style emission

- `CompileOutput` now includes `lattice`, a first-class scoped Lattice source
  artifact generated from the resolved `StyleDef`.
- Added `emit_lattice(&StyleDef)` and tests that pass the generated source
  through the Rust Lattice transpiler.
- `CompileOutput` no longer returns CSS. Web callers that need CSS should
  compile `CompileOutput.lattice` through `lattice-transpiler`.

