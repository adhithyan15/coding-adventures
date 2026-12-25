# Changelog

## 2026-12-25 (Security: jsdom no longer runs markup scripts in tests)

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. The vitest config now sets `"outside-only"`. Test-only; no
  dependency or lockfile change.
- Added `tests/jsdom-scripts-off.test.ts`, a negative control that fails under
  vitest's default.

## Unreleased

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.
- **Security:** `jsdom` `^31.1.0` (was `^25.0.0`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

## 0.1.0

Initial release. Vanilla-DOM strict-Flux runtime for Mosaic UI's HTML emitter, per `code/specs/UI33-rewrite-unified-architecture.md`.

### Added

- `MosaicAction<State>` interface + `isMosaicAction(value)` type guard.
- `MosaicStore<State>` with `dispatch`, `state`, `subscribe(selector, callback, equality?)`, `select(selector)`.
- `Middleware<State>`, `composeMiddleware(arr)` (with throw isolation), `loggerMiddleware()`.
- `createSelector(...inputs, combiner)` — memoised derived-state combinator.
- `devToolsMiddleware(options?)` — publishes UI33-rewrite §8 events via `window.postMessage` (with `ws://localhost:9229` fallback).
- Vanilla-DOM binding helpers:
  - `bindText(el, store, selector)` — `textContent`
  - `bindAttr(el, attrName, store, selector)` — HTML attribute (null removes)
  - `bindClass(el, className, store, predicate)` — CSS class toggle (multi-class via space-separated names)
  - `bindStyle(el, prop, store, selector)` — inline style property (null removes)
  - `bindList(container, store, listSelector, keyFn, renderItem)` — key-based child reconciliation preserving DOM identity for stable keys

### Notes

- Same core types as `mosaic-flux-react`. The packages are deliberately standalone to avoid coupling release cadences while the design is settling. A future `mosaic-flux-core` may extract the shared code.
- Zero runtime dependencies.
- Tested in jsdom via vitest.
- Designed as the target for the upcoming Mosaic UI HTML codegen (UI33r-E-html phase).
