### Changed — Register five Rust changelogs for sharding (LANG83 A3)

Added the `CHANGELOG.md` of aot-core, iir-to-jvm-class-file,
iir-to-cil-bytecode, iir-to-beam and riscv-backend to the document shard plans,
so `--check` and `--unshard` cover their `CHANGELOG.d/`, with history floors
for the two short ones. The other changelogs this branch had sharded were
already registered on main.

