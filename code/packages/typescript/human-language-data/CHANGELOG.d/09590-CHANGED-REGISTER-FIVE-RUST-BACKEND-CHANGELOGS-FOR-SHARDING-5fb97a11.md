### Changed — Register five Rust back-end changelogs for sharding (IIR work)

Added the `CHANGELOG.md` of aot-core, iir-to-jvm-class-file,
iir-to-cil-bytecode, iir-to-beam and riscv-backend to the document shard plans,
so `--check` and `--unshard` cover their `CHANGELOG.d/`, with history floors for
the two short ones. They are sharded once, ahead of the IIR branches that each
add an entry, so those branches can drop their own copies of the split. The IIR
work also needs interpreter-ir, x86_64-backend, aarch64-backend, iir-to-llvm and
iir-to-wasm, which were already registered.
