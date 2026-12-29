## Unreleased — the capability manifest passes the analyzer

- `required_capabilities.json` had prose as its `fs` targets, which the
  analyzer rejects, and did not declare what the crate does. It now lists
  `/dev/tty*`, `/dev/cu*` and `COM*` separately (the same ports as before),
  the Linux port listing under `/sys/class/tty`, `time:sleep`, the one
  `fcntl` call and its two `unsafe` blocks. `BUILD` runs the analyzer.
