- **`package.json` / `package-lock.json`** — added `"overrides": { "minimatch@>=7.0.0 <11.0.1": "^11.0.9" }`
  and regenerated the lockfile so `minimatch` resolves to `11.0.9` (patching
  `GHSA-g3hv-75wg-m249` across `electron-builder` / `@electron/universal` /
  `app-builder-lib`). `npm audit` reports 0 vulnerabilities.

### Added

