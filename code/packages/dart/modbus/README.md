# coding_adventures_modbus (Dart)

Strict bounded Modbus TCP request and response framing.
The Dart lane of the Rust `modbus-protocol` crate: holding/input
register reads and basic device identification encode to exact MBAP
frames, responses decode only when the transaction, unit, function,
length, and payload gates all check out — anything else is a typed
[ModbusError], never a guess.

```dart
import 'package:coding_adventures_modbus/modbus.dart';

final request = ReadRegistersRequest.create(
  RegisterTable.holding,
  0x006b,
  3,
);
final bytes = encodeReadRequest(1, 0x11, request);
final registers = decodeReadResponse(responseBytes, 1, 0x11, request);
print(registers);
```

## API

- `RegisterTable` is the holding/input table with its function code
  (`0x03`/`0x04`) and tag (`holding`/`input`).
- `ReadRegistersRequest.create(table, startingAddress, quantity)`
  validates the quantity (1–125) and the u16 address range;
  `ReadRegistersRequest.unchecked` mirrors the Rust public struct
  fields for pre-validated values.
- `encodeReadRequest(transactionId, unitId, request)` renders the
  12-byte MBAP read frame; `encodeReadDeviceIdentificationRequest`
  renders the 11-byte basic device identification frame for starting
  object ids `0x00`–`0x02`.
- `decodeReadResponse(bytes, expectedTransactionId, expectedUnitId,
  request)` parses the register payload against the originating
  request; `decodeReadDeviceIdentificationResponse` parses one
  correlated identification page.
- [ModbusError] has 21 variants covering quantity/range, ADU size,
  MBAP correlation, exception responses, byte counts, and every
  device identification gate.
