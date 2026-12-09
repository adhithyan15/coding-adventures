# coding_adventures_tls13_cookie (Dart)

Bounded TLS 1.3 cookie framing and retry echo evidence:
validate the exact opaque vector shape, encode into
caller-owned storage, and bind retry echoes byte-for-byte. The
Dart lane of the Rust `tls13-cookie` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_tls13_cookie/tls13_cookie.dart';

final limits = CookieLimits(64);
final retry =
    decodeCookie(Uint8List.fromList([0x00, 0x03, 1, 2, 3]), limits);
final client =
    decodeCookie(Uint8List.fromList([0x00, 0x03, 1, 2, 3]), limits);
final echoed = bindCookieEcho(retry, client);
print(echoed); // EchoedCookie
```

## API

- [decodeCookie] — decode one complete extension-data value
  (truncated lengths, empty/over-limit payloads, and length
  mismatches rejected; the limit is checked before payload
  availability).
- [encodeCookie] — encode one opaque cookie into caller
  storage, returning the exact value (all checks finish before
  the first output byte changes; trailing capacity untouched).
- [Tls13Cookie] — one validated value with the borrowed
  [extensionData]/[cookie] views, [length], and [isEmpty].
- [bindCookieEcho] — bind a retry cookie to its exact echo,
  retaining both parses as [EchoedCookie].
- [CookieLimits] — the validated nonzero wire-representable
  ceiling.
- [CookieError] ([InvalidMaximumCookieLength],
  [TruncatedLength], [EmptyCookie], [CookieTooLong],
  [LengthMismatch], [OutputTooSmall], [EchoMismatch]) — thrown
  on failure, mirroring the reference's `Result`.

Porting notes: error renderings are byte-exact with the
reference's `Display`, and value renderings (`Tls13Cookie`,
`EchoedCookie`) mirror its bare redacted `Debug` forms —
neither bytes nor lengths escape anywhere.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 9 reference
  tests — exact decoding, atomic encoding, limit validation,
  malformed/over-policy decoding, output-preserving encoding
  failures, echo binding and rejection, the wire-format
  maximum, and redacted diagnostics.
- **Edge** (`test/edge_test.dart`): 6 tests — exact message
  text, limits/cookie/error value semantics, limit edges,
  limit-before-availability ordering, echo identity, and view
  borrows.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — encode round-trips,
  determinism, the decode model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame extension
  data and the model asserts only-[CookieError] totality,
  determinism, exact re-encoding, and sound echo binding.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the Rust reference through twin drivers exercising
  decode, encode, and bind together, comparing outcomes,
  bytes, buffer states, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
