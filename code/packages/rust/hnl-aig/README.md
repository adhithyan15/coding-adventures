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
// By name:  cut.input_port("rst"), cut.output_port("q"); the clock bit of an
//           input port is marked (Port::clock_bit, cut.clock_port()) and reads
//           FALSE: a miter must exclude it.
// Symbols:  hnl_aig::state_index(&net, "q", 0) or a StateSymbols view (fail closed)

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
| a port name over `max_name_len`; a top name over it | `TooLarge { what: "port name length" / "top name length" }` |
| an empty, control-byte or non-ASCII port name | `BadPortName` |
| an invalid design (`top`) name | `BadTopName` |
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
| port or symbol name, bytes | 256 | 256 |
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
| `check_shape` | two port loops (name length checked in each); sorted index of port names | `P` (port counts are checked first); `2P` `u32`s, no name copied |
| `check_flops` | one loop | `F`, 3 pins each |
| `check_outputs` | loop over output bits | `OB` |
| `check_cells` | loop over cells; `Vec<bool>` of cell flags | `C`, at most 4 pins each; `C` bytes |
| `check_controls` | loop over flops | `F` |
| `StateSymbols::new` | one check loop, one sort of `Vec<u32>` by borrowed `(name, bit)`, one adjacent scan | `N`; `8N` bytes (indices and the sort buffer); no string copy; names length-checked first |
| `StateSymbols::get`, `CutAig::input_port` / `output_port` | binary search | `O(log N)` / `O(log P)` |
| `build`: `edge`, `i`, `i_ids`, `s`, `flops`, `d`, port `BitVec`s, `o` | one `Vec` each | `T`, `IB`, `IB`, `F`, `F`, `F`, `IB`/`OB`, `OB` |
| `build`: passes A and B, flop loops | each cell once, each flop twice | `C`, `2F`; at most 6 `Aig::and` per cell, 4 per flop |
| AIG nodes | grow with `Aig::and` | `1 + IB + F + max_ands + 6` (checked after every cell and flop) |
| `lower` | folds over at most 4 edges | constant |
| `CutAig::step64` | one `Aig::simulate` | nodes; output vectors `OB + 2F` |
| recursion | none (a 64 KiB stack imports a 100,000-cell chain: tested) | |
| hash-map iteration | none (`BTreeMap` for names; the `HashMap` inside `bit_blaster::Aig` is only probed, never iterated) | |

Allocation does not depend on name bytes beyond one bounded copy: every port name is
length-checked (`max_name_len`, 256) before it is copied, each port name is copied exactly
once (into its `Port`; lookups binary-search a sorted `Vec<u32>`), and symbols are never
copied (`import` does not read them; `StateSymbols` borrows). So the heap above the input is
at most `2 * max_ports * max_name_len` bytes (0.5 MB) of names, whatever the input holds.

## Worst case at the limits

`cargo run --release -p hnl-aig --example worst_case` runs each scenario in its own
process (a counting global allocator gives the exact peak heap *above the input*; RSS
is the process `VmHWM`, which also holds the generated input, so it is an upper bound
on the importer). The bar is about 2 s and 256 MB.

