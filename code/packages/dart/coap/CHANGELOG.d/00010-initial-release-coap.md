## 0.1.0

- Initial Dart lane of the coap-protocol crate: `RequestContext` (MID +
  token), `GetRequest` (validated path + optional Accept),
  `CoapResponse` / `DecodedResponse` transcribed field-for-field
  (`lib/src/coap.dart`), `encodeConfirmableGet` / `encodeEmptyAck` /
  `decodeResponse` with the same option/code/correlation gates, and an
  18-variant `CoapError` vocabulary with byte-exact message mirrors.
