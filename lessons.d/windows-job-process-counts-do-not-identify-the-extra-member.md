---
category: Cross-platform & Windows BUILD_windows
---

# Windows Job process counts do not identify the extra member

A D174 Windows refusal reported `TotalProcesses=2, ActiveProcesses=1` after the
owned root exited. Those aggregate counts prove that the Job had another active
member, but they do not identify its PID, executable, or cause. Do not attribute
the historical refusal to a test child, the toolcache Python, or any other
process without an observed identity.

Keep the original refusal and cleanup behavior. If refusal diagnostics are
needed, use one fixed-capacity process-ID snapshot, inspect only a bounded number
of members with zero-time queries, report basenames rather than paths, and close
every diagnostic handle immediately. Check the existing deadline before and
during inspection; never add a wait, retry, retained handle, or extra cleanup
allowance. A snapshot is raceable diagnostic context, not proof that the Job is
safe or that a particular member caused the refusal.
