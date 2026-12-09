# coding_adventures_http1_response_body_framing (Dart)

Strict allocation-free HTTP/1 response body-framing policy:
classify one response into a bounded body-consumption plan,
rejecting transfer coding, ambiguity, and noncanonical lengths.
The Dart lane of the Rust `http1-response-body-framing` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_http1_response_body_framing/http1_response_body_framing.dart';

final plan = classifyHttp1ResponseBody(
    Http1ResponseRequestSemantics.normal,
    200,
    [
      Http1ResponseFramingHeader(
          Uint8List.fromList('Content-Length'.codeUnits),
          Uint8List.fromList('16'.codeUnits)),
    ],
    Http1ResponseBodyFramingPolicy(64, CloseDelimitedPolicy.reject));
print(plan); // ContentLength(16)
```

## API

- [classifyHttp1ResponseBody] — classify one response into
  [NoBody], [ContentLength], or [UntilClose] (bad statuses,
  bad header syntax, transfer coding, duplicate/ambiguous
  lengths, forbidden lengths, and unsupported tunnels
  rejected, in reference order).
- [Http1ResponseFramingHeader] — one borrowed name/value field
  with redacted rendering.
- [Http1ResponseRequestSemantics] — the trusted request
  semantics ([normal], [head], [connect]).
- [Http1ResponseBodyFramingPolicy] — caller-owned body limit
  and [CloseDelimitedPolicy]; negative limits
  (unrepresentable as the reference `usize`) throw
  [ArgumentError].
- [Http1ResponseBodyFramingError] ([InvalidStatusCode],
  [InvalidHeaderName], [InvalidHeaderValue],
  [TransferEncodingForbidden], [DuplicateContentLength],
  [InvalidContentLength], [NonCanonicalContentLength],
  [ContentLengthTooLarge], [ContentLengthForbidden],
  [CloseDelimitedForbidden], [SuccessfulConnectUnsupported]) —
  thrown on failure, mirroring the reference's `Result`.

Porting notes: the status range check is total over all Dart
`int`s (anything outside 100..599 is [InvalidStatusCode]).
Length parsing folds left-to-right over exact integers with a
per-digit 2^64 check, so invalid-digit, noncanonical, and
overflow precedence matches the reference's checked arithmetic
exactly. Error renderings are byte-exact with the reference's
`Display`, and value renderings mirror its `Debug` forms.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 8 reference
  tests — canonical lengths, explicit close-delimited policy,
  transfer-coding/ambiguity rejection, length rejections,
  bodyless semantics, CONNECT handling, status/syntax
  validation, and redacted diagnostics.
- **Edge** (`test/edge_test.dart`): 7 tests — exact message
  text, policy/header/result/error value semantics, the token
  table with same-length mismatches, tab/obs-text acceptance,
  total status range, check ordering, and uint64/int64
  boundaries.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — length round-trips,
  determinism, the classification model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame statuses,
  headers, and policies and the model asserts
  only-[Http1ResponseBodyFramingError] totality, determinism,
  and in-bounds plans.
- **Differential**: 2 × 1,000 generated classifications (two
  seeds) against the Rust reference through twin drivers,
  comparing outcomes, plans, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
