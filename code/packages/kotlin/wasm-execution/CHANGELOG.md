# wasm-execution

## [Unreleased]

### Changed

- Migrated tests from JUnit 5 / kotlin.test to test-bootstrap (L0 runner via a `runTests` task; one suite entry point `TestMain.kt`); wired BUILD/BUILD_windows/settings.

## 0.1.0

- Add the initial Kotlin `wasm-execution` package
- Implement the JVM-side WASM value model, memory helpers, and interpreter core
