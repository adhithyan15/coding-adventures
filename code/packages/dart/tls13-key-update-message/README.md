# coding_adventures_tls13_key_update_message (Dart)

Exact TLS 1.3 `KeyUpdate` handshake-body framing: the one byte
whose two valid values state whether the peer requests a
response. Decodes into a typed response requirement and encodes
back into caller-owned output; it does not rotate traffic
secrets or sequence post-handshake messages. The Dart lane of
the Rust `tls13-key-update-message` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_tls13_key_update_message/tls13_key_update_message.dart';

final request = decodeKeyUpdate(Uint8List.fromList([1]));
final output = Uint8List(2);
final used = encodeKeyUpdate(request, output);
```

## API

- [decodeKeyUpdate] — decode exactly one complete body.
- [encodeKeyUpdate] — encode one request into caller-owned
  output (capacity checked first; returns bytes used).
- [KeyUpdateRequest] — the two RFC values (`wireValue`,
  `requiresResponse`, `requiredResponse`).
- [KeyUpdateError] ([InvalidBodyLength], [InvalidRequest],
  [OutputTooSmall]) — thrown on failure, mirroring the
  reference's `Result`.
- [keyUpdateBodyLength] — the framing constant (1).

Porting notes: error renderings carry the reference's
`Display` text (Dart has a single rendering channel; both
reference renderings carry exactly the kind).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 7 reference
  tests (RFC constants, exact decodes, truncation/padding
  rejection, exhaustive out-of-range rejection, round-trips,
  atomic empty-output failure, stable redacted errors) and
  pins every kind equality and rendering.
- **Edge** (`test/edge_test.dart`): check ordering,
  exhaustive two-byte bodies, exact-size output, view-relative
  writes, empty-view atomicity, one-hop response chains, and
  enum shape.
- **Property** (`test/prop_test.dart`): 4 seeded properties
  over the in-lane `pbt` package (codec round-trips, decode
  classification, response consistency, same-kind rendering
  stability).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, failure atomicity, and round-trip fidelity);
  100% line coverage with all branches hit.
- **Differential**: twin Rust/Dart drivers over exhaustive
  small bodies and seeded random corpora agree
  verdict-for-verdict (see the warehouse notes).
