### Added

- `code/programs/rust/hnl-verilog-votes`: the slice-2 external vote on the HNL-to-Verilog writer (issue #20809, `code/specs/hnl-verilog.md` section 11): a 22-design corpus, an `hnl-aig` gold model, a Yosys / Icarus / Verilator / sky130 run by `votes.sh`, and committed per-design records bound to the SHA-256 of the Verilog that `check` verifies without any external tool.
- `code/specs/hnl-verilog.md` section 11.1 and 11.2: what was run and its findings (Icarus 12.0 does not reproduce the section 2.2 glitch; Verilator `SYMRSVDWORD` on hostile names; Verilator 5.020 `--x-initial-edge` aborts with `--timing`).
