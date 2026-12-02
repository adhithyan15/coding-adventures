# Changelog

## Unreleased

- Migrate test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and native `node --test` with `--experimental-test-coverage`.
- Add conditional package `exports`, `tsconfig.test.json`, and `tests/resolve-ts.mjs`.

- Make the Windows build recipe use portable `cmd.exe` commands so the
  package and its cryptographic prerequisites run in repository CI.

## 0.1.0

- Add the TypeScript D18P definition/state/header/cursor codecs.
- Add the injected atomic channel store and deterministic memory backend.
- Add structural originator/receiver roles and shared-fixture conformance.
