- A test now runs the seccomp program to check that thread creation
  (`clone` with `CLONE_THREAD`) and `futex` are granted only to classes the
  plan labels `ambient`, that `clone3` is answered with `ENOSYS`, and that a
  `clone` without `CLONE_THREAD` (a process, brokered) is killed (issue
  22549). The filter is unchanged.

