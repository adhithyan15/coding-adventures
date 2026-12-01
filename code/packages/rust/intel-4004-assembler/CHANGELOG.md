# Changelog

## Unreleased

- Assemble the one-byte accumulator group (`CLB`, `CLC`, `IAC`, `CMC`, `CMA`, `RAL`, `RAR`, `TCC`, `DAC`, `TCS`, `STC`, `DAA`, `KBP`, `DCL`). `CLC` is required by the stale-carry fix in `ir-to-intel-4004-compiler`.

- Initial Rust port of the Intel 4004 assembler.
