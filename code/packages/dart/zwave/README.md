# coding_adventures_zwave (Dart)

Z-Wave identifier, region, and Serial API frame primitives.
The Dart lane of the Rust `zwave-core` crate: node identity,
command class ids, checksummed controller serial frames, and the
network/readiness summaries built from them. No controller logic,
no radio.

```dart
import 'package:coding_adventures_zwave/zwave.dart';

final frame = SerialFrame(
    SerialFrameType.request, 0x13, [0x02, 0x25, 0x01]);
final bytes = frame.encode();
final parsed = SerialFrame.parse(bytes);
print(parsed.summary().hasPayload);
```

## API

- [HomeId], [NodeId] (`classic` 1–232, `longRange` 1–4000),
  [RegionProfile] (12 regions with band descriptions), and
  [CommandClassId] (short/extended wire encoding) model identity.
- [CommandClassFrame] parses and encodes command frames;
  [SerialFrame] parses and encodes checksummed serial frames
  (`SOF`/`ACK`/`NAK`/`CAN`, XOR checksum from `0xff`).
- `summarizeCommandClassFrames`, `summarizeSerialFrames`, and
  `summarizeZwaveControllerReadiness` fold frames and networks
  into readiness predicates.
- [ZWaveError] has 9 variants with byte-exact message mirrors.
