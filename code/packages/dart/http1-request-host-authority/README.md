# coding_adventures_http1_request_host_authority (Dart)

Bounded allocation-free HTTP/1 request Host authority encoding:
validate one ASCII DNS name and optional port, then write one
exact lowercase authority into caller-owned storage. The Dart
lane of the Rust `http1-request-host-authority` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_http1_request_host_authority/http1_request_host_authority.dart';

final authority = validateHttp1RequestHostAuthority(
    Uint8List.fromList('OAuth.Example'.codeUnits),
    443,
    Http1RequestHostAuthorityLimits(253, 259));
final output = Uint8List(authority.encodedLength);
print(encodeHttp1RequestHostAuthority(authority, output));
// [111, 97, 117, 116, 104, ..., 52, 52, 51]
```

## API

- [validateHttp1RequestHostAuthority] — validate one borrowed
  DNS name and optional port (empty/oversized names, label
  violations, IP literals, zero ports, and over-limit
  authorities rejected, in that order). Ports outside
  `0..65535` are unrepresentable as the reference `u16` and
  throw [ArgumentError].
- [encodeHttp1RequestHostAuthority] — write the lowercase
  `host[:port]` value into caller storage, returning a view of
  the exact prefix; short outputs fail with [OutputTooSmall]
  and stay unchanged.
- [Http1RequestHostAuthority] — one validated value with the
  borrowed [host] view, [port], and [encodedLength].
- [Http1RequestHostAuthorityLimits] — caller-owned host and
  authority ceilings; out-of-range ceilings throw
  [InvalidLimits].
- [Http1RequestHostAuthorityError] ([InvalidLimits],
  [EmptyHost], [HostTooLong], [EmptyLabel], [LabelTooLong],
  [InvalidLabel], [IpLiteral], [ZeroPort], [AuthorityTooLong],
  [OutputTooSmall]) — thrown on failure, mirroring the
  reference's `Result`.

Porting notes: the reference's length `checked_add` cannot
overflow (both operands already passed ceilings far below any
overflow), so only the caller authority-limit comparison
remains, with a proof comment; likewise the decimal-branch
empty check is dead (DNS validation guarantees non-empty
components). Error renderings are byte-exact with the
reference's `Display`, and value/limit renderings mirror its
`Debug` forms.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 8 reference
  tests — exact validation and encoding, case canonicalizing
  with exact ports, LDH/IDNA names, limit construction, name
  rejections, delimiter/literal/unicode rejections, port and
  bound enforcement, and redacted renderings.
- **Edge** (`test/edge_test.dart`): 7 tests — exact message
  text, limits/error value semantics, `Option`-spelled port
  rendering, port edges, numeric-literal edges, label edges,
  and authority boundaries.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — authority round-trips,
  determinism, the DNS model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame hosts and
  ports and the model asserts
  only-[Http1RequestHostAuthorityError] totality,
  determinism, and exact lowercase encoding with clean
  short-output failures.
- **Differential**: 2 × 1,000 generated authorities (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes, encoded bytes, output-buffer states, and
  renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
