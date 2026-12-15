# coding_adventures_bacnet (Dart)

Strict bounded BACnet/IP discovery and Device-object property framing.
The Dart lane of the Rust `bacnet-protocol` crate: Who-Is broadcasts
and ReadProperty requests encode to exact BVLC/NPDU/APDU frames,
property acknowledgements and I-Am responses decode only when every
layer gate checks out — anything else is a typed [BacnetError], never
a guess.

```dart
import 'package:coding_adventures_bacnet/bacnet.dart';

final request = ReadPropertyRequest.create(7, 123, DeviceProperty.objectName);
final bytes = encodeReadProperty(request);
final value = decodeReadPropertyAck(responseBytes, request);
print(value);
```

## API

- `BacnetIpv4Address` / `BacnetSocketAddress` are hand-rolled value
  types for IPv4 addresses and endpoints (`InternetAddress` lives in
  `dart:io` and parses differently, so the lane mirrors the Rust octet
  semantics directly, following the knxnet lane).
- `encodeWhoIs(request)` renders the broadcast Who-Is frame for
  [WhoIsAll] or [WhoIsRange]; `encodeReadProperty(request)` renders
  the unicast confirmed ReadProperty frame.
- `decodeReadPropertyAck(bytes, request)` parses the correlated
  property value ([ReadPropertyValue]); `decodeIAm(bytes)` parses an
  I-Am broadcast, including the forwarded origin when present.
- [BacnetError] has 29 variants covering ranges, datagram size, BVLC,
  NPDU, APDU service, application tags, correlation, character
  strings, and trailing bytes.
