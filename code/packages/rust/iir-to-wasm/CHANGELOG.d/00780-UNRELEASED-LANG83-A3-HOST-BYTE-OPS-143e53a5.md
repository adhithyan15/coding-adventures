## Unreleased — LANG83 A3 — host byte ops: Wasm lowering

Imports `env.__host_read_byte() -> i32` (byte or -1) and `env.__host_write_byte(i32)`. The module keeps end of input sticky, substitutes the end value and traps `Trap.Overflow` on an out-of-range write.

