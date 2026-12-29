## Unreleased — the release contract, and fault_stop_and_abandon

- BVM22, "When release fails" (Fable review M1). New
  `Runtime::fault_stop_and_abandon() -> Abandoned`: calls the HAL's
  fault-stop hook, then forgets every handle, the PWM/DAC records, the
  matrix flag, the stack, locals and the pending DNS socket, bumps each
  open handle's generation once, and clears the pending release. It
  returns the TCP and UDP sockets and the DNS socket it forgot, the
  resources a fault-stop cannot reach. `Abandoned::is_empty`.
- `BoardHal` documents the release contract: every release and
  `gpio_close` answers `Ok` for something the HAL never opened or drove.
  The socket closes keep their refusing defaults (the runtime only closes
  a socket whose open succeeded; a port that implements an open but not
  its close fails closed), and the docs say why.
- `fault_stop`'s docs: a live device now calls it on every failed release.
- Tests: `fault_stop_and_abandon` reports two TCP, one UDP and the DNS
  socket, runs the hook first, forgets the pins, ends the pending state,
  and leaves the old GPIO handle stale. The lib test HAL records
  `FaultStop` instead of panicking.
