## Unreleased - 2026-12-26 - prefixed opcodes from the table

Fixed: `struct.set` is written as `0xFB 0x05` and `struct.get_u` as `0xFB 0x04`
(#23711). Every `0xFB` and `0xFC` instruction is written from the
`wasm-opcodes` tables.
