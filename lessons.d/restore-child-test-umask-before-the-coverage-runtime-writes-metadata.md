---
category: Testing & coverage
---

# Restore child-test umask before the coverage runtime writes metadata

An isolated native mode test changed its child process umask to `0200` and
correctly observed a newly written file as `0400`. Without coverage the child
passed. Under `go test -coverprofile`, its assertions still passed, but the Go
coverage runtime could not create writable metadata after the test returned.

Save the child's previous umask and restore it with `defer` after observing the
intended file modes. Isolation prevents interference with other tests; restoring
process state also protects test-runtime cleanup and instrumentation. Keep the
actual restrictive-mode assertion rather than excluding this test from coverage.
