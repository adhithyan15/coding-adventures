## 0.1.0

- Initial Dart lane of the modbus-protocol crate: `RegisterTable`,
  `ReadRegistersRequest`, `DeviceIdentificationObject`, and
  `DeviceIdentificationPage` transcribed field-for-field
  (`lib/src/modbus.dart`), `encodeReadRequest` /
  `encodeReadDeviceIdentificationRequest` / `decodeReadResponse` /
  `decodeReadDeviceIdentificationResponse` with the same MBAP and
  payload gates, and a 21-variant `ModbusError` vocabulary with
  byte-exact message mirrors.
