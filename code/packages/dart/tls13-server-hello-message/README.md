# coding_adventures_tls13_server_hello_message

A Dart port of the `tls13-server-hello-message` Rust crate:
bounded TLS 1.3 `ServerHello` message decoding (RFC 8446,
section 4.1.3).

The decoder validates the fixed legacy fields, retains the
random, session-id echo, and cipher-suite identifier, and
classifies the exact `HelloRetryRequest` random sentinel. The
final extension vector is delegated to the extension-block
lane under caller-owned ceilings.

```dart
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';

final limits = Tls13ServerHelloLimits(128, 16384, 64);
final hello = decodeTls13ServerHello(helloBytes, limits);
final suite = hello.cipherSuite.wireValue;
```

Failures throw a redacted `Tls13ServerHelloError` carrying a
payload-free kind and the byte offset where validation
failed.
