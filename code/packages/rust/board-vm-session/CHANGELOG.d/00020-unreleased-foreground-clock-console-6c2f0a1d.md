## Unreleased

### Added

- `run <id> <budget> foreground`: a run without the BACKGROUND_RUN flag. A
  plain `run` on a real device executes at most 13 instructions per frame and
  reports `running`; `sim://` does not show this, so the new test drives
  `board-vm-device` itself.
- `clock`: monotonic microseconds since the session started, from an
  injectable clock (`Session::with_clock`), for hosts such as AWK with no
  sub-second clock.
- `--console-prefix <text>` (with `--port`): discard the `00`-terminated text
  chunks some firmware prints between frames (the BVM20 bench's live build).
