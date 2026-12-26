## [Unreleased] - Security hardening

### Security

- CWE-427: the addon is now loaded only from `<package-root>/matrix_rust_napi.node`. The fallback to `../../../rust/matrix-rust-napi/` resolved to `node_modules/rust/matrix-rust-napi/` once installed, so a package named `rust` could plant native code. Building only the Rust crate is no longer enough; run this package's `BUILD`.
- CWE-20 / CWE-703: an addon without the expected exports is rejected with a `TypeError`, and a load failure names the file and keeps the original error as `cause`. Neither is memoised.
- New export `addonCandidates(moduleDir)`.

