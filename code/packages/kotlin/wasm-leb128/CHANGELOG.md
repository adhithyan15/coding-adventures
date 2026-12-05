# wasm-leb128

## [Unreleased]

### Changed
- Migrated unit tests off `kotlin.test` / JUnit 5 onto internal `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `expect`, TAP v14 output) and updated `BUILD` / `BUILD_windows` with the shared `jvm-test-bootstrap.lock`.

## 0.1.0

- Add initial Kotlin `wasm-leb128` package
- Implement 32-bit signed and unsigned LEB128 encoding and decoding
