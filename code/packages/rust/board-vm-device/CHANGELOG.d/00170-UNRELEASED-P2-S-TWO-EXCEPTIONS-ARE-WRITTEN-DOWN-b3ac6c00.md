## Unreleased — P2's two exceptions are written down

- BVM22 P2: a refused `RUN` changes nothing except what was done before the
  check. The sequence test's oracle now names both exceptions: the discard
  of a paused background run, and a reset-flagged `RUN`, which has released
  everything and reset the VM before it is refused. It used to check "no HAL
  call and the same depth" for a refused reset-flagged `RUN`, which held only
  because the integer programs never touch the HAL and a flagged module
  never leaves a stack.
