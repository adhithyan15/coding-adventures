# wasm-module-parser

## [Unreleased]

### Changed

- Migrated tests from kotlin.test/JUnit 5 to `kotlin/test-bootstrap` (L0 runner via `runTests`); wired `BUILD`/`BUILD_windows`/`settings.gradle.kts`.

## 0.1.0

- Add the initial Kotlin `wasm-module-parser` package
- Parse the core WebAssembly 1.0 sections into `WasmModule`
