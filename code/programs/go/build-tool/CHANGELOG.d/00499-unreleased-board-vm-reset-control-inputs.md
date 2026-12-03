- Register the Rust `board-vm-client` RESET mutation controller, its selector
  test, and the shared `warrant_negctl.py` supervisor as exact repository
  inputs. Editing either client-specific script now selects the Rust client
  and changes its package hash; the shared supervisor keeps its existing
  consumers and also changes the Rust client hash.
