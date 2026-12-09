# coding_adventures_tls13_server_name (Dart)

Bounded TLS 1.3 `server_name` extension framing: validate one
DNS hostname, decode and encode the exact single-`host_name`
extension data, and check empty server acknowledgements. The
Dart lane of the Rust `tls13-server-name` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_tls13_server_name/tls13_server_name.dart';

final name = TlsServerName('Api.Example.com');
final output = Uint8List(name.encodedLength);
print(name.encodeClientHello(output)); // 20
final decoded = TlsServerName.decodeClientHello(
    Uint8List.sublistView(output, 0, 20));
print(decoded == name); // true
```

## API

- [TlsServerName] — one validated hostname with [asString],
  [encodedLength], [encodeClientHello] (returns the byte
  count; short outputs fail with [OutputTooSmall] and stay
  unchanged), [decodeClientHello], and
  [validateServerAcknowledgement].
- [InvalidDnsNameKind] — the ten DNS failure categories
  carried by [InvalidDnsName].
- [ServerNameError] ([InvalidDnsName],
  [MalformedClientExtension], [UnsupportedNameType],
  [OutputTooSmall], [MalformedServerAcknowledgement]) —
  thrown on failure, mirroring the reference's `Result`.
- [serverNameExtensionType], [hostNameType],
  [maxDnsNameLength], [maxDnsLabelLength],
  [maxClientExtensionDataLength] — the protocol constants.

Porting notes: length checks use UTF-8 byte lengths exactly
like the reference's `str::len`, and decoding preserves a
leading BOM through strict UTF-8 validation (Dart's decoder
would otherwise strip it and change the verdict). Error
renderings are byte-exact with the reference's `Display`, and
the value rendering mirrors its redacted `Debug` (length and
label count only).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 6 reference
  tests — exact round-trips, the DNS policy table, atomic
  output with the bounded maximum, malformed/extra/unknown
  decoding, empty acknowledgements, and stable redacted
  diagnostics.
- **Edge** (`test/edge_test.dart`): 8 tests — exact message
  text, name/error value semantics, exact rendering, BOM
  preservation, malformed UTF-8, UTF-8 byte lengths, literal
  edges, and framing edges.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — name round-trips, determinism,
  the framing model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame extension
  data and the model asserts only-[ServerNameError] totality,
  determinism, and exact re-encoding.
- **Differential**: 2 × 1,000 generated extension-data values
  (two seeds) against the Rust reference through twin
  drivers, comparing outcomes, names, re-encoded bytes,
  buffer states, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
