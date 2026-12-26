# Changelog

All notable changes to the `hnl-verilog` package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased] - Ingot-4 top module rename

### Changed
- The README example and the module-name test in `tests/hostile.rs` use `tt_um_adhithyan15_ingot4`, the new name of the Ingot-4 Tiny Tapeout top. No library change.

## [Unreleased] - review fixes

### Added
- `WriteOptions::strict_async` (default `false`) and `VerilogError::AsyncNotHazardFree { flop, pin, why }` with `Hazard::{Cone, SharedSource}`: an opt-in check that every `R`/`S` is a constant tie, a primary-input bit or a `BUF`/`NOT` chain from one input bit, and that a `DFF_RS` does not take `R` and `S` from the same input bit. The default output (and the goldens) is byte-identical.
- Tests: `tests/strict.rs`; directed asynchronous sequences in `tests/simulate.rs` (R and S pulses with no clock, every `DFF_RS` assert/release order except the documented simultaneous release, a clock that is a bit of a vector port, all 64 vectors of `all_cells`); hostile tests for each fail-closed importer rejection in `tests/readback.rs`.

### Changed
- `is_escapable` also refuses a backslash, so spec section 8 holds for the writer alone.
- Test importer is fail-closed: assignments to an unknown name, an input bit or a `reg`, an unrecognised left-hand concatenation, a strobe number that is not its flop's Q id, and duplicate strobe/output definitions are errors.
- Test evaluator: a `0 -> x` edge counts as rising; its documentation says it is a glitch-free settle-then-fire evaluator.
- Spec (`code/specs/hnl-verilog.md`): hazards on asynchronous cones (section 2.2), time zero unspecified (2.3), strobe cost against hnl-flat section 6, naming hazards for back-end tools (3.4), honest wording of the evaluator and of the mutation tests (7, 8, 2.1), and a slice-2 section (11) listing what the external votes must cover, with a corrected Yosys sketch.

## [0.1.0] - slice 1 (issue #20809)

### Added
- `write_verilog(&FlatNetlist) -> Result<String, VerilogError>` and `write_verilog_with(&FlatNetlist, &WriteOptions)`: structural Verilog-2001 from an HNLF netlist (spec `code/specs/hnl-verilog.md`). One `module`; one `assign` per cell; one `always @(posedge ...)` block per flip-flop; asynchronous, active-high reset and set, reset first; no `initial` (HNLF defines no power-up state).
- `DFF_RS` set strobe (`h = s & ~r`) so that "R falls while S is still high" sets the flop at once, as hnl-flat 1.5 requires.
- Tied-off asynchronous pins (`R`/`S` on id 0 or 1) are spelled as the named wires `#0` and `#1`, so they survive read-back.
- Naming: every identifier is an escaped identifier; made-up names contain `#` or `@`, which no HNLF name can, so no HNLF name can collide with them (five spellings, spec section 3).
- Input vectors are unpacked into scalar wires and output vectors are one concatenation, so every operand is a scalar (no width mismatch, no bit-select in an expression).
- `WriteOptions` (`limits`, `max_bytes`, `module_name`), `VerilogError` (closed enum with a capped, escaped echo), `MAX_BYTES_DEFAULT` (64 MiB), `MAX_BYTES_CEILING` (1 GiB), `PureCapabilities`.
- Header line `// source hnlf-sha256:<hex>`: the Verilog names the exact design it was written from.
- Tests: `templates` (spec tables line by line), `readback` (the repository's Verilog parser plus an independent importer; identity equal), `simulate` (an event-driven interpreter of the parsed text against `hnl_flat::Machine`), `golden`, `mutation`, `hostile`, and unit tests.
- `golden/ingot4_top_w8.v`, `golden/ingot4_top_w12.v`, and `examples/golden.rs` (`gen` / `check`).
- `BUILD` and `BUILD_windows`: fmt, clippy `-D warnings`, tests, the release-only heavy test, golden check, rustdoc `-D warnings`, the capability analyzer and the effect certificate, coverage gate at 95%.

### Not in this slice
- Verilator lint and a Yosys equivalence check of the emitted Verilog (slice 2).
- The Tiny Tapeout wrapper (`tt_um_*`, issue #21022); `WriteOptions::module_name` lets the core be named for it.
