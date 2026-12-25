- The base seccomp filter now kills a `clone` that carries `CLONE_THREAD`
  together with any `CLONE_NEW*` namespace flag (mount, cgroup, UTS, IPC,
  user, PID or network). Before, it relied on the kernel refusing these,
  which for five of them depends on the agent lacking `CAP_SYS_ADMIN`.
  Ordinary thread creation is unchanged (issue 22726).
