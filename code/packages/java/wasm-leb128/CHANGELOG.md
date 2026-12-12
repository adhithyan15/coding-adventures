# wasm-leb128

## Unreleased

- Port unit tests off JUnit 5 onto internal `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14) and remove `mavenCentral()` for offline builds.

## 0.1.0

- Add initial Java `wasm-leb128` package
- Implement 32-bit signed and unsigned LEB128 encoding and decoding
