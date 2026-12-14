# coding_adventures_dsmr_p1 (Dart)

Strict bounded DSMR 5.0.2 P1 telegram framing and telemetry decoding.
The Dart lane of the Rust `dsmr-p1-protocol` crate: telegrams arrive as
raw bytes, the CRC-16 over the header-through-`!` span must verify, and
every allowlisted field must carry its exact unit — anything else is a
typed [DsmrP1Error], never a guess.

```dart
import 'package:coding_adventures_dsmr_p1/dsmr_p1.dart';

final telegram = parseTelegram(bytes);
print(telegram.electricityImportTariff1Kwh);
print(telegram.gas?.cubicMetres);
print(crc16('123456789'.codeUnits)); // 0xbb3d
```

## API

- `parseTelegram(bytes)` / `parseTelegramWithLimit(bytes, maxTelegramBytes)`
  parse one telegram or throw a [DsmrP1Error].
- `DsmrP1Telegram` carries the header/version/timestamp/equipment-id
  strings, the four electricity import/export tallies (tariffs 1+2,
  kWh), the active tariff indicator, instantaneous import/export power
  (kW), per-phase voltage/current/import/export arrays, and the
  optional gas reading.
- `crc16(bytes)` is CRC-16/ARC (`crc16("123456789") == 0xbb3d`).
- [DsmrP1Error] has 13 variants covering empty/oversized input,
  non-ASCII bytes, line-ending, header, terminator, and checksum-text
  shape violations, checksum mismatch (expected vs actual), malformed
  lines, duplicate/missing allowlisted fields, invalid field values,
  and wrong units.
