---
category: Testing & coverage
---

# Retain expected failed fixture runs beyond test cleanup

A negative process test can pass while its cleanup deletes the evidence needed
to diagnose the expected failure. A pre-TestMain initializer panic produces no
valid child status or snapshot. Retain its owned run directory and actual
command, exit, output, and provenance diagnostics when the contract requires
failure evidence to remain.

Check the physical directory and recorded bytes after the relevant test cleanup
boundary and again after the outer test process exits. Keep diagnostic files
separate from protocol snapshots. Missing child status remains missing; do not
invent a reported test status, an attempted flag, or a hit vector. Preserve the
previous candidate and its factual test results when correcting the retention
path.
