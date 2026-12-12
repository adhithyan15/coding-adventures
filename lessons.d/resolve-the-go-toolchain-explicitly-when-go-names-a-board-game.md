---
category: BUILD files & dependency management
---

# Resolve the Go toolchain explicitly when go names a board game

The VER35 outer-sandbox probe found `/usr/bin/go`, but it was the Go board-game
program: `go version` and `go build` both reported `Go: Unknown option`. Merely
finding an executable on PATH does not establish a language toolchain.

Check the exact compiler's version before building, and use an explicit trusted
toolchain path. If installation is needed, obtain the pinned official release
and verify its published archive digest before unpacking into the task's tools
directory. Preserve the failed probe as an environment limitation; it is not a
Kiln source failure or evidence that sandbox validation passed.
