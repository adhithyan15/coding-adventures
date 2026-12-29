## Unreleased: sim read limits and panics

- `sim::SimSession::read_bme280` takes the program limit from the board and the
  frame size from its `HELLO_ACK` instead of repeating 248 and 256, and the
  board's host id from `Profile::board_id` (also `SimSession::board_id`).
- `sim::contain_panic` turns a panic into a `native_panic` error, for the
  extensions' C entry points.
- Tests pin that a read ends a background run, releases its pin, holds no
  handle afterwards, and starts every run from a reset VM.
