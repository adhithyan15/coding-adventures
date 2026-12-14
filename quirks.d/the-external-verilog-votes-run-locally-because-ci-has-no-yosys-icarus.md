---
package: rust/hnl-verilog-votes
lane: rust
rung: infra
status: mitigated
---

# The external Verilog votes run locally because CI has no Yosys, Icarus or Verilator, and CI checks their committed record instead

The slice-2 votes of `code/specs/hnl-verilog.md` section 11 need Yosys,
Icarus Verilog, Verilator, g++ and make. The CI image has none of them, so
`code/programs/rust/hnl-verilog-votes/votes.sh` is run locally and its outcomes
are committed as `results/<design>.json`.

**Mitigated:** the BUILD runs `hnl-verilog-votes check`, which needs no external
tool. It regenerates the writer's Verilog, the gold model and the testbenches
in memory and fails if their SHA-256 differs from the committed record, so a
change to the writer, the converter, the Ingot-4 netlists or the generators
cannot leave a stale record behind. It cannot re-run the tools: a reviewer who
changes any of those inputs must rerun `votes.sh` where the tools are
installed and commit the new `results/`.
