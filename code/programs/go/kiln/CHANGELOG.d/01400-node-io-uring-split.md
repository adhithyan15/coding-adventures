### Fixed

- A traced Node step was refused at random (`unparsable-line`): `strace` can
  split an `io_uring_setup` line inside its in/out parameter block. The strace
  argv now prints that one call without the structure
  (`-e verbose=!io_uring_setup`); the parser is unchanged and still requires
  the sandbox filter's answer. `RecorderVersion` 21 -> 22.
