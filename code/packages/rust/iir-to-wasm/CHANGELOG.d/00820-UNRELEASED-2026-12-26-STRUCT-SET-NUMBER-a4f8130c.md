## Unreleased - 2026-12-26 - struct set number

Fixed: modules with a field store failed to validate in real engines because
`struct.set` was encoded as `struct.get_u` (#23711). `memory.copy` now takes its
opcode from `wasm-opcodes`.
