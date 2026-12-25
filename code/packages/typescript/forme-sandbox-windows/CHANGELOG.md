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
- Give the integration suite's trusted-Python fixture room on a loaded
  Windows runner: the toolcache copy's budget rises from 60 s to 180 s and the
  first Python test's from 75 s to 240 s. Under a full `build (windows-2025)`
  plan (#17972) the copy was killed at 60 s and both Python tests failed.

## 1.0.0 — 2026-10-05

- Join the aligned stable Forme `1.0.0` package line targeting kernel API v2; see the [`forme-types` migration guide](../forme-types/MIGRATION-v2.md) for the breaking `RenderedPage` provenance and stage/plugin version changes.

- Duplicate protocol stdin/stdout/stderr as explicitly inheritable handles
  before launching the AppContainer child, with a native byte-round-trip
  regression test for buffered runtime stdio.
- Grant the ephemeral AppContainer read/execute authority over Python's
  no-follow, ACL-verified, identity-pinned runtime distribution root, then
  revoke the propagated SID grant through the same stable handle during normal
  or janitor cleanup. Native Python byte-round-trip and overlapping-grant tests
  cover it, while a negative Node test preserves exact-executable authority.
  Runtime aliases are accepted without recursive alias traversal only when
  their opened final target remains inside that trusted root and both link and
  target pass the strict writer check; external aliases and inherit-only
  untrusted writers fail closed. Install-tree verification remains reparse-free.
- Add the native install-tree ACL verifier used by `forme install` and product
  discovery. It rejects reparse points, identity changes, untrusted owners or
  writers (including inherit-only authority on the transaction root), unsafe
  effective replacement authority on every ancestor through the volume root,
  malformed DACLs, and over-deep or
  oversized trees. Its resource bounds match the installer snapshot contract.
- Report the exact rejected trust-verification stage and an ASCII-escaped,
  length-bounded inspected path on native stderr, including immediately
  captured numeric Win32 errors for failed system calls, while preserving the
  same fail-closed result.
- Exercise Python acceptance against a private, user-owned copy of the hosted
  runtime so the test does not weaken or mutate a shared toolcache that grants
  Authenticated Users write authority. The gate first proves the hosted root is
  rejected, never follows source reparses, and then proves the private copy is
  accepted before launch.

## 0.1.0 — 2026-10-01

- Added the `forme-windows-v1` exact-snapshot native launcher.
- Added AppContainer, low-integrity restricted-token, mitigation-policy, Job
  Object, handle inheritance, and handle-count enforcement.
- Added platform probes for filesystem, network, process, memory, and handle denial.
- Added pinned snapshot handles, random ephemeral profile identities, complete
  failed-launch profile cleanup, an abnormal-exit profile janitor, a private
  cancellation channel, and a native wall-clock watchdog.
- Made the environment isolation probe clean under current MSVC secure-CRT
  warnings-as-errors builds.
- Preserved the native process-creation error in trusted-launcher stderr
  when process creation fails before readiness attestation.
- Switched process creation to the documented AppContainer security-
  capabilities flow so Windows derives the capability-free low-integrity token
  and namespace without a conflicting separately supplied primary token.
- Added the required validated `LOCALAPPDATA` environment bootstrap and used
  the documented null-token `CreateProcessAsUserW` AppContainer launch path.
- Protected the pre-existing staged snapshot from scratch ACL inheritance,
  applied explicit read/traverse ACLs, and added mutation probes.
- Moved the asynchronous profile janitor's cwd outside plugin scratch.
- Raised the integration fixture's process-handle budget so Node and Winsock
  startup are tested independently from the descriptor-exhaustion probe.
- Granted the ephemeral AppContainer SID read/execute access to the exact
  trusted runtime executable and revoked that ACE during launcher cleanup or
  asynchronous crash cleanup before deleting the profile.
- Serialized shared runtime DACL mutations across concurrent launchers and
  added an overlapping-launch integration test.
- Captured trusted-runtime stderr in integration assertions so native CI
  reports the reason for an early runtime exit.
- Passed the attested runtime kind into native launchers and used Node's
  main-path preservation for the verified symlink-free snapshot entry.
