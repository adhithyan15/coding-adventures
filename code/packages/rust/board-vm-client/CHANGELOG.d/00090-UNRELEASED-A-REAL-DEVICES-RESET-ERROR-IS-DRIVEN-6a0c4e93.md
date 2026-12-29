### Tests

- A real `BoardVmDevice` answers `RESET_VM` with its two cleanup errors, an
  abandoned socket and a pin the fault-stop hook may still be driving; the
  client sees each as a board error and its next reset succeeds (#24250). The
  RESET gate's baseline requires the test.
