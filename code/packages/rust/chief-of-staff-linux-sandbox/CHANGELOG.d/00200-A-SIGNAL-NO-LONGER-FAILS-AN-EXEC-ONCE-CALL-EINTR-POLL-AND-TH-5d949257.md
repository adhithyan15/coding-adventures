- A signal no longer fails an exec-once call (EINTR). `poll` and the
  seccomp notification ioctls are retried, all within the one 30 s wait
  budget, where an interrupted `poll` or `NOTIF_RECV` used to drop the
  listener and fail the agent's spawn with ENOSYS. A dead target and every
  other error end the wait as before, and only the sender's own `execveat`
  is continued. The manifest now declares the monotonic clock read.
