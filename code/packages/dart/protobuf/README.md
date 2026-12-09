# coding_adventures_protobuf

A Dart port of the `protobuf` Rust crate: a zero-dependency
Protocol Buffers wire-format codec. [Writer] appends fields and
[Reader] decodes them, byte-for-byte compatible with conforming
implementations. No `.proto` compiler: callers hand-write the
`encode`/`decode` calls for the messages they need.

```dart
import 'package:coding_adventures_protobuf/protobuf.dart';

final bytes = (Writer()
      ..varint(1, BigInt.from(150))
      ..string(2, 'testing'))
    .intoBytes();
// [0x08, 0x96, 0x01, 0x12, 0x07, ...]
```

Decoding throws [ProtobufError] with the reference's exact texts;
`toString` is the `Display` mirror and `debugName` the `Debug`
mirror. Unknown field numbers are yielded (never skipped), so
callers stay forward-compatible.

Porting notes:

- The reference's `u64` travels as [BigInt] (`u64::MAX`
  round-trips through 10 varint bytes); field numbers and
  fixed32 stay `int`. Widths the reference types cannot express
  fail closed with [RangeError], and rejected calls leave the
  writer unchanged.
- The error type is named [ProtobufError] because Dart's core
  library already owns `Error`.
- Borrowed slices (reader input, byte payloads) become
  snapshots: later caller mutations never disturb live readers
  or retained values.
- `u64` wrapping, tag truncation to 32 bits, length-addition
  overflow, and every error-precedence order are transcribed
  rung-for-rung, with proofs where BigInt collapses two
  reference arms into one.
