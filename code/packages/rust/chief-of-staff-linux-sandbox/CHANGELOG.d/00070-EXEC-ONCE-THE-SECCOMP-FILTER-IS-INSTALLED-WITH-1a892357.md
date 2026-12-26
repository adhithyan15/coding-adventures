- **Exec once.** The seccomp filter is installed with
  `SECCOMP_FILTER_FLAG_NEW_LISTENER`, and `execveat` on the pinned
  descriptor returns `SECCOMP_RET_USER_NOTIF`.
  - The hook sends the listener over a per-`apply` socketpair. `sendmsg` is
    allowed only on that descriptor number.
  - A supervisor thread answers the first notification with `CONTINUE`,
    then closes the listener, so every later exec gets `ENOSYS`.
  - This closes the P2.4 residual: re-running the binary, or the loader, by
    `dup2` or an absolute path.
