# ingot8-isa

The **Ingot-8 ISA step model**: one definition of what each of the 193 defined first bytes of the
8008-compatible Ingot-8 does to the architectural state. This is slice **I8-04a** of
[`ING07-ingot-8.md`](../../../specs/ING07-ingot-8.md) (issue #21800); the written contract is
[`ISA-ingot8-step-model.md`](../../../specs/ISA-ingot8-step-model.md). The symbolic form
(I8-04b) and the assembler (I8-04c) are later slices and are **not** in this crate yet.

```text
   state (177 bits)  +  ext (the bytes the bus returned)
                              |
                              v
                        step: its own `match` on the first byte
                              |
                              v
   state'  +  fx (cycles, memory write, output-latch write, fault)
```

There is no memory and no port array in the model: `ext` is what the bus returned (`mem[PC]`,
`mem[PC+1]`, `mem[PC+2]`, the byte at `{H[5:0], L}`, the byte on the addressed input port) and `fx`
is what the bus must carry out.

## Where it sits in the stack

```text
  code/specs/data/ingot8/isa-table.tsv      the data: 256 rows (I8-03)
        |  include_str!
  ingot8-isa-table-check                    parses + checks the table against both oracles
        |
  ingot8-isa  (this crate)
     state     State, Flags: 7 registers, 4 flags, 8-word push-down stack (word 0 = PC), depth, halted, fault
     opcodes   the table rows as typed values (wraps the table crate; never hand-copied)
     step      decode + step: the model's OWN match (does not read the table, does not call an oracle)
     concrete  Machine (memory + ports around the model) and step_lanes (up to 64 cases per call)
        |
  later:  I8-04b symbolic form (BvDomain, AIG for the miter), I8-04c assembler, I8-20 netlist miter
```

## Three artefacts that say what a byte means, written differently on purpose

1. `step::decode` / `step::step`, a hand-written `match` on the opcode fields (this crate);
2. the `isa-table` data (`opcodes`), written from the opcode-field rules, checked against the
   oracles by the table crate;
3. the oracles, `intel8008-simulator` and `intel8008-gatelevel`.

`tests/model.rs` compares (1) with (2) on all 256 bytes (class, mnemonic, length, access to `M`,
bus cycles, defined). `tests/oracles.rs` compares (1) with (3).

## Usage

```rust
use ingot8_isa::{Machine, State};

// MVI A,0x21 ; OUT 17 ; HLT
let mut m = Machine::new();
m.load(&[0x3E, 0x21, 0x22, 0x76], 0).unwrap();
m.run(100);
assert_eq!(m.output[17], 0x21);
assert!(m.state.halted);
assert_ne!(m.state, State::reset());
```

The pure function, with the environment supplied by the caller:

```rust
use ingot8_isa::{step, Ext, State};

let s = State::reset();
// ADI 5 (0xC4 0x05) with A = 0
let r = step(&s, &Ext { b0: 0xC4, b1: 5, b2: 0, mval: 0, pin: 0 });
assert_eq!(r.next.a(), 5);
assert_eq!(r.fx.cycles, 2); // two bus cycles: two instruction fetches
```

## What is checked, and at which rung (VER18: `tested < bounded < exhaustive < checked`)

"Exhaustive" below always means exhaustive over the axes the row names, and no more.

| Claim | Rung | Where |
|---|---|---|
| model equals **both oracles** on all 193 defined first bytes (the 63 undefined bytes are handled by design and compared with the oracles' refusal, see below) from randomised reachable states: registers, flags, PC and the 8 stack words, depth, halted, the whole memory, the input and output latches; plus the effect record against the isa-table-derived canonical form and the oracle trace (`M` address and value written) | **tested**: 4 campaigns x 144 states, each state run on the model, the simulator and the gate-level model; **only 56 to 67 distinct (registers, flags, depth) contexts per campaign**, because each walk is tested at one to three program counters | `tests/oracles.rs` |
| the same, from every (stack depth `0..=7` x one of the 10 flag combinations an ALU instruction can leave) state, all 256 bytes, simulator on all 80 states and gate-level on every fourth | **exhaustive over those 80 states**, with random registers and operands | `lockstep_grid_depth_by_flags` |
| every `JMP`, `Jcc`, `CAL`, `Ccc`, `RET`, `Rcc`, `RST` byte (42), all 63 undefined bytes and `HLT` (`0x76`, `0xFF`), from 10 flag combinations x depths `0..=9` x 5 program counters (mid-memory and `0x3FFC..=0x3FFF`), operand pair rotating over 6 pairs; every conditional byte taken and not taken at every depth `0..=7` | **exhaustive** over bytes x flags x depths x program counters; the operand pair is sampled (one of 6 per case); gate-level on every third state | `control_flow_every_byte_flags_depths_and_page_end` |
| every `IN` port and `OUT` byte (incl. `0x32`, `0x3A`) x 10 flag combinations x 5 (input latch, output latch, `A`) value combinations from `{0x00, 0xFF, random}` | **exhaustive** over those axes, both oracles | `io_every_port_byte_flags_and_values` |
| ALU: 8 operations x every `A` x every second operand x `CY` x 9 source forms (immediate, `B C D E H L`, `A`, `M` with `H[7:6]` set) | **exhaustive** against the simulator; the six boundary values `00 01 7F 80 FE FF` against the gate-level model | `tests/directed.rs` |
| `INR`/`DCR`: 8 destinations (`M` incl.) x all 256 values x 10 flag states (5 flag sources x `CY`) | **exhaustive** against the simulator (and the byte in memory for `M`); boundary values against the gate-level model | `tests/directed.rs` |
| rotates: 4 x all 256 `A` x `CY` | **exhaustive** against both oracles | `tests/directed.rs` |
| `MOV` (all 37 bytes) x 256 values; `MVI` (8) x 256; `IN` (8) x 256 pin values; every `OUT` byte x 256 `A` with the 24 output latches compared | **exhaustive** against the simulator; 8 boundary values against the gate-level model | `tests/directed.rs` |
| every byte that touches `M` (19) x `M` in `{0x0000, 0x00FF, 0x3F00, 0x3FFF}` x `H[7:6]` clear and set x 6 memory values, byte at `M` compared | **exhaustive** over those axes, both oracles | `tests/directed.rs` |
| frame conditions (nothing changes but what the table class says, derived from the class and the pre-state) on the 300 random pre-states, whose stacks and flags are arbitrary rather than oracle-reachable; halted and halted+fault stutters at varied depths; `MOV`/`MVI`/`IN`/`OUT` leave all 16 flag combinations alone; `RST` and `JMP` on a garbage stack | **tested** | `tests/model.rs` |
| model decoder equals the isa-table on class, mnemonic, length, `M` access, bus cycles, defined | **exhaustive** over the 256 first bytes | `tests/model.rs` |
| canonical effect record of every first byte from 300 random pre-states, derived from the table row and the pre-state only; running states keep the invariants | **tested** | `tests/model.rs` |
| ALU (immediate and all 8 source forms) x all 16 prior `CY z s p` patterns, `INR`/`DCR` of every destination, rotates (bit-by-bit reference), conditions (16 flag combinations x depths `0..=7`) against independent references, no oracle | **exhaustive** over the operand axes | `tests/model.rs` |

Nothing here is claimed at `checked`: that needs the symbolic form and the miter against the netlist
(I8-04b, I8-20).

## Where the model and the oracles differ, on purpose

| Case | Oracles | Model |
|---|---|---|
| the 63 undefined first bytes | `UnknownOpcode`, state unchanged | `halted = fault = 1`, nothing else changes, PC not advanced |
| a 2- or 3-byte instruction crossing `0x3FFF` (F13) | `TruncatedInstruction`, state unchanged | wraps modulo 2^14 |
| a halted state | `Halted`, state unchanged | the same state, `fx` zero, one stutter clock |

The oracle-ledger facts F4 and F7 to F13 of ING07 are each pinned by a named test (F10 by `f10_ports_are_decoded_in_the_opcode`; the others in `tests/oracles.rs`).

## Limits, stated

* **Reachable states only.** Neither oracle has setters, so a state is reached by running code
  (random images, forced `MVI`s and `CAL`s, forced PC). States the oracles cannot reach from reset
  (for example nonzero stack words above `depth`) are not compared with an oracle; the model's
  push/pop on such states is pinned by `ret_cal_and_the_shift_register_on_arbitrary_states`
  against the contract's formulas, not against an oracle. The same holds for the *frame
  conditions* on such states: they are asserted from the table class (`tests/model.rs`), not from
  an oracle.
* A wide stack word (above 14 bits) is outside the invariants. Every running instruction ends with
  the program counter masked to 14 bits (a popped wide return address included); the other stack
  words pass through unchanged, and a halted or faulting step returns the state unchanged, so a
  wide word stays wide there. Pinned by `step_never_panics_on_illegal_states`.
* **Not bit-sliced.** `step_lanes` loops over the scalar `step`; the bit-sliced evaluation over
  `hw_proof::Concrete` belongs to the symbolic slice.
* The table is **not independent of the decoder it will feed** (ING07 section 5).

## Running

```bash
cargo test --release -p ingot8-isa     # about 55 to 70 s; the gate-level oracle dominates
```

The BUILD file's coverage line runs only the library and the `model` and `directed` test binaries
(about 4 s of test time under instrumentation, 99.7% line coverage, gate `--fail-under 95`); the
oracle campaigns run in the plain test step.
