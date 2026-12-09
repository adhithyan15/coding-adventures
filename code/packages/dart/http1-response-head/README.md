# coding_adventures_http1_response_head (Dart)

Bounded allocation-free HTTP/1 response-head decoding: strict
status line and header syntax with the exact encoded head and
unconsumed body tail. The Dart lane of the Rust
`http1-response-head` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_http1_response_head/http1_response_head.dart';

final head = decodeHttp1ResponseHead(
    Uint8List.fromList('HTTP/1.1 200 OK\r\nContent-Type: text\r\n\r\nbody'.codeUnits),
    Http1ResponseHeadLimits(1024, 256, 8));
print(head.statusCode); // 200
print(head.headers.length); // 1
print(head.bodyTail); // [98, 111, 100, 121]
```

## API

- [decodeHttp1ResponseHead] — decode one response head,
  retaining the unconsumed body bytes (incomplete/oversized/
  non-CRLF input, bad status lines, and malformed or excess
  headers rejected, in reference order).
- [Http1ResponseHead] — one decoded value with [version],
  [statusCode], [reasonPhrase], [headers] in wire order,
  [encodedHead], and [bodyTail].
- [Http1ResponseHeader] — one field with [name]/[value] views
  (values trimmed of outer whitespace) and
  [nameEqIgnoreAsciiCase].
- [Http1ResponseVersion] ([http10]/[http11]).
- [Http1ResponseHeadLimits] — caller-owned head, line, and
  header-count ceilings; out-of-range ceilings throw
  [InvalidLimits], and a negative header ceiling
  (unrepresentable as the reference `usize`) throws
  [ArgumentError].
- [Http1ResponseHeadError] ([InvalidLimits],
  [IncompleteHead], [HeadTooLong], [InvalidLineEnding],
  [LineTooLong], [InvalidVersion], [InvalidStatusLine],
  [InvalidStatusCode], [InvalidReasonPhrase], [TooManyHeaders],
  [ObsoleteLineFolding], [MissingHeaderColon],
  [EmptyHeaderName], [InvalidHeaderName], [InvalidHeaderValue])
  — thrown on failure, mirroring the reference's `Result`.

Porting notes: the line scanner transcribes every
head/line-limit interaction exactly, including the
terminator's own bound checks and the CRLF-at-end
head-vs-incomplete split. Error renderings are byte-exact with
the reference's `Display`, and value renderings mirror its
redacted `Debug` forms.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 9 reference
  tests — exact decoding, HTTP/1.0 with obs-text, limit
  construction, line failures, status-line failures, header
  failures, exact limits with empty values, shape failures,
  and message coverage.
- **Edge** (`test/edge_test.dart`): 7 tests — exact message
  text, limits/header/error value semantics, the header-name
  token table, value byte edges, name-matching edges, limit
  edges, and count/order edges.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — head round-trips, determinism,
  the decode model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame heads and
  the model asserts only-[Http1ResponseHeadError] totality,
  determinism, and consistent values.
- **Differential**: 2 × 1,000 generated heads (two seeds, plus
  header-count cases) against the Rust reference through twin
  drivers, comparing outcomes, versions, statuses, headers,
  splits, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
