# Changelog — conduit-hello (TypeScript)

## [Unreleased]

### Changed

- Migrated tests from Vitest (`vitest`, `vitest.config.ts`) to `@coding-adventures/test-bootstrap` and
  Node's native test runner (`--experimental-transform-types`, `--test-coverage-lines=80`, coverage
  scoped to `app.ts`). BUILD / BUILD_windows run `npm test`. Tests 15 -> 16.
- The route table moved from `hello.ts` into `app.ts` as `buildHelloApp(writeLine)`; the after-filter's
  access log goes through the injected `writeLine`. `hello.ts` (the application boundary) wires stdout
  and the real server. The test now exercises the real route table instead of a hand-copied duplicate.
- Still an end-to-end test over a real loopback server (the route dispatch lives in the native addon,
  so there is no in-process dispatch to fake); only the stdout access log is injected.

### Fixed

- The relative import of `typescript/conduit/src` in `hello.ts` had one `..` too many; corrected.

- `BUILD_windows` now runs the tests on Windows (same steps as the Unix `BUILD`), now that `typescript/conduit` builds its native addon there, instead of skipping.

### Fixed

- Added a `BUILD_windows` skip stub. The program needs `typescript/conduit`'s
  native addon, which conduit's own `BUILD_windows` does not build on Windows,
  so its tests failed with `Cannot find module '../conduit_native_node.node'`.

## [0.1.0] — 2026-04-25

### Added

Initial release — demo program for the WEB05 TypeScript Conduit port.

- `hello.ts` — 8-route Express-style demo: root HTML, named capture JSON,
  POST echo, 301 redirect, halt(403), 503 before filter, error handler, 404.
- `tests/conduit_hello.test.ts` — 15 integration tests via real TCP.
