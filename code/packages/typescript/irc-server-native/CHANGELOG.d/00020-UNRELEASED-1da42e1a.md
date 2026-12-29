## [Unreleased]

### Security

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.

### Changed

- `BUILD_windows` now builds the N-API addon and runs the tests on Windows (same steps as the Unix `BUILD`) instead of skipping. The N-API symbols are imported from `node.exe` through `node-bridge`'s `raw-dylib` table, so no `node.lib` is needed; the stale `build.rs` comment saying otherwise is corrected.

