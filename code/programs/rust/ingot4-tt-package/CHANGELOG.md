# Changelog

## Unreleased

### Security: hardening after review

- The generated `test.yaml` pins `actions/checkout` (v7.0.1) and `actions/upload-artifact` (v7.0.2) to full commit
  ids, the ones their `v7` tags named on 2026-12-26. `package/` is regenerated.
- `check` reads only regular files of at most 4 MiB, in the package and in the golden corpus, and walks the package
  for symlinks before it reads anything.
- `gen` writes through a `create_new` temporary file and a rename. It now also refuses a symlinked destination
  *file* (before, only symlinked directories were refused, and the write followed a linked file).

### Changed: the top module is `tt_um_adhithyan15_ingot4`

- Renamed from `tt_um_ingot4` in the generator, `info.yaml` (`top_module`, `source_files`), the wrapper file
  (`src/tt_um_adhithyan15_ingot4.v`), `test/Makefile`, `test/tb.v` and `docs/info.md`. The name carries the owner's
  GitHub username, so a clash is very unlikely; it has not been checked against the Tiny Tapeout registry, and the
  uniqueness `OWNER-TODO` is replaced by a comment saying so.

### Changed: the owner's author, Discord and copyright values

- `info.yaml` now has `author: "Adhithya Rajasekaran"` and `discord: ""` (the owner has no Discord account; the
  Tiny Tapeout template allows an empty value). `LICENSE` stays MIT and reads
  `Copyright (c) 2026 Adhithya Rajasekaran`. `package/` is regenerated.
- Tests assert these values, that no `OWNER-TODO` remains for the three fields, and that the name appears in no
  other file of the package. The ROM condition and the tile size
  remain `OWNER-TODO`.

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
- The package workflow's token is read-only (`permissions: contents: read`), and the one third-party
  action (`test-summary/action`) is pinned to the commit of tag v2.6 instead of the movable tag
  (security-review hardening).
- The workflow's checkout step sets `persist-credentials: false`: no later step needs git
  credentials, so the token is not left in `.git/config` (security-review hardening).
- The wrapper is hand-written Verilog, not an HNL netlist: HNLF refuses a reset pin that depends on a flop
  (`from_netlist: ... R and S must be functions of the non-clock inputs only`), and a reset synchronizer is
  exactly that.

### Changed: review round 1

- The testbench now checks `uio_oe = 7F` and `uio_out[7] = 0` (reset test and every program), `PHASE` (0 after reset
  and at halt; 1 for exactly `cycles - 2 - steps` cycles), a halted chip clocked five more times with a non-zero
  `ui_in[7:4]`, and clears the expectation to X before each `$readmemh`. `rst_n` is released with a settle delay, never
  in the time step of a rising edge.
- New `testpin` module and programs `T1a`/`T1b`: a `JCN` on the `TEST` pin driven by `uio_in[7]` (`uio_in` = `80`
  and `7F`). The expectation is from the `ingot4-isa` model, cross-checked on the netlist simulator by `gen`, and
  labelled as such in the `.exp` files. `.exp` files now start with two `//` comment lines (source).
- `gen` refuses a symlinked subdirectory of the output, not only a symlinked output directory.
- `info.yaml` title and `docs/info.md` no longer say "verified"; the evidence table says which part carries which
  evidence. `docs/info.md` loses the owner-actions section (they live in the README and PF46 14.3), loses its
  box-drawing characters, recommends that the board drive `clk` itself, and says to hold `rst_n` low for at least one
  clock period.
- Workflow updated to the template's current versions (ubuntu-26.04, checkout v7, test-summary v2.6, upload-artifact v7).
- README and spec: delete `src/project.v`, `test/test.py`, `test/requirements.txt` after copying onto the template; the
  escaped net names are untested through hardening; cocotb is installed by the gate-level action whether or not
  `requirements.txt` exists (our Makefile's exit code and `results.xml` decide).
