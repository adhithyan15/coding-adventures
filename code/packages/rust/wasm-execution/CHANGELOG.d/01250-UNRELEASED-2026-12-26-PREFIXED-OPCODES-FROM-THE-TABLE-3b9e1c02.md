## Unreleased - 2026-12-26 - prefixed opcodes from the table

Changed: the decoder and both prefix handlers match on `wasm_opcodes::GcOp` /
`MiscOp` with no hand-typed sub-opcode, and read the `0xFB` sub-opcode as a
LEB128 `u32`, as the validator does (#23711).
