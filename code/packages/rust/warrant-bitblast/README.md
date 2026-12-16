# warrant-bitblast

Bit-blasts a Warrant `profile hardware` model (`Bits<N>`, `Bool`) into an and-inverter
graph, and checks the circuit against the Warrant evaluator. VER04w slice 5
(`code/specs/VER04w-warrant-bits.md`, GitHub issue #20810).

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
- `lower`: walks a checked model body once, inlining calls, against any `Backend`.
- `blast_model`: the one-call entry point; one input port per parameter, one output port
  named `result`.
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

## Evidence words

The differential reports `exhaustive` (at most 16 total input bits, every assignment,
the count asserted to be `2^k`) or `sampled` (corner cases plus seeded random). It never
says "proved": a passing run is agreement on the inputs tried.

## Tests

`tests/differential.rs` (a TF01 `harness = false` run, also under the negative control
`--sabotage always-pass`), `tests/hostile.rs`, and unit tests. Thirteen circuit mutants
and twelve source mutants must each be killed.
