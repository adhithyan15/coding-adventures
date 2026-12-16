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
|---|---:|---:|---|
| **G1-02** | `ig1_mask` (the mask unit) | **13** (4 shared + 9 per lane) | exhaustive over all 2^10 = 1024 inputs |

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
  that the enumerated count is `2^10 = 1024`. For the 768 vectors where at most one class
  line is high (what a decoder can produce) the expected value is read from the **ISA model
  itself**: build a real instruction byte of that class, run `ingotg1_isa::concrete::step_cases`
  and observe `moff'`, the register write, the colour write and `done'`. For the other 256
  vectors (two class lines high, which no decoder produces) there is no instruction, so the
  expectation is a plain restatement of the model's priority `MNOT > MSET > CMP`; a separate
  test checks that restatement against the ISA model on all 768 legal vectors.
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
  | `MaskIgnoresFreeze` | the mask update ignores the freeze | rejected |

* **Single-cell mutation sweep**: every cell is rewritten in turn (AND to OR, NAND to NOR,
  NOT to BUF, MUX data inputs swapped): 13 mutants, 0 survive.

Evidence words are the spec's: **exhaustive** and **checked**; hardware tops out below
"proved", and this crate does not claim it.

## Where this fits

```text
   ingotg1-isa  (the model: lane_step, done_step)  <--- checked against ---  ingotg1-netlist
   hnl-builder  (the netlist kit)                  <--- built on ----------  ingotg1-netlist
```

Later slices add the lane datapath (G1-04), the shader decoder (G1-05) and the top level
(G1-06); this crate is where they land.

## Running

```bash
cargo test -p ingotg1-netlist
cargo run -p ingotg1-netlist --example cell_counts
```
