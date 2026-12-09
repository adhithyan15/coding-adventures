# coding_adventures_tls13_aes128_gcm_record

A Dart port of the `tls13-aes128-gcm-record` Rust crate:
bounded TLS 1.3 AES-128-GCM record protection.

The package seals one protected content value into one
complete record and opens one exact record back, composing
sequence reservations, inner plaintext, outer framing, and
fixed-memory AES-128-GCM. Public failures precede nonce
consumption; once reserved, every result consumes the nonce,
including authentication failure. Clearing is explicit
(`OpenedTls13Record.dispose`, seal scratch wiping); Dart has
no destructors.

```dart
import 'package:coding_adventures_tls13_aes128_gcm_record/tls13_aes128_gcm_record.dart';

final used = sealTls13Aes128GcmRecord(
  writeState,
  ciphertextPolicy,
  innerPolicy,
  plaintext,
  scratch,
  wire,
);
final opened = openTls13Aes128GcmRecord(
  readState,
  ciphertextPolicy,
  innerPolicy,
  record,
  output,
);
```

Bound failures throw a redacted `RecordProtectionError`.
