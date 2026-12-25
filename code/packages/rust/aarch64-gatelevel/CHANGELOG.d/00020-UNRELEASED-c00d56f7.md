## Unreleased

### Fixed

- Rust 1.100 clippy (`-D warnings`) drift in `tests/python_differential.rs`: `needless_range_loop`: seed the register file with `iter_mut().enumerate()`; behaviour unchanged.

