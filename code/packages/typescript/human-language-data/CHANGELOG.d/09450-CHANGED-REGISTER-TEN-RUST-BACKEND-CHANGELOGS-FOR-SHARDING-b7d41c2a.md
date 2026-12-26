### Changed — Register ten Rust back-end changelogs for sharding (IIR work)

Added the `CHANGELOG.md` of interpreter-ir, aot-core, x86_64-backend,
aarch64-backend, iir-to-llvm, iir-to-wasm, iir-to-jvm-class-file,
iir-to-cil-bytecode, iir-to-beam and riscv-backend to the document shard plans,
so `--check` and `--unshard` cover their `CHANGELOG.d/`, with history floors for
the two short ones. They are sharded once, ahead of the IIR branches that each
add an entry, so those branches can drop their own copies of the split.

