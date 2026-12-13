---
category: Cross-platform & Windows BUILD_windows
---

# Windows Job aggregate counts do not identify the reported-active process

A D174 Windows refusal reported `TotalProcesses=2, ActiveProcesses=1` after the
owned root exited. The snapshot reports two processes in Job history and one
active count, but it does not identify which process that active count
represents; root accounting lag may still be reflected. Do not attribute the
historical refusal to a test child, the toolcache Python, or any other process
without an observed identity.

Keep the original refusal and cleanup behavior. If refusal diagnostics are
needed, use one fixed-capacity process-ID snapshot, inspect only a bounded number
of members with zero-time queries, confirm `IsProcessInJob` before reporting a
basename or state, report basenames rather than paths, and close every
diagnostic handle before returning. A raced or nonmember PID is not identified
as a Job member. Check the existing deadline before and
during inspection; never add a wait, retry, retained handle, or extra cleanup
allowance. A snapshot is raceable diagnostic context, not proof that the Job is
safe or that a particular member caused the refusal.
