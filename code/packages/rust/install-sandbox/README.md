# install-sandbox

Run an untrusted package install script (`postinstall`, `setup.py`,
`npm ci --foreground-scripts`) under a deny-default kernel sandbox derived
from an allowlist, and **fail with an exact report** when it touches anything
it was not allowed to. Spec: `code/specs/SC01-install-script-sandbox.md`
(PF00 section 3 S3, backlog PF-041).

```text
 allowlist.json (required_capabilities.json vocabulary, spec 13)
        |  capability-cage parse + lower
        v
    Allowlist --render--> (deny default (with message "<run tag>")) + allows
        |                                  |
        |                                  v  /usr/bin/sandbox-exec
        +--- scrubbed env, timeout ---> untrusted command
                                           |  denials logged by the kernel
                                           v  tagged, attributed by tag
                         JSON report: fs.read / fs.write / net.connect / proc.exec
```

## What this slice contains

* `policy`: capability manifest -> resolved allowlist (canonical paths,
  ports, env names). Unenforceable capabilities are rejected, never ignored.
* `profile`: allowlist -> Seatbelt profile. Installs the base deny that
  `capability-os-sandbox` models but its applier does not yet install.

Platform: macOS (Seatbelt) first; Linux (Landlock + seccomp) is slice 2.
