# coding_adventures_http1_request_header_field (Dart)

Bounded allocation-free HTTP/1 request-header field encoding:
validate one token field name and narrow ASCII field value,
then write one exact field line into caller-owned storage. The
Dart lane of the Rust `http1-request-header-field` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_http1_request_header_field/http1_request_header_field.dart';

final field = validateHttp1RequestHeaderField(
    Uint8List.fromList('Host'.codeUnits),
    Uint8List.fromList('provider.example'.codeUnits),
    Http1RequestHeaderFieldLimits(64, 512, 580));
final output = Uint8List(field.encodedLength);
print(encodeHttp1RequestHeaderField(field, output));
// [72, 111, 115, 116, 58, 32, ..., 13, 10]
```

## API

- [validateHttp1RequestHeaderField] — validate one borrowed
  name and value (empty/oversized/non-token names, oversized/
  invalid/outer-whitespace values, and over-limit complete
  lines rejected, in that order).
- [encodeHttp1RequestHeaderField] — write `name: value\r\n`
  into caller storage, returning a view of the exact prefix;
  short outputs fail with [OutputTooSmall] and stay unchanged.
- [Http1RequestHeaderField] — one validated value with the
  borrowed [name]/[value] views and [encodedLength].
- [Http1RequestHeaderFieldLimits] — caller-owned name, value,
  and line ceilings; out-of-range ceilings throw
  [InvalidLimits], and a negative value ceiling
  (unrepresentable as the reference `usize`) throws
  [ArgumentError].
- [Http1RequestHeaderFieldError] ([InvalidLimits], [EmptyName],
  [NameTooLong], [InvalidName], [ValueTooLong], [InvalidValue],
  [ValueHasOuterWhitespace], [LineTooLong], [OutputTooSmall])
  — thrown on failure, mirroring the reference's `Result`.

Porting notes: the reference's length `checked_add` chain
cannot overflow (both operands already passed ceilings far
below any overflow), so only the caller line-limit comparison
remains, with a proof comment. Error renderings are byte-exact
with the reference's `Display`, and value/limit renderings
mirror its `Debug` forms.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 7 reference
  tests — exact validation and encoding, token names with
  empty/spaced values, limit construction, name rejections,
  value rejections, line/output bounds, and redacted
  renderings.
- **Edge** (`test/edge_test.dart`): 7 tests — exact message
  text, limits/error value semantics, the token and value byte
  tables, limit edges, exact line boundaries, and encode
  exact-fit with view borrows.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — encode round-trips,
  determinism, the byte-class model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame names and
  values and the model asserts
  only-[Http1RequestHeaderFieldError] totality, determinism,
  and exact encoding with clean short-output failures.
- **Differential**: 2 × 1,000 generated fields (two seeds)
  under three limit sets against the Rust reference through
  twin drivers, comparing outcomes, encoded bytes,
  output-buffer states, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
