## Unreleased — error paths are tested

- `open`, the bootloader touch and the `fcntl` step now have private forms
  that take their host operations as parameters; the public functions pass the
  real ones. No public change. One `unsafe` block remains.
- Tests drive each failure through a recording fake port: a clear that fails
  while opening, each failing DTR change, each `fcntl` failure, a driver that
  refuses a timeout, clone or break, and formatted writes.
- Line coverage: `bounded.rs` 99%, `lib.rs` 98%, `sync.rs` and `console.rs`
  and `line.rs` 100%. Only `available_ports`, a pass-through to the host's
  port enumeration, is not run.
