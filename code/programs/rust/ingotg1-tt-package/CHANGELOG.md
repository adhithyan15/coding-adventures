# Changelog

## [Unreleased]

### Security: hardening after review

- `checks/regen.sh` fails closed: a commit that cannot be fetched is a failure, and the `REGEN_REQUIRED` variable
  is gone (no local use needed it). `source_ref` must be `main` and the commit an ancestor of `main`; `claude/`
  branches are no longer accepted by the script or by `gen --source-ref`. A listed file, or either provenance
  file, that is a symlink, lies under one or is not a regular file is refused; copies use `cp -P`
  (`--no-dereference`, in the form both GNU and BSD `cp` accept). `tests/regen.rs` runs the script.
- The generated workflows pin `actions/checkout` (v7.0.1) and `actions/upload-artifact` (v7.0.2) to full commit
  ids, the ones their `v7` tags named on 2026-12-26.
- `check` reads only regular files of at most 4 MiB; `gen` writes through a `create_new` temporary file and a
  rename. `package/` is regenerated.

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
