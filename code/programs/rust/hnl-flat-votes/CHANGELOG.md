# Changelog

## 0.1.0, round 3 (polish)

- `votes.sh`: `private_dir` runs in a subshell with `set -f` and refuses a trailing `+` (POSIX ACL) in
  the mode; tested with a stubbed `ls`. The Yosys inputs did not change (no change to `hier.rs`,
  `plan.rs` or the corpus), so the committed records are still the ones the Yosys 0.33 run produced.
- BUILD, BUILD_windows and Cargo.toml say "binding fields and vote outcomes", not "byte for byte". README: the
  accumulator has a multiplexer and lacks `wrong_kind`.

## 0.1.0, round 2 (review fixes for A4)

- Three more mutant classes (`wrong_kind`, `crossed_flop_d`, `flop_kind`), two of them on flip-flops;
  a design now gets every class that applies, so the accumulator has five mutants instead of one.
  Selection now includes cells that drive flip-flop inputs. Each record binds the Verilog and script
  hash of every mutant (`mut_<m>_verilog_sha256`, `mut_<m>_script_sha256`).
- Re-run with Yosys 0.33: 15 of 15 designs reported equivalent; 72 of 72 mutants rejected. Records
  regenerated.
- `check` now says what it checks (binding fields), not "byte for byte". Two tests tie the records to
  the `ingot4-proofs` receipts from both sides (see the README).
- README: what is independent (the hierarchical writer, Yosys's flattening) and what is not (the plan
  uses `hnl-flat-check`'s elaboration for the flip-flop pairing; symbol names are not voted on).
- `votes.sh`: the work-directory permission test no longer uses GNU `find -perm /mode` (it parses
  `ls -ldn` and `id -u` and refuses what it cannot parse); records are written to `results/` next to
  the script whatever the current directory is; the work directory's path is printed.
- `hier.rs`: an output connection with no bit is an error, not a panic. Test scratch directories are
  removed.
: `hnl-flat-votes`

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
- First local run (Yosys 0.33): 15 of 15 designs reported equivalent by Yosys (128 matched pairs on the W = 8 CPU:
  15 output bits and 113 flip-flop states), 40 of 40 mutants rejected.
- The vote is an external witness; it raises no rung.
