# coding_adventures_tls13_supported_versions

A Dart port of the `tls13-supported-versions` Rust crate:
bounded TLS 1.3 `supported_versions` framing and selection
policy (RFC 8446, section 4.2.1).

A client sends a one-byte-length-prefixed preference list;
a server sends exactly one selected two-byte version. The
two wire shapes stay separate so a caller cannot interpret
one in the other's context.

```dart
import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';

final configured = [tls13Version];
final offer = ClientVersionOffer(configured);
final encoded = Uint8List(3);
offer.encode(encoded);
final selected =
    offer.validateServerSelection(Uint8List.fromList([0x03, 0x04]));
```

Framing and policy failures throw a payload-free
`VersionError`.
