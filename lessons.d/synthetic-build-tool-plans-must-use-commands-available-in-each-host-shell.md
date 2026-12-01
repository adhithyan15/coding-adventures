---
category: Cross-platform & Windows BUILD_windows
---

# Synthetic build-tool plans must use commands available in each host shell

The cache-hashing CLI regression created temporary plan packages with `BUILD`
commands set to `true`. That works in POSIX shells, but the build tool executes
these plans through the host shell; Windows `cmd.exe` does not provide `true` as
a built-in. The end-to-end test therefore depended on an unrelated executable
being present on `PATH` and failed on a Windows runner before it could check
hashing.

Use a command supported by every shell the test may exercise (`echo built` in
this fixture), or invoke an explicitly provisioned cross-platform test program.
When a test runs the build tool through its CLI, account for the host's actual
BUILD shell instead of assuming the test process has POSIX semantics. Restore
package-level process state mutated by an in-process CLI harness as well; the
related global-restoration rule is recorded in
`ruby-coverage-reload-resets-per-file-counters-exercise-entrypoints-after-load.md`.
