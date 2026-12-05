# coding_adventures_constraint_engine (Dart)

Pluggable solver tactics for the Constraint-VM: the engine entry
point with SAT (CDCL), LIA (interval propagation plus Cooper-style
elimination) and certified QF_BV (bit-blasting with DRAT proofs)
tactics. The Dart lane of the Rust `constraint-engine` crate.

```dart
import 'package:coding_adventures_constraint_core/constraint_core.dart'
    as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart';

final engine = Engine()
  ..declareVar('x', const core.SortInt())
  ..assertPred(
      core.PGt(core.PVar('x'), core.PInt(BigInt.zero)));
final result = engine.checkSat();
print(result); // Sat — x maps to a positive integer
assert(result is Sat);
```

## API

- [Engine] — `declareVar`/`setLogic`/`assertPred`,
  `resetAssertions`/`resetAll`, `snapshot` (for `PushScope`),
  and [Engine.checkSat], which dispatches on the active logic:
  `QF_LIA` to the LIA tactic, `QF_BV` to the certified
  bit-blasting tactic, and boolean problems to the SAT tactic.
- [SolverResult] (sealed: `Sat` with a [Model], `Unsat`,
  `Unknown` with a verbatim reason) with `isSat`/`isUnsat`/
  `isUnknown` predicates and `model()` extraction.
- [Model]/[Value] (`ValueBool`, `ValueInt`, `ValueReal`,
  `ValueBitVec`) with `insert`/`get`, `length`/`isEmpty`,
  and equality.
- [SatTactic] — CDCL over the in-lane `cdcl-sat` lane:
  `solveClauses`/`collectClauses`, `Literal`/`ClauseAnswer`,
  `nnfSizeBound`.
- [LiaTactic] — `propagateIntervals`, `linearize`,
  `atomsLeZero`, exact `floorDiv`/`ceilDiv`, `mentionsVar`,
  `evalAsConst`.
- [BvTactic] — certified lowering to SAT: `Term`/`Lowering`,
  `literal`/`indexedLiteral`, width/`*Estimate` size bounds.

`Unknown` reasons embed reference `Debug` output verbatim, so
diagnostics print exactly like the Rust side. Counts are
int64-signed with documented ceilings; u64/i128 payloads use
[BigInt] where messages must print exactly.

## Validation

- **Unit** (`test/engine_test.dart`, `test/sat_test.dart`,
  `test/lia_test.dart`, `test/lia_soundness_test.dart`,
  `test/lia_unknown_test.dart`, `test/bv_test.dart`,
  `test/bv_faithfulness_test.dart`): mirrors all 107
  reference tests, including the ignored-tier overflow
  case, which stays skipped exactly like the reference
  `#[ignore]`.
- **Edge** (`test/edge_test.dart`): 55 tests — engine
  dispatch corners, exact `Unknown` texts, debug-string
  escaping and every shape, i128 clamp windows, linearize
  refusals, propagation budgets, CNF blowup, NNF
  saturation, and both bit-blasting caps.
- **Property** (`test/prop_test.dart`): 5 seeded properties
  over the in-lane `pbt` package — engine determinism, SAT
  and boxed-LIA agreement with the brute-force oracles,
  SAT model verification, and BV identities through the
  engine.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign
  over the in-lane `fuzz` package; a verdict (never an
  exception) always comes back, SAT models satisfy every
  assertion, and verdicts are deterministic.
- **Differential**: 7,600 hostile constraint programs
  against the compiled Rust reference through twin drivers,
  byte-comparing verdict, model, and proof text: zero
  mismatches.
- **Coverage**: 100% lines and all callable functions.
