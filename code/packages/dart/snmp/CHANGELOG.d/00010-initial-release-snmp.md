## 0.1.0

- Initial Dart lane of the snmp-protocol crate: `ObjectIdentifier`,
  `GetRequest`, `SnmpValue`, `VariableBinding`, and `GetResponse`
  transcribed field-for-field (`lib/src/snmp.dart`),
  `encodeGetRequest` / `decodeGetResponse` with the same BER and
  correlation gates, and a 24-variant `SnmpError` vocabulary with
  byte-exact message mirrors. Counter64 uses `BigInt` (Dart `int`
  cannot hold the full u64 range).
