## Unreleased — Windows CRC checker Cargo linker config

- The bounded CRC model regeneration command now supplies the repository Rust
  workspace `.cargo/config.toml` explicitly. Its temporary mirror cwd does not
  inherit Cargo configuration from the separate manifest path, and the explicit
  config retains the existing `rust-lld` choice for Windows MSVC.
- The canonical config is an exact Python oracle selection and package-hash
  input. The Windows-front regression checks the active checker command and the
  real changed-config hash route.
