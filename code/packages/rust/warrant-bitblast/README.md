# warrant-bitblast

Bit-blasts a Warrant `profile hardware` or `profile machine` model (`Bits<N>`, `Bool`,
and records and tuples of them) into an and-inverter graph, and checks the circuit
against the Warrant evaluator. VER04w slice 5 (`code/specs/VER04w-warrant-bits.md`,
GitHub issue #20810) and VER04y slice 5 (`code/specs/VER04y-warrant-machine-refines.md`
section 3.6, issue #21620).

```text
  .warrant text --parse/check--> model --lower--> Backend --AigBackend--> bit_blaster::Aig
                                   |                                          |
                                   +---- Evaluator (warrant-grammar) <--differential--+
```

## What is in it

- `Backend`: twelve primitives (`constant not and or xor add sub eq ult mux slice
  concat`) plus `width`; every other operator (`ne ule ugt uge implies extract zext sext
  shl_const shr_const sar_const bit`) is a provided method built from them, with explicit
  edge behaviour. It is shaped like `hw-proof`'s `BvDomain` and does not depend on it.
- `AigBackend`: the implementation over `bit-blaster`, overriding the derived operators
  with cheaper circuits.
- `lower` / `lower_flat`: walk a checked model body once, inlining calls, against any
  `Backend`. `lower_flat` takes one value per input leaf and returns one per result leaf;
  `lower` is the form for a single-leaf result.
- `blast_model`: the one-call entry point; one input port per input leaf and one output
  port per result leaf.
- `W0812` (not blastable) and `W0813` (a budget: AND gates, input bits, lowering nodes,
  lowering depth), as `BlastError`. Every identifier a diagnostic carries is echoed
  bounded (160 characters) and sanitised (non-printable-ASCII becomes `?`).
- `Blasted` keeps its fields private: read them with `aig()`, `inputs()` and `outputs()`.
  `evaluate` returns `None` (never panics) on a wrong argument count, a value that does
  not fit its port, or ports that do not describe the graph.

```rust
use warrant_bitblast::BlastLimits;
// blast_model(&file, &checked, "inc", BlastLimits::default())?.evaluate(&[9]) == Some(vec![10])
```

## Records and tuples

A flat-able value (depth at most 4, at most 1024 leaf bits) is one port per leaf,
declaration order, depth first, the first field in the lowest bits:

```text
  record St(pc: Bits<12>, acc: Bits<4>, cy: Bool)

  parameter `s: St`      s.pc (12 bits, offset 0)  s.acc (4, 12)  s.cy (1, 16)
  aggregate result       result.pc  result.acc  result.cy
  scalar parameter `k`   k
  scalar result          result
```

Construction, projection (`s.acc`, `t.0`) and `set<f>(r, e)` are wiring and build no
gate; `==`, `!=` and `if` work leaf by leaf. `match` on an aggregate, and any type that
is not flat-able, is `W0812`.

`BlastLimits::max_input_bits` is `None` by default, meaning the profile's default: 64
(ceiling 160) for `hardware`, 256 (ceiling 512) for `machine`.

## Evidence words

The differential reports `exhaustive` (at most 16 total input bits, every assignment,
the count asserted to be `2^k`) or `sampled` (corner cases plus seeded random). It never
says "proved": a passing run is agreement on the inputs tried.

## Tests

`tests/differential.rs` (a TF01 `harness = false` run, also under the negative control
`--sabotage always-pass`), `tests/hostile.rs`, `tests/aggregates.rs` (the pinned flatten
layout, refusals and budgets), and unit tests. Thirteen circuit mutants
and twelve source mutants must each be killed.
