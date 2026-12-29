## Unreleased — the serial path gets in step before its first request

- `smoke`, `repl`, the bootloader reboot and `open_hardware_transport` sent
  their first HELLO straight down a freshly opened port. Half a frame left in
  the board's decoder by an aborted session was glued to it, and the command
  failed. They now run `board-vm-serial`'s `open_in_step` first (`00`, HELLO
  with a fresh nonce), which also closes the port only once the line is quiet
  and bounds each exchange in time.
- `open_hardware_stream` still returns the port as opened; its caller
  (`board-vm-session`) gets in step itself.
- New `tests/serial_sync.rs`: a pty board holding half a frame. The REPL and
  smoke tests failed before this change; a third test keeps the unsynchronised
  path as a negative control.
