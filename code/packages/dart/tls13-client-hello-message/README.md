# coding_adventures_tls13_client_hello_message

A Dart port of the `tls13-client-hello-message` Rust crate:
exact, bounded TLS 1.3 `ClientHello` message-body decoding
(RFC 8446, section 4.1.2).

The decoder checks the fixed legacy version, retains the
random, session ID, and preference-ordered cipher suites as
views into the input, requires the single null compression
method, and delegates the mandatory extension vector to the
extension-block lane with a seven-byte minimum payload.

```dart
import 'package:coding_adventures_tls13_client_hello_message/tls13_client_hello_message.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';

final limits = ClientHelloLimits(8, ExtensionBlockLimits(16384, 64));
final message = decodeClientHello(helloBytes, limits);
final suites = message.cipherSuites.toList();
```

Framing and resource failures throw a payload-free
`ClientHelloError`; extension-vector failures arrive wrapped
as `ClientHelloError.extensions` with their dependency cause.
