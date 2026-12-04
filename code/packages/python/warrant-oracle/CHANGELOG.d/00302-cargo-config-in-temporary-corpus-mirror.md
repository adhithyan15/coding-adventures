## Unreleased — Keep the checked-in Cargo linker policy in the CRC mirror

- The bounded CRC mutation control copies the repository's `.cargo/config.toml`
  into its temporary corpus mirror before invoking the Rust generator. Cargo
  discovers configuration from its working directory upward; an absolute
  `--manifest-path` does not make Cargo load configuration from that manifest's
  ancestors. The test keeps its existing command, working directory, timeout,
  and caller override behavior.
