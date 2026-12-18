# Changelog — @coding-adventures/forme-deploy-runner-fs-adapter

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

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

- Exercise disappearing nested-target races with native paths on every
  supported operating system, including Windows.
- Add a zero-write target inspection API for `forme deploy --dry-run`; it
  preflights content and verifies existing target state without locks, staging,
  root creation, or transaction residue.
- Allow callers that already walked a trusted directory chain to bind the
  canonical parent device/inode identity into inspection and publication,
  rejecting a parent swap before staging.

## 0.1.0 — 2026-09-20

Initial FM-B045 release.

### Added

- Complete-tree filesystem publication from strictly validated deploy
  manifests and core-verified content snapshots.
- Private sibling staging, an exclusive per-root lock, a same-parent backup,
  explicit commit/finalize/rollback states, and one-shot publication.
- Write-free exact-tree detection, stale-file and stale-directory pruning,
  cooperative cancellation, retry-safe phased rollback, and deterministic
  cleanup that preserves primary failure diagnostics.
- Streaming existing-tree scans bounded by entry count, nesting depth, and
  portable-path metadata bytes.
- Fail-closed nested-entry race handling and final cancellation checks before a
  prepared transaction can escape to its caller.

### Security

- Reject linked roots, linked path components, non-regular entries, and files
  with multiple hard links before publication.
- Create staging files exclusively, verify canonical containment and exact
  size/digest after writing, and revalidate both stage and target before swap.
- Bind the canonical parent and every transaction-owned directory to its
  device/inode identity before each rename, deletion, or lock release.
- Never mutate an existing file in place or follow a link during content reads,
  staging, replacement, cleanup, or rollback.
