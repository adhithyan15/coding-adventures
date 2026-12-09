# coding_adventures_tls13_record_protection

A Dart port of the `tls13-record-protection` Rust crate:
data-driven routing for reviewed TLS 1.3 record protection.

The retained selected suite is the only routing input. The
dispatcher admits the two repository-owned production record
routes (AES-128-GCM, ChaCha20-Poly1305) and rejects the
recognized AES-256-GCM suite before parsing, encoding, output
mutation, or nonce consumption. Opened records are
algorithm-erased views; clearing is explicit (`dispose`).

```dart
import 'package:coding_adventures_tls13_record_protection/tls13_record_protection.dart';

final used = sealTls13Record(
  writeState,
  ciphertextPolicy,
  innerPolicy,
  plaintext,
  scratch,
  wire,
);
final opened = openTls13Record(
  readState,
  ciphertextPolicy,
  innerPolicy,
  record,
  output,
);
```

Bound failures throw a redacted `RecordProtectionError`.
