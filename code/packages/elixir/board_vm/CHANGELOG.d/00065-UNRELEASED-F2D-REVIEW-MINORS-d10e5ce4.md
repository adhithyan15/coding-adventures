## Unreleased: f2d review minors

- Tests: the Elixir and Rust scenario size limits are checked to be the same
  number, and the board-process fault test is named for what it injects (a
  reset; a stuck bus cannot be reached through a `Board` process, because the
  only profile with I2C cannot complete its handshake, #24245).
- `Transport.Fake` not advancing background runs is recorded in BVM26 as a
  known divergence from `sim://` (#24258).
