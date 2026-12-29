## Unreleased: a panic-path close discards output

- A serial port closed because a NIF panicked has its unsent output discarded
  first, as any other close does, so that it cannot wait for the tty to drain.
- The BUILD deletes the probe-enabled library when its tests end, passing or
  not, and runs the NIF's own `cargo test`.
