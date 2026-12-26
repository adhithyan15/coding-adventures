## Unreleased

- Fix the test suite against test-bootstrap 0.5's built-in `.rejects`,
  `.resolves` and `toMatchObject`: `tests/support.ts` re-exports test-bootstrap's
  `expect` instead of assigning its own matchers onto it, which threw
  "Cannot set property rejects of #<Expectation> which has only a getter" once
  those became getters. Same 42 tests; this unblocks the deploy workflows'
  "Prove filesystem rollback contract" step.
- BREAKING: `publishFilesystemSite`, `inspectFilesystemSite` and
  `prepareFilesystemPublication` now require a `filesystem: FilesystemPort`
  option. The library no longer imports `node:fs` (CLAUDE.md rule 17); the real
  binding is `createNodeFilesystemPort()` from the new `./node` subpath, wired
  explicitly by `forme-cli`.
- The port is a hand-written interim bridge shaped after the D21 fs actions;
  replace it with the D21a generated fs capability when available. Updated
  `required_capabilities.json` justification accordingly.
- Migrate tests from Vitest module mocking to `node:test` via
  `@coding-adventures/test-bootstrap` with a data-driven fault-plan wrapper
  around the real node port (same 42 cases and assertions); drop `vitest`,
  `@vitest/coverage-v8` and `vitest.config.ts`; add `BUILD_windows`. This
  supersedes the 30 s `testTimeout`/`hookTimeout` raise from #21771: `node:test`
  has no per-test timeout by default, so the Windows CI case that ran just over
  Vitest's 5,000 ms default no longer has a budget to exceed. The assertions are
  unchanged.

