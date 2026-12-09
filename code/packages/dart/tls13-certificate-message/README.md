# coding_adventures_tls13_certificate_message

A Dart port of the `tls13-certificate-message` Rust crate:
bounded TLS 1.3 Certificate message decoding (RFC 8446,
section 4.4).

The decoder frames one already-delimited handshake body
into borrowed request-context and certificate-entry slices
under caller-owned ceilings. It never parses X.509,
interprets extensions, or authenticates anything.

```dart
import 'package:coding_adventures_tls13_certificate_message/tls13_certificate_message.dart';

final limits = Tls13CertificateMessageLimits(1024, 32, 900, 4, 512, 128);
final message = decodeTls13CertificateMessage(certBytes, limits);
final entries = message.entries.toList();
```

Framing and resource failures throw a redacted
`Tls13CertificateMessageError` carrying a payload-free kind
and the byte offset where validation failed.
