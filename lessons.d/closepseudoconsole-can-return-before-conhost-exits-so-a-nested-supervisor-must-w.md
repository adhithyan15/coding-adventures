---
category: Cross-platform & Windows BUILD_windows
---

# ClosePseudoConsole can return before conhost exits, so a nested supervisor must wait for its own console host

A D174 control run was refused with `total=3 active=1`, the survivor being
`conhost.exe` (job 159863079538, #22888). The console host that
`CreatePseudoConsole` starts is taken to be a child of the *calling* process, so
it is not in the supervised child's Job, but in a nested run it is in the outer
supervisor's Job. `ClosePseudoConsole` may return before conhost exits (observed
in job 159863079538, inferred from that snapshot), so the inner supervisor could
exit while its host was still alive.

Fix the inner shutdown, not the outer acceptance rule. The launcher uses no call
that returns the host's handle: it diffs a Toolhelp snapshot of its own
`conhost.exe` children across `CreatePseudoConsole` under a lock, opens a handle
while the HPCON is still open, and then checks that handle's identity (still our
child, system image), because a PID read from a snapshot is not proof. After
`ClosePseudoConsole` it waits with a bound that refuses on timeout.
