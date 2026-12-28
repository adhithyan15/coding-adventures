## Unreleased - 2026-12-26 (`struct.set` is `0xFB 0x05`)

- No source change: `field_store` still lowers to
  `GcInstruction::StructSet`, which `wasm-module-encoder` 0.2.14 now encodes
  as the GC spec's `0xFB 0x05` instead of `0xFB 0x04` (`struct.get_u`).
  `gc_field_store_emits_struct_set` and the `field_load` + `field_store`
  test now expect `0xFB 0x05`, and the first also checks that `0xFB 0x04`
  does not appear.

