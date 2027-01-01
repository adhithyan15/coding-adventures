# ingotg1-netlist

The gate-level blocks of **Ingot-G1**, the four-lane beam-racing GPU of
[`GPU00-ingot-g1.md`](../../../specs/GPU00-ingot-g1.md), written as netlist generators on the
`hnl-builder` kit and tested against the executable ISA model in
[`ingotg1-isa`](../ingotg1-isa). It is a pure library: no capability, no `unsafe`, and a
committed effect certificate. This is the sibling of
[`ingot4-netlist`](../ingot4-netlist) and follows its recipe (blocks as inline, module and
instance forms; exhaustive checks against a model; sabotage controls that must be rejected).

## Status: blocks so far

| slice | block | cells | tested how |
|---|---|---:|---|
| **G1-02** | `ig1_mask` (the mask unit) | **13** (4 shared + 9 per lane) | exhaustive over all 2^10 = 1024 inputs |
| **G1-05** | `ig1_decoder` (the shader decoder) | **39** (spec estimate: about 70) | P2 exhaustive over all 2^9 = 512 inputs |
| **G1-05** | `ig1_front` (`ir` + `done` + decoder) | **52** = 39 + 4 + 9 flip-flops | clocked, 64 x 400 random cycles against the ISA model |
| **G1-04** | `ig1_lane_alu` (the lane ALU, `W = 8`) | **167** (spec 6.2 estimate: 164) | P1 exhaustive over all 2^20 `(op, a, b)` |
| **G1-06** | `ig1_lead` (the glue on the brick), `build_top(4, 8)` (the whole chip) | **128** (glue); **1,846** cells, 229 flip-flops (whole chip) | the goldens and directed tests on the simulator against the closed form and the ISA model; every reachable `(h, v)` for the glue |
| **G1-04** | `ig1_lane` (one lane, `W = 8`) | **363** = 318 gates + 45 flip-flops (spec 6.2 estimate: 352, 45 flops) | 154,880 vectors against the ISA `lane_step`, every byte x go x mask state |

## G1-02: `ig1_mask`, the chip-local mask unit

Ingot-G1 has no branches: all four lanes follow one instruction stream, and a one-bit **mask**
per lane decides whether a write happens (predication, spec section 2.4). This block is that
decision as gates: `moff` (the mask stored inverted so reset means "active"), the forcing of
every lane to active at slot 0, the `CMPEQ`/`CMPLT` AND, `MSET`, `MNOT`, the `done_eff`
freeze, and the write-enable gating of register writes and `OUT`.

```text
   done_eff = done AND (t != 0)          m_eff = (t == 0) ? 1 : NOT moff
   go       = NOT done_eff               live  = m_eff AND go
   wr_en    = we  AND live               out_en = out AND live
   m_new    = MNOT ? NOT m_eff : MSET ? 1 : CMP ? m_eff AND cond : m_eff
   moff'    = go ? NOT m_new : moff      done'  = done_eff OR end
```

### Ports of module `ig1_mask`

| inputs (1 bit each) | meaning |
|---|---|
| `moff`, `done`, `start`, `end` | the lane's stored inverted mask; the `done` flop; the strobe `t == 0`; `END` is executing |
| `we`, `out`, `cmp`, `mset`, `mnot` | the instruction class (a register write, `OUT`, a compare, `MSET`, `MNOT`) |
| `cond` | the lane's compare result (`a == b` or `a < b`, already selected) |

Outputs: `moff_next`, `wr_en`, `out_en`, `done_eff`, `go`, `done_next`.

A chip uses **one** shared half (`done_gate` + `done_next`: 4 cells) and **one `lane_mask`
per lane** (9 cells), which is the spec's "about 10 per lane". The whole `ig1_mask` module
(both halves, one lane) is 13 cells.

### Cell count

```text
ig1_mask (whole)    13 cells   AND2=5 MUX2=3 NAND2=1 NOR2=1 NOT=2 OR2=1
done_gate+done_next  4 cells   AND2=1 NOT=2 OR2=1
lane_mask           +9 cells
```

Regenerate with `cargo run -p ingotg1-netlist --example cell_counts`.

### How it is checked

* **Exhaustive** (`tests/test_mask.rs`): all ten inputs are enumerated, and the test asserts
  that the enumerated count is `2^10 = 1024`. For the 192 vectors where at most one of the five class
  lines is high (what a decoder can produce) the expected value is read from the **ISA model
  itself**: build a real instruction byte of that class, run `ingotg1_isa::concrete::step_cases`
  and observe `moff'`, the register write, the colour write and `done'`. For the other 832
  vectors (two class lines high, which no decoder produces) there is no instruction, so the
  expectation is a plain restatement of the model's priority `MNOT > MSET > CMP`; a separate
  test checks that restatement against the ISA model on all 192 legal vectors. Exhaustive over 1024: 192 against the ISA model, 832 against a
  plain restatement of its mux priority. `tests/test_compose.rs` wires the real decoder to
  the mask unit and compares the composition with the ISA model, which checks that a decoder
  only produces the legal vectors and that the decoder's lines mean what `lane_step` means.
