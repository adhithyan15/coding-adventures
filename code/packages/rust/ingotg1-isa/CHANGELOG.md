# Changelog

## Unreleased

### Added

- First slice of the Ingot-G1 ISA (GPU00 slice G1-03, `code/specs/GPU00-ingot-g1.md`):
  `lane_step`, `done_step` and the 4-lane `array_step`, written once over `hw_proof::BvDomain`
  (executable on `Concrete`, 64 cases per call), covering every row of section 2.3 and the
  mask rules of section 2.4.
- `opcodes`: the section 2.2 encoding as data (`Instr`, total `decode`, `encode`).
- `ShaderImage` (at most 16 bytes, `Err(TooLong)` beyond) with the one-clock ROM image
  rotation (`rom[a] = slot[(a + 1) mod 16]`) and its inverse.
- `assembler`: assembler (`;` or newline separated, `#` comments) and disassembler.
- `validate`: the define-before-use validator of section 2.5, tracking the mask as an
  identity-and-polarity pair; rejects the section 2.5 counterexample.
- `reference`: the golden shaders S1..S6 and directed tests T1, T2 (source, bytes, closed-form
  colour).
- `interp`: a plain `u8` interpreter, independent of `lane_step`.
- Tests: all rows of section 2.3 at 8 bits (the two-register rows over all 65,536 `(a, b)`
  pairs), goldens and T1/T2 byte-exact, model = interpreter = closed form on every golden and
  on seeded random sweeps; 100% line coverage under `cargo tarpaulin` (LLVM engine).
- BUILD, BUILD_windows, `required_capabilities.json` (no capabilities) and a committed
  effect certificate.
