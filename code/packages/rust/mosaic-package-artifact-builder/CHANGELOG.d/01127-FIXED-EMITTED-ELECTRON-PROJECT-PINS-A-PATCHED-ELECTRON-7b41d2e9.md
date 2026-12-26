### Fixed: the emitted Electron project pins the newest Electron on the 43 line

- The emitted Electron `package.json` now pins `electron` 43.10.1 instead of
  43.8.1. Both are outside the vulnerable range of GHSA-jr5w-w6x2-84p9
  (`>=43.0.0-alpha.1 <43.8.1`).
- 43.10.1 is the newest release on the 43 line that had passed the seven-day
  cooldown, so the major version does not change.
