# hnl-aig

Imports one **HNLF** flat netlist (`hnl-flat`) as a `bit_blaster::Aig`, with every
flip-flop **cut** into a state input and a next-state output. This is the circuit
the Ingot-4 SAT proofs (VER18, `code/specs/VER18-hardware-proofs.md` section 3) run on,
so it is built to be an exact, independent, deterministic witness of the HNLF
semantics (`code/specs/hnl-flat-format.md` section 1.5).

## Where it fits

```text
  gate-netlist-format (HNL, hierarchical)
        |  hnl_flat::from_netlist                       (the bound artefact)
        v
  .hnlf bytes --hnl_flat::read--> FlatNetlist --hnl_aig::import--> CutAig
                                       |                             |
                                       |                             +--> hw-proof (later):
                                       v                                  miters, Tseitin,
                            hnl_flat::Machine  <--- compared with ---     cdcl-sat, drat-check
                            hardware-vm HnlSimulator  (the differential test, VER18 4.1)
```

Runtime dependencies: `hnl-flat` (default features) and `bit-blaster`. Nothing else.
`#![forbid(unsafe_code)]`, no recursion, no hash-map iteration, no third-party crate.

## Usage

```rust
use hnl_aig::import;
use hnl_flat::{read, Limits};

# let bytes = b"hnlf 1 mod3 2 2 1 2 2 2 0\ni clk 1\ni rst 1\no q 2 4 5\nf DFF_R 6 2 3\nf DFF_R 7 2 3\nc NOR2 5 4\nc BUF 4\nend\n";
let net = read(bytes, &Limits::default())?;
let cut = import(&net)?;

// AIG inputs are `i` then `s`:   cut.i  (primary inputs, clock skipped)
//                                cut.s  (the raw Q of each flop)
// AIG outputs:                   cut.o  (primary outputs  o(s,i), file order)
//                                cut.d  (next state       d(s,i), flop order)
// Per flop: cut.flops[k] = { kind, q, q_eff, r, s, d_pin, next }
// By name:  cut.input_port("rst"), cut.output_port("q"), cut.state_index("q", 0)

// 64 lanes at once: bit l of each word is lane l.
let step = cut.step64(&[0b10], &[0, 0])?;
assert_eq!(step.d[0] & 0b11, 0b01); // from state 0, lane 0 (rst=0) goes to 1, lane 1 (rst=1) to 0
# Ok::<(), Box<dyn std::error::Error>>(())
```

`import_with(&net, &ImportLimits)` takes explicit limits (below). A miter builder
adds its own logic to `cut.aig` (it is an ordinary `bit_blaster::Aig`) and reads
`cut.i`, `cut.s`, `cut.o`, `cut.d` and the port `BitVec`s.

### The cut

```text
   i -->|   +-----------------------------+
        |   |  combinational cloud (AIG)  |--> o(s,i)   primary outputs
   s -->|-->|                             |
   (Q)  |   |                             |--> d(s,i)   next state, s' = d(s,i)
        |   +-----------------------------+
```

The cloud reads each flop's **effective** value `q_eff`, not the raw `Q`
(VER18 3.5): while `R` is asserted the flop already reads 0 *during* the cycle.

```text
  kind     q_eff (read by cells and outputs)    next state d_f
  DFF      Q                                    D
  DFF_R    !R & Q                               !R & D
  DFF_S    S | Q                                S | D
  DFF_RS   !R & (S | Q)                         !R & (S | D)
```

`R` and `S` are edges over `i` alone (checked, below), `D` is computed from
`q_eff` and `i`. One function (`cells::controlled`) writes both columns.

## What is re-checked (finding HW01)

The importer does not call `FlatNetlist::validate` and does not assume the value came
from the reader. Each refusal is its own `ImportError` variant and a one-line ASCII message.

