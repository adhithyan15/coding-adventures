# wasm-runtime

## [Unreleased]

### Changed

- Migrated tests from JUnit 5 to test-bootstrap (L0 runner, local `Assertions` helper); wired BUILD, BUILD_windows and settings.gradle.kts to `java/test-bootstrap`.

## 0.1.0

- Add the initial Java `wasm-runtime` package
- Compose parsing, validation, instantiation, and execution for JVM WASM modules
