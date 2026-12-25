## Unreleased — `load_byte` / `store_byte` check their bounds (#22958)

### Security

- The same hole and the same fix as `x86_64-backend`: `load_byte` and `store_byte` now raise `Trap.Bounds` outside `0 <= offset < len`, reading the size gc-core records before the block.

### Added

- `tests/byte_bounds_simulator.rs` runs the emitted code on `aarch64-simulator`, so the check is executed on every host, not only on arm64.

