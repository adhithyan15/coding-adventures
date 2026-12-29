## Unreleased - 2026-12-26 - opcode table transcription test

New `tests/spec_transcription.rs` (LANG110 SM20a) compares `OPCODES`,
`ATOMIC_OPS` and `SIMD_OPS` with tables typed by hand from the WebAssembly
specification, in both directions, and lists the instructions the crate lacks.
The vector table also checks that each `SimdOpKind` variant spells its
instruction. The README describes the test.

