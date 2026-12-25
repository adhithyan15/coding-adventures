# Changelog — engram-electron

## Unreleased

### Security

- **Security:** the lockfile resolves `semver` 7.8.6 (was 7.8.5, and 7.7.4
  under `app-builder-lib`), 6.3.2 (was 6.3.1) and 5.7.3 (was 5.7.2),
  clearing GHSA-rfgr-cjwv-66j6 (moderate: denial of service through a slow
  regular expression in range parsing). `package.json` gains an override for
  `semver` ranges below 7.8.6, because `app-builder-lib` pins `~7.7.3`,
  which has no patched release. Development dependency only.
- **`package.json` / `package-lock.json`** — added `"overrides": { "minimatch@>=7.0.0 <11.0.1": "^11.0.9" }`
  and regenerated the lockfile so `minimatch` resolves to `11.0.9` (patching
  `GHSA-g3hv-75wg-m249` across `electron-builder` / `@electron/universal` /
  `app-builder-lib`). `npm audit` reports 0 vulnerabilities.

### Added

- **`tests/dependency-security.test.mjs`** and **`tests/main.test.mjs`** —
  native `node --test` suite with `--experimental-test-coverage` verifying
  the `minimatch` override and lockfile floors, `electron >= 43.8.1`,
  registry-only integrity hashes, window `webPreferences` hardening
  (`nodeIntegration: false`, `contextIsolation: true`), dev/prod URL loading,
  and platform lifecycle handlers.
- **`BUILD_windows`** — Windows build recipe matching `BUILD`'s leaf-to-root
  transitive dependency installation, `engram-app` build, TypeScript
  compilation, and `npm test`.

### Changed

- **`BUILD_windows`** — install and build the shared TypeScript test-bootstrap
  prerequisite before building the dependent app and Electron wrapper.
- **`electron/main.ts`** — factored `DEFAULT_WINDOW_OPTIONS`,
  `rendererIndexPath()`, `createWindow()`, and `registerAppLifecycle()` and
  guarded top-level `app.whenReady()` auto-registration so compiled
  `dist-electron/main.js` can be imported and tested directly under Node.
- **`BUILD`** — updated to run `npm ci --quiet`, `npm run build`, and
  `npm test`.

## 0.2.0 — 2026-03-25

Initial release of the standalone Electron wrapper.

### Added

- **`electron/main.ts`** — Electron main process. Dev mode loads Vite dev server
  (`VITE_DEV_SERVER_URL`). Prod mode loads `renderer/index.html` (the engram-app
  Vite build, copied by the BUILD step).

- **`electron-builder.yml`** — packages `renderer/` + `dist-electron/` into
  platform installers: macOS (dmg + zip), Windows (nsis + portable), Linux (AppImage).

- **`BUILD`** — installs all transitive deps, builds engram-app, copies `dist/` to
  `renderer/`, compiles the main process.

### Extracted from `engram-app` 0.1.0

The Electron configuration and `electron/` directory previously lived in
`engram-app`. Splitting them out lets `engram-app` be deployed as a plain web
app (GitHub Pages) while this package handles native desktop distribution.
