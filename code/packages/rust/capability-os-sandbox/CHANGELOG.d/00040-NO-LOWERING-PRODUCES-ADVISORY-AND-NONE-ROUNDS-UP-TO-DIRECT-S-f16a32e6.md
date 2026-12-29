- No lowering produces `Advisory`, and none rounds up to `Direct` (S-P2).
  `Direct` now means a kernel primitive names the exact declared target.
  - `ffi:*` is `Unsupported` on every platform, Portable included. Native
    code runs in the agent's address space, so nothing can scope or broker
    it. It was `Direct` on Linux, macOS, FreeBSD and OpenBSD.
  - `proc:*` is brokered on every platform, which includes `proc:exec`: the
    supervisor spawns and the agent never execs. It was `Direct` through
    seccomp, Seatbelt, job objects and jails.
  - `net:*` is brokered on every platform. It was `Direct` through
    `cgroup_bpf.sock_addr` (privileged), Seatbelt (ports, not hosts),
    AppContainer `internetClient` (all or nothing) and jails (root).
  - A filesystem target is `Direct` only when it names one normalised
    absolute path. These are all brokered:
    - glob syntax (`*`, `**`, `/tmp/*`, `?`, `[..]`);
    - the root `/` and any target ending in a separator, since a directory
      grants its whole subtree;
    - relative paths, `~`, `.` and `..` components, and empty components;
    - control characters;
    - a path in another OS family's syntax: a drive path on Unix, a `/`
      path on Windows, and a backslash inside a Unix path;
    - on Windows, a component ending in a dot or a space (Windows strips
      them) or containing `:` (an alternate data stream).
  - Time grants are brokered on every platform (superseded by #22161: now
    `ambient`, not enforced).
  - Primitive names follow `<os>.host_broker.<category>`. The Linux resolver
    is `linux.host_broker.resolver` (it was `linux.seccomp.brokered_resolver`).
  - `SandboxRule::is_native` and the summary's `native_rules` no longer count
    `Unsupported` rules as native coverage.

### Not yet

