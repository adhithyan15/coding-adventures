# coding_adventures_iir_coverage_lcov (Dart)

lcov-format exporter for `LineCoverageReport`: [toLcov] renders a
report in lcov info-file format for the downstream coverage
ecosystem. The Dart lane of the Rust `iir-coverage-lcov` crate.

```dart
import 'package:coding_adventures_iir_coverage_lcov/iir_coverage_lcov.dart';

print(toLcov(report));
// TN:
// SF:demo.twig
// DA:1,1
// ...
```

## API

- [toLcov] — one record per file (`TN:`, `SF:`, `DA:`, `LF:`,
  `LH:`, `end_of_record`), trailing newline for safe
  concatenation, injection-proof path sanitisation (`\r`/`\n`
  and `end_of_record` substrings neutralised).

## Validation

- **Unit** (`test/lcov_test.dart`): mirrors all 11 reference
  tests.
- **Edge** (`test/edge_test.dart`): 6 tests — adjacent and
  pre-suffixed tokens, CRLF pairs, tab passthrough, empty
  paths, and an exact multi-line document.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — determinism, record shape,
  injection-proofing, count agreement, and DA agreement.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes decode into
  reports and the model asserts determinism, shape,
  injection-proofing, and agreement.
- **Differential**: 2 × 1,000 generated reports (two seeds)
  against the compiled Rust reference through twin drivers,
  byte-comparing the lcov: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions (one documented ignore region over the zero-hit
  count arm, unreachable until reports list unhit lines).