| Input | Variant |
|---|---|
| a cell reads an id not smaller than its own (loop, or past the end) | `ForwardRead` |
| wrong pin count for a cell kind | `CellArity` |
| `R`/`S` pins disagree with the flop kind | `FlopPinsDisagreeWithKind` |
| a flop pin or output bit reads an id that does not exist | `FlopPinOutOfRange`, `OutputIdOutOfRange` |
| clock id is not an input id | `ClockNotAnInput` |
| two flops with different clocks | `SecondClock` |
| the clock feeds a cell, `D`, `R`, `S` or an output | `ClockUsedAsData { site }` |
| an `R` or `S` cone reaches a flop `Q` | `ControlNotStateIndependent` |
| zero-width port; duplicate port name | `PortWidthZero`, `DuplicatePortName` |
| a symbol outside the flop and cell ids; a repeated flop symbol | `SymbolIdOutOfRange`, `DuplicateSymbol` |
| a size above the caller's `ImportLimits` (including the AND budget) | `TooLarge { what, got, max }` |
| a limit above the format's ceiling | `LimitAboveCeiling` |

A flop `D` may read any id but the clock, **including a later cell**: that forward
read is how state feeds back. Never a partial import: on any error the AIG under
construction is dropped.

*Unknown cell kinds.* HNLF kinds are closed enums, so an unknown kind cannot be
written in a `FlatNetlist`. The cell table has an exhaustive `match` with no wildcard
arm: a kind added to `hnl-flat` is a compile error here (VER18 3.1 notes this).

## The cell table (VER18 3.3)

```text
  BUF  A -> A          NOT A -> !A       AND2/3/4 -> and(and(A,B),C)..    OR2/3/4 -> or(..)
  NAND -> !and(..)     NOR -> !or(..)    XOR2/3 -> xor(xor(A,B),C)        XNOR2/3 -> !xor(..)
  MUX2 pins A B S      Y = S ? B : A     call: aig.mux(S, B, A)   (then-edge first)
```

Folds go left to right so the node numbering (hence CNF and digest) is fixed.

## Limits

| | `ImportLimits::default()` (the `hnl-flat` reader policy) | `ImportLimits::CEILING` (the format) |
|---|---|---|
| ports, each direction | 1,024 | 65,536 |
| port width | 4,096 | 65,536 |
| input bits, output bits | 65,536 | 1,048,576 |
| flops | 100,000 | 1,048,576 |
| cells | 100,000 | 4,194,304 |
| symbols | 200,000 | 5,242,880 |
| AND nodes in the AIG | 1,048,576 | 3,145,728 |

The AND budget exists because the *output* is bigger than the input (an `XOR3` is six
ANDs, a flop up to four). At the default counts the AIG cannot exceed 1,000,000
ANDs, so the budget is never binding there; it guards callers who raise the counts.

## Loop and allocation audit (`src/import.rs`, `src/cells.rs`, `src/cut.rs`)

`P` ports, `IB`/`OB` input/output bits, `F` flops, `C` cells, `N` symbols; all are
compared with `ImportLimits` before anything that scales with them is allocated.
`T = 2 + IB + F + C` (below 2^23).

| Where | Loop or allocation | Bound |
|---|---|---|
| `check_shape` | two port loops, the port-name map | `P` (port counts are checked first), `2P` entries |
| `check_flops` | one loop | `F`, 3 pins each |
| `check_outputs` | loop over output bits | `OB` |
| `check_cells` | loop over cells; `Vec<bool>` of cell flags | `C`, at most 4 pins each; `C` bytes |
| `check_controls` | loop over flops | `F` |
| `check_symbols` | loop over symbols; map of flop symbols | `N`, `O(log)` per insert |
| `build`: `edge`, `i`, `i_ids`, `s`, `flops`, `d`, port `BitVec`s, `o` | one `Vec` each | `T`, `IB`, `IB`, `F`, `F`, `F`, `IB`/`OB`, `OB` |
| `build`: passes A and B, flop loops | each cell once, each flop twice | `C`, `2F`; at most 6 `Aig::and` per cell, 4 per flop |
| AIG nodes | grow with `Aig::and` | `1 + IB + F + max_ands + 6` (checked after every cell and flop) |
| `lower` | folds over at most 4 edges | constant |
| `CutAig::step64` | one `Aig::simulate` | nodes; output vectors `OB + 2F` |
| recursion | none (a 64 KiB stack imports a 100,000-cell chain: tested) | |
| hash-map iteration | none (`BTreeMap` for names; the `HashMap` inside `bit_blaster::Aig` is only probed, never iterated) | |

Allocation is proportional to the input: the only copies of input data are the port
names and the names of symbols on flops (each at most 256 bytes in a reader-checked value).

## Worst case at the limits

