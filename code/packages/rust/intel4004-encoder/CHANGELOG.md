# Changelog — intel4004-encoder

## Unreleased - Nib port I/O built-ins (#22963)

- Add `encode_wmp`, `encode_wrr`, `encode_rdr` and their opcode constants.

## [Unreleased]

### Added

- Add pure `encode_add`/`encode_clc` helpers and opcode constants for the
  register-add/clear-carry sequence required by Nib's modulo-16 `add_u4`.
- Add required_capabilities.json (pure computation).

## v0.2.0 — 2026-08-31 — RAM addressing and data operations

Adds pure encoders for `FIM`, `SRC`, `DCL`, `WRM`, `RDM`, and the four
RAM-status read/write instructions. These are the complete instruction
families needed to map Nib's one-nibble `bcd` statics across the 4004's 256
main and 64 status RAM characters.

## v0.1.0 — 2026-06-03 — initial carve-out from iir-to-intel4004 v0.3.0

Phase 4 of the historical-arch backend migration (see
`code/specs/HISTORICAL-ARCH-BACKEND-MIGRATION.md`).  Same byte
values as the deprecated `iir-to-intel4004`; this crate just
moves the encoding tables to the proper architectural layer.

### Added

- `LDM_OPCODE` (0xD0), `LD_OPCODE` (0xA0), `XCH_OPCODE` (0xB0),
  `JUN_OPCODE` (0x40).
- `HALT_LOOP = [0x40, 0x00]` (`JUN 0x000`).
- `GP_REGISTER_COUNT` (= 16), `LDM_MAX` (= 15), `LDM_MIN_SIGNED`
  (= -8).
- `encode_ldm`, `encode_ld`, `encode_xch`, `encode_jun`.

### Tests

9 unit tests + 1 doctest pin every opcode and every `encode_*`
byte output (including edge cases: zero, max 4-bit, overflow
masking, max 12-bit JUN address).
