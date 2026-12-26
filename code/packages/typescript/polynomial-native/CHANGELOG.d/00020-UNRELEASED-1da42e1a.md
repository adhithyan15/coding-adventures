## [Unreleased]

### Security

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.

### Changed

- `BUILD_windows` now builds the Rust N-API addon and runs the vitest suite on Windows (same steps as `bitset-native`, `graph-native` and the other native addons that already run there) instead of skipping. The old skip's premise (no `node.lib`) no longer holds: `node-bridge` links the Node host symbols with `raw-dylib`.
- Fixed the Windows link: this crate declares its own extra N-API externs (`napi_create_array_with_length`) that `node-bridge` does not, so that `extern` block now carries the same `raw-dylib` import of `node.exe` (the first Windows run failed with `rust-lld: error: undefined symbol: napi_...`). No effect on Linux or macOS.

