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
- Declare the native launcher as `proc:exec`, the capability that starting a
  program needs. The manifest said `proc:spawn`, which was never a Spec 13
  pair. It went unnoticed while `spawn` was an unknown action, but D21 now
  defines `spawn` for `thread` (starting a worker inside the process), so
  `proc:spawn` became a rejected cross-pair.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

- Align the host-owned default descriptor budget with FM02's specified 256 so
  standard Node and Python runtimes are not terminated during normal Windows
  startup when a plugin manifest omits resource overrides.

## 0.1.0 — 2026-10-01

- Added exclusive exact-snapshot entry and config-schema staging.
- Added trusted absolute runtime-distribution selection and a minimal child environment.
- Added bounded native-helper readiness attestation and fail-closed cleanup.
- Added validated memory, CPU, and descriptor resource-limit arguments.
- Added wall-clock limits, immutable caller snapshot capture, and supervised
  POSIX process-group termination without retaining bare plugin PIDs.
- Added a private Windows supervisor-control pipe so cancellation preserves Job
  and ephemeral-profile cleanup.
- Bound the exported process factory directly to the production
  `forme-plugin-host` request and result types.
- Made cross-platform staging and readiness fixtures honor native Windows path
  and executable-name semantics.
- Kept per-platform coverage gates deterministic while testing Windows system
  root validation and delegating POSIX cleanup paths to native platform gates.
- Added the trusted native launcher's bounded exit result to attestation-failure
  diagnostics without exposing plugin-controlled output.
- Added bounded trusted-launcher stderr to failed pre-attestation diagnostics
  so unavailable OS primitives retain their actionable native error.
- Supplied the validated `LOCALAPPDATA` bootstrap required for Windows to
  construct and rewrite an AppContainer environment without copying ambient
  application variables.
- Passed the validated manifest runtime kind to native launchers for
  runtime-specific, fail-closed bootstrap behavior.