* **Sabotage controls**: the same netlist is built with one deliberate mistake
  (`MaskFault`), and the exhaustive check must reject each one. All are rejected:

  | fault | what it breaks | result |
  |---|---|---|
  | `ReplaceNotAnd` | `CMP` replaces the mask instead of ANDing into it | rejected (`moff_next`) |
  | `MnotReadsRawM` | `MNOT` complements the raw `m`, not `m_eff` | rejected (`moff_next`) |
  | `DoneNeverCleared` | `done_eff = done`: one `END` freezes the chip for good | rejected |
  | `SlotZeroEndIgnored` | an `END` at slot 0 does not set `done` again | rejected (`done_next`) |
  | `ForcingMissing` | no forcing to active at slot 0 | rejected |
  | `WriteIgnoresMask` | a masked-off lane still writes | rejected |
  | `MaskIgnoresFreeze` | the mask update ignores the freeze | rejected (standalone only) |
  | `WriteIgnoresFreeze` | a frozen lane still writes (`live = m_eff`) | rejected (`wr_en`/`out_en`) |

  `MaskIgnoresFreeze` is observable only on the standalone unit: once the decoder gates the
  class lines with `go`, the `go` mux on the mask update is redundant (when `done_eff = 1` we
  are not at slot 0, so `moff_new` already equals `moff`), so the composition test cannot see
  it. `WriteIgnoresFreeze` is the rejectable control for the write-enable half of the freeze.

* **Single-cell mutation sweep**: every cell is rewritten in turn (AND to OR, NAND to NOR,
  NOT to BUF, MUX data inputs swapped): 13 mutants, 0 survive.

Evidence words are the spec's ladder (GPU00 section 7: `tested < bounded < exhaustive <
checked`, where **checked** is the SAT/DRAT rung and is not reached here): **exhaustive**
where every input was enumerated, **tested** for simulation on random and directed vectors.
This crate claims nothing above "exhaustive".

## G1-05: `ig1_decoder`, generated from the ISA table

One instruction byte in, control lines out. **Nothing is a hand-copied table.** Every line is
a *predicate over `ingotg1_isa::opcodes::Instr`* (the ISA crate's plain decoder, `opcodes.rs`),
evaluated on all 256 bytes to a truth table; the gates are derived from that table by
Quine-McCluskey (merge minterms that differ in one bit into cubes), a greedy cover and a
redundancy pass, then AND-per-cube / OR-per-line. The generator even *derives* where the
destination-register field sits (bits 5:4 for `LDI`, bits 3:2 otherwise) by probing the ISA
decoder. If the ISA encoding changed, the netlist would follow.

Inputs: `byte[8]` and `go`. **`go` is `NOT done_eff`, not the raw `done` flop** (spec P2 calls
this bit "`done`"; it must be `done_eff` because `END` is forgotten at slot 0, so gating on
the raw flop would freeze slot 0).

| outputs | |
|---|---|
| `h_mov h_add h_sub h_and h_or h_xor h_ldi h_unary h_rds` | ungated class lines that steer the result mux |
| `we out cmp mset mnot end` | state-changing lines, **gated by `go`** (spec P2) |
| `rd[1:0]` | destination register (`byte[5:4]` for `LDI`, else `byte[3:2]`) |

`rs`, `imm4` and the unary/`RDS` selector are plain wires of the byte (`byte[1:0]`,
`byte[3:0]`): they cost no cell. The reserved bytes `0xE6..=0xFE` raise no line (`NOP`); the
generated `we` line came out as `OR2(NOT b5, NOT b6)`, equivalent to `NAND(b5, b6)`.

```text
ig1_decoder   39 cells   AND2=12 AND3=1 AND4=15 MUX2=2 NOT=8 OR2=1
ig1_front     52 cells   AND2=13 AND3=1 AND4=15 DFF_R=9 MUX2=2 NOT=10 OR2=2
                         (decoder 39 + shared done gate 4 + 9 flip-flops: 8 for `ir`, 1 for `done`)
```

The spec (section 3.4) estimated about 70 cells from the 78-cell Ingot-4 decoder; the
minimised, table-generated decoder is 39. (The Ingot-4 decoder also handles a phase flop and
two-byte instructions, which G1 does not have.)

### `ig1_front`: the `ir` capture and the `done` flop

`ir` is 8 `DFF_R` that sample `rom_data` every edge (reset `0x00`, a no-op): the lanes
execute `ir` on the next clock, so the external ROM has a whole period to answer (spec 3.3).
`done` is one `DFF_R` with `done' = done_eff OR end`, where `end` is the decoder's `END` line
for the byte in `ir`. State: 9 flip-flops, all with asynchronous reset.

