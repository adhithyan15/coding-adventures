## Unreleased

### Fixed

- Rust 1.100 clippy (`-D warnings`) drift in `src/pipeline.rs (tests)`: `needless_range_loop`: test iterates `adder.results` with `iter().enumerate()`; behaviour unchanged.

