# coding_adventures_knxnet_ip (Dart)

Strict bounded KNXnet/IP Search Request and Search Response framing.
The Dart lane of the Rust `knxnet-ip-protocol` crate: search requests
encode with an explicit unicast response endpoint, responses decode
only when the header, HPAI, device information, and service families
all check out — anything else is a typed [KnxnetIpError], never a
guess.

```dart
import 'package:coding_adventures_knxnet_ip/knxnet_ip.dart';

final endpoint = KnxSocketAddress(
  KnxIpv4Address(192, 0, 2, 5),
  50000,
);
final request = encodeSearchRequest(endpoint);
final response = decodeSearchResponse(responseBytes);
print(response.individualAddressString());
print(response.friendlyName);
```

## API

- `KnxIpv4Address` / `KnxSocketAddress` are hand-rolled value types
  for IPv4 addresses and UDP endpoints (`InternetAddress` lives in
  `dart:io` and parses differently, so the lane mirrors the Rust
  octet semantics directly, following the tls-server-identity lane).
- `encodeSearchRequest(endpoint)` renders the 14-byte Search Request,
  rejecting non-unicast endpoints.
- `decodeSearchResponse(bytes)` parses one Search Response with its
  control endpoint, medium, addresses, serial/MAC, friendly name, and
  sorted-deduplicated service families.
- [KnxnetIpError] has 18 variants covering endpoint, size, header,
  HPAI, DIB shape/duplication/absence, medium, serial, routing,
  friendly-name, and Core-family violations.
