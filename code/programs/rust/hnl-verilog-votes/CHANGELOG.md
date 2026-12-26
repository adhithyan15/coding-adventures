# Changelog

All notable changes to the `hnl-verilog-votes` program will be documented in this file.

## [Unreleased]

### Documentation
- README: the sky130 vote is a logic-equivalence check and records no slew or timing result (A5, #22228).

### Added
- First version: slice 2 of the HNL-to-Verilog writer (issue #20809), the independent external vote of `code/specs/hnl-verilog.md` section 11.
- `gen`, `record`, `check` and `list` commands; `votes.sh` orchestrates Yosys, Icarus Verilog and Verilator.
- A 22-design corpus (Ingot-4 tops W=8 and W=12, `all_cells`, `all_flops`, eight seeded random netlists with hostile names, directed asynchronous sequences, the hazard example, time-zero designs).
- An independent gold model written from the `hnl-aig` cut; text mutants of the writer's output as negative controls.
- Committed records `results/<name>.json` binding every outcome to the SHA-256 of the Verilog, the gold model and the testbenches; `check` verifies them without any external tool.
