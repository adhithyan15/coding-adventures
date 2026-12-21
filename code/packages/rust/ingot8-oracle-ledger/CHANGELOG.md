# Changelog

## Unreleased

### Changed

- I8-06a (#21760, #21761): the F4 and F7 tests that pinned the encoder/assembler disagreements
  now assert the fixed agreement (`fixed_f04_*`, `fixed_f07_*`): `RET` is `0x3F` in the encoder,
  assembler and both oracles; `OUT 17`/`OUT 21` round-trip assembler to oracle decode to latch;
  every other `OUT` port is refused by the assembler. Tests that record oracle behaviour (what
  the oracles do with `0x07`, `0x03` and the 24 `p << 1` bytes) are unchanged, except that the
  corpus-port test writes its three bytes literally since the assembler no longer emits them.

### Added

- New test-only crate, Ingot-8 slice **I8-01** (`code/specs/ING07-ingot-8.md`, section 9.1): the
  **oracle ledger**. `OBSERVED:` tests pin findings **F4 and F7 to F13** of section 3.4 on both
  8008 oracles side by side (`intel8008-simulator` and `intel8008-gatelevel`), so that a change
  to either oracle's behaviour for these findings fails a test (broader drift is I8-01b, the
  differential fuzz, #21798). Neither oracle crate is edited.
- Library: the `Oracle` trait (forwards to the two CPUs' identical public API), `for_each_oracle`,
  `boot`, `step_n`, `probe`.
- 32 tests, one file per finding: F4 `OUT p` assembles to `p << 1` (24 ports decoded one by one;
  only 17 and 21 write a latch; 25 and 29 decode and write nothing); F7 `RET` is `0x07` (RTC),
  `0x03` (RFC) or `0x3F`, `HLT` is `0x76` or `0xFF`; F8 193 defined and 63 undefined bytes
  (literal list), 37 `MOV` slots (literal list), length histogram; F9 the 16 return bytes against
  an independently restated `DDD & 3` rule over 10 flag states; F10 `IN` has 8 opcodes, `OUT` 4,
  latch bounds; F11 `reset()` versus `run()`; F12 nine nested calls and eight returns (the eighth at depth 0), seven calls then seven returns, and `RST`, against a
  restated rotating-register model; F13 `TruncatedInstruction` at `0x3FFE`/`0x3FFF`, 14-bit PC.
- BUILD, BUILD_windows, `required_capabilities.json` (no capabilities) and a committed effect
  certificate.