| scenario | result | time | heap (peak, above input) | RSS (process peak) |
|---|---|---|---|---|
| default_xor3 (100k DFF_RS + 100k XOR3) | 999,996 ANDs | 125 ms | 76.3 MB | 85 MB |
| default_bits (65,536 in + 65,536 out) | 415 ANDs | 2 ms | 4.7 MB | 5 MB |
| default_ports (1,024 + 1,024 ports) | 415 ANDs | 2 ms | 4.9 MB | 6 MB |
| default_symbols: import (100k flops, 256-byte names) | 207,996 ANDs | 24 ms | 18.8 MB | 73 MB |
| default_symbols: StateSymbols view | view built | 19 ms | 1.6 MB | 73 MB |
| **default_symbols_adv: StateSymbols view (200k symbols, 248-byte shared prefix)** | view built | 37 ms | 3.2 MB | 121 MB |
| **default_longnames: import (200k symbols, 1,500-byte names = 300 MB)** | 200,000 ANDs | 23 ms | 19.3 MB | 329 MB |
| default_longnames: StateSymbols view | refused: name too long | 0 ms | 0.0 MB | 329 MB |
| default_portnames (2,048 ports, 256-byte names) | 0 ANDs | 1 ms | 0.7 MB | 4 MB |
| ceiling_chain (1 Mi flops, 4 Mi BUF) | 2,097,152 ANDs | 423 ms | 270.5 MB | 553 MB |
| ceiling_xor3 (4 Mi XOR3, budget 3 Mi ANDs) | refused: AND nodes | 333 ms | 161.6 MB | 418 MB |
| ceiling_bits (1 Mi in + 1 Mi out) | 0 ANDs | 36 ms | 67.1 MB | 56 MB |
| ceiling_symbols: import (1 Mi flops, 256-byte names) | 2,105,148 ANDs | 361 ms | 237.0 MB | 786 MB |
| ceiling_symbols: StateSymbols view | view built | 313 ms | 16.8 MB | 786 MB |
| **ceiling_symbols_adv: StateSymbols view (5,242,880 symbols, 256-byte names, 248-byte shared prefix)** | view built | 991 ms | 83.9 MB | 3160 MB |

(Port names of 50 kB are refused by length before any copy: tested, at most 2 KiB allocated.)

- **The default limits are inside the bar everywhere**: at most 0.13 s and 76 MB of
  heap (the largest AIG the default counts can make). The heap above the input does
  **not** depend on name bytes: the 300 MB-of-names row costs the same 19 MB as the same
  design without symbols (a test asserts equality within 4 KiB).
- **The ceilings are opt-in.** Time stays under 2 s for every row in the table, with one
  exception: a crafted fingerprint-collision symbol table (below) takes about 20 s at the
  ceiling. `ceiling_chain` (the largest value
  without ANDs) takes 270 MB of heap, a little over the 256 MB bar; every other row is
  under it (`ceiling_symbols` was 588 MB before symbols stopped being copied). The adversarial symbol
  row's RSS (3 GB) is the generated input of 1.4 GB of names, not the view (84 MB).
- **Refusals are cheap.** A count above its limit is refused after reading the counts
  only (tested: at most 2 KiB allocated); a structural error found late allocates one
  flag per cell and no AIG (tested).

## Tests

| File | What it checks |
|---|---|
| `tests/cell_conformance.rs` | VER18 4.3: every cell kind, every input row, E1 (HNL simulator) and E2 (this crate) against the spec 3.3 table; the pinned `MUX2` rows; chains of cells |
| `tests/flop_cut.rs` | every flop kind with every `Q`/`R`/`S`/`D` combination against the 3.5 tables; `q_eff` seen downstream in the same cycle; canonical order (the only guard for VER18 3.4); the clock bit of a wide port; deterministic `Debug` |
| `tests/mod3.rs` | the mod-3 counter of VER18 3.8 as a golden test (table, formulas, reset image, `Inv`) |
| `tests/differential.rs` | VER18 4.1: random designs, 64 lanes per `Aig::simulate` call, against `hnl_flat::Machine` and `hardware-vm`'s `HnlSimulator64` |
| `tests/real_designs.rs` | every `ingot4-netlist` block, both engines, 64 lanes; small combinational blocks over *every* input |
| `tests/ingot4_top.rs` | the top level at W = 8 (113 flops, 686 cells) and W = 12 (129, 734): deterministic conversion, byte-identical write and re-read, both engines |
| `tests/determinism.rs` | import twice and from another thread: identical nodes, edges, flops, ports; pinned digests |
| `tests/hostile.rs` | one test per refusal above, every limit, every message; every `StateSymbols` rule (HNLF 1.7), port name lengths, port lookup |
| `tests/hostile_resources.rs` | time and heap at the limits (counting allocator), the symbol view's counted work against its budget (with a quadratic and a whole-name negative control), no recursion, cheap refusals, heap independent of port and symbol name bytes; the ceiling scenarios are `#[ignore]` and run by `BUILD` in release |
| `tests/fuzz.rs` | mutants and garbage: never panics, refuses exactly what the validator refuses (symbols aside), whatever it accepts passes the differential check; symbol mutants against the validator's symbol rules |

