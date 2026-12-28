## [Unreleased]

### Fixed — Windows build

- Added `BUILD_windows`. The Unix `BUILD` copies the cdylib with a `cp ... || cp ...`
  fallback chain, which `cmd` cannot run, so the package failed in the first Windows
  full build ("The system cannot find the path specified") even though cargo had just
  built `matrix_rust_napi.dll`. The Windows file builds the crate, copies the dll to
  `matrix_rust_napi.node` with `copy`, then runs the same vitest suite.

