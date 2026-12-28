# Changelog

All notable changes to the `ingotg1-verilog-votes` program will be documented in this file.

## [Unreleased]

### Fixed (security review, LOW)
- `ge_cmos`, `um2_cmos`, `ge_spec6` and the `comb + flops` sums of `check` use checked arithmetic:
  a tampered receipt with astronomical counts is a reported problem, not an overflow panic
  (`ge_*` return `Option<u64>`).
- `votes.sh` checks a caller's work directory with a portable `id -u` + `ls -ldn` parse (owner,
  group/other write bits, no trailing `+` ACL mark, anything unparsable refused) instead of
  `find -perm /022`, which fails open where `find` lacks the test.
- `votes.sh` resets `gcomb=0` at the top of `vote_design`.
- `votes.sh` passes `--results "$HERE/results"` to `record`, so records are written only under the
  package's `results/`. Receipts are unchanged.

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
