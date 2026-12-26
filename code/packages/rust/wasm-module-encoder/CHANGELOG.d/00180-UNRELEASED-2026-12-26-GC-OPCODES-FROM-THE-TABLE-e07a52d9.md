## Unreleased - 2026-12-26 - gc opcodes from the table

Fixed: `GcInstruction::StructSet` encoded `0xFB 0x04`, which is
`struct.get_u`; real engines rejected the module (#23711). Sub-opcodes now come
from `wasm_opcodes::GcOp`, a new dependency.
