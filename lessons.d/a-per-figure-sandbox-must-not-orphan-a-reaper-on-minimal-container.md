---
category: Security boundaries
---

# A per-figure sandbox must not orphan a reaper on minimal container hosts

The first Bubblewrap boundary used its default intermediate PID-1 reaper. On
this minimal container, each short figure conversion left an adopted zombie
because the host's init did not reap it. Hundreds of figures would accumulate
hundreds of such entries. A controlled before/after probe showed that
`--as-pid-1` avoids that extra reaper: the native command itself becomes the
namespace's PID 1, and Linux kills remaining namespace children when it exits.
Verify child termination on timeout as well as successful return; process
cleanup belongs to a native boundary's acceptance tests.
