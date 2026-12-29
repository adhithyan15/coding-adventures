## Unreleased — the moved code's tests live here

- The `sync` and `console` tests moved here from `board-vm-session`, and the
  `SerialLine` and pseudo-terminal tests moved from `src/` to `tests/`, so no
  test under `src/` needs a capability the crate does not. The drop-is-capped
  test ends a runaway wait from its fake port instead of from a second thread.
- `SerialLine::port` lends the port for inspection.
- New tests for `bounded_frames`, the quiet closer's forwarding, the clock and
  the nonce source. Line coverage of the moved modules: `console.rs` 99%,
  `line.rs` 100%, `sync.rs` 99%.
