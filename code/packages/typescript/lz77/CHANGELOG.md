# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed

- Tests now import `describe`, `it` and `expect` from our own `@coding-adventures/test-bootstrap` (a new in-repo dev dependency) instead of `node:test` and `node:assert`. The same 39 tests run, with every assertion kept. `BUILD` builds test-bootstrap first.
- The coverage gate is raised from 80% of lines to at least 95% of lines and 95% of branches. The new `tests/coverage_gate.mjs` also fails when a source file is missing from the coverage report, so an empty measurement cannot pass as 100%.
- The gate also rejects `node:coverage` comments in `src/`, anything but comments and re-exports in the unmeasured `src/index.ts`, and a set of `tests/**/*.test.ts` files that differs from the gate's list. `npm test` now runs the gate.
- After the tests, the gate reads a TAP report and requires no failed, cancelled, skipped or todo test, and passing test names equal to the new `tests/expected-tests.txt`. An early `process.exit(0)` no longer passes.\n- The gate also rejects symlinks and non-`.ts` files in `src/`, `@ts-ignore`, `@ts-nocheck` and `@ts-expect-error` there (in any letter case, as TypeScript reads them), quotes inside `src/index.ts` export braces, and duplicate coverage records.\n- `tsconfig.test.json` emits source maps, so coverage is reported against `src/lz77.ts`.

### Security

- Hardening (CWE-789): deserialiseTokens clamps the untrusted header count to the complete tokens present instead of looping over the claimed count (no preallocation existed, so not a crash, but iteration no longer depends on the claim). decode stops at an invalid (zero or too-large) offset instead of pushing undefined bytes.
- Added tests/hostile_headers.test.ts (wired into the npm test scripts): hostile headers checked for bounded time, plus round trips over every byte string of length <= 2 and a seeded random sample.

## [0.1.0] - 2026-04-11

### Added

- Initial implementation of LZ77 encoding/decoding (CMP00 specification)
- Streaming API: `encode` and `decode` for token stream manipulation
- One-shot API: `compress` and `decompress` for Uint8Array I/O
- Fixed-width 4-byte token serialisation using DataView (big-endian)
- `Token` interface with `offset`, `length`, `nextChar` fields
- `token()` factory function for constructing tokens
- `serialiseTokens` and `deserialiseTokens` exported for testing
- Byte-by-byte copy in `decode` handles overlapping matches correctly
- 33 tests, 0 failures
