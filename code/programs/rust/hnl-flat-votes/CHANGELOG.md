# Changelog: `hnl-flat-votes`

## 0.1.0

- New program (assurance slice A4, #22227, epic #22223): the external Yosys vote on the HNL flattener,
  for the open assumption `tcb.hnl.from-netlist-correct`. Follows `hnl-verilog-votes` (gen, record,
  check, votes.sh, committed receipts that CI byte-checks without Yosys).
- `hier`: a small hierarchical Verilog writer for `gate_netlist_format::Netlist` (one Verilog module
  per HNL module, module instances kept, the cell templates of HNLF 1.1 and the flip-flop templates of
  `hnl-verilog` 2.2). It never sees a flat netlist.
- `corpus`: fifteen designs: the thirteen netlists the Ingot-4 proofs cite (eleven blocks, the two CPU
  tops), a `reference` hierarchy with every flattening feature and every cell and flip-flop kind, and a
  `wide` bus design.
- `plan`: per design, `<name>.hier.v`, `<name>.flat.v` (`from_netlist` then `hnl-verilog`), the Yosys
  script (`flatten`, flip-flop registers renamed to the flat names, `equiv_make`, `equiv_simple`,
  `equiv_induct`, `equiv_status -assert`), and up to three mutants of the flat file (crossed net,
  swapped binding, dropped cell) that Yosys must reject.
- `record`, `check`: `results/<name>.json` binds every outcome to the SHA-256 of the hierarchical file,
  the flat file, the script and the netlist identity; `check` regenerates all of it, runs
  `hnl-flat-check` on each pair, and refuses a stale hash or a vote that is not `pass`.
- First local run (Yosys 0.33): 15 of 15 designs proven equivalent (128 matched pairs on the W = 8 CPU:
  15 output bits and 113 flip-flop states), 40 of 40 mutants rejected.
- The vote is an external witness; it raises no rung.
