---
category: Security boundaries
---

# A ForkExec error is not a native init quiescence acknowledgement

`ForkExec` can fail after the kernel created the child. Its internal error path
waits for that child, but it does not return our protocol's verified terminal
`Wait4` result, and it may discard its own wait error. Only failures proven to
occur before entering `ForkExec` can be reported as trusted no-child refusals.
After entering the fork/exec handshake, preserve unknown-spawn residue unless
the supervisor itself obtains and validates the exact child terminal result.
