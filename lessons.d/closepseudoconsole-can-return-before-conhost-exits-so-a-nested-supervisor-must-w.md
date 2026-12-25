---
category: Cross-platform & Windows BUILD_windows
---

# ClosePseudoConsole can return before conhost exits, so a nested supervisor must wait for its own console host

A D174 control run was refused with `total=3 active=1`, the survivor being
`conhost.exe` (#22888). `CreatePseudoConsole` starts that host as a child of the
*calling* process, so it is never in the supervised child's Job, but in a nested
run it is in the outer supervisor's Job. `ClosePseudoConsole` does not promise
that the host has exited when it returns (newer Windows builds return early), so
the inner supervisor could exit while its host was still alive.

Fix the inner shutdown, not the outer acceptance rule. No documented call gives
back the host's handle: diff a Toolhelp snapshot of your own `conhost.exe`
children across `CreatePseudoConsole`, open a `SYNCHRONIZE` handle while the
HPCON is still open (so the PID cannot be reused), and after
`ClosePseudoConsole` wait on it with a bound that refuses on timeout.
