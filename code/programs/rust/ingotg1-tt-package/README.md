# ingotg1-tt-package

The Tiny Tapeout package for **Ingot-G1**, the four-lane beam-racing shader array of
[`GPU00-ingot-g1.md`](../../../specs/GPU00-ingot-g1.md) (slice G1-13, issue #21676).
It follows `ingot4-tt-package`. `gen` writes the files of a Tiny Tapeout project repository;
`check` fails if any committed file is not byte for byte what `gen` writes now.

```
  ingotg1_netlist::build_top(4, 8)            VGA numbers (spec 4.1) + closed-form colours
             |                                              |
   hnl-flat -> hnl-verilog                              src/model.rs
             v                                              v
  src/ingot_g1_core.v   <-- wrapper (reset sync)      test/*.lines, *.idx
             \_________________  package/  _________________/
```

## Use

```
cargo run -- gen                        # write package/
cargo run -- check                      # what CI runs: regenerate in memory, compare byte for byte
cd package && bash checks/lint.sh       # Verilator (local, and the TT repository's CI)
cd package && bash checks/synth.sh      # Yosys and jq
cd package/test && make                 # Icarus Verilog, about 1.7 million clocks (minutes)
```

At a sync to the Tiny Tapeout repository, stamp where the files came from:
`cargo run -- gen --out DIR --source-commit <40 hex> --source-ref main`.
The commit must already be on `main`: `checks/regen.sh` runs the generator of that commit, so it refuses any
other branch, and after a squash merge the commits of the pull request's branch are not on `main`.
It fails, and never skips, when the commit cannot be fetched.
The committed `PROVENANCE` reads `OWNER-TODO`. That repository does not exist yet.

## The test

`test/tb.v` plays the board: it serves the 16-byte shader ROM, clocks and resets the chip and
compares `{uio_out, uo_out}` on every clock with the model's word; `uio_oe` must stay `0x3F`.

| test | what |
|---|---|
| `reset_synchronizer` | asynchronous assert (clock stopped, and inside hsync), release after two edges |
| `s3` | checkerboard, one frame: the lanes diverge inside every group |
| `s5` | moving ramp, frames `f` = 0, 1, 1: `frm`, and `hold` freezing the counter |

The first 32 clocks of colour after reset are not compared (spec 4.6). A gate-level run
(`GATES=yes`) replays `s3` only.

The model (`src/model.rs`) never reads the netlist. `tests/model.rs` compares the two, and BUILD
runs the three-frame comparison in release, so CI covers the vectors without Icarus.

## Local runs (2026-12-26; Icarus 12.0, Verilator 5.020, Yosys 0.33)

| run | result |
|---|---|
| `make` (RTL) | 3 of 3 pass |
| Mutation: core reset from one flop | all three fail |
| Mutation: one byte of `s3.hex` changed | `s3` fails |
| Mutation: `uio_in` of the core tied to 0 (no `hold`) | `s5` fails |
| `GATES=yes make` with empty PDK files and a Yosys-generic netlist with power pins added | 2 of 2 pass: this exercises the Makefile and `GL_TEST` plumbing only; **the sky130 run has not been done** |
| `checks/lint.sh` | ok: 16 allowed `UNUSEDSIGNAL` warnings, all in the core (the G1-07 votes' list) |
| `checks/synth.sh` | ok: 1560 generic cells (budget 1700), 231 flops (229 + 2), all with asynchronous reset |
| `synth` then `abc -g cmos`, `stat -tech cmos` | 1845 cells, 231 flops, about 9,634 combinational transistors |

By the unit of spec 6.4 (`T/4 + 20/3 F`) the last row is about 3,950 gate-equivalents, about
14,800 um2 at 3.75 um2 per GE. That is a model, not a mapped sky130 area. It does not fit a
1x1 tile and is expected to fit 1x2, which is why `info.yaml` says `1x2` (provisional).

## Owner actions

* `tiles`: set after a hardening run reports the area (`OWNER-TODO` in `info.yaml`).
* Name clearance of "Ingot-G1" for publication (spec open question O7).
* Create the Tiny Tapeout project repository from the template, copy `package/` over it with a
  stamped `gen`, and delete the template's `src/project.v`, `test/test.py` and
  `test/requirements.txt`. The template's `src/config.json` stays; check its `CLOCK_PERIOD`
  against the 39.7 ns period of 25.175 MHz.
* Run the GDS action and the gate-level test; send back the area and timing.
* Name the ROM source on the board (O5) and check the PMOD and monitor (O3, O4).

## Evidence words

`check` is a byte comparison. The testbench and `tests/model.rs` are **tests**. Lint and the
synthesis structure checks are **checked** by external tools run locally. Nothing here covers
the hardened netlist, timing, or a board.

## Code map

| file | role |
|---|---|
| `src/model.rs` | what the pins must show, clock by clock |
| `src/scenes.rs` | which shaders and frames are replayed |
| `src/wrapper.rs` | the core's Verilog and the wrapper |
| `src/tb.rs` | the testbench generator |
| `src/files.rs` | `info.yaml`, docs, licence, Makefile, workflows, check scripts |
| `src/provenance.rs` | `PROVENANCE` and hashes |
| `src/safe_fs.rs` | size-capped reads; writes by temporary file and rename |
| `src/lib.rs`, `src/main.rs` | `package`, `gen`, `check`, the command line |

## Handling of files

* `check` reads only regular files of at most 4 MiB and refuses a symlink anywhere in the package.
* `gen` refuses a symlink it finds, and writes each file to a new temporary file that it renames into place. A
  parent *directory* swapped for a link during the run is not covered.
* `checks/regen.sh` refuses a listed file that is a symlink or lies under one.
* Every action in the generated workflows is pinned to a full commit id (a test enforces it).

Licence: MIT.
