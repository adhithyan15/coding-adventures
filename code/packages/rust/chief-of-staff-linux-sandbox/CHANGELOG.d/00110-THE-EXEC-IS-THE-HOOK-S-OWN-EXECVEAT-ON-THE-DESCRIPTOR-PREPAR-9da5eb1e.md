- The exec is the hook's own: `execveat` on the descriptor `prepare`
  opened, with `AT_EMPTY_PATH` (S-I4d). The seccomp program kills `execve`,
  and allows `execveat` only on that descriptor number with that flag. What
  runs is the file that was parsed and given its Landlock rule, even if its
  path is replaced after `prepare`.
