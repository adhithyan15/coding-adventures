# Changelog — @coding-adventures/forme-deploy-runner-fs-adapter

## Unreleased

- Raise the vitest `testTimeout` and `hookTimeout` to 30 s. The suite does real
  filesystem work, and on loaded Windows CI runners one case,
  "publishes changed bytes even when the old file has the same size", took
  5,234 ms and then 5,232 ms, just over the 5,000 ms default. The assertions
  are unchanged; only the time budget grows.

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
