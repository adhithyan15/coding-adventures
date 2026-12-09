# coding_adventures_http1_fixed_request_body (Dart)

Bounded allocation-free HTTP/1 fixed request-body length
binding: retain one body under an explicit ceiling, bind it to
one exact Content-Length field, and encode its length as
canonical shortest decimal. The Dart lane of the Rust
`http1-fixed-request-body` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_http1_fixed_request_body/http1_fixed_request_body.dart';
import 'package:coding_adventures_http1_request_header_field/http1_request_header_field.dart'
    as header_field;

final evidence = validateHttp1FixedRequestBody(
    Uint8List.fromList('secret'.codeUnits),
    Http1FixedRequestBodyLimits(4096));
final field = header_field.validateHttp1RequestHeaderField(
    Uint8List.fromList('Content-Length'.codeUnits),
    Uint8List.fromList('6'.codeUnits),
    header_field.Http1RequestHeaderFieldLimits(64, 64, 132));
final bound = bindHttp1FixedRequestContentLengthField(evidence, field);
print(bound.body.contentLength); // 6
```

## API

- [validateHttp1FixedRequestBody] — bind one borrowed body to
  its exact byte length under caller limits.
- [bindHttp1FixedRequestContentLengthField] — bind one exact
  body to one exact validated field (ASCII case-insensitive
  name; canonical shortest-decimal value required).
- [encodeHttp1FixedRequestContentLength] — encode the exact
  length as canonical shortest decimal into caller storage,
  returning a view of the exact prefix; short outputs fail
  with [OutputTooSmall] and stay unchanged.
- [Http1FixedRequestBody] — the retained evidence with [body],
  [contentLength], and [contentLengthValueLength].
- [Http1FixedRequestContentLengthField] — the binding with
  [body] and [field].
- [Http1FixedRequestBodyLimits] — the caller-owned ceiling;
  zero admits only the empty body, negatives (unrepresentable
  as the reference `usize`) throw [ArgumentError].
- [Http1FixedRequestBodyError] ([InvalidLimits], [BodyTooLong],
  [OutputTooSmall]) and
  [Http1FixedRequestContentLengthFieldError] ([NotContentLength],
  [ContentLengthMismatch]) — thrown on failure, mirroring the
  reference's `Result`s.

Porting notes: the canonical-decimal comparison is exact
(equal lengths plus byte equality over the shortest form).
Error renderings are byte-exact with the reference's
`Display`s, and value renderings mirror its redacted `Debug`
forms. This lane depends on the `http1-request-header-field`
lane (promote that lane first).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 12 reference
  tests — exact binding, mixed-case names with canonical zero,
  name rejection, mismatch rejection, redacted binding debug,
  exact encoding, zero encoding, every decimal width, zero and
  maximum limits, over-limit rejection, unchanged short
  outputs, and redacted body debug.
- **Edge** (`test/edge_test.dart`): 7 tests — exact message
  text, limits/error value semantics, exact value renderings,
  six-digit widths, same-length name mismatches, negative
  limits, and encode exact-fit with view borrows.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — length round-trips,
  determinism, the binding model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame bodies and
  values and the model asserts only-lane-error totality
  (dep-lane failures surface unwrapped), determinism, and
  exact encoding.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the Rust reference through twin drivers exercising
  validation, dep-lane field parsing, binding, and encoding
  together, comparing outcomes, bytes, buffer states, and
  renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
