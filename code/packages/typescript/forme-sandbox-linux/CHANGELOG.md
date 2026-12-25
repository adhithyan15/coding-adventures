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

- Added the `forme-linux-v1` exact-snapshot native launcher.
- Added user/mount/PID/network/IPC/UTS namespaces, private root, seccomp,
  `no_new_privs`, cgroup v2, rlimit, and descriptor enforcement.
- Added platform probes for filesystem, network, process, memory, and fd denial.
- Added post-chroot digest verification, capability dropping, delegated-cgroup
  validation, a monotonic wall-clock watchdog, and mount/session escape denial.
- Enabled unprivileged user namespaces in the dedicated hosted-runner gate when
  Ubuntu's AppArmor sysctl otherwise blocks the required namespace primitive.
- Replaced the optional Linux `AF_ALG` digest dependency with a package-local
  portable SHA-256 implementation derived from the repository's
  FIPS-vector-tested C package, without adding cross-platform build edges.
- Preserved bounded child setup exit codes for host-side attestation diagnostics.
- Required the host build process to begin in a delegated child cgroup and
  restored launcher membership there before removing each plugin leaf.
- Preserved the exact private-root mount stage in pre-attestation diagnostics.
- Kept the private root's `/dev` empty instead of importing host device nodes;
  runtimes retain inherited standard handles and the allowed `getrandom` syscall.
- Allowed read-only socket metadata inspection for inherited protocol pipes so
  Node/libuv can attach standard I/O without granting socket creation or network I/O.
