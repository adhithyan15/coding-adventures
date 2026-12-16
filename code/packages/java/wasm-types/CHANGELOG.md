# wasm-types

## [Unreleased]

### Changed

- Migrated test suite from JUnit 5 to zero-dependency `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`) emitting TAP v14 output.
- Wired `java/test-bootstrap` in `BUILD`, `BUILD_windows`, and `settings.gradle.kts`.

## 0.1.0

- Add initial Java `wasm-types` package
- Implement WebAssembly 1.0 structural types and module container
