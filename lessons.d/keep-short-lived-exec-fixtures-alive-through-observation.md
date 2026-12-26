---
category: Testing & coverage
---

# Keep short-lived exec fixtures alive through observation

The hosted poller-versus-settle race test retained exactly one record per
exec, but one terminal copy of `/bin/true` was refused as `mismatch` while the
step exited zero. The supervisor's final image recheck can conservatively
refuse a process that disappears during observation. The failure log did not
record the errno or identity needed to identify the precise branch.

A test of record ownership should control its fixture's lifetime explicitly.
Have the terminal image wait on an invocation-owned descriptor until its
record is emitted and its identity is independently checked. Then release it
with a checked token and require its completion report and zero exit. Test
wrong-token and EOF behavior, as well as missing, duplicate and reordered
records. Keep production guards and refusal acceptance intact; adding a fixed
sleep merely moves the fixture's exit race.
