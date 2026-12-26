# Changelog

## [0.1.0] - 2026-12-26

### Added

- `Ingot4m`, a behavioural model of the whole Ingot-4M microcontroller (ING04
  section 11, issue #22964): `intel4004-simulator` as the core, 256-byte ROM, one RAM
  chip, `RDR` and `TEST` input pins behind a two-flop synchroniser, `WRR` and `WMP`
  output latches, a bounded pin-change log, reset, clock counting and a state snapshot.
- `PortWiring::LoopBack` and `InputSync::Direct` for lock-step against the oracles.
- Demo ROM images: blink, button, two-digit BCD counter, keypad scan.
- Tests pinning inverted `JCN` at `0xFE` and `0xFF`, with `TEST` asserted and not.
