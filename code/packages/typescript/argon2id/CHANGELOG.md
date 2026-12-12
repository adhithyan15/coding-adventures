# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, added `BUILD_windows`, updated `package-lock.json` to build `@coding-adventures/test-bootstrap` and `@coding-adventures/blake2b` first, and added `.gitignore`.

## 0.1.0 — 2026-04-19

- Initial release: pure-TypeScript argon2id (RFC 9106).
- One-shot API: `argon2id(...)` returns raw bytes, `argon2idHex(...)` returns lowercase hex.
- Supports optional secret key (`K`) and associated data (`X`).
- Implements RFC 9106 v1.3 only (the live version).
- Tests: RFC 9106 §5 canonical vector plus parameter-edge suite.
