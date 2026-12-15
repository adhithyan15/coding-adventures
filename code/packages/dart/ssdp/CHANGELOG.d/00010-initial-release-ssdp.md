## 0.1.0

- Initial Dart lane of the ssdp-protocol crate: `SearchRequest`
  (search target, MX wait, user agent) with `SearchRequest.defaults()`,
  `SearchResponse` (location/server/target, USN/UDN pair with optional
  USN target, max-age, optional BOOTID/CONFIGID) transcribed
  field-for-field (`lib/src/ssdp.dart`), `encodeMSearch` /
  `decodeSearchResponse` with the same header/USN/correlation/max-age
  gates, and a 19-variant `SsdpError` vocabulary with byte-exact
  message mirrors.
