## 0.1.0

- Initial Dart lane of the bacnet-protocol crate: `DeviceProperty`,
  `ReadPropertyRequest`, `ReadPropertyValue`, `WhoIsRequest`,
  `BvlcFunction`, `SegmentationSupport`, and `IAmResponse`
  transcribed field-for-field (`lib/src/bacnet.dart`),
  `encodeWhoIs` / `encodeReadProperty` / `decodeReadPropertyAck` /
  `decodeIAm` with the same BVLC/NPDU/APDU gates, and a 29-variant
  `BacnetError` vocabulary with byte-exact message mirrors.
