# coding_adventures_tls13_inner_plaintext

A Dart port of the `tls13-inner-plaintext` Rust crate:
allocation-free TLS 1.3 inner-plaintext framing.

Protected records hide their real content type inside
authenticated cleartext: content, one nonzero content-type
byte, and optional zero padding. This package owns that
syntax boundary only — it never authenticates or decrypts.

```dart
import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';

final policy = Tls13InnerPlaintextPolicy(
  [TlsContentType.applicationData],
  1024,
);
final output = Uint8List(32);
final used = encodeTls13InnerPlaintext(
  policy,
  TlsContentType.applicationData,
  content,
  2,
  output,
);
final decoded = decodeTls13InnerPlaintext(
  policy,
  Uint8List.sublistView(output, 0, used),
);
```

Failures throw a payload-free `InnerPlaintextError`.
