# coding_adventures_wasm_opcodes

Opcode metadata for Dart WebAssembly tooling: the full single-byte
table (188 entries), the atomic family (67 `0xFE` sub-opcodes), and the
SIMD family (252 `0xFD` sub-opcodes with lane-shape kinds), each with
by-byte and by-name lookup. Tables are transcribed from the reference
and verified by an automated row-for-row diff plus 77 mirrored tests.
