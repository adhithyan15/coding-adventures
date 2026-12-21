# Changelog

## Unreleased

### Added: the Tiny Tapeout package for Ingot-4 (issue #21022, PF46 section 14)

- `gen` writes `package/`, laid out like the root of a Tiny Tapeout project repository: `info.yaml`
  (yaml_version 6, all 24 pins, `tiles` provisional, `clock_hz` 1000, owner placeholders), `docs/info.md`,
  `LICENSE` (MIT), `src/ingot4_top_w8.v` (the W=8 core written by `hnl-verilog`; byte-identical to the
  committed `hnl-verilog/golden/ingot4_top_w8.v`), `src/tt_um_ingot4.v` (the template top: PF46 7.3 pin map,
  `uio_oe = 0111_1111`, a 2-flop reset synchronizer), `test/tb.v`, `test/Makefile`,
  `test/<program>.hex` and `.exp`, and `.github/workflows/test.yaml`.
- `check` regenerates every file in memory and fails on a missing, stray (a symlink is refused) or differing
  file; the local `make` output (`test/results.xml`, `test/sim_build/`) is ignored.
- The testbench is Verilog-2001 (owner decision: no cocotb, no Python). It serves the ROM with `$readmemh`,
  resets the chip, runs G1-G7, G5e and U1 until `HALTED` within `2 * steps + 4` cycles, reads `R0..R15` with
  the debug peek and `ACC`, `CY`, `PC` from the pins, compares with the golden expectation, and writes JUnit
  `results.xml` itself. A black-box `reset_synchronizer` test runs first. It works for RTL and for
  `GATES=yes` (`VPWR`/`VGND` connected under `GL_TEST`).
- The Makefile writes a failing `results.xml` before simulating.
- The wrapper is hand-written Verilog, not an HNL netlist: HNLF refuses a reset pin that depends on a flop
  (`from_netlist: ... R and S must be functions of the non-clock inputs only`), and a reset synchronizer is
  exactly that.
