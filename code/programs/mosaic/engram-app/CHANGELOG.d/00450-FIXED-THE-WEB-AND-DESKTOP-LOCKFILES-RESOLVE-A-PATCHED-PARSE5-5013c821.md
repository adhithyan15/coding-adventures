### Fixed — the web and desktop lockfiles resolve a patched parse5

- The Mosaic emitters now pin `jsdom` 31.3.0, so `npm/web/package-lock.json` and
  `npm/electron/package-lock.json` move with it and resolve `parse5` 8.1.1
  (GHSA-wp8c-jm64-5g84). Each lock was updated in place from the newly emitted
  package.json, so only the jsdom subtree moved.
