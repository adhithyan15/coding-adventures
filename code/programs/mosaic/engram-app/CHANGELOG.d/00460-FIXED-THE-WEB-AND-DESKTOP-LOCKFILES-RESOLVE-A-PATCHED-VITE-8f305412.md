### Fixed — the web and desktop lockfiles resolve a patched vite

- The Mosaic emitters now pin `vite` 7.3.8, so `npm/web/package-lock.json` and
  `npm/electron/package-lock.json` move from 7.3.7 with them. This clears the
  critical advisory GHSA-p4f5-76q4-ffq7 (remote code execution through a Vite
  dev server exposed to the network). Each lock was updated in place from the
  newly emitted package.json, so only the `vite` entry moved.
