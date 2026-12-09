# coding_adventures_http1_request_line (Dart)

Bounded allocation-free HTTP/1 request-line validation and
encoding: validate one method and origin-form target, then
write one exact request line into caller-owned storage. The
Dart lane of the Rust `http1-request-line` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_http1_request_line/http1_request_line.dart';

final line = validateHttp1RequestLine(
    Uint8List.fromList('GET'.codeUnits),
    Uint8List.fromList('/token'.codeUnits),
    Http1RequestVersion.http11,
    Http1RequestLineLimits(16, 256, 300));
final output = Uint8List(line.encodedLength);
print(encodeHttp1RequestLine(line, output));
// [71, 69, 84, 32, 47, ..., 13, 10]
```

## API

- [validateHttp1RequestLine] — validate one borrowed method,
  origin-form target, and version (empty/oversized/non-token
  methods, empty/oversized/non-origin/invalid targets, and
  over-limit complete lines rejected, in that order).
- [encodeHttp1RequestLine] — write `method target version
  CRLF` into caller storage, returning a view of the exact
  prefix; short outputs fail with [OutputTooSmall] and stay
  unchanged.
- [Http1RequestLine] — one validated value with the borrowed
  [method]/[target] views, [version], and [encodedLength].
- [Http1RequestVersion] — [http10] / [http11].
- [Http1RequestLineLimits] — caller-owned method, target, and
  line ceilings; out-of-range ceilings throw [InvalidLimits].
- [Http1RequestLineError] ([InvalidLimits], [EmptyMethod],
  [MethodTooLong], [InvalidMethod], [EmptyTarget],
  [TargetTooLong], [TargetNotOriginForm], [InvalidTarget],
  [LineTooLong], [OutputTooSmall]) — thrown on failure,
  mirroring the reference's `Result`.

Porting notes: the target grammar (pchar set, single-`?`
query flip, `%XX` escapes) is transcribed exactly, including
check order. The reference's length `checked_add` chain cannot
overflow (both operands already passed ceilings far below any
overflow), so only the caller line-limit comparison remains,
with a proof comment. Error renderings are byte-exact with the
reference's `Display`, and value/limit renderings mirror its
`Debug` forms.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 8 reference
  tests — exact validation and encoding, token methods with
  HTTP/1.0, the full origin-form grammar, limit construction,
  method rejections, target rejections, line/output bounds,
  and redacted renderings.
- **Edge** (`test/edge_test.dart`): 8 tests — exact message
  text, limits/error value semantics, both version
  renderings, the method token table, percent/query edges,
  limit edges, exact line boundaries, and encode exact-fit
  with view borrows.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — line round-trips, determinism,
  the validation model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame methods and
  targets and the model asserts
  only-[Http1RequestLineError] totality, determinism, and
  exact encoding with clean short-output failures.
- **Differential**: 2 × 1,000 generated lines (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes, encoded bytes, output-buffer states, and
  renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
