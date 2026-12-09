# coding_adventures_tls13_record

A Dart port of the `tls13-record` Rust crate: allocation-free
TLS 1.3 outer-record framing.

Plaintext callers supply the record types their current
state permits; ciphertext always uses the outer
`application_data` type. Both paths enforce the absolute
length ceilings before borrowing the fragment.

```dart
import 'package:coding_adventures_tls13_record/tls13_record.dart';

final policy = Tls13PlaintextPolicy([TlsContentType.handshake], 1024);
final output = Uint8List(32);
final used = encodeTls13Plaintext(
  policy,
  TlsContentType.handshake,
  fragment,
  output,
);
final record = decodeTls13Plaintext(
  policy,
  Uint8List.sublistView(output, 0, used),
);
```

Failures throw a payload-free `RecordError`.
