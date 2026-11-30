# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, `BUILD_windows`, and `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## [0.3.0] - 2026-08-08

### Added

- Typed Level 3 Vault lease, direct-delivery, and release APIs.
- Strict Vault parameter/result validation and redaction-safe opaque lease
  receipts.

## [0.2.0] - 2026-08-03

### Added

- Level 2 `defineAgent` registration for one-file TypeScript agents.
- Injected `SimpleAgentRuntime` with receive, handler, publish, acknowledge
  ordering and fail-closed UTF-8/output validation.

## [0.1.0] - 2026-08-03

### Added

- Strict line-delimited JSON-RPC transport for the D18 host protocol.
- Level 3 `channel_read`, `channel_write`, and `channel_ack` APIs.
- Lossless integer and binary-payload decoding with fail-closed validation.