`cargo run --release -p hnl-aig --example worst_case` runs each scenario in its own
process (a counting global allocator gives the exact peak heap *above the input*; RSS
is the process `VmHWM`, which also holds the generated input, so it is an upper bound
on the importer). The bar is about 2 s and 256 MB.

| scenario | result | time | heap (peak, above input) | RSS (process peak) |
|---|---|---|---|---|
| default_xor3 (100k DFF_RS + 100k XOR3) | 999,996 ANDs | 121 ms | 76.3 MB | 85 MB |
| default_bits (65,536 in + 65,536 out) | 415 ANDs | 2 ms | 4.7 MB | 5 MB |
| default_ports (1,024 + 1,024 ports) | 415 ANDs | 3 ms | 5.2 MB | 6 MB |
| default_symbols (100k flops, 256-byte names) | 207,996 ANDs | 72 ms | 52.2 MB | 107 MB |
| ceiling_chain (1 Mi flops, 4 Mi BUF) | 2,097,152 ANDs | 524 ms | 270.5 MB | 553 MB |
| ceiling_xor3 (4 Mi XOR3, budget 3 Mi ANDs) | refused: AND nodes | 548 ms | 161.6 MB | 418 MB |
| ceiling_bits (1 Mi in + 1 Mi out) | 0 ANDs | 35 ms | 67.1 MB | 56 MB |
| ceiling_symbols (1 Mi flops, 256-byte names) | 2,105,148 ANDs | 886 ms | 587.6 MB | 1146 MB |

- **The default limits are inside the bar everywhere**: at most 0.12 s and 76 MB of
  heap (the largest AIG the default counts can make).
- **The ceilings are opt-in.** Time stays under 2 s, but memory does not always stay
  under 256 MB: `ceiling_chain` (the largest value without ANDs) takes 270 MB, and
  `ceiling_symbols` (the importer keeps a copy of every flop symbol name, so a hostile
  value with a million 256-byte names costs as much again as the value itself) 588 MB
  heap. A consumer that lifts the limits to the ceilings must budget about 1 GB.
- **Refusals are cheap.** A count above its limit is refused after reading the counts
  only (tested: at most 2 KiB allocated); a structural error found late allocates one
  flag per cell and no AIG (tested).

## Tests

| File | What it checks |
|---|---|
| `tests/cell_conformance.rs` | VER18 4.3: every cell kind, every input row, E1 (HNL simulator) and E2 (this crate) against the spec 3.3 table; the pinned `MUX2` rows; chains of cells |
| `tests/flop_cut.rs` | every flop kind with every `Q`/`R`/`S`/`D` combination against the 3.5 tables; `q_eff` seen downstream in the same cycle; canonical order |
| `tests/mod3.rs` | the mod-3 counter of VER18 3.8 as a golden test (table, formulas, reset image, `Inv`) |
| `tests/differential.rs` | VER18 4.1: random designs, 64 lanes per `Aig::simulate` call, against `hnl_flat::Machine` and `hardware-vm`'s `HnlSimulator64` |
| `tests/real_designs.rs` | every `ingot4-netlist` block, both engines, 64 lanes; small combinational blocks over *every* input |
| `tests/ingot4_top.rs` | the top level at W = 8 (113 flops, 686 cells) and W = 12 (129, 734): deterministic conversion, byte-identical write and re-read, both engines |
| `tests/determinism.rs` | import twice and from another thread: identical nodes, edges, flops, ports; pinned digests |
| `tests/hostile.rs` | one test per refusal above, every limit, every message |
| `tests/hostile_resources.rs` | time and heap at the limits (counting allocator), no recursion, cheap refusals; the ceiling scenarios are `#[ignore]` and run by `BUILD` in release |
| `tests/fuzz.rs` | mutants and garbage: never panics, refuses exactly what the validator refuses, whatever it accepts passes the differential check |

The differential test starts from loaded **arbitrary** states (lane 0 all-zero, lane 1
all-one, the rest random), not only reset-reachable ones, and compares outputs during
the cycle and state after every edge. The HNL simulator writes inputs one port at a time
(issue #21060), so for that engine each flop's `R`/`S` cone reads a single input port.

## Spec notes

No divergence from VER18 section 3 or 4. One clarification was added to section 3.1:
unknown cell kinds cannot be written in HNLF, and the importer's cell table is
exhaustive, so a new kind is a compile error rather than a runtime refusal.
