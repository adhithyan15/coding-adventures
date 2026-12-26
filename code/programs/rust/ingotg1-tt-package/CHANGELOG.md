# Changelog

## [0.1.0] - 2026-12-26

### Added

- The Tiny Tapeout package for Ingot-G1 (GPU00 slice G1-13, issue #21676), top module
  `tt_um_adhithyan15_ingot_g1`: `gen` writes it, `check` compares it byte for byte.
- `src/`: the chip written by `hnl-verilog` from `build_top(4, 8)`, and a wrapper with a
  two-flop reset synchronizer.
- `test/`: an Icarus testbench that replays the checkerboard shader for one frame and the
  moving ramp for three frames (with `hold`), comparing all VGA and `uio` pins on every clock
  with vectors from a Rust pin model; the model is checked against the netlist in BUILD.
- `checks/`: Verilator lint and Yosys synthesis scripts, and `regen.sh`.
- `PROVENANCE` (stamped at sync time with `gen --source-commit --source-ref`) and
  `PROVENANCE.sha256`.