### How it is checked

* **P2, exhaustive** (`tests/test_decoder.rs`): all nine inputs are enumerated and the
  test asserts that the count is `2^9 = 512`. The expected values are a plain `match` on
  `ingotg1_isa::opcodes::decode`, sharing no code with the generator. A second test rebuilds
  the ISA's own `Instr` from the netlist outputs for every byte and requires
  `== decode(byte)`; 25 bytes are reserved NOPs. With `go = 0` every state-changing line is
  low for every byte.
* **Sabotage controls**, each rejected by the exhaustive check: a flipped decode bit (`we`
  inverted), each of the 15 lines inverted in turn, `go` ignored (tied high), and reserved
  byte `0xE6` promoted to `MSET`.
* **Composition** (`tests/test_compose.rs`): the real decoder, `done_gate`, `done_next` and
  `lane_mask` wired together, exhaustive over byte x done x start x moff x cond (2^12 = 4096,
  asserted), compared with `ingotg1_isa` `step_cases` (`lane_step`/`done_step`) under five
  register sets and both `c` values: `moff'`, `done'`, which register is written and
  whether `c` is written. 64 vectors (a compare byte with `rd == rs` and a `cond` no
  register can produce) cannot occur and are skipped and counted. This ties the decoder's
  line meanings to the model, which the table-vs-predicate check alone does not. Four wrong
  decoders (extra `we` byte, swapped `MSET`/`MNOT`, wrong `rd` field, `END` not decoded) are
  rejected, and a one-off edit of the library's `we` predicate failed this test and the
  decoder tests before being reverted.
* **Single-cell mutation sweep**: 39 mutants, 0 survive (43 for `ig1_front`, 0 survive).
  Only a genuine output mismatch counts as a kill; a simulator error fails the test.
* **Clocked** (`tests/test_front.rs`): 64 random sequences x 400 clocks with random
  asynchronous resets; `ir`, `done`, `done_eff`, `go` and every decoded line equal the
  reference each clock, and the next `done` is taken from the ISA's own `array_step`.
  Sabotages: `ir` flops without reset, and an OR turned into an AND.
* **Hostile use** (`tests/test_hostile.rs`): wrong widths and exhausted budgets are build
  errors, not panics.

## G1-04: `ig1_lane_alu` and `ig1_lane`

A **lane** is a register file, an ALU, a mask bit and two colour registers; the chip has four
copies of it, all fed the same instruction byte. This slice builds one lane and its ALU, both
width-parametric (`W` even, at least 4; `W = 8` for G1).

```text
   ir[7:0], decoder lines, nstart, go, dload (shared)          X, Y, F, lane_id (W bits each)
        |                                                              |
        v                                                              v
   regfile 4 x W (2R 1W) --a--> ig1_lane_alu <-- op = f(ir)       RDS = mux_tree(X, Y, F, lane_id)
        ^                  \--b--^   |  result, cond                    |
        |                           |   v                                v
        +---- wdata <-- ldi ? imm4 : rds ? RDS : result <----------------+
        ^
   wr_en  <-- lane_mask (G1-02, called not re-derived) <-- cond          c' = out_en ? b[5:0] : c
                                                                         d' = dload  ? c'     : d
```

### `ig1_lane_alu`: one shared adder, ten MUX2 per bit

The recipe is `ingot4-netlist`'s ALU (one adder, operand conditioning, one-hot-style routing),
rebuilt width-parametric and with the logic ops. The 4-bit `op` is chosen so that the lane
builds it with two multiplexers from the instruction byte:

| op | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8-11 | 12 | 13 | 14 | 15 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| result | `b` | `a+b` | `a-b` | `a&b` | `a\|b` | `a^b` | `a-b` | `a-b` | = 12-15 | `a<<1` | `a>>1` | `~a` | swap halves |
| name | MOV | ADD | SUB | AND | OR | XOR | CMPEQ | CMPLT | (unreachable) | SHL | SHR | NOT | SWP |

The lane builds `op = {h_unary, ir[6], h_unary ? ir[1] : ir[5], h_unary ? ir[0] : ir[4]}`, so a
two-register instruction (including the compares) gives `ir[6:4]` = 0..7 and a unary
instruction `1100 dd kk` gives **12 + kk**: SHL, SHR, NOT and SWP are emitted as 12..15 and
**never as 8..11**. The ALU defines 8..11 as the same four operations (bit 2 is ignored when
bit 3 is set), so codes 8..11 are legal but unreachable from the lane. Both sets are tested
against the ISA's unary instructions in P1; `tests/test_lane.rs` reads the lane's `op` tap for
all 256 bytes and asserts the exact code per class.

* `sub = op[1]`: the adder output is read only by ADD (`op[1] = 0`) and SUB/CMPEQ/CMPLT
  (`op[1] = 1`), so no decode is needed. (A first draft decoded `op1 AND (op2 OR NOT op0)`;
  the mutation sweep showed the extra gates were dead logic, and they were removed.)
