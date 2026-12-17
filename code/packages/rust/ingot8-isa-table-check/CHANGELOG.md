# Changelog

## Unreleased

### Added

- New crate (Ingot-8 slice **I8-03**, `code/specs/ING07-ingot-8.md` section 9.1): the
  256-row `isa-table` (`code/specs/data/ingot8/isa-table.tsv`) as a typed value (`parse`,
  `committed`, `IsaTable`, `Row`, `MemAccess`, `TableError`) and its `digest` (the 12-hex prefix
  goes into the `decode-pla` module name, ING05 2.3).
- `tests/oracles.rs`: every row against `intel8008-simulator` (full probe battery) and
  `intel8008-gatelevel` (lighter battery), on length, mnemonic, written register, read registers,
  condition and sense, port, memory access and bus cycles; the 63 undefined bytes fault atomically
  on both; and the two oracles are equal on all 256 x 6 probes. Exhaustive over the 256 first
  bytes for the probe states used; a check, not a proof.
- `tests/encoders.rs`: the table against `intel-8008-assembler` and `intel8008-encoder`, in both
  directions, with the disagreements pinned and cited (F4 / #21760 `OUT`, F7 / #21761 `RET`, F8
  `MOV`, F9 aliases).
- `tests/boundary.rs`: the `0x3FFF` rule (F13), the halt rule and the reset state (F11) on both
  oracles.
- BUILD, BUILD_windows, `required_capabilities.json` (no capabilities).

### Changed (review round 1)

- Shape rules in `parse`: every column is enforced both where it applies and where it does not
  (`cond`/`sense`, `port` bound to the mnemonic, `src`, `dst`, `mem`, `dst = M` iff a write, an
  undefined row blank with one `IF` cycle). Per-class counts asserted one class at a time.
- `tests/oracles.rs`: reads use the table's `src` for `INR`, `DCR`, rotates and `OUT`; `class` is
  compared with the class of the oracle's mnemonic; the bus is built from observations only
  (consumed bytes, observed `M` read and write, the oracle's own `IN`/`OUT`); the gate-level rows
  run as four parallel tests (suite time about 120 s to about 30 s); the setup flags are asserted.
- `tests/encoders.rs`: the assembler's whole encoding length must equal the row length.
- A unit test `include_str!`s `ISA-ingot8-step-model.md` and requires the current digest in it.
- `#![forbid(unsafe_code)]`, generated `src/capabilities.rs`, `effect_certificate.json`, and the
  module, certificate and coverage lines in BUILD.
- The Go build tool schedules this crate when the TSV or the contract changes
  (`repository_inputs.go`, `ingot8_isa_table_inputs_test.go`).
