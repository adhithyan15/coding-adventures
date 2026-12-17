# ingotg1-netlist

The gate-level blocks of **Ingot-G1**, the four-lane beam-racing GPU of
[`GPU00-ingot-g1.md`](../../../specs/GPU00-ingot-g1.md), written as netlist generators on the
`hnl-builder` kit and checked against the executable ISA model in
[`ingotg1-isa`](../ingotg1-isa). It is a pure library: no capability, no `unsafe`, and a
committed effect certificate. This is the sibling of
[`ingot4-netlist`](../ingot4-netlist) and follows its recipe (blocks as inline, module and
instance forms; exhaustive checks against a model; sabotage controls that must be rejected).

## Status: blocks so far

| slice | block | cells | checked how |
|---|---|---:|---|
| **G1-02** | `ig1_mask` (the mask unit) | **13** (4 shared + 9 per lane) | exhaustive over all 2^10 = 1024 inputs |
| **G1-05** | `ig1_decoder` (the shader decoder) | **39** (spec estimate: about 70) | P2 exhaustive over all 2^9 = 512 inputs |
| **G1-05** | `ig1_front` (`ir` + `done` + decoder) | **52** = 39 + 4 + 9 flip-flops | clocked, 64 x 400 random cycles against the ISA model |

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

Evidence words are the spec's: **exhaustive** and **checked**; hardware tops out below
"proved", and this crate does not claim it.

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

## Where this fits

```text
   ingotg1-isa  (the model: lane_step, done_step)  <--- checked against ---  ingotg1-netlist
   ingotg1-isa  (opcodes.rs: the ISA table)        <--- generates ----------  ig1_decoder
   hnl-builder  (the netlist kit)                  <--- built on ----------  ingotg1-netlist
```

Later slices add the lane datapath (G1-04) and the top level (G1-06); this crate is where
they land.

## Running

```bash
cargo test -p ingotg1-netlist
cargo run -p ingotg1-netlist --example cell_counts
```
