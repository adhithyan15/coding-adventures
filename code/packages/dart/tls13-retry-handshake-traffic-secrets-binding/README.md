# coding_adventures_tls13_retry_handshake_traffic_secrets_binding

A Dart port of the `tls13-retry-handshake-traffic-secrets-binding`
Rust crate: exact-message TLS 1.3 retry handshake
traffic-secret binding.

The package binds one exact-message retry base schedule to
its handshake traffic secrets, derives the server Finished
key only from the retained server secret, and reconstructs a
fresh selected transcript only from the same exact retry
messages — keeping each proof attached to the next stage.

```dart
import 'package:coding_adventures_tls13_retry_handshake_traffic_secrets_binding/tls13_retry_handshake_traffic_secrets_binding.dart';

final traffic = bindRetryHandshakeTrafficSecrets(evidence, storage);
final finished = bindRetryServerFinishedKey(traffic, finishedStorage);
final continuation = bindRetryServerTranscriptContinuation(finished);
```

Bound failures throw redacted binding errors.
