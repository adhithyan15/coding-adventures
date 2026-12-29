## Unreleased — a failed release stops the pins and never locks the board

- BVM22, "When release fails" (Fable review M1 and M2; security review
  LOW 3). Every failed release calls the HAL's fault-stop hook at once:
  `stop_and_reset`, the discard of a paused background run, the release
  after a refused request, and a run whose own release returns
  `CleanupFailed` (foreground and background). The runtime keeps its
  records, so runs stay refused until a release completes.
- `BOOTLOADER_REBOOT` reboots even when the release fails: the hook has
  undriven the pins, and a board that cannot release must still be
  reflashable.
- `RESET_VM` whose release fails again calls
  `Runtime::fault_stop_and_abandon`: the VM is reset and runs are allowed.
  The answer is the empty `RESET_VM` unless a socket was abandoned; then it
  is `BoardFault` naming the kinds ("reset; abandoned tcp sockets"), since
  BVM01's empty answer cannot carry the report. New `BoardFault::Abandoned`.
- Tests: `tests/release_failure.rs`, a board whose socket close always
  fails beside a GPIO pin (STOP keeps failing closed and stops the pins,
  RESET_VM abandons and reports the socket, BOOTLOADER_REBOOT proceeds); the
  test FakeBoard models pins the hook undrove; every abandoned-kind
  message is distinct and names exactly its kinds.
