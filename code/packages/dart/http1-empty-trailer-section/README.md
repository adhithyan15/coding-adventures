# coding_adventures_http1_empty_trailer_section (Dart)

Strict decoding of an empty HTTP/1 trailer section: only the
exact empty terminator is accepted; every trailer field is
rejected. The Dart lane of the Rust
`http1-empty-trailer-section` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_http1_empty_trailer_section/http1_empty_trailer_section.dart';

final section = decodeHttp1EmptyTrailerSection(
    Uint8List.fromList('\r\nnext'.codeUnits));
print(section.encodedSection); // [13, 10]
print(section.remainder); // [110, 101, 120, 116]
```

## API

- [decodeHttp1EmptyTrailerSection] — decode one exact CRLF
  representing an empty trailer section (incomplete input,
  non-CRLF endings, and trailer fields rejected).
- [Http1EmptyTrailerSection] — one validated value with the
  [encodedSection] and [remainder] views (both borrow the
  input, like the reference).
- [Http1EmptyTrailerSectionError] ([IncompleteSection],
  [InvalidLineEnding], [TrailerFieldsUnsupported]) — thrown on
  failure, mirroring the reference's `Result`.

Porting notes: the two-byte decision table is transcribed
exactly (empty/lone-CR incomplete, lone-LF or CR-plus-other an
invalid ending, any other first byte a trailer field without
waiting). Error renderings are byte-exact with the reference's
`Display`, and the value rendering mirrors its redacted
`Debug`.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 4 reference
  tests — exact decoding with a borrowed remainder,
  incomplete/invalid endings, trailer-field rejection, and
  stable non-echoing errors.
- **Edge** (`test/edge_test.dart`): 5 tests — exact message
  text, error value semantics, rendering with borrow pinning,
  first/second byte tables, and non-consumption of a following
  terminator.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — the two-byte decision model,
  determinism, split exactness, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame sections and
  the model asserts
  only-[Http1EmptyTrailerSectionError] totality, determinism,
  and exact splits.
- **Differential**: the exhaustive two-byte-prefix sweep
  (65,793 cases) plus 2 × 1,000 generated sections (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes, splits, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
