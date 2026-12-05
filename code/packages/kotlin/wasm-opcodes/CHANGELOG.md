# wasm-opcodes

## [Unreleased]

### Changed
- Migrated unit tests off `kotlin.test` / JUnit 5 onto internal `kotlin/test-bootstrap` (`Suite`, `L0Runner`, `expect`, TAP v14 output) and updated `BUILD` / `BUILD_windows` with the shared `jvm-test-bootstrap.lock`.

## 0.1.0

- Add the initial Kotlin `wasm-opcodes` package
- Load and expose the upstream WebAssembly opcode metadata table
