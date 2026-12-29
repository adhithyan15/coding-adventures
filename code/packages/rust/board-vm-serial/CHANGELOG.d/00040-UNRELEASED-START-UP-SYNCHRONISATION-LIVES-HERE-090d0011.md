## Unreleased — start-up synchronisation lives here

- `console`, `sync` and `line` (`SerialLine`, the monotonic clock and the
  nonce source) moved here from `board-vm-session`, so that `board-vm-cli`,
  which the session depends on, can use them. The code is unchanged apart from
  `sync::HOST_NAME`. `board-vm-protocol` is now a normal dependency.
- The `SerialLine` tests moved with it. The `sync` and `console` tests stay in
  `board-vm-session`, which re-exports both modules; they run against this
  code.
