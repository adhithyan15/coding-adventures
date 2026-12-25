# Changelog — forme-shell-desktop

## Unreleased

### Security

- **Security:** the lockfile resolves `semver` 7.8.6 (was 7.8.5), clearing
  GHSA-rfgr-cjwv-66j6 (moderate: denial of service through a slow regular
  expression in range parsing). `package.json` is unchanged. Development
  dependency only.
- **Security:** the lockfile resolves `vite` 8.3.8 (was 8.3.4), clearing
  GHSA-p4f5-76q4-ffq7 (critical: remote code execution through a dev server
  exposed to the network). `rolldown` moves 1.2.12 to 1.2.18 with it.
  Development dependency only; `package.json` is unchanged.
- Refreshed the lockfile's record of the linked `forme-render-static` package to
  `parse5` `^8.1.1` (was the stale `^7.3.0`), with npm 11.13.0. No installed
  dependency changes.

### Changed

- The FM-B072 release gate no longer requires a macOS host. The native app is
  not shipped yet, so macOS is a deferred host: Linux and Windows are the
  required hosts, and this package's `BUILD` still runs the native gate on
  Darwin in the ordinary build job and the daily full build.

### Added

- Added the FM-B072 supported-platform release composition, which runs the
  checked-in desktop product front beside the live-site, API-v2, benchmark,
  browser-budget, and external exact-head security-review policy on Linux,
  macOS, and Windows (macOS later made non-required, see Changed) and contributes one bounded host attestation to the
  aggregate technical verdict.
- Added the FM09 Tauri v2 product boundary and restrictive main-window CSP.
- Added contained, crash-safe native project storage with opaque
  compare-and-swap revisions, full persisted-state validation, and canonical
  UUIDv7 identity creation.
- Added a reproducible authoring product pipeline using the real Forme
  orchestrator, router, renderer, reviewed classless theme, and emitter.
- Added the bounded, closed product-worker protocol plus a version-pinned
  single-executable worker with deterministic artifact metadata.
- Added native worker identity and contained output-tree validation, including
  path, size, digest, revision, build, and exact-key protocol checks.
- Added the audited macOS Seatbelt launcher with per-run worker and launcher
  re-verification, RSS/CPU/wall/fd limits, parent-death retirement, bounded
  scratch trees, and sticky workspace poisoning after uncertain outcomes.
- Added a capability-token loopback preview URL with exact Host validation and
  byte re-verification before a snapshot becomes visible.
- Added native storage, IPC-shape, capability, and product parity tests.
- Added native-only local target selection, bounded target reviews, stale
  directory and unsafe-permission detection, owner-only complete-tree staging,
  descriptor-relative atomic publication, and exact-revision acknowledgement.
- Added macOS extended-ACL rejection, identity-bound publication cleanup,
  per-file and aggregate worker output limits, and shared disposal admission
  across storage, preview, publication, and native target state.
- Added one TypeScript/Rust persisted-state parity corpus, including exact
  ECMAScript whitespace and JavaScript safe-integer behavior.
- Added the React host adapter for target discovery/configuration, closed
  publication results, and durable `lastPublication` recording only after the
  native commit succeeds.

### Fixed

- Fixed the loopback preview server dropping connections on macOS: an
  accepted socket inherits the listener's `O_NONBLOCK` there (Linux's
  `accept4` does not), so a request read before the client had written
  failed with `WouldBlock` and the client saw a broken pipe. Each accepted
  connection is now made blocking, bounded by its read and write timeouts.
- Fixed macOS single-executable worker assembly for thin Node distributions by
  copying matching thin Mach-O executables directly while retaining universal
  binary thinning and rejecting architecture mismatches.
- Added a portable-only Windows build front so unsupported macOS native gates
  are never parsed or invoked by Windows package builds.
