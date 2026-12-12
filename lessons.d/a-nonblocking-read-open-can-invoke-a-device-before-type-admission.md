---
category: Security boundaries
---

# A nonblocking read open can invoke a device before type admission

The inactive Go site-carrier reader design initially used
`O_RDONLY|O_NONBLOCK|O_NOFOLLOW` followed by `fstat`. Independent review caught
that this protects a FIFO liveness case but can still invoke a device driver's
open operation before the type check. Do not use a readable open to discover
whether an attacker-controlled leaf is a regular file.

The Linux/amd64 design instead pins names with `O_PATH|O_NOFOLLOW|O_CLOEXEC`,
checks the pinned type, and read-opens only that exact regular inode through
trusted kernel current-process procfs, retaining the pin and verifying identity.
Final binding probes use O_PATH too. Host control of procfs is an explicit
prerequisite; checking its filesystem type alone does not prove process identity.
Other platforms need their own qualified operations, not a check-then-open
fallback. Linux's frozen Go syscall package omits O_PATH on amd64; use its named,
architecture-scoped UAPI value rather than assuming the identifier exists.

A Unix-domain-socket refusal fixture also exceeded sockaddr_un's path limit
when it used testing.T's descriptive temporary directory. Binding through the
owned fixture directory descriptor keeps the socket pathname bounded without
weakening the special-file assertion.
