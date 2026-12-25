### Fixed: the emitted Electron project pins a patched Electron

- The emitted Electron `package.json` now pins `electron` 43.10.1 instead of
  43.8.0. 43.8.0 is in the vulnerable range of GHSA-jr5w-w6x2-84p9 (eMudhra
  intermediate certificate mitigation, `>=43.0.0-alpha.1 <43.8.1`).
- 43.10.1 is the newest release on the 43 line, so the major version does not
  change.
