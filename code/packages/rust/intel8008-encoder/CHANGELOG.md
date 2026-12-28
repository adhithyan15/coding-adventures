# Changelog — intel8008-encoder

## [Unreleased]

### Fixed

- `RET` is now `0x3F`, the unconditional return both Intel 8008 oracles
  decode. It was `0x07`, which is `RTC` (return if carry set). ING07 F7 /
  #21761 (slice I8-06a). No in-workspace caller used the constant besides tests.

### Added

- Add required_capabilities.json (pure computation).

## v0.1.0 — 2026-06-03 — initial carve-out

Phase 6 of the historical-arch backend migration.  Opcode
constants + canonical word constants + `encode_*` helpers
carved from iir-to-intel8008 v0.3.9.
