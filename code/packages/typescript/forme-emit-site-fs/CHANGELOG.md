# Changelog

## Unreleased

### Changed

- Migrate test suite from Vitest to `@coding-adventures/test-bootstrap` and native `node --test --experimental-transform-types` with `tests/resolve-ts.mjs` and `--experimental-test-coverage` (`--test-coverage-lines=80`).
- Add `BUILD_windows` matching `BUILD`.
- Raise the whole-site in-memory safety bounds so large static sites (the
  ~2,150-page products site) fit: aggregate UTF-8 page content 32 MiB to
  256 MiB, aggregate usage entries 65,536 to 1,048,576. The 16 MiB per-page
  and 65,536-page caps are unchanged, the limits stay finite, and the
  overflow-safe subtraction budget check and error message shapes are
  unchanged.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

### Fixed

- Drain live page and asset inputs concurrently before asset-dependent page
  rewriting, avoiding a bounded sibling-stream deadlock at 128 shared-source
  pages. Page snapshots now have explicit page-count, per-page/aggregate UTF-8
  byte, aggregate nested-usage, and FM05 package-name safety limits.

### Added

- Verify `RenderedPage.usedIslands` against exact island-module asset uses,
  emit fingerprinted external module tags, and preserve those IDs in deploy
  routes.
- Prune unreferenced `script` assets while preserving the zero-JavaScript path
  for static pages.

### Security

- Require descriptor-only canonical bounded provenance for every page and
  reject legacy source-only or forged plugin output before materialization.
- Reject missing, duplicate, non-script, non-JavaScript-MIME, or usage-list
  mismatches before materializing an interactive page. Recompute reviewed
  script SHA-256 bindings, snapshot bounded page usage, and reject exact or
  portable case/Unicode-normalization output-path collisions before writes.

## 0.2.0 — 2026-09-19

### Added

- Typed `Stream<RenderedPage>` plus named `Stream<Asset>` fan-in.
- Deterministic SHA-256 asset filenames, placeholder rewriting, static file
  writes, `DeployAssetEntry` records, and complete artifact build identities.
- A normalized `publicPathPrefix` for project-site deployments such as GitHub
  Pages, with per-segment URL encoding.
- Collision, unresolved-reference, malformed-path, byte-length, and
  cancellation diagnostics before or during materialization.
- Explicit side-effect replay from a validated `DeployArtifact`, including
  portable-path and byte validation plus fresh-process output restoration.
- Symlink-safe canonical containment and exclusive temporary-file publication
  for both normal materialization and replay.
