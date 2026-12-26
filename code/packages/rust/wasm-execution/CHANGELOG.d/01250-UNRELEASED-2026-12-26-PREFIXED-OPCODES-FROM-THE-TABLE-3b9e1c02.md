## Unreleased - 2026-12-26 - prefixed opcodes from the table

Fixed: `struct.set` is `0xFB 0x05` and `struct.get_u` is `0xFB 0x04`, as the
GC proposal numbers them; they were swapped (#23711). The decoder and both
prefix handlers match on `wasm_opcodes::GcOp` / `MiscOp` with no hand-typed
sub-opcode, and read the sub-opcode as a LEB128 `u32`, as the validator does.
