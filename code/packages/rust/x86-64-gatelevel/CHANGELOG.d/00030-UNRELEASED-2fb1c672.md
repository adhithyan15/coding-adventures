## Unreleased

### Fixed

- Rust 1.100 clippy (`-D warnings`) drift in `tests/python_differential.rs`: `needless_range_loop`: seed the GPRs with `iter_mut().enumerate()`; behaviour unchanged.

