## [0.9.103] - 2026-12-26 - `struct.get_u` is `0xFB 0x04` and `struct.set` is `0xFB 0x05`, as in the GC spec

The `0xFB` decoder and handler had these two sub-opcodes swapped:
`struct.set` was `0x04` and `struct.get_u` was `0x05`. The GC proposal's
binary grammar has them the other way round. `wasm-module-encoder` and
`wasm-wast-parser` used the same swapped numbers, so every in-repo round trip
passed. V8, however, read each `struct.set` that `lang-aot` emitted as
`struct.get_u` and rejected the module: 36 of the 1513 `lang_matrix` Wasm
modules failed `WebAssembly.validate` in Node 22 with "struct.get_u: ... has
non-packed type anyref".

- `decode_function_body`'s sub-opcode table and `DecodedOperand::Gc`'s doc
  table now list `0x04 struct.get_u` and `0x05 struct.set`. The decoder's
  two-immediate `0x02..=0x05` arm is unchanged, because all four take the same
  immediates.
- The `0xFB` handler reads fields for `0x02..=0x04` and writes for `0x05`.
- Hand-written bytecode in the tests (`test_decode_struct_ops_carry_indices`,
  the cons-cell mutation test and the W33 packed-field tests) now uses the
  spec's numbers.

Modules produced by older builds of this repository, with `struct.set` encoded
as `0x04`, are now read as `struct.get_u`. No such module is committed.

