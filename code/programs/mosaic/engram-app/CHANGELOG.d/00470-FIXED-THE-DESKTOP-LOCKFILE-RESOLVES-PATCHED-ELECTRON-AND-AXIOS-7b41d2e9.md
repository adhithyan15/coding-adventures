### Fixed: the desktop lockfile resolves a patched Electron and axios

- The Mosaic emitter now pins `electron` 43.10.1, so
  `npm/electron/package-lock.json` moves from 43.8.0 with it. This clears
  GHSA-jr5w-w6x2-84p9 in the runtime that ships inside the desktop app.
- `axios`, a development dependency reached through `wait-on`, moves from
  1.20.0 to 1.22.0, clearing GHSA-6746-99mh-37fc (fixed in 1.21.0) and
  GHSA-26pv-57r2-4g6r (fixed in 1.22.0). Its own dependencies
  move with it: `follow-redirects` 1.16.1 to 1.16.3, and `proxy-from-env` is no
  longer needed.
- The lock was updated in place from the newly emitted `package.json`, so no
  unrelated entry moved.
