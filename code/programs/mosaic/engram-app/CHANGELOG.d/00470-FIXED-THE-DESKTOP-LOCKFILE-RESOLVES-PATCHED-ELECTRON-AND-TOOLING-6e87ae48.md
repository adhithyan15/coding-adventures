### Fixed — the desktop lockfile resolves a patched electron and tooling

- `npm/electron/package-lock.json` moves `electron` to 43.8.1
  (GHSA-jr5w-w6x2-84p9) and `concurrently` to 10.0.6, following the emitter.
- Transitive updates inside the existing ranges: `axios` 1.22.0, `cross-spawn`
  7.1.2, `follow-redirects` 1.16.3, `joi` 18.3.2, `semver` 7.8.6 and
  `shell-quote` 1.12.0, `minimatch` 11.0.16 (two locations) and
  `@isaacs/nonrecursive-glob-match` 1.1.7. No new package names; `proxy-from-env` leaves the tree.
- This is a stopgap. The 14 advisories left in the lockfile are all in the
  electron-builder 25 tree. They are not chased here, because Engram is leaving
  Electron for the Mosaic native hosts (spec UI93).
