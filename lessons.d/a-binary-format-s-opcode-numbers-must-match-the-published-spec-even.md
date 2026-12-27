---
category: Testing & coverage
---

# A binary format's opcode numbers must match the published spec, even when the bytes seem to stay inside the repository

### What went wrong

The WebAssembly GC spec numbers `struct.get_u` as `0xFB 0x04` and
`struct.set` as `0xFB 0x05`. This repository used them the other way round.
`wasm-module-encoder` had shipped `struct.set = 0x04`. When W33 added
`struct.get_u`, `wasm-wast-parser` gave it the free byte `0x05` on purpose, and
its doc comment explained that the swap was safe because "this repo's
`0xFB`-prefixed bytecode never round-trips through anything OUTSIDE" its own
crates. `wasm-execution` and `wasm-validator` followed the same numbers, so
every in-repo test passed.

The assumption was already false. `lang-aot` writes `.wasm` files for any
engine to run. When the `lang_matrix` Wasm column's modules were checked with
Node 22's `WebAssembly.validate`, 36 of 1513 were rejected with "struct.get_u:
... has non-packed type anyref": V8 read every emitted `struct.set` as
`struct.get_u`.

### What to do

- Use the published opcode numbers from the start. Do not keep a wrong number
  to avoid touching a shipped encoder. Renumbering everything in one change
  costs less than renumbering later, once more code depends on the wrong
  number.
- Do not decide that a binary format is internal only. Any byte stream that is
  written to a file can reach another implementation later.
- Check encoder output with an engine outside the repository, not only with
  the repository's own decoder. Keep the bytes the outside engine accepted as
  a golden test, and record a negative control. See
  `wasm-module-encoder/tests/v8_gc_opcodes.rs`, and the related lesson "An
  encoder and decoder written together can share a bug that every round trip
  hides".
- Enforce the spec's validation rules in the in-repo validator as well. Here,
  the rule that `struct.get_s`/`get_u` need a packed field would have caught
  the swap inside the repository.
