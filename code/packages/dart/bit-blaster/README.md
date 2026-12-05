# coding_adventures_bit_blaster (Dart)

And-inverter graphs, Tseitin encoding, and fixed-width bit-vector
circuits (QF_BV semantics) over the CDCL SAT solver: machine
integers become Boolean formulas, exactly, for certified proofs.
The Dart lane of the Rust `bit-blaster` crate (VER10).

```dart
import 'package:coding_adventures_bit_blaster/bit_blaster.dart';
import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';

// "Subtraction is addition of the two's complement", for all pairs
// of 16-bit integers, proved and certified.
final g = Aig();
final (a, b) = (BitVec.input(g, 16), BitVec.input(g, 16));
final lhs = sub(g, a, b);
final rhs = add(g, a, neg(g, b));
final same = eq(g, lhs, rhs);

// The miter: is there an input where they differ?
final cnf = Cnf.empty(0);
Tseitin().assertTrue(g, same.negate(), CnfSink(cnf));
final s = Solver.fromCnfWithProof(cnf);
assert(s.solve() == SolveResult.Unsat); // no counterexample
```

## API

- [Aig] / [Edge] (`2·node + complement`): `input`, `and` (constant
  folding, `a ∧ a`, `a ∧ ¬a`, structural hashing), `or`, `xor`,
  `xnor`, `implies`, `mux`, `andAll`, `orAll`, 64-way `simulate`,
  single-pattern `eval`, node/input counters, and `clone`.
- [Tseitin]: incremental cone encoding (`lit`, `assertTrue`,
  `nodeVar`, `inputValue`) into a [ClauseSink] — a [SolverSink] or
  a [CnfSink] (the reference implements its trait on those types
  directly; Dart carries the two adapters).
- [BitVec] (LSB-first) and the QF_BV operations: `not`, `and`,
  `or`, `xor`, `add`, `sub`, `neg`, `mul`, constant and barrel
  shifts (`shlConst`/`lshrConst`/`ashrConst`, `shl`/`lshr`/`ashr`),
  all eight comparisons, `ite`, `udiv`/`urem`/`sdiv`/`srem`,
  `extract`/`concat`/`zext`/`sext`.

Constants take [BigInt] (the reference's `u128`). Width mismatches
throw [ArgumentError], bad extracts [RangeError], and empty-vector
misuse [StateError], each with the reference's text. Counts are
64-bit signed (the reference counts in `u64`).

## Validation

- **Unit** (`test/aig_test.dart`, `test/tseitin_test.dart`,
  `test/bv_test.dart`): mirrors all 14 reference unit tests.
- **Integration** (`test/exhaustive_test.dart`,
  `test/faithfulness_test.dart`, `test/miters_test.dart`): mirrors
  all 22 reference integration tests — exhaustive operator checks
  against integer arithmetic, the faithfulness pipeline (value,
  uniqueness, simulation agreement, certified proofs, composite
  terms, miter identities and refutations), and certified miters —
  plus the crate doc example. The reference's `#[ignore]`d
  exhaustive tier is a skipped test with the same note.
- **Edge** (`test/edge_test.dart`): 14 tests — value semantics,
  clone independence, gate-call structure, empty-vector corners,
  extract ranges, width refusals, sink behavior, and the u64
  remainder helper.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — arithmetic, shifts, concat/extract,
  comparisons, Tseitin functionality.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; eval and solve agree with the oracle
  and only documented errors escape. Ad-hoc 20,000-iteration runs
  over two more seeds: zero crashes.
- **Differential**: 1,000 randomized circuit recipes against the
  compiled Rust reference through twin drivers, byte-comparing
  simulated values and structural counters (nodes, ANDs, calls):
  zero mismatches.
- **Coverage**: 100% lines and all callable functions.
