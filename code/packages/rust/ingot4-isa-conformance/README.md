# ingot4-isa-conformance

**Independent validation of the Ingot-4 ISA model** (assurance slice A7 part 1, issue #22230,
epic #22223), for the claim `gate.isa-model.matches-oracles`.

The model in [`ingot4-isa`](../ingot4-isa) is checked by lock-step against two simulators that
were written in this repository (`intel4004-simulator`, `intel4004-gatelevel`) and against the
Ingot-4 netlist.  This crate adds evidence that does **not** come from code written alongside
the model: expected values worked out by hand from the specification text.

```text
   PF46 (code/specs/PF46-ingot-4-cpu.md) + PF46d
        |  read by a person, rule by rule                  |  parsed by spec_table.rs
        v                                                  v
   vectors  code/specs/data/ingot4/isa-vectors/*.txt     the list of 21 opcodes
   properties  tests/spec_properties.rs                        |
        |                                                      v
        v                                         "every opcode has a vector" (a test)
   ingot4-isa model     intel4004-simulator     intel4004-gatelevel     Ingot-4 netlist
        \________________________ all must reproduce the expected state ______________/
```

**Rung of evidence: tested.**  Nothing here is a proof; it is more independent *tests*, and
`gate.isa-model.matches-oracles` stays a tested claim.

## What is in it

| piece | where | what it does |
|---|---|---|
| **Conformance vectors** | `code/specs/data/ingot4/isa-vectors/*.txt` | one instruction, a starting state, the expected next state, the spec section cited in each vector |
| Vector parser and runner | `src/vector.rs`, `src/runner.rs` | parse the files, execute each vector on every machine in its `oracles` list, report every disagreement with the vector's state |
| Machines | `src/machine.rs` | the model, `intel4004-simulator`, `intel4004-gatelevel` (each put in an arbitrary state) and the netlist, `ingot4_netlist::TopCpu` (put in a state by a driver program the netlist itself executes: `JUN`+`JMS` pairs for the stack, `FIM`/`LDM`/`IAC`, `JUN pc` or `JUN pc-1`+`HLT`, then `TEST` is set) |
| Spec opcode table | `src/spec_table.rs` | parses the 21 opcodes (encodings, bytes, clocks) out of PF46 4.2 and 4.3 itself |
| **Property tests** | `tests/spec_properties.rs` | the rules of PF46 as exhaustive sweeps; expected values computed in the test from the spec's formulas |
| Vector tests | `tests/vectors.rs` | all machines vs all vectors; opcode coverage from the spec; the "test of the test" |

### The vector format

```text
vector SUB.no-borrow
  spec     PF46 6.2 worked example: ACC=5 Rn=3 CY=0 -> ACC=2, CY=1
  rom      93                           # SUB R3
  before   pc=0x100 acc=5 r3=3
  after    pc=0x101 acc=2 cy=1          # 0101 + 1100 + 1 = 1_0010
  consumed 1
  clocks   1
```

`before` lists what is not at its reset value; `after` lists what the instruction changes and
everything else must be unchanged (PF46's own reading of its instruction table).  A vector that
a machine cannot take lists the machines that can (`oracles model sim`) and must say why
(`why ...`).  The reasons are checked, not just read: each excluded machine is run on the vector
and must refuse or disagree for the stated cause (TEST = 1 and halted starts for the 4004
oracles, an undefined opcode they implement or reject, `sp = 3` for everyone but the model, and
`masked` for W = 8 vectors that a 4004 oracle passes only after PF46d 10.1's `mask_to_width`).
A machine that reproduces a vector it is excluded from fails the test, except with the cause
`unobservable`: the 4004 oracles implement `SRC`, `DCL`, `WRM` or `WPM` on an undefined byte, but
the effect (RAM address latch, bank, RAM cell, program RAM) is outside the compared `ArchState`,
so their agreement with the one-byte NOP would be vacuous; the test accepts that only when the raw
oracle agrees and the byte is outside the PF46 opcode table.  `RDM` is `implement` for both
oracles (each runs on a freshly constructed simulator per case, so no vote depends on vector order).  The full grammar is in
`src/vector.rs`.

### Who votes on the 183 vectors

| machine | votes | not asked about |
|---|---|---|
| model (`ingot4-isa`) | 183 | nothing |
| `intel4004-simulator` | 125 | TEST = 1, halted starts, `sp = 3`, undefined bytes it implements or rejects, W = 8 vectors it passes only through the mask, and six undefined bytes whose agreement would be vacuous (see below) |
| `intel4004-gatelevel` | 125 | the same vectors as the simulator |
| netlist (`TopCpu`) | 181 | only the two `sp = 3` vectors: the 2-bit pointer value 3 is unreachable from reset (PF46 6.4) |

### The rules the property tests cover

Carry and borrow (`ADD`, `SUB`, `IAC`, the full-adder table, the stale-carry example of PF46
3.3), the accumulator and carry operations (`CMA CLC CMC TCC TCS CLB RAL RAR NOP`), loads and
exchange for every register, register pairs and `FIM` for all 8 pairs times all 256 data bytes,
all 16 `JCN` conditions with the page rule at W = 12 and W = 8, `JUN` / `JMS` / `BBL` and the
3-slot stack (wrap, overwrite by a fourth call, random call/return sequences against a
reference written from the push/pop sentences), `HLT` and the halted machine, undefined bytes
as one-byte `NOP` (the 93 bytes outside the spec table), `sp = 3`, reset values, the
unprogrammed ROM reading `NOP`, ROM size 2^W and PC wrap, the clocks column.

### The test of the test

`ingot4-isa` can run with one rule deliberately broken (`Defect`, 29 of them).
`every_deliberately_broken_model_rule_fails_some_vector` runs the vectors on each broken model
and requires a failure for every one; `every_deliberately_broken_model_rule_fails_some_property`
does the same for the property tests (the property rig takes a `Defect`).

## Running

```bash
cd code/packages/rust
cargo test --locked --release -q -p ingot4-isa-conformance
```

Release profile, because the gate-level oracle and the netlist simulator are driven thousands
of times.

## Findings and open questions

See the CHANGELOG.  At the time of writing no vector or property disagrees with the model, the
two 4004 oracles (inside their domain) or the netlist.  The one spec question the vectors raised
(which slot a pop reads at the unreachable pointer value 3) is closed: PF46 6.4 now says slot 1
in section 5 numbering, as the step-model spec does.
