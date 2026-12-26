# ingot4-tt-package

The Tiny Tapeout package for **Ingot-4**, our verified 4-bit CPU (PF46 section 14, issue #21022).
`gen` writes everything a Tiny Tapeout project repository needs; `check` proves nothing, but it fails if any
committed file is not byte for byte what `gen` writes now.

```
 code/specs/data/ingot4/golden/  (G*.expect.json, G*.hex)         ingot4_netlist::build_top(8)
            |                                                              |
            |                                                       hnl-flat -> hnl-verilog
            v                                                              v
   test/<prog>.hex, <prog>.exp, tb.v                              src/ingot4_top_w8.v
                                                src/tt_um_adhithyan15_ingot4.v  (template, hand-written)
   info.yaml  docs/info.md  LICENSE  test/Makefile  .github/workflows/test.yaml
            \_________________________  package/  ___________________________/
```

## Use

```
cargo run -- gen                       # write package/
cargo run -- check                     # what CI runs: regenerate in memory, compare byte for byte
cd package/test && make                # RTL simulation with Icarus Verilog (local)
cd package/test && GATES=yes PDK_ROOT=... make   # gate-level, needs the hardened netlist (owner's CI)
```

`--golden DIR` and `--out DIR` override the defaults (`../../../specs/data/ingot4/golden`, `package`).

## What is in `package/`

| Path | What | Made by |
|---|---|---|
| `src/ingot4_top_w8.v` | the W=8 core, escaped identifiers and all | `hnl-verilog`, from `ingot4_netlist::build_top(8)` |
| `src/tt_um_adhithyan15_ingot4.v` | top module: pin map (PF46 7.3), `uio_oe = 8'b0111_1111`, reset synchronizer | fixed template in `src/wrapper.rs` |
| `info.yaml` | yaml_version 6, 24 pins, `tiles: "1x1"` (provisional), `clock_hz: 1000` | `src/files.rs` |
| `docs/info.md` | how it works, pins, how to run, evidence words, owner actions | `src/files.rs` |
| `LICENSE` | MIT; `Copyright (c) 2026 Adhithya Rajasekaran` | `src/files.rs` |
| `test/tb.v` | the Verilog-2001 testbench; writes `results.xml` | `src/tb.rs` |
| `test/<G1..U1>.hex`, `.exp` | program image (one byte per line) and expected final state | the golden corpus |
| `test/Makefile` | `make` (RTL), `GATES=yes make`, `make clean` | `src/files.rs` |
| `.github/workflows/test.yaml` | the template's test job without scripted tests | `src/files.rs` |

**Not shipped on purpose:** `test/requirements.txt` and any Python. The gate-level action installs cocotb 1.8.0
whether or not `requirements.txt` exists (without it, it applies a plain grep of `results.xml`); cocotb is installed but
unused, and what decides is our Makefile's exit code and the `results.xml` that `tb.v` writes. The other template files (`gds.yaml`, `docs.yaml`, `fpga.yaml`, the viewer jobs...) stay exactly as the
Tiny Tapeout template ships them; the gate-level action copies the hardened netlist to `test/gate_level_netlist.v`
and runs our Makefile with `GATES=yes`.

## Why the wrapper is hand-written

The preferred route was to build the wrapper as an HNL netlist with `hnl-builder` and write it with `hnl-verilog`,
like the core. It was tried and refused by the model itself:

```
from_netlist: hnlf convert: pin `R` of `u_core_u_acc_u_q_0` depends on a flop or the clock;
R and S must be functions of the non-clock inputs only
```

A reset synchronizer drives the core's reset from a flop, which HNLF forbids (the proofs assume reset is
independent of state: `gate.reset.async-controls-state-independent`). So the one piece outside everything the
proofs cover is a few lines of Verilog-2001; the core stays machine-written. Port naming was not the problem.

```
 rst_n -- async assert --> [ q1 ] -> [ q2 ] -- NOT --> core rst        1 -> D of q1
                              ^        ^
                              +-- clk -+       release reaches the core only just after a clk edge
```

