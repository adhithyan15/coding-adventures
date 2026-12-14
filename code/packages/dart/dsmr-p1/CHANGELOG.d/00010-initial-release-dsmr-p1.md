## 0.1.0

- Initial Dart lane of the dsmr-p1-protocol crate: `DsmrP1Telegram`
  (header/version/timestamp/equipment strings, four import/export
  tallies, active tariff, instantaneous kW, four per-phase arrays,
  optional gas reading) and `DsmrGasReading` transcribed
  field-for-field (`lib/src/dsmr_p1.dart`), `parseTelegram` /
  `parseTelegramWithLimit` with the same CRLF/ASCII/header/checksum
  gates, `crc16` (CRC-16/ARC), and a 13-variant `DsmrP1Error`
  vocabulary with byte-exact message mirrors.
