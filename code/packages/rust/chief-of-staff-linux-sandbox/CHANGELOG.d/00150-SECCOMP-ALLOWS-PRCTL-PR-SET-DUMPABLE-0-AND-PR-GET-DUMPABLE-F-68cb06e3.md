- seccomp allows `prctl(PR_SET_DUMPABLE, 0)` and `PR_GET_DUMPABLE` for
  every confined process, so a broker can clear its dumpability after exec.
  Setting it to anything else is still a kill.
