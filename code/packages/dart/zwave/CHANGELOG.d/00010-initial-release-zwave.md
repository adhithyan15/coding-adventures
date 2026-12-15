## 0.1.0

- Initial Dart lane of the zwave-core crate: node/region/command
  identity, command-class and serial frame codecs, and the
  network/batch/readiness summaries (`lib/src/zwave.dart`), with a
  9-variant `ZWaveError` vocabulary whose messages mirror the Rust
  `Display` text byte-for-byte.
