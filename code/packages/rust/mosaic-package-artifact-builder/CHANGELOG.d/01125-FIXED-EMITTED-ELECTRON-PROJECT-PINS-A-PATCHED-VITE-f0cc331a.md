### Fixed: the emitted Electron project pins a patched vite

- The emitted Electron `package.json` now pins `vite` 7.3.8 instead of 7.3.7.
  7.3.7 is affected by GHSA-p4f5-76q4-ffq7 (critical: remote code execution
  through a dev server exposed to the network), and 7.3.8 is patched.
- No builder source changed: the version comes from `mosaic-emit-react`'s
  `pinned_vite` default, which the Electron emitter inherits.
