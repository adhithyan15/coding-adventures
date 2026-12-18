# Changelog

All notable changes to `@coding-adventures/forme-authoring-preview` are recorded
here.

## Unreleased

### Changed

- **Breaking:** `createAuthoringPreview` now requires a `scheduler` option
  (`Scheduler { setTimeout(fn, ms): TimerHandle; clearTimeout(handle): void }`).
  The coordinator no longer calls the global `setTimeout`/`clearTimeout`
  itself; the debounce runs on whatever scheduler the caller injects.
- Added `createSystemScheduler()` (`src/system-scheduler.ts`), the real
  `globalThis.setTimeout` adapter, for the application boundary. The
  `forme-shell-desktop` product path now passes it explicitly.
- Declared the `time:sleep` capability for that adapter in
  `required_capabilities.json`.
- Tests moved from Vitest to `node:test` plus
  `@coding-adventures/test-bootstrap` (B06 phase 1). Fake timers are gone: tests
  inject a deterministic `ManualScheduler` (virtual time, `advance(ms)`,
  `pending()`) that implements the `Scheduler` interface. 38 original cases
  kept, 11 added (scheduler wiring with spies and `expectCallOrder`, dispose
  clears the timer, missing scheduler rejected, fake and adapter self-tests);
  49 total. `vitest`, `@vitest/coverage-v8` and `vitest.config.ts` removed;
  coverage thresholds (lines 95, branches 90, functions 95) now enforced by
  the Node runner.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

## 0.1.0 — 2026-10-03

### Added

- Added an exact-revision coordinator that snapshots validated durable
  authoring state and delegates isolated project materialization to a narrow
  host boundary.
- Routed every prepared revision through the existing FM03
  `Orchestrator.watch` path and FM07 static-artifact conversion rather than a
  second renderer.
- Added bounded edit coalescing, superseded preparation and build
  cancellation, idempotent cleanup, and disposal.
- Preserved the last good artifact set across failed, cancelled, malformed, or
  superseded builds while reporting active and last-good revisions separately.
- Added closed, capped, redacted diagnostic records and defensive handling for
  hostile or malformed host results.
- Added a generation-bound synchronous publisher commit gate, bounded immutable
  artifact snapshots, exact identifier rejection, and shared concurrent
  disposal so stale or malformed host activity fails closed.
- Hardened production `Session` accessor snapshots, typed-array intrinsic
  sizing/copying, portable path collisions, proxy rejection, watch-retirement
  failures, private watch and publisher cancellation races, frozen idle-stream
  cleanup, poisoned retirement, intrinsic host-function dispatch, and
  commit-time last-good attribution.
- Added adversarial lifecycle tests with 95%+ statement, 99%+ line, 100%
  function, and 90%+ branch coverage.
