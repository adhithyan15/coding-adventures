# Changelog

All notable changes to the `hnl-verilog` package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
