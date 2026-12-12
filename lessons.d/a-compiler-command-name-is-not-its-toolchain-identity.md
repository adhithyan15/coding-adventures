---
category: Testing & coverage
---

# A compiler command name is not its toolchain identity

The first Twig Warrant six-lane replay found `/usr/bin/go` on PATH, but that
program rejected `go test` with `Go: Unknown option: test`. The actual installed
Go compiler was in the task's tool directory. Rust's earlier lane had run;
there was no successful six-lane result and no observed Go backend defect.

Before generation or native execution, resolve every required compiler and
capture its version. Verify identifying output such as `go version go...`,
not just the command's existence, then select the intended toolchain with a
per-command PATH. Fail on missing/wrong tools; never count that setup failure
as a semantic red or silently skip the lane. Preserve the failed log and run
the full unchanged oracle again with the verified compiler identities.
