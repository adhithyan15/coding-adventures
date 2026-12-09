# coding_adventures_tls13_chacha20_poly1305_record

A Dart port of the `tls13-chacha20-poly1305-record` Rust crate:
bounded TLS 1.3 ChaCha20-Poly1305 record protection.

The package seals one protected content value into one
complete record and opens one exact record back, composing
sequence reservations, inner plaintext, outer framing, and
fixed-memory ChaCha20-Poly1305. Public failures precede nonce
consumption; once reserved, every result consumes the nonce,
including authentication failure. Clearing is explicit
(`OpenedTls13Record.dispose`, seal scratch wiping); Dart has
no destructors.

```dart
import 'package:coding_adventures_tls13_chacha20_poly1305_record/tls13_chacha20_poly1305_record.dart';

final used = sealTls13Chacha20Record(
  writeState,
  ciphertextPolicy,
  innerPolicy,
  plaintext,
  scratch,
  wire,
);
final opened = openTls13Chacha20Record(
  readState,
  ciphertextPolicy,
  innerPolicy,
  record,
  output,
);
```

Bound failures throw a redacted `RecordProtectionError`.
