# Changelog

## Unreleased

### Changed

- I8-06a (#21760, #21761): `tests/encoders.rs` now asserts the fixed agreement. `RET` is `0x3F`
  from the assembler and the encoder (the table's `RET`); the assembler emits `OUT` only for
  ports 17 and 21 and refuses the rest, so the only remaining disagreements are the 27 `MOV`
  pairs (F8), the aliases (F9) and the two unassemblable `OUT` bytes (`0x32`, `0x3A`).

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

### Changed (review round 2)

- `parse` rebuilds the mnemonic from class, `dst`, `src`, `cond`, `sense` and `port` and requires
  equality (S1-S3): `dst` is now required for `MOV`, `MVI`, `INR`, `DCR`, `ROT`, `IN` and is `A`
  for `ALU`/`ALUI` except a compare; `OUT` has `src = A`; rotates have `dst = src = A`; `INR`/`DCR`
  have `dst = src`; `JMP`, `CAL`, `RET`, `HLT` are named by their class; `RST n` has `n` in 0..=7.
- Numbers must be in canonical spelling (S4): `0x0A` not `0x0a`/`0x+A`, no `+17`, `017`, `+2`.
- `IN` ports must be 0..=7 and `OUT` ports 17, 21, 25, 29, with a typed `BadField` (S5); the
  index-out-of-bounds in the oracle check cannot be reached.
- New test `every_single_column_mutant_of_a_defined_row_is_caught`: every single-column change of
  every defined row (length, class, dst, src, cond, sense, port, mem, bus) is rejected by `parse`
  or by the simulator check; the 27 mutants that slipped in round 1 are asserted by name.
- Wording (S6-S8): the spec evidence cells restored for `MVI`, `INR`/`DCR`, `ALU`, `ALUI`, `JMP`;
  the rung word `checked` is a target, not a claim; the remaining exceptions (letters of
  invisible-effect rows pinned by the mnemonic rule, the bus list built from observations) are
  stated in the README, the contract and `lib.rs`.

### Changed (review round 1)

- Shape rules in `parse`: the columns are checked both where they apply and where they do not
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
