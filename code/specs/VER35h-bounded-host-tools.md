# VER35h — Bounded trusted host tools

**Work item:** [#21194](https://github.com/adhithyan15/coding-adventures/issues/21194).
**Parents:** VER35g, #21183.

## Authority

Provide an internal POSIX runner for explicitly trusted host tools. Its caller
supplies an absolute executable argv, exact environment mapping, absolute cwd,
wall deadline and aggregate stdout/stderr byte budget. No shell, inherited
environment, stdin input or descriptor grant is implicit. This is resource
supervision, not a sandbox or authorization mechanism: it must never license
candidate execution in the trusted qualification authority.

Refuse invalid shapes, relative executable/cwd, NULs and out-of-policy limits
before starting. Permit deadlines above zero up to 300 seconds, output budgets
from zero through 16 MiB and bounded argv/environment sizes. The caller chooses
concrete tool provenance and semantic command admission; absolute paths alone
do not authenticate executables. There is no public CLI to launch candidates.

## Lifecycle

Start the tool in a private process session with stdin closed and separate
nonblocking stdout/stderr pipes. Use one monotonic wall deadline including all
output draining. Read at most one byte beyond the remaining aggregate budget
to detect overflow without unbounded allocation. Deadline or overflow raises a
fixed refusal, never a successful or truncated result. A normal exit returns
exact distinct stdout/stderr bytes and its actual return code, including
nonzero/signal status; success interpretation belongs to the caller.

On every failure, kill the launched process group, close pipes and reap the
direct child with a bounded cleanup wait. On normal exit, also terminate any
remaining members of its private group; a descendant retaining a pipe cannot
turn an expired session into success. Group cleanup assumes trusted tools do
not escape their process session. Daemon-owned resources such as a Docker
container require their own exact scoped cleanup in the orchestrator; killing
the CLI is insufficient. This utility does not claim cgroup containment.

Require exclusive child ownership and default SIGCHLD handling. Observe terminal
state with waitid/WNOWAIT so the leader's identity remains reserved until group
cleanup; do not signal a numeric process group after reaping its leader. If
another child reaper takes ownership, refuse without signaling a reused id.

No candidate-controlled executable, descendant or environment is acceptable at
this host boundary. A future container/profile runner must independently
enforce that separation. Unsupported POSIX controls fail rather than downgrade.
Do not include command/environment contents, paths, output or raw OS exceptions
in refusal messages. Retain normal tool diagnostics only as returned bounded
data; publication or policy must not interpret that data as authorization.

## Acceptance

Use harmless local fixed Python/system-tool fixtures for exact separate output,
empty output budget, abnormal exits, deadline, continuous-output overflow,
inherited-environment refusal, invalid preflight/start errors and cleanup.
Verify direct children are reaped and pipes closed on every observed failure.
No third-party target or real secret is involved. Record platform limitations.
Wire production Docker orchestration and legacy runtime callers separately;
F13 remains unavailable and no registry operation is added by this utility.
