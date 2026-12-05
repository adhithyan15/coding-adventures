# install-sandbox

Run an untrusted package install script (`postinstall`, `setup.py`,
`npm ci --foreground-scripts`) under a deny-default kernel sandbox derived
from an allowlist, and **fail with an exact report** when it touches anything
it was not allowed to. Spec: `code/specs/SC01-install-script-sandbox.md`
(PF00 section 3 S3, backlog PF-041).

```text
 allowlist.json (required_capabilities.json vocabulary, spec 13)
        |  capability-cage validation + lowering
        v
    Allowlist --render--> (deny default (with message "<run tag>")) + allows
        |                                  |
        |                                  v  /usr/bin/sandbox-exec
        +--- scrubbed env, timeout ---> untrusted command
                                           |  denials logged by the kernel
                                           v  attributed by tag, canary-flushed
                         JSON report: fs.read / fs.write / net.connect / proc.exec
```

## Use

```sh
install-sandbox run --dir ./pkg --manifest allowlist.json \
    --tool-dir /opt/homebrew/bin --pass-env NPM_CONFIG_CACHE \
    --timeout-secs 120 --report report.json -- /bin/sh ./postinstall.sh
```

Exit codes: 0 pass, 1 command failed, 2 usage, 3 sandbox unavailable (it
refuses to run, never runs unsandboxed), 10 violation, 11 timeout,
12 detection incomplete. See the spec for the report schema.

## Modules

* `policy`: capability manifest to resolved allowlist (canonical paths, ports,
  env names). Unenforceable capabilities are rejected, never ignored.
* `profile`: allowlist to Seatbelt profile. Installs the base deny that
  `capability-os-sandbox` models but its applier does not yet install.
* `report`: `install_sandbox_report.v1`, shaped like
  `capability_runtime_evidence.v1`.
* `runner`: spawn, process-group timeout, environment scrub, log parsing.
  The platform seam: Linux (Landlock + seccomp) is slice 2.

## Tests

`tests/live.rs` runs real fixtures (benign, malicious, unsandboxed negative
control, timeout, hostile directory name). On a host without a usable
sandbox they print SKIPPED; set `INSTALL_SANDBOX_REQUIRE=1` (CI) to make that
a failure. Only a macOS run executes them: a green non-macOS job proves
nothing about the sandbox.

## Limits

* macOS records the destination of a denied connect as `remote:*:PORT`: port
  only, not the host. Reads of withheld environment variables are prevented
  but not observable.
* A process that leaves the process group with `setsid` stays sandboxed but is
  not killed at timeout.
* Reading denials needs `log show` for the Sandbox sender (works for an admin
  user); otherwise the run reports `detection-incomplete`.
