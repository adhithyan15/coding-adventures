# coding_adventures_snmp (Dart)

Strict bounded SNMPv2c GET request and response framing.
The Dart lane of the Rust `snmp-protocol` crate: GET requests encode
to exact BER frames, responses decode only when the version,
community, request id, error fields, binding count, OIDs, and value
tags all check out — anything else is a typed [SnmpError], never a
guess.

```dart
import 'package:coding_adventures_snmp/snmp.dart';

final request = GetRequest.create(7, [ObjectIdentifier.parse('1.3.6.1.2.1.1.3.0')]);
final bytes = encodeGetRequest([109, 111, 110, 105, 116, 111, 114], request);
final response = decodeGetResponse(responseBytes, [115, 101, 99, 114, 101, 116], request);
print(response.variableBindings);
```

## API

- `ObjectIdentifier.parse(text)` / `ObjectIdentifier(...)` build
  validated OIDs (2–128 arcs, first-arc rules, canonical dotted text).
- `GetRequest.create(requestId, oids)` validates the positive request
  id and the 1–32 OID count; `GetRequest.unchecked` mirrors the Rust
  public struct fields for pre-validated values.
- `encodeGetRequest(community, request)` renders the BER GET frame;
  `decodeGetResponse(bytes, expectedCommunity, request)` parses the
  correlated response with typed [SnmpValue] bindings.
- [SnmpValue] has 8 variants (integer, octet string, OID, IP address,
  counter32/gauge32/time ticks, counter64). Counter64 uses [BigInt]:
  Dart `int` is 64-bit signed and cannot hold the full u64 range the
  source supports (the reference suite requires `u64::MAX`).
- [SnmpError] has 24 variants covering community, request, OID, BER
  shape, correlation, agent errors, bindings, and value tags.
