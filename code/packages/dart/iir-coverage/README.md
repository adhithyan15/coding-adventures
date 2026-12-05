# coding_adventures_iir_coverage (Dart)

IIR-level coverage projection: [buildReport] takes an IIR module
(each function carrying a `sourceMap` lockstep with
`instructions`) plus an [ExecutionTrace] (per-function set of
reached instruction indices) and returns a [LineCoverageReport]
answering "which source lines ran?". The Dart lane of the Rust
`iir-coverage` crate.

```dart
import 'package:coding_adventures_iir_coverage/iir_coverage.dart';
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;

final report = buildReport(module, {
  'main': {0, 1, 2}
}, 'demo.twig');
print(report.linesForFile('demo.twig')); // e.g. [1, 2, 3]
```

## API

- [CoveredLine] — one reached source line: `file`, 1-based
  `line`, and `iirHitCount` (distinct IIR instructions, never a
  frequency), with value equality.
- [LineCoverageReport] — sorted covered lines with
  `linesForFile`, `totalLinesCovered`, `files`,
  `totalIirHits`, value equality, and an `empty` factory.
- [ExecutionTrace] — `Map<String, Set<int>>`: function name to
  reached instruction indices.
- [CoverageError] — sealed lane errors ([UnknownFunction],
  [IpOutOfBounds], [SourceMapDriftedFromInstructions]) with
  exact display texts, thrown by [buildReport].
- [buildReport] — the projection: drops synthetic positions,
  de-duplicates by (function, IP), sorts by line, saturates
  hit counts at 2³²−1.

When several trace entries are invalid, the reported error
follows the trace's iteration order (insertion order for map
literals); the reference iterates a `HashMap`, so its choice
there is nondeterministic. Negative IPs (unrepresentable in
the reference's `usize`) fail closed with [IpOutOfBounds].

## Validation

- **Unit** (`test/coverage_test.dart`): mirrors all 16 reference
  tests.
- **Edge** (`test/edge_test.dart`): 9 tests — fail-closed
  negative IPs, empty IP sets, multi-error precedence,
  duplicate function names, unmodifiable views, the empty
  factory, and equality/hash/display laws.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — determinism, report shape laws,
  model-based projection agreement, empty-input laws, and
  error precision.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes decode into
  modules and traces and the model asserts determinism,
  report laws, and exact error types.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the compiled Rust reference through twin drivers,
  comparing reports and error displays: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
