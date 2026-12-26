### Changed: the desktop lockfile resolves Electron 43.10.1

- The Mosaic emitter now pins `electron` 43.10.1, so
  `npm/electron/package-lock.json` moves from 43.8.1 with it.
- The lock was updated in place from the newly emitted `package.json`, so no
  other package moved.
