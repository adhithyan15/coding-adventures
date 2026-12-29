### Added

- A test drives `RESET_VM`'s typed cleanup error against a real device: a socket
  that cannot be closed is abandoned and reported once, and the next reset
  succeeds. The RESET gate's baseline requires it (#24250).
