## 0.1.0

- Initial Dart lane of the board-vm-protocol crate: frame, COBS,
  CRC-16, ULEB128, and payload codecs (`lib/src/boardvm.dart`) with
  a 15-variant `ProtocolError` vocabulary whose `toString` mirrors
  the Rust `Debug` text byte-for-byte (the source defines no
  `Display`).
