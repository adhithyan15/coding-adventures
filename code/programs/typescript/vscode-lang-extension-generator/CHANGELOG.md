# Changelog

All notable changes to `vscode-lang-extension-generator` are documented
in this file.

## Unreleased

- **Security:** the lockfile resolves `semver` 7.8.6 (was 7.8.4), clearing
  GHSA-rfgr-cjwv-66j6 (moderate: denial of service through a slow regular
  expression in range parsing). `package.json` is unchanged. Development
  dependency only.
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

## 0.2.0 - Spec-driven flow

- Added `--language-spec <path>` flag that consumes the JSON document
  produced by each language's `<lang>-spec-dump` binary (twig-spec-dump,
  etc.).  The generator now reads `languageId`, `languageName`,
  `fileExtensions`, `keywords`, `lineComment`, and `blockComment`
  straight from the compiled lexer/parser rlibs — no manual flag-passing
  needed when a spec is available.
- All other CLI flags became optional overrides when `--language-spec`
  is set.
- Hardened security: validators reject quotes, backticks, backslashes,
  newlines, `${}` substitution markers in `languageName`/`description`;
  validators restrict `lspBinary`/`dapBinary` to alphanumerics + `_./-`.
  All user-controlled values flow through `JSON.stringify` before
  embedding in generated TypeScript source (defense-in-depth).  TOCTOU
  on writes converted to noisy errors via `flag: "wx"`.
- Generated BUILD scripts are POSIX-compatible (no `set -euo pipefail`,
  no bash shebang) so they run cleanly under dash on Ubuntu CI.
- 94 unit + smoke + integration tests; ~98% coverage.

## 0.1.0 - Initial release

- Generates VS Code extensions wrapping LSP and/or DAP servers for
  any language built on the LANG-VM pipeline.
- Both capabilities ship in one extension (the rust-analyzer / Pylance
  pattern) so users install one thing.
- LSP-only, DAP-only, and combined configurations all supported.
- Optional minimal TextMate grammar from a `--keywords` list.
- Deterministic output: identical inputs produce byte-identical files.
- Spec: `code/specs/LS04-vscode-extension-generator.md`.
