# coding_adventures_iir_coverage_json (Dart)

JSON exporter for `LineCoverageReport`: [toJson] renders a report
as a compact v1-schema JSON document with RFC 8259 string
escaping. The Dart lane of the Rust `iir-coverage-json` crate.

```dart
import 'package:coding_adventures_iir_coverage_json/iir_coverage_json.dart';

print(toJson(report));
// {"schema_version":1,"files":[{"path":"demo.twig",...}]}
```

## API

- [schemaVersion] — the emitted schema version (`1`).
- [toJson] — dependency-free, hand-rolled writer: files sorted
  by path, lines sorted ascending, `lines_found`/`lines_hit`
  counts, exact `iir_hit_count` values, compact (no
  whitespace), injection-proof path escaping.

## Validation

- **Unit** (`test/json_test.dart`): mirrors all 10 reference
  tests.
- **Edge** (`test/edge_test.dart`): 4 tests — the full C0
  escape sweep, DEL passthrough, empty paths, and an exact
  multi-line document.
- **Property** (`test/prop_test.dart`): 5 seeded properties over
  the in-lane `pbt` package — determinism, schema validity
  via a real JSON parse, compactness, path round-trips, and
  report agreement.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes decode into
  reports and the model asserts determinism, schema,
  compactness, round-trips, and zero control-byte leaks.
- **Differential**: 2 × 1,000 generated reports (two seeds)
  against the compiled Rust reference through twin drivers,
  byte-comparing the JSON: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions (two documented ignore regions over arms that
  are unreachable until multi-file support lands).
