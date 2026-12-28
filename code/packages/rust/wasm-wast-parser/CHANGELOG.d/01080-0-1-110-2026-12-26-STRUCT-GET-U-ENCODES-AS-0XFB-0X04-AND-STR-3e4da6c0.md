## 0.1.110 — 2026-12-26 — `struct.get_u` encodes as `0xFB 0x04` and `struct.set` as `0xFB 0x05`

`encode_gc_struct_array_instr` used to swap these two on purpose, to keep the
`struct.set = 0x04` that `wasm-module-encoder` and `wasm-execution` already
used. Its doc comment argued the swap was safe because these bytes never left
the repository. They do: `lang-aot` emits `.wasm` for other engines, and V8
rejected every module whose `struct.set` it read as `struct.get_u`. All the
in-repo crates now use the spec's numbers, so the deviation and its
justification are gone. The doc comment's table is now the spec's table, and
`struct_get_get_s_get_u_set_resolve_field_by_name_and_by_number` expects
`0x04` for `struct.get_u` and `0x05` for `struct.set`.

