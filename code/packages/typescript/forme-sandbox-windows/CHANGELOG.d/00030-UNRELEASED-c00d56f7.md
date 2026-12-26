## Unreleased

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.
- Give the integration suite's trusted-Python fixture room on a loaded
  Windows runner: the toolcache copy's budget rises from 60 s to 180 s and the
  first Python test's from 75 s to 240 s. Under a full `build (windows-2025)`
  plan (#17972) the copy was killed at 60 s and both Python tests failed.

