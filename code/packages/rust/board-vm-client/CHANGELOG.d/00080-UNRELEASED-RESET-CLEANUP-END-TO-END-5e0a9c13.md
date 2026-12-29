### Added

- A test drives `RESET_VM`'s typed cleanup error against the real
  `BoardVmDevice` over a fake HAL: a socket
  that cannot be closed is abandoned and reported once, and the next reset
  succeeds. The RESET gate's baseline requires it (#24250).
