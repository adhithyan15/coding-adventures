## Unreleased — returning halts instead of restarting the program

* `ret_*`, `ret_void` and an empty body lower to `SYSCALL`, the simulator's
  halt, instead of `JR $ra`. In a flat image `$ra` is 0, so the return
  restarted `main` (#23041).
