- `start` and `stop` no longer wait for a host (#22138). The daemon calls them
  under its control-plane lock, so a host that never sent hello, or ignored
  Terminate, stalled every API request and tick. `start` now returns with the
  host `Starting` and its pump does the secure bootstrap; bootstrap failures,
  `BootstrapTimeout` among them, are reported by a later `inspect`, with no
  exit code, and `launch_failed` says they are launch failures. `stop` returns with the host `Stopping`, and a later `inspect`
  reaps it or kills it after the graceful-stop timeout. `start` on a stopping
  host returns the new `StillStopping` error.
