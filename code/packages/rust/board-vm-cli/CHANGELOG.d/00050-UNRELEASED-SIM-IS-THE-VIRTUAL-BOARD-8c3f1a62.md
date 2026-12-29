### Changed

- `sim://` is `board-vm-virtual` (BVM26 F2c): a profile name or scenario text
  after the scheme, the profile's standing in the connection line, and a
  background run that is answered after one slice and then goes on until it
  halts or is stopped. `sim://loopback` and other unknown names are refused
  with the list of profiles.
- `run_repl` takes a `ReplInput`; `board-vm repl` on `sim://` reads lines on a
  thread so the board goes on while the prompt waits.
- `SimTransport::new` takes a `SimLink`.
