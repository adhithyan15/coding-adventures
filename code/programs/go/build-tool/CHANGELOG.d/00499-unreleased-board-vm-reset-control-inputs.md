- Register the Rust `board-vm-client` RESET mutation controller, its selector
  test, the shared `warrant_negctl.py` supervisor, and the canonical Rust
  `.cargo/config.toml` as exact repository inputs. Editing the source controls
  or build configuration now selects the Rust client and changes its package
  hash; the shared supervisor keeps its existing consumers and also changes
  the Rust client hash.
