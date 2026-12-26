### Fixed — emitted Electron project pins a patched electron and concurrently

- `electron` moves from 43.8.0 to 43.8.1 (GHSA-jr5w-w6x2-84p9).
- `concurrently` moves from 10.0.4 to 10.0.6, the first release that no longer
  pins a `shell-quote` affected by GHSA-pqg4-j6r4-53mv (critical).
