## Unreleased

### Fixed

- Rust 1.100 clippy (`-D warnings`) drift in `src/lib.rs`: `needless_range_loop`: stride computation in `softmax` and the gradient code iterates `shape` with `enumerate().skip()`; behaviour unchanged.

