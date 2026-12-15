## 0.1.0

- Initial Dart lane of the knxnet-ip-protocol crate: `KnxIpv4Address` /
  `KnxSocketAddress` value types, `KnxMedium`, `SupportedServiceFamily`,
  and `SearchResponse` transcribed field-for-field
  (`lib/src/knxnet_ip.dart`), `encodeSearchRequest` /
  `decodeSearchResponse` with the same HPAI/DIB/correlation gates, and
  an 18-variant `KnxnetIpError` vocabulary with byte-exact message
  mirrors.
