# Changelog — md5 (Kotlin)

## [Unreleased]

### Changed

- Migrated the test suite off JUnit 5 and `kotlin.test` onto `kotlin/test-bootstrap` (TF01g Level 0 runner + TAP v14 output).

## 0.1.0 — 2026-07-11

### Added

- Initial release: pure-Kotlin port of the `md5` reference package.
- `Md5.sumMd5(ByteArray)` → 16-byte RFC 1321 digest.
- `Md5.hexString(ByteArray)` → 32-char lowercase hex digest.
- `Md5.Digest` — streaming hasher with `update`, non-destructive `digest` /
  `hexDigest`, and `copy` for independent snapshots.
- Correct little-endian block parsing, length field, and digest output; Kotlin's
  native 32-bit `Int` arithmetic (`Int.rotateLeft`, `and 0xff` byte masking,
  `.toInt()` for constants > 0x7FFFFFFF).
- 21 tests (kotlin.test): all seven RFC 1321 Appendix A.5 vectors, little-endian
  byte order + the 0x00..0xFF known digest, output-format/determinism/avalanche
  properties, padding block boundaries (0/55/56/63/64/127/128), and streaming
  parity with the one-shot API.
- Documented security note: MD5 is cryptographically broken; checksum use only.
