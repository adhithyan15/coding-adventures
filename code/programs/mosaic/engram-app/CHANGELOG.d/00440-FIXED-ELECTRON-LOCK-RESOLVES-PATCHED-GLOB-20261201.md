### Fixed — the desktop lock resolves patched glob 14.0.6

`npm/electron/package-lock.json` and `scripts/build-electron.sh` now resolve
patched `glob` 14.0.6, eliminating Dependabot alert `#8212`
(`GHSA-qxr8-q827-836c`, affecting `glob >=13.0.5 <=14.0.5`) and
`GHSA-3g3m-2fjr-6pw4` (`>=9.0.0 <13.0.7`):

- `scripts/build-electron.sh` bumps `@electron/asar` from `4.3.0` to `4.3.2`
  (published 2026-11-12, clearing the seven-day `--before` floor; natively
  depends on `glob@^14.0.2`) and injects
  `"overrides": {"glob@>=9.0.0 <=14.0.5": "^14.0.6"}` into the emitted
  `package.json` so `config-file-ts` (`glob@^10.3.12`) also dedupes onto
  hoisted `node_modules/glob@14.0.6` while leaving legacy `glob` 7.x/8.x
  callback consumers untouched.
- `npm/electron/package-lock.json` was regenerated incrementally under npm 11
  with `--ignore-scripts` and the seven-day `--before` floor, preserving all
  20 `libc` platform selector entries and keeping all other dependencies intact.
- `tests/npm_lockfiles.rs` now verifies that `build-electron.sh` and
  `npm/electron/package-lock.json` keep matching `overrides` and that no `glob`
  entry in the Electron lockfile falls inside `>=9.0.0 <=14.0.5`.
- Other pre-existing advisories in `npm/electron/package-lock.json` remain
  untouched (`cross-spawn` 7.1.0 is inside the seven-day `--before` floor;
  `electron` 43.8.0 and `concurrently` 10.0.4 are pinned in
  `mosaic-package-artifact-builder`; `electron-builder` 26.x adds
  `electron-winstaller` with an install script).
