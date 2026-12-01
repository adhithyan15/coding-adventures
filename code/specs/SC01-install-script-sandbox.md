# SC01 - Install-Script Sandbox (`install-sandbox`)

Status: slice 1 (macOS Seatbelt). Linux Landlock/seccomp is slice 2.
Origin: PF00 section 3 S3 and backlog row PF-041.

## Problem

`npm ci`, `pip install`, `gem install` and friends run third-party code
(`postinstall`, `setup.py`, `extconf.rb`) with the installing user's full
authority: `~/.ssh`, cloud credentials in the environment, the network. Spec 13
removes install hooks from this repo's own packages. SC01 covers the other
direction: packages we consume.

`install-sandbox` runs one command (a script, or a whole `npm ci
--foreground-scripts`) under a deny-default kernel sandbox derived from an
allowlist, and **observes and fails** when the command touches anything it was
not allowed to. Denial is the defence; the report is the evidence.

## Inputs

```
install-sandbox run --dir <package dir>
                    [--manifest <allowlist.json>] [--pass-env NAME]...
                    [--tool-dir <dir>]... [--timeout-secs N] [--report <file>]
                    -- <program> [args...]
```

The allowlist is a standard `required_capabilities.json` manifest (spec 13;
each entry validated by `capability-cage`'s `Capability::new`; the agent
read/write separation rule is not applied, because an allowlist states what
we permit, not what one agent combines). Only these capabilities are meaningful here:

| Capability | Lowered to (macOS) |
|---|---|
| `fs:read:<path>` / `fs:list` | `file-read*` on the path (subpath if a directory or `/**` suffix, else literal) |
| `fs:write` / `create` / `delete` | `file-write*` + `file-read*` on the path |
| `proc:exec:<abs path>` or `*` | `process-exec` on that literal (or any) |
| `net:connect:localhost:<port>` / `*:<port>` | `network-outbound` to that TCP port |
| `env:read:<NAME>` | the variable name passes the environment scrub |

Everything else (`ffi`, `thread`, `ui`, `net:dns`, remote hostnames, ...) is
**rejected**, not ignored: Seatbelt cannot scope a remote hostname, and a
quiet downgrade is a hole (D18S S-P3).

Implicit grants, always: read+write the package dir (so its `node_modules`),
read+write a fresh private scratch dir (also `HOME` and `TMPDIR`), read of a
minimal system-runtime set (dyld cache, `/usr/lib`, `/System/Library`,
`/bin`, `/usr/bin`, `/private/etc/passwd`, `/private/etc/ssl/openssl.cnf`),
three named mach/shm services libc start-up needs, and exec of the command's
own program and of the system shells (`/bin/sh` is a variant selector that
execs `/bin/bash`; running a shell gains a script nothing). `--tool-dir` adds
read+exec of a toolchain directory. `process-fork` is allowed; `process-exec`
is the gate that decides what may run.

## Base deny

`capability-os-sandbox` models the base `macos.seatbelt.deny_default` but its
applier still starts `(allow default)`. SC01 installs the base itself: the
profile begins `(deny default (with message "<run tag>"))`. The crate reports
the base primitives from `BasePolicy::for_os` it actually installed.

## Environment scrub

The child gets an empty environment plus `PATH=/usr/bin:/bin`, `HOME`,
`TMPDIR`, `LANG=C` and exactly the names allowed by `--pass-env` or
`env:read`. The report lists passed names, and withheld names that look
sensitive (`KEY`, `SECRET`, `TOKEN`, `PASSWORD`, `CREDENTIAL`, `AWS_`...).
Names only, never values. Reads of withheld variables are *prevented*, not
*observed*: the kernel has no event for `getenv`.

## Detection (macOS)

Two sources, merged:

1. **Seatbelt log.** The profile's deny rule carries a unique per-run message
   tag, so every denial the kernel logs for this run (including descendant
   processes) is attributable by tag, not by guessing pids. After the child
   exits, `log show --predicate 'sender=="Sandbox"'` is read and lines with
   the tag are parsed (`Sandbox: <proc>(<pid>) deny(1) <operation> <target>`).
   A **canary** sandboxed process with the same tag is run after the child;
   once its denial appears in the log, every earlier denial has been flushed.
   If the canary never appears (log unavailable, no permission), the report
   says `log: "incomplete"` and the run **fails closed**.
2. **EPERM lines.** stdout/stderr lines containing `Operation not permitted`
   are reported verbatim (bounded). This is a witness of what the process
   itself saw, and is the fallback when the log is incomplete.

Operation classes: `file-read*` -> `fs.read`; `file-write*` -> `fs.write`;
`network-outbound` -> `net.connect` (macOS logs the destination as
`remote:*:PORT`: the kernel records the **port, not the host**); `network-bind` -> `net.listen`;
`process-exec*` -> `proc.exec`; any other operation (mach, sysctl, ...) ->
`other` (with the raw operation). Targets are exact paths or `remote:*:PORT`.

`startup_noise`: bash's start-up probe of `/dev/tty` is denied (a script must
not read the user's terminal) but listed separately instead of failing a
benign script. Only the shell process qualifies.

Not reliable: `fs.read` denials of `file-read-metadata` also arise from
`$PATH` lookups and symlink resolution; they are reported (class `fs.read`,
operation `file-read-metadata`) and count as violations. Processes that
escape the child's process group with `setsid` stay sandboxed but are not
killed at timeout.

## Verdict and exit codes

| Code | Meaning |
|---|---|
| 0 | command exited 0 and no violation |
| 1 | command exited non-zero, no violation |
| 2 | usage or allowlist error |
| 3 | sandbox unavailable: **refuses to run**, never runs unsandboxed |
| 10 | at least one violation (even if the command exited 0) |
| 11 | timeout; the process group is killed |
| 12 | detection incomplete: canary never seen in the log, no violation proven; fails closed |

## Report

`install_sandbox_report.v1` JSON, shaped like
`capability_runtime_evidence.v1` (`schema`, `package`, `live`, `overall`):
`command`, `exit`, `env`, `allowed`, `violations[]`
(`class`, `operation`, `target`, `process`, `count`), `startup_noise[]`,
`detection`, `stdout_tail`, `stderr_tail`.

## Tests (live, not skippable in CI)

1. benign postinstall writing inside its package dir -> exit 0.
2. malicious postinstall reading `$FIXTURE_HOME/.ssh/id_rsa`, connecting to a
   loopback listener, reading `$AWS_SECRET_ACCESS_KEY`, and exec of an
   undeclared binary -> exit 10, each attempt in the report, secret absent
   from output. No real credentials, no outbound traffic.
3. negative control: the same script unsandboxed in a throwaway `HOME`
   exfiltrates the fake key and fake secret to the loopback listener.
4. `INSTALL_SANDBOX_REQUIRE=1` turns "sandbox unavailable" from a printed
   skip into a test failure (the `KILN_REQUIRE_SANDBOX` pattern).

## Structure and slice 2

`policy` (allowlist -> `Allowlist`) and `profile` (`Allowlist` -> Seatbelt
text) are pure and portable. `runner` (spawn, timeout, scrub, log parse) is the
platform seam: `runner::macos` today; Linux adds `runner::linux` (Landlock +
seccomp, observed with the VER08b strace observer) behind the same
`Allowlist` and report types.
