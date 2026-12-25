# Changelog

All notable changes to the Journal App will be documented in this file.

## [Unreleased]

### Security

- **Security:** the lockfile resolves `semver` 7.8.6 (was 7.8.5, and 7.7.4
  under `app-builder-lib`), 6.3.2 (was 6.3.1) and 5.7.3 (was 5.7.2),
  clearing GHSA-rfgr-cjwv-66j6 (moderate: denial of service through a slow
  regular expression in range parsing). `package.json` gains an override for
  `semver` ranges below 7.8.6, because `app-builder-lib` pins `~7.7.3`,
  which has no patched release. Development dependency only.
- `jsdom` `^31.1.0` (was `^25.0.0`) so the test tree resolves
  `parse5` 8.1.1 or later, clearing GHSA-wp8c-jm64-5g84 (high: denial of
  service). Test dependency only. jsdom 31 needs Node `^22.22.2`,
  `^24.15.0` or `>=26`; CI uses 22.23.5.

### Changed

- `main.tsx` now passes `globalThis.indexedDB` as the second argument to
  `IndexedDBStorage`, which takes its IndexedDB factory by injection instead of
  reading the global (Vitest-exit wave 41). Behaviour is unchanged: when the
  factory is missing, `open()` still rejects and the app falls back to
  `MemoryStorage`.
- Migrated unit and React component tests from `vitest` / `@vitest/coverage-v8` /
  `@testing-library/jest-dom` to `@coding-adventures/test-bootstrap` and Node's
  built-in test runner (`node --import=./test/setup.mjs --test`), adding
  `test/loader.mjs`, `test/setup.mjs`, and `src/__tests__/test-utils.ts`, and
  removing `vitest.config.ts`.
- Added `BUILD_windows` and updated `BUILD` to install and build
  `@coding-adventures/test-bootstrap` and run `npm run build` + `npm test`.
- No longer released. `release-journal.yml` now releases the Mosaic Journal
  (`code/programs/mosaic/journal-app`, J5e of #14416), so this app's Electron
  build and its `journal-v*` tag-push trigger are gone. That release never
  ran: no `journal-v*` tag was ever pushed. The app's code, its
  `electron-builder.yml` and its local `electron:build` script are unchanged
  and still work. Deleting the app is a separate decision.

### Security

- Added an npm `overrides` rule for `cross-spawn@>=7.0.0 <7.1.2` (`^7.1.2`)
  so `cross-env` and `electron-builder` transitive dependencies no longer pull
  vulnerable `cross-spawn` 7.0.6 (`GHSA-ghv9-86vm-4v8m`; `npm audit` reports
  0 vulnerabilities).
- Added an npm `overrides` rule for `minimatch@>=7.0.0 <11.0.1` (`^11.0.9`)
  so `electron-builder` transitive dependencies (`app-builder-lib`,
  `@electron/universal`) no longer pull vulnerable `minimatch` 9.x/10.x
  releases (GHSA-g3hv-75wg-m249; `npm audit` reports 0 vulnerabilities).
- Added an npm `overrides` rule for `tar` (`>=8.0.0`, resolving to `8.0.4`) so
  `electron-builder` transitive dependencies (`app-builder-lib`, `node-gyp`) no
  longer pull vulnerable `tar` 7.5.22 (`GHSA-25mm-r35j-6hgm`), and updated `ws`
  to `8.23.1` (`GHSA-37g9-w4hg-h9qr`); `npm audit --audit-level=moderate`
  reports 0 vulnerabilities.

## [0.1.0] - 2026-04-02

### Added

- Initial release of the Journal app
- Entry CRUD (create, read, update, delete)
- Split-pane markdown editor with live GFM preview (150ms debounce)
- Timeline view with entries grouped by date (reverse chronological)
- Read-only entry view with rendered markdown
- Pluggable storage via `@coding-adventures/storage` interface
- Default IndexedDB backend with MemoryStorage fallback
- Welcome seed entry on first visit demonstrating GFM syntax
- Flux state management via `@coding-adventures/store`
- Fire-and-forget persistence middleware
- Electron desktop app wrapper with security defaults
- Dark theme via `@coding-adventures/ui-components`
- i18n support with English locale
- Hash-based routing (works with file:// and GitHub Pages)
- Unit tests for reducer, persistence middleware, and preview pipeline
- Component tests for Timeline, EntryCard, EntryEditor, and EntryView
- GitHub Actions release workflow (`journal-v*` tags)
- GitHub Actions deploy workflow for GitHub Pages
- electron-builder config for macOS (DMG), Windows (NSIS), Linux (AppImage)