The differential test starts from loaded **arbitrary** states (lane 0 all-zero, lane 1
all-one, the rest random), not only reset-reachable ones, and compares outputs during
the cycle and state after every edge. The HNL simulator writes inputs one port at a time
(issue #21060), so for that engine each flop's `R`/`S` cone reads a single input port.

## Symbols and the clock bit

`import` does not read symbols. State is resolved by `StateSymbols::new(&net, &limits)` (or
the one-shot `state_index`), a borrowed view that checks HNLF 1.7 itself (ids in `[Q0, T)` and
strictly increasing, name grammar and length, bit below the port width limit, `(name, bit)`
unique) and refuses a symbol that names a cell. Nothing in it is copied. The view holds one
`(u64 fingerprint, u32 symbol index)` pair per symbol, cells included (16 bytes each, no sort buffer): the
sort key is a fingerprint of the name, so name bytes are scanned once (grammar and hash)
and compared only inside runs of equal fingerprint (the duplicate check); `get` binary
searches the fingerprint, then compares bytes. The adversarial ceiling case (5,242,880
symbols, 256-byte names sharing a 248-byte prefix) takes about 1 s in release (13 s with a
sort on the names themselves). An ignored test pins it under 256 MB of heap and pins its
**work**, counted, not timed (ING01 section 1, item 6): `StateSymbols::new_metered` takes a
`SymbolMeter`, and with a `SymbolCost` the test asserts

| unit | bound | measured at the ceiling |
|---|---|---|
| name bytes read | exactly 2 per name byte (grammar scan, fingerprint) | 2,684,354,560 |
| key comparisons | at least `2 (N - 1)`, at most `(N - 1) + 1.25 N ceil(log2 N)` | 124,857,438 (bound 155,975,679) |
| full-name comparisons | 0 (no fingerprint collides on honest names) | 0 |

The counts are the same on every run and every machine. A view that sorts quadratically
breaks the key bound 64 times over at 4,096 symbols, and one that sorts the names
themselves, or a fingerprint that collides on these names, breaks the full-name bound; a
non-ignored test shows both through the same meter. The seconds are still printed, as
information. (The test used to assert under 2 s, then under 4 times a floor timed on the
same machine. Both failed on loaded shared runners with the code unchanged, issue #22493:
a stopwatch measures the machine.) `StateSymbols::new` passes `()`, whose empty methods
compile to nothing.

**The fingerprint is unkeyed, so collisions can be crafted** (the 2026-12-08 review built a
5,242,880-name multicollision in milliseconds). Correctness does not depend on it: a
fingerprint is never taken as equality, every run of equal fingerprints is sorted and
searched by the full bytes, and lookups and duplicate detection stayed exact under crafted
collisions. Only time degrades. A table whose symbols all share one fingerprint is one run
and gets a full-byte sort: about 0.27 s at the default limits (inside the bar) and about
20 s at the opt-in ceiling. The hash is deliberately not keyed with process randomness,
which would make the crate depend on an entropy source; a multikey string quicksort for
large runs is the known fix if the ceiling ever needs the 2 s bar under attack.

`CutAig::state_edges(&symbols, name, bit)` returns `(s[k], d[k])` for the flop a symbol
names. The view and the cut must come from the same netlist; the flop count is checked and
a mismatch is `NetlistMismatch`.

The clock is not an AIG input, so the clock bit of an input port reads `Edge::FALSE` in
`Port::bits`; `Port::clock_bit` and `CutAig::clock_port()` mark it, and a miter must exclude
it. `Debug` for `CutAig` prints sizes and edge vectors, never the graph's hash table: do not
digest the `Debug` form.

## Spec notes

No divergence from VER18 section 3 or 4. One clarification was added to section 3.1:
unknown cell kinds cannot be written in HNLF, and the importer's cell table is
exhaustive, so a new kind is a compile error rather than a runtime refusal.
