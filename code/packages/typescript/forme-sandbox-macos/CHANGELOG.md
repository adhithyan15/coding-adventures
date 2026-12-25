# Changelog

## Unreleased

- **Security:** the lockfile resolves `semver` 7.8.6 (was 7.8.5), clearing
  GHSA-rfgr-cjwv-66j6 (moderate: denial of service through a slow regular
  expression in range parsing). `package.json` is unchanged. Development
  dependency only.
- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.14 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

## 0.1.0 — 2026-10-01

- Added the `forme-macos-v1` exact-snapshot native launcher.
- Added deny-default Seatbelt enforcement, rlimits, trusted RSS monitoring,
  single-process policy, and private readiness attestation.
- Added passing platform probes for filesystem, network, process, memory, and fd denial.
- Added post-Seatbelt digest verification, explicit snapshot write denial,
  trusted runtime dependency roots, RSS/wall-clock watchdogs, and a stable
  `kqueue` parent-death watcher.
- Added deterministic Homebrew runtime-root derivation coverage.
- Limited loaded-image discovery to macOS so cross-platform policy validation
  does not collect an unused, slow host diagnostic report.
