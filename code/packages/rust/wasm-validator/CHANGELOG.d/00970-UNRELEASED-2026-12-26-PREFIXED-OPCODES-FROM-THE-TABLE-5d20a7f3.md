## Unreleased - 2026-12-26 - prefixed opcodes from the table

Changed: sub-opcodes of `0xFB` and `0xFC` come from `wasm-opcodes`, and the
`0xFB` one is read as a LEB128 `u32` (#23711).
