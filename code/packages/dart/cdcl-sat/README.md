# coding_adventures_cdcl_sat (Dart)

A conflict-driven clause-learning (CDCL) SAT solver: two watched
literals, first-UIP learning, backjumping, VSIDS, Luby restarts,
assumptions with failed cores, and DRAT proofs for the trusted
kernel. The Dart lane of the Rust `cdcl-sat` crate (VER09).

```dart
import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';

// (x1 ∨ x2) ∧ (¬x1 ∨ x2) ∧ (¬x2 ∨ x3)
final cnf = parseDimacs('p cnf 3 3\n1 2 0\n-1 2 0\n-2 3 0\n');
final solver = Solver.fromCnf(cnf);
assert(solver.solve() == SolveResult.Sat);
assert(cnf.isSatisfiedBy(solver.model()));
```

## API

- `Solver()` — empty solver; `newVar`, `reserveVars`, `addClause`
  (level-0 simplification; `false` once UNSAT), `numVars`,
  `numClauses`, `numLearnts`.
- `solve()` / `solveWithAssumptions(assumptions)` — [SolveResult]
  (`Sat`, `Unsat`, `Unknown` on budget exhaustion). Learned clauses
  persist across calls.
- `model()` / `modelValue(v)` — the SAT model;
  `failedAssumptions()` — the sorted UNSAT core;
  `fixedLiterals()` — level-0 facts; `stats()` — a [Stats]
  snapshot; `isOk()`.
- `setConflictBudget` / `setWorkBudget` — honest `Unknown` limits;
  the solver stays usable afterwards.
- `enableProof` / `proof()` / `takeProof` — in-memory DRAT logging
  for `drat-check` (must start before the first clause).
- `parseDimacs` / `parseDimacsWithLimit` / `writeDimacs`, [Cnf]
  (`empty`, `addClause`, `isSatisfiedBy`) — the strict DIMACS
  reader/writer; errors are [DimacsError] with verbatim texts.
- [Var], [Lit] (packed `2·var + sign`, `Comparable`), [LBool],
  [luby], [DratProof]/[ProofStep], [VarHeap].

Three adaptations are forced by the language, and documented at
each site: `Lit.variable` (not `var`, a reserved word),
`Cnf.empty` (the reference's `Cnf::new`), and `BigInt` for the two
u64-wide header counts in errors. Five solver fields/methods
(`maxLearnts`, `numOriginal`, `varInc`, `claInc`, `level`,
`computeLbd`) plus `VarHeap` and the rescale constants are public
so the reference's own white-box tests port directly; the reference
keeps them private. `assert!` panics surface as [RangeError] with
the reference's exact text; counts are 64-bit signed (the
reference counts in `u64`); the learned-clause sort is stabilized
explicitly (Dart's sort is not stable), which the statistics
fingerprint verifies.

## Validation

- **Unit** (`test/lit_test.dart`, `test/luby_test.dart`,
  `test/proof_test.dart`, `test/heap_test.dart`,
  `test/dimacs_test.dart`, `test/solver_test.dart`): mirrors all 41
  reference unit tests plus the 3 doc examples.
- **Integration** (`test/differential_test.dart`,
  `test/drat_test.dart`, `test/audit_test.dart`): mirrors all 41
  reference integration tests — brute-force differentials,
  kernel-certified proofs with a damaged-proof negative corpus, the
  exhaustive small domains (4,495 + 27,405 + 6,545 formulas,
  254,475 assumption solves), budget honesty, determinism, hard
  families, and the search-statistics fingerprint, which matches
  exactly.
- **Edge** (`test/edge_test.dart`): 15 tests — encoding boundaries,
  the no-phantom-line rule, u64-wide counts, formula corners, error
  values, snapshot/read-only semantics, budget corners, proof
  continuation, and heap corners.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — DIMACS round-trips, solve vs brute
  force, core soundness, determinism, heap order.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; only [DimacsError] escapes and every
  verdict is deterministic. Ad-hoc 20,000-iteration runs over two
  more seeds: zero crashes.
- **Differential**: 1,200 randomized formulas against the compiled
  Rust reference through twin drivers, byte-comparing verdict,
  model, all 8 stats, and the full proof text: zero mismatches.
- **Coverage**: 100% lines and all callable functions (the
  lone misses are the synthetic `LBool`/`SolveResult` enum
  constructors, which cannot be invoked).
