## Unreleased

- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.
- `BUILD` no longer installs `test-bootstrap`: `directed-graph` stopped
  naming it as a dev dependency, so it is no longer a prerequisite and the
  build tool rejected the reference as undeclared.

- Rewrite `BUILD_windows` for `cmd.exe`. The build tool runs every line
  through `cmd /C`, but the file was written as a PowerShell script, so its
  first line (`$ErrorActionPreference = 'Stop'`) failed and the package could
  never build on Windows. It now installs its `file:` deps with
  `npm install --prefix`, the same pattern as `language-ladder`.

