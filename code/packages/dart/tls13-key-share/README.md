# coding_adventures_tls13_key_share

A Dart port of the `tls13-key-share` Rust crate: bounded TLS
1.3 key-share extension framing and selection.

Client shares are validated under the named-group policy
and framed as extension data without allocation; one
ServerHello share must then select a group from the exact
retained client offer. No key agreement happens here.

```dart
import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';

final entry = validateClientKeyShare(policy, 0x001d, keyExchange);
final encoded = encodeClientKeyShares([entry], output);
final decoded = decodeClientKeyShares(encoded.asBytes, policy, limits);
```

Failures throw payload-free `KeyShareError` or
`KeyShareLimitsError` values.
