# ingotg1-verilog-votes

The Verilog and Yosys spike of Ingot-G1: slice **G1-07** of
[`code/specs/GPU00-ingot-g1.md`](../../../specs/GPU00-ingot-g1.md) (issue #21670, epic #21023).
Section 6.5 of that spec says "Yosys `stat` on the Verilog that `hnl-verilog` writes decides
the real number"; this program produces that number for both candidate instances and records
the lint, equivalence and `BUF`-survival checks that go with it.

It is built exactly like its Ingot-4 precedent, [`hnl-verilog-votes`](../hnl-verilog-votes)
(PR #21469): the tools are not in CI, so the work is split into a **local** half that needs
Yosys and Verilator and a **CI** half that needs neither, meeting in committed receipts.
The words used are "checked", "agree" and "disagree". These are external votes; they raise no
evidence rung and nothing here is a proof.

Why a new program and not a corpus entry in `hnl-verilog-votes`: that program's votes are
about the *writer* (gold model, Icarus simulation, mutants, 22 designs), and its record format
has no place for a flow-dependent area figure. Adding two 1,800-cell designs would also make
every Ingot-4 run slower and couple two specs' evidence. A sibling program with the same
shape (`gen` / `record` / `check`, one JSON per design, `votes.sh`) follows the precedent
without bending it.

## How it fits together

```
 LOCAL, needs yosys + verilator                 CI, needs none
 ------------------------------                 --------------
 sh votes.sh                                    cargo run -- check
   ingotg1-verilog-votes gen   -> <name>/tt_um_ingot_g1.v          regenerates the Verilog in memory,
   (hnl-verilog output, derived                                     hashes it, re-derives every number
    allowed-warnings list, counts)                                  the netlist fixes, and compares
   verilator, yosys                                                 with results/*.json and allowed/*.txt
   ingotg1-verilog-votes record -> results/*.json
```

If `ingotg1-netlist`, the `hnl-flat` converter or the `hnl-verilog` writer changes, `check`
fails until `votes.sh` is rerun where the tools exist and `results/` (and `allowed/`) are
committed. `check` cannot tell whether a recorded figure was measured honestly; it guarantees
that it was recorded for exactly these bytes and agrees with the facts the netlist fixes.

## The designs

| name | `build_top(lanes, w)` | role |
|---|---|---|
| `g1` | `(4, 8)` | Ingot-G1, the shipped instance |
| `g1_2l` | `(2, 8)` | Ingot-G1-2L, the pre-registered fallback (spec 1.3) |

Both have the top module `tt_um_ingot_g1`, so each lives in its own directory
(`<name>/tt_um_ingot_g1.v`) to keep Verilator's `DECLFILENAME` quiet.

## The votes

| Vote id | What is run |
|---|---|
| `verilator_lint` | `verilator --lint-only -Wall --top-module tt_um_ingot_g1`. The warnings must equal, both ways, the list in `allowed/<name>.txt` (the Ingot-4 mirror's `checks/verilator-allowed.txt` format, `CODE file 'signal'`). The list is **derived from the netlist** (`design::facts`), not copied from a run, and committed with a reason per entry. |
| `yosys_stat_generic` | `hierarchy; proc; flatten; opt; techmap; opt; check -assert; stat`: the flow of the Ingot-4 mirror's `checks/synth.sh` (619 generic cells for Ingot-4), so figures compare. |
| `yosys_stat_cmos` | `synth -flatten; dfflegalize -cell $_DFF_PN0_ 01; abc -g cmos; opt_clean; stat -tech cmos`: enable flops are legalised to the plain async-reset flop plus a mux (sky130 has no reset-and-enable flop), ABC maps to the CMOS gate set, `stat -tech cmos` counts transistors of the combinational cells. |
| `yosys_equiv_generic`, `yosys_equiv_cmos` | the writer's Verilog (after `proc; flatten`) against each synthesised netlist: `async2sync` on both, `equiv_make`, `equiv_simple -undef`, `equiv_induct` (no initial-state constraint), `equiv_status -assert`. |
| `yosys_equiv_controls` | the same equivalence must **reject** the cmos netlist after (a) every `$_XOR_` turned into `$_XNOR_`, (b) every reset-to-0 flop turned into reset-to-1. |
| `buf_survival` | open question O12: see below. |

The numbers a vote records are `key=value` tokens. `check` re-derives, from the netlist alone:
flops (Yosys must count the same 229 / 139 as HNL), output bits plus flops (a lower bound on
matched equivalence points), the `BUF` census and the dead cells, and the warning list; and from
the recorded counts, the gate-equivalent figures below.

## Units: what a "gate-equivalent" is here

Spec 6.4 states the area in gate-equivalents (GE, NAND2 = 1) because no PDK is available
without a download. Two figures, both **models**, neither a layout:

* `ge_cmos = T/4 + 20/3 per flop`, with `T` the Yosys CMOS transistor count of the
  combinational cells (a NAND2 is 4 transistors) and 20/3 GE per flop (a sky130 `dfrtp_1`,
  about 25.0 um2, over a NAND2, about 3.75 um2). `um2_cmos = ge_cmos x 3.75`.
  The transistor model counts an inverter as half a gate where a library cell is a full
  NAND2-sized cell (+100 GE for the 201 inverters of G1) and an XOR as 3 GE where `xor2_1` is
  about 2.3 (-); it ignores buffers inserted by placement, the clock tree and filler.
* `ge_spec6 = 5.5 per flop + 2 per combinational cell`, the rule of thumb of spec 6.4 applied
  to the **generic-flow** cell count.

No sky130 liberty file was used. The two models agree within 2.5% of each other.

## Results (Yosys 0.33, Verilator 5.020)

| | G1 `(4, 8)` | G1-2L `(2, 8)` |
|---|---:|---:|
| HNL cells, flattened (README of `ingotg1-netlist`) | 1,846 | 1,076 |
| flip-flops (HNL = Yosys) | 229 | 139 |
| generic flow, cells (comb + flops) | 1,558 (1,329 + 229) | 945 (806 + 139) |
| cmos flow, cells (comb + flops) | 1,836 (1,607 + 229) | 1,096 (957 + 139) |
| cmos transistors, combinational | 9,838 | 5,588 |
| **`ge_cmos`** | **3,986 GE** | **2,324 GE** |
| **`um2_cmos`** | **14,948 um2** | **8,714 um2** |
| `ge_spec6` (generic flow) | 3,918 GE | 2,377 GE |
| spec 6.4 estimate it replaces | about 4,300 GE | about 2,500 GE |
| Verilator `-Wall` | 16 `UNUSEDSIGNAL`, all allowed | 16 `UNUSEDSIGNAL`, all allowed |
| equivalence with synthesised netlist (generic / cmos) | proven / proven | proven / proven |
| negative controls rejected | 2 of 2 | 2 of 2 |

`results/<name>.json` is the record; this table repeats its figures.

### Lint

Sixteen warnings per design, all `UNUSEDSIGNAL`, all on nets nothing reads, none changes
behaviour:

* `ena`: Tiny Tapeout's enable input (spec 5), 1 warning.
* `uio_in@0..5` and `uio_in@7`: only bit 6, `hold`, is read (spec 5, O9), 7 warnings.
* 8 **dead cells** (identical in G1 and G1-2L): 6 `AND4` product terms of the decoder that
  feed no control line and the two top carry-out `AND2` cells of the `h` and `v` counters of
  the `vga-timing` brick. They are in the 1,846 / 1,076 HNL counts and `opt_clean` deletes them.

### O12: do the `BUF`s survive?

**No.** `BUF` is a plain `assign` in the Verilog, so it is a wire alias in Yosys and never a
cell. Counted from the hierarchical netlist (instance names say what each is):

| role | G1 | G1-2L |
|---|---:|---:|
| `lane_id` gathers (`u_gather_*` in the top) | 24 | 8 |
| `x` gathers (inside `ig1_lead`) | 24 | 8 |
| pin buffers on `uio_out` / `uio_oe` (`u_buf_out_*` in the top) | 12 | 12 |
| the one `BUF` in each lane | 4 | 2 |
| **total, = the flat `BUF` count** | **64** | **30** |

Yosys: 0 `BUF` cells right after `proc`, 0 in the final cmos netlist, and 0 cell pins tied to
a constant (so the constant `lane_id` bits are folded into the logic that reads them, not
buffered). What the final netlist keeps are 68 (G1) / 48 (G1-2L) `assign` aliases for public
wire names: names, not cells, and not area. The 24 `lane_id` and 24 `x` buffers therefore cost
nothing after synthesis; the decision of the spec (Q2: leave `lane_id` `W` bits wide) stands.

### Input to open question O1 (G1 or G1-2L, 1x1 or 1x2): **not decided here**

O1 is the owner's decision. These are the measured figures set against the tile budgets the
repository already carries; **Tiny Tapeout's current tile size could not be re-read** (the
documentation host is not reachable from this environment), so both repository figures are
shown and both are unverified:

* spec section 6.4: a 1x1 tile is about **16,000 um2** at 100% (1x2: 32,000);
* `ING04` / `ING07`: a 1x1 tile is about **18,000 um2**, usable at roughly **50% to 67%**
  utilisation, i.e. 9,000 to 12,000 um2 of cells (1x2: 18,000 to 24,000 and 36,000 um2).

| | um2 | share of a 1x1 at 100% (16,000 / 18,000) | share of a 1x2 at 100% (32,000 / 36,000) |
|---|---:|---:|---:|
| G1 | 14,948 | 93% / 83% | 47% / 42% |
| G1-2L | 8,714 | 54% / 48% | 27% / 24% |

* **G1 does not fit 1x1.** It uses 83 to 93% of the raw tile; at 50 to 67% utilisation it
  needs 1.2 to 1.9 tiles. By these figures **G1 fits 1x2**: 14,948 um2 against 16,000 to
  21,000 um2 of cell capacity at 50% to 67% utilisation of a 32,000 um2 tile (18,000 to
  24,000 of the 36,000 um2 one). The margin is about 7% at the pessimistic end.
* **G1-2L is a marginal 1x1 candidate, not a safe one.** 8,714 um2 fits a 1x1 only if
  utilisation of 54% (16,000 um2 tile) or 48% (18,000 um2 tile) is reached; at 50% it is over
  the first and under the second. It is comfortably inside a 1x2.
* The spike's figures are about 7% below the spec's own estimate for both instances (3,986
  against about 4,300 GE; 2,324 against about 2,500 GE).
* None of this is a place-and-route result. Buffer insertion, the clock tree, tap and filler
  cells and routing congestion all push the real area up; the hardening run decides.

## Running

```sh
# CI-safe, no external tool: fails if a record or an allowed list is stale
cargo run --locked -q -- check

# local, with yosys and verilator installed; rewrites results/ (commit it with allowed/)
sh votes.sh /some/absolute/work/dir
```

`votes.sh` is orchestration only: every file it feeds the tools and every count it asserts comes
from `ingotg1-verilog-votes gen`. To refresh `allowed/` after a netlist change, copy
`<work>/<name>.allowed.txt` to `allowed/<name>.txt` (`check` says which differs).

## Dependencies

All in the repository: `hnl-verilog`, `hnl-flat` (feature `hnl`), `gate-netlist-format`
(for the hierarchical `BUF` census), `ingotg1-netlist`. No third-party crate is named in
`Cargo.toml`. Licence: MIT.
