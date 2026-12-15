## 0.1.0

- Initial Dart lane of the ipp-protocol crate: `PrinterState` and
  `PrinterAttributes` transcribed field-for-field
  (`lib/src/ipp.dart`), `encodeGetPrinterAttributes` /
  `decodeGetPrinterAttributesResponse` with the same framing and
  validation gates, and a 12-variant `IppProtocolError` vocabulary
  with byte-exact message mirrors.
