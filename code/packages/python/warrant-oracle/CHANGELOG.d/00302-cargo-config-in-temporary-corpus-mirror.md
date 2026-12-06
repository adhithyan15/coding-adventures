## Unreleased — Keep the checked-in Cargo linker policy in the CRC mirror

- The bounded CRC mutation control copies the canonical Rust workspace config
  `code/packages/rust/.cargo/config.toml` into its temporary corpus mirror
  before invoking the Rust generator. Cargo discovers configuration from its
  working directory upward; an absolute `--manifest-path` does not make Cargo
  load configuration from that manifest's ancestors. The exact workspace
  config is now an oracle selection and package-hash input. The test keeps its
  existing command, working directory, timeout, and caller override behavior.
