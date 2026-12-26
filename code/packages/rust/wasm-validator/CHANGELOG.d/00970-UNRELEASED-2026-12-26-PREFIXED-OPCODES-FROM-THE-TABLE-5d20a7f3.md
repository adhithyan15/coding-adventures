## Unreleased - 2026-12-26 - prefixed opcodes from the table

Fixed: `struct.set` is `0xFB 0x05` and `struct.get_u` is `0xFB 0x04`; the two
were swapped (#23711). Sub-opcodes of `0xFB` and `0xFC` come from
`wasm-opcodes`, and the `0xFB` one is read as a LEB128 `u32`.
