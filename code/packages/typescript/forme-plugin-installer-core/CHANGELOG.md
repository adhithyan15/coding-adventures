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

## 0.1.0 — 2026-09-30

- Add bounded defensive preparation of complete plugin path-and-byte snapshots.
- Validate manifests, selected runtime entries, referenced schemas, signatures,
  trust roots, reviewed grants, and capability templates before filesystem IO.
- Generate deterministic manifest-bound `grants.toml` authority snapshots.
- Restrict verified trust to minimal distributions fully bound by the current
  manifest-plus-selected-entry signature contract.
- Add exclusive same-root locking, private staging, byte-for-byte verification,
  atomic replacement, rollback, immutable mode, cancellation, and exact no-op
  reinstalls.
- Reject unsafe roots and targets, links, non-regular files, identity changes,
  path collisions, and unbounded package or filesystem scans.
- Bound grant preprocessing, package topology, destination names, and existing
  directory-only trees; reserve the full case-folded `grants.toml` namespace.
- Use reversible URI capability path expansion for drive letters, backslashes,
  whitespace, controls, and non-ASCII bytes without POSIX path aliasing.
- Reject shared-writable POSIX roots and existing trees, require an explicit
  Windows root-and-tree ACL verifier, and bind every transaction directory to
  the root owner and filesystem.
- Detect exact and case-folded file/ancestor collisions independent of input
  order before any filesystem operation.
- Allow the bounded 8,195-entry defensive scan test sufficient time on Windows
  hosted runners.
