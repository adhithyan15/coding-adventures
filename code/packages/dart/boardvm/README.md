# coding_adventures_boardvm (Dart)

Binary protocol framing and payload codecs for Board VM.
The Dart lane of the Rust `board-vm-protocol` crate: versioned
frames with CRC-16 integrity, COBS wire encoding, ULEB128 scalars,
and every request/report payload codec.

```dart
import 'package:coding_adventures_boardvm/boardvm.dart';

final frame = Frame(
    flags: flagResponseRequired,
    messageType: MessageType.hello,
    requestId: 0x1234,
    payload: helloPayload);
final wire = encodeStreamFrame(frame);
final parsed = decodeStreamFrame(wire);
print(parsed.messageType == MessageType.hello);
```

## API

- [BoardEncoder] / [BoardDecoder] are the public ULEB128-capable
  scalar codecs (little-endian ints, bools, strings, values).
- `encodeFrame` / `decodeFrame` add the version header and CRC-16;
  `encodeWireFrame` / `decodeWireFrame` add COBS plus the zero
  terminator; `encodeStreamFrame` / `decodeStreamFrame` compose both.
- `encodeHello` … `decodeValue` cover every payload shape; caps and
  run reports decode headers first, then stream their entries.
- [ProtocolError] has 15 variants; `toString` mirrors the Rust
  `Debug` text, since the source defines no `Display`.
