# Changelog

All notable changes to the `ingotg1-verilog-votes` program will be documented in this file.

## [Unreleased]

### Added
- First version: slice G1-07 of `code/specs/GPU00-ingot-g1.md` (issue #21670), the Verilog and
  Yosys spike of Ingot-G1, built like its Ingot-4 precedent `hnl-verilog-votes`.
- `gen`, `record`, `check`, `list` commands; `votes.sh` orchestrates Verilator and Yosys.
- Two designs, `build_top(4, 8)` (`g1`) and `build_top(2, 8)` (`g1_2l`), written to Verilog by
  `hnl-verilog`.
- Votes: Verilator `-Wall` lint against a derived allowed-warnings list; Yosys `stat` in the
  Ingot-4 generic flow and in a cmos-mapped flow (transistors, gate-equivalents); equivalence of
  the writer's Verilog with each synthesised netlist, with two negative controls; the `BUF`
  survival census (open question O12).
- Committed `results/<name>.json` (SHA-256 of the Verilog, tool versions, figures) and
  `allowed/<name>.txt`; `check` verifies both without any external tool and re-derives every
  number the netlist fixes (flops, `BUF` census, dead cells, the warning list) and the
  gate-equivalent arithmetic.
