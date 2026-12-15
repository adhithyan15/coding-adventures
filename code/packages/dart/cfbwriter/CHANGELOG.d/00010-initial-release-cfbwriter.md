## 0.1.0

- Initial Dart lane of the cfb-writer crate: deterministic
  version-3 CFB serialisation (`lib/src/cfbwriter.dart`) via
  `CfbWriter` / `writeCfb`, with FAT fixed-point layout, mini-FAT
  packing, and lossy 31-unit name truncation mirroring the source.
