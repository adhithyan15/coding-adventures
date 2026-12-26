# Changelog

All notable changes to the `hnl-verilog-votes` program will be documented in this file.

## [Unreleased]

### Added
- Design 27: the registered `cbus4` monitor brick (ING05 B-cbus, #23301), driven with random bus
  traffic and resets.
- Designs 25 and 26: the registered `timer` and `clock-enable-div` bricks (ING05 B6, #21582).
- A 24th corpus design: the registered `reset-sync` brick (ING05 B9, #21584), with `rst_in` pulses
  between clock edges and releases.
- A 23rd corpus design: the registered `rom-image` brick (ING05 B2, #21578). Its gold model is a
  Verilog `case` table written from the image, so the Yosys equivalence compares the gates with the
  image. Entries may now bring their own gold model.

### Documentation
- README: the sky130 vote is a logic-equivalence check and records no slew or timing result (A5, #22228).

### Added
- First version: slice 2 of the HNL-to-Verilog writer (issue #20809), the independent external vote of `code/specs/hnl-verilog.md` section 11.
- `gen`, `record`, `check` and `list` commands; `votes.sh` orchestrates Yosys, Icarus Verilog and Verilator.
- A 22-design corpus (Ingot-4 tops W=8 and W=12, `all_cells`, `all_flops`, eight seeded random netlists with hostile names, directed asynchronous sequences, the hazard example, time-zero designs).
- An independent gold model written from the `hnl-aig` cut; text mutants of the writer's output as negative controls.
- Committed records `results/<name>.json` binding every outcome to the SHA-256 of the Verilog, the gold model and the testbenches; `check` verifies them without any external tool.
