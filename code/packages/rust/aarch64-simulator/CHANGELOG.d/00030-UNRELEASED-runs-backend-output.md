## Unreleased

### Fixed

- Register 31 in ADD/SUB (immediate) and AND/ORR/EOR (immediate) is now SP, not
  XZR (XZR remains the destination of ADDS/SUBS/ANDS). `apple-m1-simulator`
  delegates here, so it is fixed too (#22980).

### Added

- A native profile, `AArch64Simulator::native()`: little-endian fetch and data,
  the Arm ARM encodings of ADD/SUB and logical immediate, SMULH/UMULH and the
  64-bit REV/REV32,
  64-bit LDP/STP (signed offset, pre- and post-index), ADR/ADRP, and SP
  alignment checking. `UDF`, including the all-zero word, is the typed
  `PermanentlyUndefined`; `SVC` and unmodelled words are `UnknownInstruction`.
- `HostCalls` and `run_hosted`: an injected host for calls to stub addresses,
  with `HostCallFailed` for a refusal and a mandatory step limit.
- `new()` keeps the big-endian Spec 07v teaching profile and its words, which
  the Python corpus and the gate-level crates depend on. Several of those words
  are not the architecture's; do not check generated code with it.
