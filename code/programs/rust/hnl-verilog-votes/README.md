# hnl-verilog-votes

The independent external vote on the HNL-to-Verilog writer (`hnl-verilog`),
as defined in [`code/specs/hnl-verilog.md`](../../../specs/hnl-verilog.md)
section 11 (slice 2 of issue #20809, under the Ingot epic #20816).

Slice 1 showed that the writer's output reads back and simulates against
`hnl_flat::Machine` using the repository's own parser and evaluator. This
program asks three outside tools, none of which shares code with the writer:
**Yosys** (equivalence and structure), **Icarus Verilog** (event simulation)
and **Verilator** (lint and time zero). The words used are "checked",
"agree" and "disagree"; nothing here is a proof.

## How it fits together

```
 LOCAL, needs the tools                       CI, needs none
 ----------------------                       --------------
 sh votes.sh                                  cargo run -- check
   hnl-verilog-votes gen   -> <name>.v          regenerates every file in memory,
   (writer output, gold model,                  hashes it, and compares with the
    testbench, counts, mutants)                 committed results/<name>.json
   yosys / iverilog / verilator
   hnl-verilog-votes record -> results/*.json
```

* **Gold model** (`src/gold.rs`): built from the `hnl-aig` cut, not from the
  writer's templates. Plain synchronous registers, the asynchronous behaviour
  as combinational `q_eff` logic, every AIG node one `assign`. Only the
  *names* of the flop wires are borrowed from the writer, so Yosys can pair
  them.
* **Corpus** (`src/corpus.rs`, 27 designs): the Ingot-4 tops at W=8 and
  W=12; `all_cells` (all 19 cell kinds, all 64 input vectors); `all_flops`
  (every flop kind, pins on inputs, on `BUF`/`NOT` chains and tied to 0 and
  1); `rand_1`..`rand_8` (seeded random netlists with hostile names: keywords,
  `.`, `$`, case twins); the directed sequences of spec section 7
  (`dir_*`); the hazard example `glitch`; the time-zero designs `tz_*`; and the
  registered `rom-image` brick (ING05 B2), whose gold model is a Verilog `case` table written from
  the image, so that `yosys_equiv` compares the emitted gates with the image itself (its text
  mutants must be rejected too); the registered `reset-sync` brick (ING05 B9), driven with
  `rst_in` pulses that no clock edge accompanies; and the registered `timer` and `clock-enable-div`
  bricks (ING05 B6); and the registered `cbus4` monitor brick (ING05 B-cbus), driven with random bus traffic.
* **Reference for the event simulation**: `hnl_flat::Machine`, with the
  asynchronous update taken from the `hnl-aig` cut (the two are cross-checked
  at every step while the testbench is generated).

## The votes (spec section 11)

| Item | Vote id | What is run |
|---|---|---|
| 1, 2 | `yosys_equiv` | `proc; flatten; async2sync`, `equiv_make` against the gold model, `equiv_simple`, `equiv_induct`, `equiv_status -assert`: induction over the matched flop state with no initial-state constraint. The number of matched `$equiv` cells must equal output bits plus flops. |
| 3 | `yosys_structure` | after `proc`: flop count, `$dff`/`$adff`/`$dffsr` counts, none of `$dlatch`/`$aldff`/`$sr`/`$dlatchsr`, one `Complex async reset` warning per `DFF_RS`, `check -assert`. |
| control | `yosys_mutants` | the same equivalence must reject every text mutant of the output (`src/mutants.rs`). The Icarus testbench rejects them too (`icarus_controls.log` in the work directory). |
| 4 | the corpus | see above |
| 5 | `icarus_sim` | event-by-event simulation with real zero-delay scheduling, compared with `Machine` after every event (one input bit per event; no clock edge is compared before the first one). Designs whose `R`/`S` cone `strict_async` refuses are not simulated (recorded `omitted`). The `glitch` design is expected to disagree; see "Findings". |
| 6 | `verilator_lint` | `--lint-only -Wall`; only `UNUSEDSIGNAL` and `SYNCASYNCNET` are allowed (plus `SYMRSVDWORD` on the `rand_*` designs, see "Findings"). |
| 6 | `verilator_x_initial_edge` | the `tz_*` designs under Verilator with and without `--x-initial-edge`, and the timed testbench under Verilator. |
| 7 | `sky130_postmap` | Yosys `synth -flatten; dfflibmap; abc` with the sky130 liberty file, then equivalence of the mapped netlist with the gold model. |
| (note) | no timing vote | The `sky130_postmap` vote is a logic-equivalence check of the mapped netlist. It runs no static timing, so it neither records nor can record max-slew, setup or hold results; the max-slew warnings seen for Ingot-4 come from the Tiny Tapeout GDS run, see `ingot4-proofs/README.md`. |
| 8 | the record | `results/<name>.json`: SHA-256 of the Verilog **next to** the header's `hnlf-sha256`, SHA-256 of the gold model and the testbenches, tool versions, each outcome. |

## Running

```sh
# CI-safe, no external tool: fails if a record is stale
cargo run --locked -q -- check

# local, with yosys, iverilog, verilator, g++ and make installed
SKY130_LIB=/path/to/sky130_fd_sc_hd__tt_025C_1v80.lib sh votes.sh /some/work/dir
```

`votes.sh` is orchestration only. Every file it feeds the tools and every
count it asserts comes from `hnl-verilog-votes gen`.

### Why CI does not run the tools

The CI image has neither Verilator nor Yosys nor Icarus. The external votes
are therefore run locally and their record is committed; CI runs `check`,
which regenerates the writer's output and fails if it no longer hashes to the
committed record. A change to the writer, to `hnl-flat`'s converter, to the
Ingot-4 netlists, to the gold generator or to the testbench generator makes
`check` fail until `votes.sh` is rerun where the tools exist and the new
`results/` are committed. `check` cannot tell whether the recorded outcomes
were produced honestly; it guarantees only that they were produced for
exactly these bytes. See `quirks.d/` for the repository note.

## Findings of the first run

See `results/` and the "Slice 2" section of the spec; they are summarised
there so there is one place to read.

## Dependencies

All in the repository: `hnl-verilog`, `hnl-flat` (feature `hnl`), `hnl-aig`,
`bit-blaster`, `ingot4-netlist`. No third-party crate is named in
`Cargo.toml`. Licence: MIT.
