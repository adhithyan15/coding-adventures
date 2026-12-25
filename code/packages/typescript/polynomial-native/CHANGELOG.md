# Changelog — @coding-adventures/polynomial-native

All notable changes to this package will be documented in this file.

## [Unreleased]

### Security

- **Security:** the lockfile resolves `semver` 7.8.6 (was 7.7.4), clearing
  GHSA-rfgr-cjwv-66j6 (moderate: denial of service through a slow regular
  expression in range parsing). `package.json` is unchanged. Development
  dependency only.
- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.

### Changed

- `BUILD_windows` now builds the Rust N-API addon and runs the vitest suite on Windows (same steps as `bitset-native`, `graph-native` and the other native addons that already run there) instead of skipping. The old skip's premise (no `node.lib`) no longer holds: `node-bridge` links the Node host symbols with `raw-dylib`.
- Fixed the Windows link: this crate declares its own extra N-API externs (`napi_create_array_with_length`) that `node-bridge` does not, so that `extern` block now carries the same `raw-dylib` import of `node.exe` (the first Windows run failed with `rust-lld: error: undefined symbol: napi_...`). No effect on Linux or macOS.

## [0.1.0] — 2026-04-03

### Added

- Initial release: native Node.js addon wrapping the Rust `polynomial` crate via `node-bridge` N-API FFI.
- Exposes all twelve polynomial operations as free functions (not a class):
  - `normalize(poly)` — strip trailing near-zero coefficients
  - `degree(poly)` — index of the highest non-zero coefficient
  - `zero()` — the zero polynomial `[0.0]`
  - `one()` — the one polynomial `[1.0]`
  - `add(a, b)` — term-by-term addition
  - `subtract(a, b)` — term-by-term subtraction
  - `multiply(a, b)` — polynomial convolution
  - `divmodPoly(dividend, divisor)` — long division returning `[quotient, remainder]`
  - `divide(a, b)` — quotient only
  - `modulo(a, b)` — remainder only
  - `evaluate(poly, x)` — Horner's method evaluation at a point
  - `gcd(a, b)` — Euclidean GCD of two polynomials
- `std::panic::catch_unwind` used to turn Rust panics (e.g. divide-by-zero) into JS exceptions.
- Full TypeScript declarations in `index.d.ts`.
- 35+ unit tests in `tests/polynomial_native.test.ts` using Vitest.
- `BUILD` file for integration with the repo's Go-based build tool.