The core's Verilog is identical, byte for byte, to the committed `hnl-verilog/golden/ingot4_top_w8.v` (so
the votes recorded for that file apply to it, and a test here asserts the identity).

## The test

`test/tb.v` plays the board (see `src/tb.rs` for the diagram):

1. `reset_synchronizer` (pins only, so it runs on the gate-level netlist too): reset asserts with the clock
   stopped; after release the PC stays 0 for two edges and moves on the third; same with release 2 ns before an edge.
2. For each of G1-G7, G5e, U1: load the image, reset, clock until `HALTED` within `2*steps+4` cycles, read
   `R0..R15` with the peek (`ui_in[3:0]` -> `uio[3:0]` while halted), `ACC` from the cycle before the `HLT`
   edge, `CY` and `PC`, compare with `<prog>.exp`.
   Every run also checks `uio_oe = 7F` and `uio_out[7] = 0`, that `PHASE` is 0 after reset and at halt and 1 for exactly the
   cycles that fetch a second byte (`cycles - 2 - steps`), and that the halted chip, clocked five more times with a
   non-zero `ui_in[7:4]`, still shows `HALTED`, `PC`, `CY` and every register. `expv` is cleared to X before each
   `.exp` is read, so a short or missing file fails.
2b. `T1a` and `T1b` (`uio_in` = `80` and `7F`) run a `JCN` on the `TEST` pin and land in different places. Their
   expectation is **not** from the golden corpus (the 4004 oracles tie `TEST` low): it is from the `ingot4-isa` model
   (`IsaOracle`), cross-checked by `gen` on the netlist in the `hnl-flat` simulator (`TopCpu`); the `.exp` files say so.
3. Write `results.xml` (`<testsuite>`, one `<testcase>` each, `<failure>` on mismatch or timeout).

`make` writes a failing `results.xml` first, so a crashed or unfinished simulation never looks green.

## Local runs (2026-12-21; Icarus 12.0, Verilator 5.020, Yosys 0.33; CI has none, see `quirks.d/`)

On 2026-12-25, after the top module was renamed, `make` (RTL, 12 of 12), the Verilator lint (the same two warnings)
and the Yosys `check` and `stat` (619 cells) were re-run with the same results. The mutation rows and the
`GATES=yes` mock run are from 2026-12-21 and were not re-run.

| Run | Result |
|---|---|
| `make` (RTL) | 12 of 12 pass: `reset_synchronizer`, G1 (14 cycles), G2 (34), G3 (19), G4 (10), G5 (26), G5e (24), G6 (114), G7 (198), U1 (17), T1a (8), T1b (8) |
| Mutation: one expected value changed (G3 `R1` 6 -> 15) | 1 `<failure message="item 1: got 6 expected 15"/>`, `make` exits 2 |
| Mutation: one ROM byte corrupted (G1 byte 3) | 1 failure, `item 2: got 9 expected 5` |
| Mutation: core reset from `q1` (one flop) / directly from `rst_n` (none) | `reset_synchronizer` fails (items 103 / 102) |
| Mutation: `uio_oe = 00` / `uio_out[7] = 1` | all 12 tests fail (items 20 / 21) |
| Mutation: `.test(1'b0)`, `.test(1'b1)`, `.test(uio_in[6])` | one `T1` program fails for each of the first two, both for the third (item 2: `R2` is the other branch); the golden programs still pass |
| Mutation: PHASE stuck at 0 | 10 failures (item 24, the PHASE cycle count); the two programs with no two-byte instruction are not affected |
| Mutation: a halted chip is reset when `ui_in[7:4]` = 5 | items 219 (the re-check after clocking the halted chip) |
| Mutation: an `.exp` file one line short, or missing | fails (`expected` is X) |
| Mutation: syntax error in `src/` | `make` exits 2, `results.xml` still holds the failure |
| `GATES=yes make` with a mock PDK and a Yosys-generic netlist wrapped with power pins | 12 of 12 pass: this exercises the Makefile and the `GL_TEST` power-pin plumbing only; **the real sky130 run has not been done** (no PDK here) |
| `verilator --lint-only -Wall --top-module tt_um_adhithyan15_ingot4` | 2 warnings, both `UNUSEDSIGNAL` on two generated wires of the core (`\#712`, `\#767`), the two the `hnl-verilog` votes already record; wrapper clean |
| `yosys: hierarchy -check; proc; check -assert` | clean |
| `yosys: synth -flatten -top tt_um_adhithyan15_ingot4; stat` | 619 generic cells: 115 flops (103 `$_DFFE_PN0P_`, 12 `$_DFF_PN0_`), 153 `$_MUX_`, 120 `$_ANDNOT_`, 122 `$_OR_`, 26 `$_ORNOT_`, 19 `$_NOR_`, 18 `$_XOR_`, 15 `$_NOT_`, 14 `$_AND_`, 12 `$_NAND_`, 5 `$_XNOR_` |
| sky130 liberty / technology mapping | not available here; the core's own mapping vote (113 `dfrtp_1`) is in `hnl-verilog-votes/results/ingot4_top_w8.json` |

