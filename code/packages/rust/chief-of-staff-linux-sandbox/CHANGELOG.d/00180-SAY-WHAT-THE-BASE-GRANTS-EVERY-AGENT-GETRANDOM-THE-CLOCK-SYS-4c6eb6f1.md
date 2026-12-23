- Say what the base grants every agent: `getrandom`, the clock syscalls and
  `/dev/urandom` (ambient, D18S S-P1a, #22161). The filter is unchanged.
  The single files the Landlock base grants are now one table, and new tests
  run the seccomp program and read that table to check that entropy and the
  clock are granted only to classes the plan labels `ambient`, and that the
  brokered network and process classes have no syscall of their own.

