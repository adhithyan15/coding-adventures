# coding_adventures_nut_protocol

A Dart port of the `nut-protocol` Rust crate: strict bounded
Network UPS Tools read-only protocol framing. It encodes
`LIST VAR` requests and decodes the correlated `BEGIN LIST
VAR` … `END LIST VAR` responses with fixed byte, variable,
and name budgets.

```dart
import 'package:coding_adventures_nut_protocol/nut_protocol.dart';

final request = encodeListVarRequest('ups-1');
final response = decodeListVarResponse(bytes, 'ups-1');
```

Failures throw a `NutProtocolError` — catch and switch to
handle each case. `toString` renders the reference display
(raw payloads); `debugName` renders the derived `Debug`
spelling.
