## Unreleased — the loopback fails a release as the device does

- `PROGRAM_BEGIN` always releases what the old program holds, as the
  device does, not only a paused background run: a halt with keep left
  handles that a new upload must release (security review INFO).
- A failed release (STOP, RESET_VM, PROGRAM_BEGIN, a reset-flagged RUN, or
  a run's own) calls the fake HAL's fault-stop hook, counted by
  `FakeHal::fault_stops`. `RESET_VM` whose release fails abandons through
  `Runtime::fault_stop_and_abandon` and answers the empty ACK (the
  loopback opens no sockets).
