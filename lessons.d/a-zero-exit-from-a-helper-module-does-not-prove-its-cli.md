---
category: Testing & coverage
---

# A zero exit from a helper module does not prove its CLI ran

The D21l current-main preflight ran `build_tool_boundary_sync.py --check`
directly. That file defines a callable maintenance command and has no script
entry point, so Python exited0 without executing the synchronizer. The earlier
baseline-pass claim is invalid even though the separate old-history absence
check was genuine. Preserve that distinction in both private and issue records.

Discover the actual caller and dispatch syntax in source. Invoke
`build_tool_conformance.py sync-boundary --check`, capture the exact head,
arguments, exit code and output, and require its explicit in-sync result before
claiming the check passed. A quiet zero exit from an importable helper, skipped
test or wrong command is not execution evidence.
