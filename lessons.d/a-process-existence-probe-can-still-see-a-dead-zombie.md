---
category: Testing & coverage
---

# A process-existence probe can still see a dead zombie

On Linux, a successful `kill(pid, 0)` does not establish that a process is
running: a dead, unreaped zombie remains visible. Kiln's original
`TestExecProbeKillsTheProcessGroup` failed while polling process existence.
A later observation of its orphan as a zombie under PID 1 could not date
its death, because the fixture sends a fallback SIGKILL before failing.
Do not use post-fallback state to explain away the original failure.

Keep the original assertions and preserve the ordinary-host failure. In a
separately labelled diagnostic run, insert only an in-poll `/proc/<pid>/stat`
observation before the original sleep and fallback. All 50 observations in
that modified run showed `Z` before fallback; that supports an attribution
for that run, not an inferred timeline for the original PID. The modified
fixture still failed and was not exact-source positive qualification.

A separately executed, single-purpose application supervisor then enabled
and checked its own child-subreaper state and continuously reaped only dead
adopted children while the unchanged original suite ran. One wait-status
owner retained the actual Go exit. The suite passed under that selected
supervisor with no cleanup assistance and no children left. Never change an
importing caller's process-global subreaper state, or signal live descendants
on the normal path to make a termination assertion pass. Timeout, residue,
cleanup assistance, incomplete evidence or supervisor errors disqualify the
run.

Retain the two failures alongside the supervised pass, including source and
supervisor hashes, raw streams, outcomes and reaping observations. This is
qualification of exact source under an explicit application profile; it
establishes neither an ordinary-host pass nor universal native, all-host or
production-supervisor behavior. It does not erase the unknown original
process timeline.