115 flops = the core's 113 plus the 2 synchronizer flops. The tile count is therefore a guess until a
hardening run reports the area.

## Evidence words

`check` is a byte comparison: it shows the committed package is what the generator writes, nothing more.
The testbench is a **test** (eleven programs and the reset test, RTL). The core's Verilog is **read back and simulated** by
`hnl-verilog` and **checked** equivalent to an independent gold model on the recorded corpus by Yosys; the proofs
of the core (`ingot4-proofs`) are about the netlist under declared assumptions and do not cover the wrapper, the
Verilog text, the synchronizer or the board. Nothing here is "proved".

## Open conditions and owner actions

* **ROM condition** (`gate.rom.latency-zero`, still open): the board's microcontroller must put the byte for
  `uo_out` on `ui_in` before the next rising edge, so the chip runs at a slow clock. The testbench ROM is
  combinational, so it satisfies the condition by construction; a real board is untested.
* Top module: `tt_um_adhithyan15_ingot4`. It carries the owner's GitHub username, so a clash is very unlikely; it
  has not been checked against the Tiny Tapeout registry.
* Owner values filled in: `author` is "Adhithya Rajasekaran" and `discord` is `""` (the owner has no Discord
  account; the template allows it to be empty) in `info.yaml`; `LICENSE` stays MIT with that name as copyright
  holder. The full name appears in those two files only.
* Still open (`grep -r OWNER-TODO package`): the real `tiles`, and confirming the ROM condition (`clock_hz`).
* Copying `package/` over a fresh template leaves three template files to delete: `src/project.v`, `test/test.py` and
  `test/requirements.txt`.
* Watch the escaped net names (`#` and `@` in the flattened core): untested through hardening and the gate-level netlist.
* The board drives `clk` (owner decision 2026-12-21): the microcontroller steps it after setting `ui_in`, so there is no
  ROM-latency condition on the demo board. `clock_hz: 1000` is nominal. Write the board firmware to that protocol.
* Run the GDS action and the gate-level test in the Tiny Tapeout project repository; send back the area.

## Code map

| File | Role |
|---|---|
| `src/corpus.rs` | read `*.expect.json` and cross-check `*.hex` (Intel HEX, checksums verified) |
| `src/wrapper.rs` | the core's Verilog and the wrapper template |
| `src/tb.rs` | the testbench generator |
| `src/files.rs` | `info.yaml`, `docs/info.md`, `LICENSE`, Makefile, workflow |
| `src/safe_fs.rs` | size-capped reads; writes by temporary file and rename |
| `src/lib.rs`, `src/main.rs` | `package`, `gen`, `check`, the command line |

## Handling of files

* `check` reads only regular files of at most 4 MiB (package and golden corpus alike), and refuses a symlink
  anywhere in the package.
* `gen` refuses a symlink it finds, and writes each file to a new temporary file that it renames into place, so a
  link planted between the check and the write is replaced, not followed. A parent *directory* swapped for a link
  during the run is not covered: point `gen` only at a directory no one else is changing.
* Every action in the generated workflow is pinned to a full commit id (a test enforces it). To move to a newer
  release, change the id and the version comment in `src/files.rs`.

Licence: MIT.
