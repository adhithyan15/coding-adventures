# wasm-runtime

## [Unreleased]

### Changed

- Migrated tests from JUnit 5 / kotlin.test to test-bootstrap (L0 runner via a `runTests` task; one suite entry point `TestMain.kt`); wired BUILD/BUILD_windows/settings.

## 0.1.0

- Add the initial Kotlin `wasm-runtime` package
- Compose parsing, validation, instantiation, and execution for JVM WASM modules
