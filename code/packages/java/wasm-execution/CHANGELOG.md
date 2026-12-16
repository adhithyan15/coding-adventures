# wasm-execution

## [Unreleased]

### Changed

- Migrated tests from JUnit 5 to test-bootstrap (L0 runner, local `Assertions` helper); wired BUILD, BUILD_windows and settings.gradle.kts to `java/test-bootstrap`.

## 0.1.0

- Add the initial Java `wasm-execution` package
- Implement the JVM-side WASM value model, memory helpers, and interpreter core