* Flags: `eq = (a XOR b) == 0` (valid for every op, shares the XOR with `XOR`), `lt = NOT
  carry-out` of `a + NOT b + 1` (valid when `op[1] = 1`), `cond = op[0] ? lt : eq` (valid for
  ops 6 and 7, where `op[0]` is the instruction's bit 4).
* The result of ops 6 and 7 (`a - b`) is *not an ISA result*: the lane never writes a
  compare's result, and the ALU defines it so that P1 has a total contract. Every other op's
  result is compared with the ISA's own instruction (8..11 through their 12..15 twins).

### `ig1_lane`

`lane_id` is a **free input port** (P3 needs it free); `lane_id_const` ties it for one lane.
`LaneCfg { lanes, width }` carries the spec's `lanes` and `W`; the datapath of one lane does
not depend on `lanes` (it bounds `lane_id_const` and is what the top level instantiates).
`moff` is clocked from `moff_next` on every clock with no enable (a no-op at slot 0 re-arms
the mask), `we` is gated by `go` twice (decoder and `live`), and the display register `d`
loads the **D input** of `c` at `dload` (slot 15), so the last `OUT` of a group counts.

The register file is `hnl_bricks_mem::regfile` (the spec's `datapath::regfile`, which moved to
the brick crates). The write data is a pre-allocated wire driven by the last cell of the
result mux (`cell_into`), so the loop through the read ports costs no `BUF`; only the one-bit
write enable needs one (`lane_mask` returns it as a fresh signal).

### Cell and flip-flop counts, next to the spec's section 6.2

```text
ig1_lane_alu (W=8)   167 cells  AND2=24 CONST_0=1 MUX2=81 NOT=10 OR2=17 OR4=2 XOR2=32
ig1_lane (W=8)       363 cells  AND2=32 AND3=4 BUF=1 CONST_0=1 DFF_R=45 MUX2=214 NAND2=1 NOR2=1
                                NOT=13 OR2=17 OR4=2 XOR2=32
```

| part | spec 6.2 estimate | built |
|---|---:|---:|
| register file 4 x 8, 2R1W (64 storage + 6 write decode + 48 read trees) | 118 | 118 |
| ALU and result mux (adder 40, conditioning 8, AND/OR/XOR 24, NOT 8, 80 MUX2, flags 9) | 164 | 167 (includes `eq`, `lt`, `cond`) |
| `RDS` mux (X, Y, F, LANE) | 24 | 24 |
| op build (2 MUX2), LDI/RDS/ALU result routing (8 + 4 MUX2, 4 AND2, 1 NOT) | in "ALU and result mux" | 19 |
| compare and mask logic + write-enable and `OUT` gating (`lane_mask`) | 18 + 4 | 9 (+ 1 `BUF`) |
| `c` (6) and `d` (6), `MUX2` + `DFF_R` per bit | 24 | 24 |
| `moff` flop | 1 (in "compare and mask") | 1 |
| **Lane** | **352** | **363** (45 flip-flops, spec: 45) |

The counts are locked by tests (`tests/test_lane_alu.rs`, `tests/test_lane.rs`) and regenerated
by the `cell_counts` example. At `W = 4` the ALU is 84 cells, at `W = 16` 329.

### How it is checked

* **P1, exhaustive** (`tests/test_lane_alu.rs`): the ALU is enumerated over all
  `2^(op_bits + 16) = 2^20 = 1,048,576` `(op, a, b)` (asserted), 64 per simulator call, about
  5 s in a debug build. The expectations come from the **ISA model** (`step_cases`): each op is
  run as a real instruction byte on every `(a, b)`, `result` from `r0'`, the flags from the mask
  the compares leave. `eq` is checked on all 16 ops, `lt` on the 8 ops with `op[1] = 1`, `cond`
  on ops 6 and 7. The enumeration is asserted to visit all 2^20 points **once each** (a bitset
  over the points is asserted all-ones, so the count cannot hide a repeat). The module form
  `ig1_lane_alu_w8` is run the same way, and the ALU is also run exhaustively at `W = 4` and
  `W = 6` against a plain restatement (result, `eq`, `lt` and `cond`).
* **P3 lane step** (`tests/test_lane.rs`): the lane's 45 flip-flops are *loaded* with 64
  independent random full states per call, the inputs are applied, one clock edge is run, and
  the flip-flops are read back and compared with `ingotg1_isa::lane_step` run directly on
  `hw_proof::Concrete` (a dev-dependency only for this oracle). Every input is drawn
  independently: **`x` and `lane_id` are two independent random bytes over all 8 bits**, not
  `4g + k` and `k` (the earlier `array_step`-based vectors tied them, and a lane that wired
  `lane_id` to `x[1:0]` passed). 1,700 random calls (108,800 vectors, fixed seed)
  plus 9,216 directed vectors (every byte x both `go` values x slots 0 and 15 x both mask
  states x three operand sets) plus 36,864 directed vectors (every byte x all 12 x 12 pairs of
  edge values in the registers it reads): 154,880 in all, about 1.8 s in a debug build. The
  test asserts that all 256 x 2 x 2 `(byte, go, mask)` triples were run, that slots 0 and
  15 and both `done` values occur in the random set and in the directed set, and that
  `lane_id != x[1:0]` and `lane_id > 3` occur. The harness wires the
  real decoder and `done_gate` in front of the lane, so the check also ties the decoder's lines
  to the lane.
* **Sabotage controls**, each rejected *for the stated reason* (the check collects every
  mismatch, and the test asserts which fields and which bytes fail):

  | fault | what it breaks | rejected on |
  |---|---|---|
  | `AddCarryIn` | `ADD` carries in a 1 | `result` of op `ADD` only: all 65,536 `(a, b)` |
  | `SwapShifts` | `SHL` and `SHR` swapped | `result` of ops 8, 9 and the aliases 12, 13 |
  | `SignedLt` | `CMPLT` signed | `lt` (ops 2, 3, 6, 7, 10, 11, 14, 15) and `cond` of `CMPLT`; 2 x 128 x 128 vectors; `result` and `eq` untouched |
  | `OutReadsRd` (P3's control) | `OUT` reads the destination field | lane fields `c` and `d` only, bytes `0xE1..=0xE3`, `d` only at slot 15 |
  | `DisplayLoadsOldC` | `d` loads the old `c` | `d` only, slot 15 only, `OUT` bytes |
  | `RdsSwapsXy` | `RDS` X and Y swapped | registers only, `RDS X` and `RDS Y` bytes |
  | `LaneIdFromX` | `RDS LANE` yields `{x[1:0], 0...}` | registers only, bytes `0xD3 0xD7 0xDB 0xDF` |
  | `LaneIdHighZero` | `lane_id[W-1:2]` tied to 0 | registers only, the same four bytes |
  | `CondInverted` | compare kind inverted | `moff` only, compare bytes |
  | `MaskFault` x 4 | replace-not-AND, `MNOT` on raw `m`, no forcing, write ignores mask | replace-not-AND: `moff`, compares; `MNOT` on raw `m`: `moff`, `0xE5`; no forcing: `r0..r3`, `c`, `moff`, slot 0 only; write ignores mask: registers and `c`, never `moff` |

  `MaskIgnoresFreeze` and `WriteIgnoresFreeze` are *equivalent* inside the composition (the
  decoder already gates every state-changing line by `go`); the test asserts they pass.
* **Single-cell mutation sweeps**: the lane ALU, **166 mutants, 166 killed**. The lane with its
  decoder and `done_gate` harness, **365 mutants, 355 killed, 10 survivors**. The test asserts
  `total == 365`, `dead == 10` and that the survivors are **equal** to the dead set. "Dead"
  means the backward cone from the output ports through every input pin (flip-flop `D` pins
  included) does not contain the cell; the 10 are decoder cells that feed only the unconsumed
  lines `h_mov .. h_xor` and `end` (the lane builds its op from raw instruction bits), and the
  test checks that by observing those seven lines as extra ports: the cells that appear only
  in their cone are exactly the dead set, and with them observed nothing is dead. Those cells
  are swept against their own lines in `tests/test_decoder.rs`. The sweep rewrites gates and
  `MUX2`s only: it excludes the 45 flip-flops and the constant, which are covered by the
  flop-to-state bijection and the full-state comparison of every vector.
* **Control-line contract**: the lane trusts that its control lines are `ig1_decoder` of the
  same `ir`, gated by the same `go`; combinations the decoder cannot produce (`cmp` on a
  non-compare byte, `we` on a compare, `h_ldi & h_rds`) are undefined. See `src/lane.rs`.
* **Reset**: random nonzero flop values are loaded, `rst` is asserted, and every flop reads 0
  (at `W` = 4, 6, 8 and the module form).
* **Width**: the lane with the real decoder and `done_gate` at `W = 4` (25 flip-flops) and
  `W = 6` (37), run on random and directed vectors and a multi-cycle program from reset. The
  ISA model is 8-bit only, so the expectation at `W != 8` is a plain restatement of spec
  sections 2.3 and 2.4 (`SWP` swaps `W/2`-bit halves, `c` is `min(6, W)` bits), which is itself
  compared against `lane_step` on every `W = 8` vector.
* **Hostile use**: `lanes` must be exactly 2 or 4 and `width` even and at least 4, in `lane`,
  `lane_module` and `lane_id_const`; the module name `ig1_lane_l{lanes}_w{W}` carries the lane
  count so two configs cannot share a module; budgets are pre-checked (`40 W + 100` for the
  lane, `21 W + 16` for the ALU; the real counts are within 15 percent of the ALU bound for
  `W >= 8`).

The evidence words are the spec's ladder: **exhaustive** for P1 (all 2^20 points) and
**tested** for everything simulated on random and directed vectors, P3 included; **checked**
(the SAT/DRAT rung) is not claimed, and neither is "proved" (the SAT miter of P3 is slice G1-09).

## G1-06: `ig1_lead`, `build_top` and `TopGpu`

`build_top(lanes, w)` assembles the chip of spec sections 3 to 5 from the blocks above and one
kit brick, and `TopGpu` is the harness that runs it on `hardware-vm`'s HNL simulator.

```text
   u_vga   vga-timing brick (hnl-bricks-io), instantiated through its generic interface:
           clk rst -> h v hsync vsync active line_end frame_end   (canonical 640x480@60 coordinates)
   u_lead  ig1_lead: nstart start dload  x0..x3  y  f  grp frm  (the 16-clock lead, spec 4.6)
   u_front ig1_front: ir <- rom_data, done, the decoder lines
   u_lane0 .. u_lane3  ig1_lane: lane_id tied to k, x_k from the lead
   display d[h'[3:2]] AND active -> 6 colour flops;  hs = NOT hsync, vs = NOT vsync -> 2 flops
   pins    uo_out = { hsync_n, B0, G0, R0, vsync_n, B1, G1, R1 }    uio_out = { 0, 0, frm, grp, rom_addr }
```

### Pin map as built (spec section 5)

| pin | dir | as built |
|---|---|---|
| `ui_in[7:0]` | in | `rom_data`, registered into `ir` |
| `uo_out[0..7]` | out | `R1 G1 B1 vsync_n R0 G0 B0 hsync_n` (`R1 = c[5]` ... `B0 = c[0]`) |
| `uio_out[3:0]` | out | `rom_addr = h'[3:0]` (rotated ROM image: `ShaderImage::rom_image`) |
| `uio_out[4]` | out | `grp`, registered `t == 15`: high in slot 0 |
| `uio_out[5]` | out | `frm`, registered `(h', v') = (783, 524)`: one clock per frame, high at `(784, 524)` |
| `uio_out[7:6]`, `uio_oe` | out | `0`, and the constant `0011_1111` |
| `uio_in[6]` | in | `hold`, through a 2-flop synchroniser; the rest of `uio_in` and `ena` are unused |
| `clk`, `rst_n` | in | the pixel clock; `rst_n` is inverted once, inside |

### Cell and flip-flop counts

Measured on the flattened netlist (`cargo run -p ingotg1-netlist --example cell_counts`); the
spec's section 6 and 4.6 figures are estimates (about 1,990 cells with the brick glue, 229 flops).

| `(lanes, W)` | cells | flip-flops | `vga-timing` | `ig1_lead` | `ig1_front` | lanes | top-level glue |
|---|---:|---:|---:|---:|---:|---:|---:|
| **(4, 8)**, shipped G1 | **1,846** | **229** | 139 (20) | 128 (12) | 52 (9) | 4 x 363 (45) | 75 (8) |
| **(2, 8)**, the G1-2L twin | **1,076** | **139** | 139 (20) | 112 (12) | 52 (9) | 2 x 363 (45) | 47 (8) |
| (4, 4), the 4-bit test instance | 1,124 | 145 | 139 (20) | 92 (8) | 52 (9) | 4 x 196 (25) | 57 (8) |

(Flip-flops in brackets.) By kind for the shipped shape: `MUX2` 896, `AND2` 240, `XOR2` 170,
`OR2` 89, `NOT` 91, `BUF` 64, `AND3` 19, `AND4` 21, `OR4` 9, `NAND2` 4, `NOR2` 4, `CONST_0` 7,
`CONST_1` 3, `DFF_R` 229. The flip-flop figures equal the state inventory of spec 3.5 (229) and
section 1.3 (139) exactly. The 64 `BUF` cells are gather and port buffers the netlist builder
adds where a bus crosses a module boundary from several nets: 24 for the `lane_id` ports of
lanes 1 to 3 (lane 0's is all zeros, one net), 24 for the `x` buses inside `ig1_lead`, 12 pin
buffers on `uio_out` / `uio_oe` in the top and the one `BUF` inside each of the 4 lanes (the
earlier "16 port and pin buffers" is these 12 + 4; G1-07 counts them by instance name). They
are 3.5% of the cells. The glue's three carry-out `AND2` cells that nothing reads were
dropped (`ig1_lead` has its own `increment`, a half-adder chain whose top stage is a bare
`XOR2`).

### After synthesis (G1-07)

Measured by `code/programs/rust/ingotg1-verilog-votes` on the Verilog `hnl-verilog` writes for
these two shapes (Yosys 0.33; receipts committed there and byte-checked in CI). External votes,
no evidence rung.

| `(lanes, W)` | HNL cells | flops | Yosys generic cells | Yosys cmos cells | cmos transistors (comb.) | gate-equivalents | cell area at 3.75 um2 / GE |
|---|---:|---:|---:|---:|---:|---:|---:|
| (4, 8), G1 | 1,846 | 229 | 1,558 | 1,836 | 9,838 | **3,986** | 14,948 um2 |
| (2, 8), G1-2L | 1,076 | 139 | 945 | 1,096 | 5,588 | **2,324** | 8,714 um2 |

* The gate-equivalent is a transistor model (`T/4 + 20/3` per flop), not a library mapping;
  no sky130 liberty file was used. The spec's section 6 estimate (about 4,300 and 2,500 GE) was
  about 7% high.
* All 64 (30) `BUF`s are wire aliases in Yosys and never a cell: the `lane_id` and `x`
  buffers do not survive (spec open question O12), and no cell pin is tied to a constant.
* **Eight cells nothing reads** (six `AND4` decoder product terms and the two top carry-outs of
  the brick's `h` and `v` counters) are in the 1,846 and 1,076; they are the 16 `UNUSEDSIGNAL`
  warnings of Verilator `-Wall`, next to `ena` and seven `uio_in` bits. Yosys deletes them.
* The flip-flops are 229 / 139 in Yosys as in HNL; in the generic flow 156 of the 229 become
  enable flops (the `MUX2` of a register is absorbed).

### Decisions (where the spec left a choice)

* **`frm` is the registered decode of `(h', v') = (783, 524)`.** Spec 5 says "high for one clock
  at h = v = 0", in *stored* coordinates; the brick path (4.6) does not restate it. Stored
  `h = v = 0` is canonical `(784, 524)`, the first clock of the pre-roll of line 0, which is the
  same position at which `f` ticks. So `frm` is the registered `tick` decode **without** the
  `hold` term (spec: it pulses whether or not `hold` is high). It is high from `(784, 524)`.
* **`y` at the pre-roll of line 0 is 0.** 4.6 writes `y_comp = ((h' >= 784) ? (v'+1) mod 525 :
  v') >> 1`; the wrap at `v' = 524` is built exactly (a compare against 524), so line 0's first
  group is computed with `y = 0`. The incrementer is only `W` bits wide (only the low `W` bits
  are seen), with carry-in `pre AND v'[0]`.
* **`W < 8`: `x`, `y` and `f` are their low `W` bits; the `f` counter has `W` flops.** Spec 1.3:
  the coordinates wrap. Counting only `W` bits changes nothing the lanes can see.
* **`W < 6`: the colour is zero-extended at the *top*** (the colour register keeps its low
  pins, `c[3:0]` drives `G1 G0 B1 B0`, and the missing high bits `c[5:4]`, the red pair, are 0),
  the spec leaving the 4-bit pin assignment open (it is a test instance).
* **Two lanes: `x = 2g + k`, a lane is eight screen pixels wide, the display select is
  `h'[3]`.** Spec 1.3 gives the geometry (80 x 240); this is its arithmetic.
* **`lane_id` stays `W` bits wide (decision Q2).** It is a constant per lane; the builder
  gathers its mixed constant bits with `BUF` cells (24 of the 64; the 24 `x` buffers sit in
  `ig1_lead`). G1-07 measured it: after Yosys they are wire aliases, 0 `BUF` cells (O12 closed, see "After synthesis" above).
* **`hs`/`vs` are stored active-high from `NOT hsync`, `NOT vsync`.** The brick is used in its
  negative-polarity default, so its receipts apply unchanged; two inverters before and two after
  the flops are the price (spec 3.5).
* **The ROM is answered combinationally by the harness** from `rom_addr` (a real ROM has a
  whole clock period). A ROM image is the rotated image of `ShaderImage::rom_image`.
* **The first two groups after reset are not drawn right.** Group 0 of line 0 needs a pre-roll
  that does not exist after reset (its display register is 0: black), and group 1's slot 0 is
  the reset no-op (spec 3.3). The first frame is incomplete at the left edge (32 pixels of line 0);
  **accepted (decision Q3)**: no pre-roll, 0 cells, because one would break the all-`DFF_R`, all-zero
  reset image of spec 7.7. The exception is exactly the first 32 clocks after reset release;
  spec 4.6 ("The start-up exception") says G1-09, G1-10 and G1-11 exclude exactly those 32 clocks
  of colour and no others.
* **`frm` is not moved.** It rises at `(784, 524)`, after the slot-0 fetch at `(783, 524)`, so a
  shader switch "right after `frm`" is late (spec section 5 has the real contract; the optional
  `(767, 524)` decode is open question O11, not built).

### How it is checked

* **Shaders.** S1..S6, T1, T2 on `build_top(4, 8)`, eight at a time (one external ROM per
  simulator lane). From reset: every pixel of lines 0 to 2 (except the 32 start-up pixels). By
  `TopGpu::seek`, which writes the counters (not a chip input): every pixel of lines 3, 100,
  240, 478 and 479 (`y` up to 239), and line 0 and line 1 with `f` = 1, 0, 255 (the frame
  boundary and the wrap 255 -> 0). A ninth shader, `y >> 2`, shows `y[7:6]`, which no golden
  does. The netlist is compared with the hand-written closed form
  (`ingotg1_isa::reference`) and the ISA model is compared with the same closed form, so netlist
  and model agree through it. Each is compared with the hand-written closed form
  (`ingotg1_isa::reference`) **and** with the ISA model, twice (`interp::run_group` and `lane_step`
  through `concrete::run_group_cases`), the model run from a dirty start state. Status: **tested**.
* **The `start` wire.** Every golden is padded with `0x00` after `END`, which a `start` that
  is really `nstart` cannot disturb, so two raw images carry it: live code after `END` (must
  stay frozen: colour 48, not 0) and `END` in slot 15 (the next group's slot 0 must still run).
* **Whole frames, no seek.** `full_frame_two_frames_from_reset_...` runs two frames and 1,600
  clocks from reset (T-d of spec 7.5): every pin on every clock, `rom_addr`, `grp`, `frm`
  (high exactly at `(784, 524)`), the syncs, blanking and the colour of the nine shaders and
  both raw images, `f` and `v` wrapping twice. About 17 s in `--release` and far too slow in
  debug, so it is `#[ignore]`d and **BUILD and BUILD_windows run it in release** (`--ignored
  full_frame`). Its smoke twin (3.5 lines) runs in every profile, and so does a short natural
  crossing of the frame boundary (S4 pins `y`, so a counter that did not wrap would show).
* **Switching the shader.** `TopGpu::set_rom` changes a ROM mid-run. The test checks the
  contract below.
* **Twin and 4-bit.** `(2, 8)` against the closed form at eight-pixel shader pixels; `(4, 4)`
  against `x & 15`, `(x ^ y) & 15`, `((x + f) & 15) >> 2` written out by hand.
* **Pins.** `hsync_n` low 96 clocks of every 800 and `vsync_n` low exactly lines 490 and 491, on
  every clock, one clock after the brick (the output flops delay all pins alike); blanking is
  black; `rom_addr`, `grp`, `frm`, `uio_oe`, `hold` (the frame counter does not tick while held).
* **Reset.** All 229 flops are 0 with `rst_n` low, before any clock, with clocks while in
  reset, and after an asynchronous reset in the middle of an hsync pulse; `uo_out = 0x88` (both
  syncs high, colour 0), `uio_out = 0`, `uio_oe = 0x3F`.
* **The lane number.** Three views of `RDS r0,LANE` (`k`, `k << 4`, `k << 2` with `lane_id[7:6]`
  through a swap) so every bit of the `lane_id` port can show, at four and two lanes.
* **The glue.** `ig1_lead`'s combinational outputs against the spec formulas at **every**
  reachable `(h', v')`, all 420,000 (**exhaustive** over the reachable states), for four
  `(lanes, W)` shapes and for both the inline and the module form; every single-cell fault in the
  **combinational cone** of those outputs is caught (a thinned set of `v` plus three unreachable
  ones, because the compare against 524 is exact). The `f`, `frm`, `grp` and `hold` cells are
  not in that cone: they are covered by the top-level tests (`hold`, `frm`/`grp`, the natural
  frame-boundary crossing and the full-frame run).

### Switching the shader

`frm` marks the `f` increment only (`(784, 524)`). To switch the ROM image cleanly, the new
shader's **slot-0 byte must be on `ui_in` no later than `(h', v') = (783, 524)`** (address 15
of the rotated image), and the switch should fall on a group boundary. The safe window is the
whole vertical blanking, about 36,000 clocks; `vsync_n` falling is a ready trigger. Measured:
new data from `h' <= 783` is clean; from 784 the first group of line 0 runs one old byte
(shows 3 in the test); from 785 two (shows 48); all later groups are clean.

## Where this fits

```text
   ingotg1-isa  (the model: lane_step, done_step)  <--- tested against ---  ingotg1-netlist
   ingotg1-isa  (opcodes.rs: the ISA table)        <--- generates ----------  ig1_decoder
   hnl-builder  (the netlist kit)                  <--- built on ----------  ingotg1-netlist
   hnl-bricks-comb / hnl-bricks-mem (adder, mux tree, regfile, registers)  <--- ig1_lane
```

Later slices add the proofs (G1-09); this crate is where they land.
`hnl-bricks-io` (the `vga-timing` brick) is the one runtime dependency G1-06 added.

## Running

```bash
cargo test -p ingotg1-netlist
cargo run -p ingotg1-netlist --example cell_counts
```
