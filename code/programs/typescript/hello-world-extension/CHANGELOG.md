# Changelog

## Unreleased

### Security

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.

### Changed
- Migrated off Vitest + jsdom onto Node's built-in test runner plus `@coding-adventures/test-bootstrap` (spec B06 Phase 1). `vitest.config.ts` and the `jsdom` devDependency removed; `tests/resolve-ts.mjs` added.
- Dependency inversion: `initPopup(info, resolveApi)` now receives the popup element (narrow `InfoTarget` contract) and the browser-API resolver as parameters instead of reading `document` and the `chrome`/`browser` globals. The DOM/global wiring (`DOMContentLoaded` listener) moved to the new boundary module `src/popup/main.ts`, which `popup.html` now loads; Vite still bundles it to `popup.js`.
- New pure `src/lib/select-api.ts` (`selectBrowserAPI(scope)`) holds the `browser`-over-`chrome` precedence rule so tests pass plain objects instead of mutating globals.
- Tests: 5 before, 7 after (all 5 original assertions kept against fakes; 2 added for `selectBrowserAPI`). Line coverage of `src/` (excluding the service worker and `main.ts` boundary) 100% against an 80% gate. BUILD runs `npm test`; `BUILD_windows` added.

## 0.1.1 — 2026-03-29

### Added
- Multi-browser build script (`npm run build:release`) producing `dist/chrome/`, `dist/firefox/`, `dist/safari/`
- GitHub Actions release workflow — push a tag `hello-world-extension-v*` to get downloadable zip files for each browser

## 0.1.0 — 2026-03-29

### Added
- Popup UI with "Hello World" greeting and extension runtime info
- Background service worker that logs on extension install
- Cross-browser support via browser-extension-toolkit shim
- Dark mode support (follows system preference)
- Vite build configuration for extension bundling
- Unit tests for popup initialization logic
