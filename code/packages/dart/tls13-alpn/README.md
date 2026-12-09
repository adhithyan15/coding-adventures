# coding_adventures_tls13_alpn (Dart)

Bounded TLS Application-Layer Protocol Negotiation extension
data: client offers, decoded lists, and server selection
binding. Protocol enablement and handshake placement stay
with caller policy. The Dart lane of the Rust `tls13-alpn`
crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_tls13_alpn/tls13_alpn.dart';

final offer = ClientAlpnOffer([Uint8List.fromList('h2'.codeUnits)]);
final output = Uint8List(offer.encodedLength);
offer.encode(output);
```

## API

- [ClientAlpnOffer] — the validated preference list
  (`length`, `isEmpty`, `get`, `contains`, `encodedLength`,
  `encode`, `validateServerSelection`).
- [DecodedAlpnProtocolList] — the decoded framing
  (`decode`, `length`, `isEmpty`, `get`, `iter`).
- [AlpnProtocolIter] — the fused wire-order iterator.
- [SelectedAlpnProtocol] — the bound selection
  (`asBytes`).
- [AlpnError] (11 payload-free variants) — thrown on
  failure, mirroring the reference's `Result`.
- [alpnExtensionType]/[maxAlpnProtocolNameLength]/
  [maxAlpnProtocolCount]/[maxAlpnExtensionDataLength] —
  protocol constants (16, 255, 64, 65535).

Porting notes: non-positive ceilings and indices join the
reference's zero/miss channels. The protocol list structure
is copied while the byte arrays stay borrowed, mirroring the
reference's nested borrows. Error renderings carry the
reference's `Display` text (Dart has a single rendering
channel); value and iterator renderings mirror the
reference's redacted `Debug` shapes byte-exactly. Derived
lengths are excluded from equality (comparing them would
add provably-dead arms); a successful decode is never
empty, so server selection indexing is infallible.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 8
  reference tests (round-trips, opaque bytes, offer
  validation, atomic encoding, decoder bounds, server
  binding, package maxima, redaction) and pins every
  error equality and rendering plus value equality
  and rendering.
- **Edge** (`test/edge_test.dart`): negative ceilings,
  ceiling boundaries, out-of-domain indices, iterator
  contract and independence, borrow backing, length
  boundaries, and selection edges.
- **Property** (`test/prop_test.dart`): 3 seeded properties
  over the in-lane `pbt` package (exact round-trips,
  ceiling binding, selection binding).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, atomicity, and iterator fusion); 100% line
  coverage with all branches hit.
- **Differential**: twin Rust/Dart drivers over offer
  fixtures and seeded random corpora agree verdict-for-verdict
  (see the warehouse notes).
