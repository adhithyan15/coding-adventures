# Changelog

## 2026-12-25 (Security: jsdom no longer runs markup scripts in tests)

- vitest defaults jsdom to `runScripts: "dangerously"`, which runs `on*`
  handlers and created `<script>` elements found in the test page. jsdom is not
  a sandbox. The vitest config now sets `"outside-only"`. Test-only; no
  dependency or lockfile change.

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

Initial release. Web Component strict-Flux runtime for Mosaic UI per `code/specs/UI33-rewrite-unified-architecture.md`.

### Added

- All core types from `mosaic-flux-html` (duplicated in this package per UI33-rewrite §6.1 "standalone runtimes" policy):
  - `MosaicAction<State>` + `isMosaicAction` guard
  - `MosaicStore<State>` with `dispatch` / `state` / `subscribe` / `select`
  - `Middleware<State>` + `composeMiddleware` + `loggerMiddleware`
  - `createSelector` memoised derived-state combinator
  - `devToolsMiddleware` (postMessage + ws fallback)
  - DOM binding helpers: `bindText` / `bindAttr` / `bindClass` / `bindStyle` / `bindList`
- **`MosaicHostElement<State>` base class** — custom-element base with managed binding lifecycle:
  - `attachShadowIfNeeded()` — idempotent open-shadow attachment
  - `track(unsubscribe)` — register cleanup; auto-disposed on `disconnectedCallback`
  - `dispatch(action)` shortcut delegating to the bound store
  - `connectedCallback` invokes subclass `bindStore(store)` when a store is set
  - `disconnectedCallback` invokes every tracked unsubscribe
  - Setting `element.store = s` after connection triggers rebind (disposes old bindings, calls `bindStore(s)`)
  - Setting `element.store = null` disposes existing bindings
  - Bad unsubscribes are isolated (one throwing unsubscribe doesn't prevent others from running)
- **`defineMosaicElement(tagName, class, options?)`** — idempotent `customElements.define` wrapper. Second call with same tag is a no-op (first definition wins). Throws if `customElements` is unavailable. Module reload / HMR safe.

### Future direction

- v0.2.0 may extract the shared core into `mosaic-flux-core` once all 7 backends ship and the architecture has settled. Until then, the duplicated core is intentional per UI33-rewrite §6.1.

### Tests

- 75 unit tests via vitest (jsdom env)
- Coverage: 92.39% lines / 95.16% branches / 88.88% funcs / 92.39% statements
- `element.ts` (the unique surface) at 100% on every metric
