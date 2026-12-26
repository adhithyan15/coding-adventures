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

## Module names are checked, not trusted

Each `*_module` builder defines its module once, with `NetlistBuilder::define_once`.  A netlist
that already holds another circuit under that name (or under the name of a module the block
instantiates) gets `BuildError::ModuleExists`, never the foreign circuit (#23056).

## Where this fits

```text
   ingotg1-isa  (the model: lane_step, done_step)  <--- tested against ---  ingotg1-netlist
   ingotg1-isa  (opcodes.rs: the ISA table)        <--- generates ----------  ig1_decoder
   hnl-builder  (the netlist kit)                  <--- built on ----------  ingotg1-netlist
   hnl-bricks-comb / hnl-bricks-mem (adder, mux tree, regfile, registers)  <--- ig1_lane
```

Later slices add the top level (G1-06) and the proofs (G1-09); this crate is where they land.

## Running

```bash
cargo test -p ingotg1-netlist
cargo run -p ingotg1-netlist --example cell_counts
```
