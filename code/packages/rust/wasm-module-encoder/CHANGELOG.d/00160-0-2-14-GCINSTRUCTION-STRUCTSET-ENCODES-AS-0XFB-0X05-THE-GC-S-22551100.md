- 0.2.14 (`GcInstruction::StructSet` encodes as `0xFB 0x05`, the GC spec's
  `struct.set`; it used to emit `0xFB 0x04`, which is `struct.get_u`):
  every in-repo decoder used the same wrong number, so round trips passed,
  but V8 rejected `lang-aot`'s modules with "struct.get_u: ... has
  non-packed type anyref". New `tests/v8_gc_opcodes.rs` compares a whole
  cons-cell module (`struct.new`, `struct.set`, `struct.get`, `ref.test`)
  with bytes that Node v22.24.0 (V8 12.4) validates and runs, and records
  that the same bytes with `0x04` are rejected.

