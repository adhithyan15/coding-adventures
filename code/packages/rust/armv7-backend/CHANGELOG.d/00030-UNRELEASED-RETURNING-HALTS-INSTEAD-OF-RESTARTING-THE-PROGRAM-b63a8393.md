## Unreleased — returning halts instead of restarting the program

* `ret_*`, `ret_void` and an empty body lower to `SWI 0`, the simulator's
  halt, instead of `BX LR`. In a flat image `LR` is 0, so the return
  restarted `main` (#23041). The output is no longer callable as a function.
