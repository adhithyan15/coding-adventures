- Tests: a Rust unit test over the NIF's scheduling table requires exactly the
  five `serial_*` functions on dirty I/O schedulers and the other dirty ones
  on dirty CPU schedulers, which the Elixir scheduler trace cannot tell
  apart. `BUILD` now runs `cargo test` for the NIF.
