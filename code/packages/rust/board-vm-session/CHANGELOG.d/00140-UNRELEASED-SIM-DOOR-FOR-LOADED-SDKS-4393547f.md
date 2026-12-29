## Unreleased: sim door for loaded sdks

- `sim::SimSession`: the virtual board for an SDK loaded into the process
  (the Python and Ruby extensions, issue #24254). `open` takes a `sim://`
  endpoint of at most `MAX_ENDPOINT_BYTES`, `exchange` takes one wire frame and
  returns the reply, and `read_bme280` runs the Rust BME280 driver
  (`board-vm-drivers`) against the board. It is `board-vm-cli`'s `SimLink`;
  there is no second simulator, and no file, port or socket is opened.
