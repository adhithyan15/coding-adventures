# Changelog

All notable changes to `@coding-adventures/forme-authoring-publish` are recorded
here.

## Unreleased

- Migrate test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and native `node --test --experimental-transform-types --experimental-test-coverage` (95% line / 90% branch / 95% function thresholds) with `tests/resolve-ts.mjs`; BUILD and BUILD_windows install and build test-bootstrap first, then run `npm run build` and `npm test`. Test count unchanged (21). `vi.fn` mocks become test-bootstrap `fn`.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

## 0.1.0 — 2026-10-04

### Added

- Added an exact-revision authoring publication coordinator over the existing
  FM08 manifest, verified content reader, and reviewed target boundary.
- Added closed target review data, canonical manifest identity attribution,
  full content preflight, and exact-revision durable acknowledgement.
- Added fail-closed cancellation, overlap rejection, idempotent preparation
  retirement, redacted diagnostics, and poisoned retry after uncertain
  external, cleanup, or persistence outcomes.
- Added hostile-input and lifecycle tests with 97%+ statements, 99%+ lines,
  100% functions, and 90%+ branch coverage.
- Hardened synchronous adapter re-entry and replaced the raw builder store with
  a revocable manifest-restricted wrapper that re-verifies every target read.
- Reserved publication admission before session inspection, rejected proxy and
  accessor-backed boundaries with bounded schema snapshots, and made concurrent
  disposal share one cleanup settlement.
- Reused the core's exact opaque revision validator across snapshot, staleness,
  and durable-record phases so a deployed token cannot fail only at persistence.
- Treated resolved preparations without a capturable own retirement method as
  indeterminate cleanup and poisoned retry instead of allowing resource overlap.
