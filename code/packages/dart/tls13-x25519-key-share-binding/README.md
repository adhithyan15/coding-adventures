# coding_adventures_tls13_x25519_key_share_binding

A Dart port of the `tls13-x25519-key-share-binding` Rust crate:
exact TLS 1.3 X25519 key-share binding.

The package binds one caller-owned X25519 scalar to the exact
offered and selected key shares: the scalar's derived public
key must match the retained offer before the server share
reaches the key-agreement primitive. A message-bound entry
point carries the same guarantee with the full four-message
retry evidence attached. Clearing is explicit (`dispose`).

```dart
import 'package:coding_adventures_tls13_x25519_key_share_binding/tls13_x25519_key_share_binding.dart';

final secret = deriveBoundX25519SharedSecret(
  serverShare,
  privateScalar,
  output,
);
final bytes = secret.asBytes;
```

Bound failures throw a redacted `KeyShareBindingError`.
