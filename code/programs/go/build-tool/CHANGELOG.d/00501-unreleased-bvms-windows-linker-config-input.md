## Unreleased — Warrant oracle Cargo linker config input

- The Python Warrant oracle now selects and hashes the repository Rust Cargo
  linker config consumed by its CRC checker when Cargo runs from a temporary
  mirror. The regression checks the actual Windows-selected front and proves
  edits to the config and checker source change the oracle package hash.
