---
category: Rust
---

# Rust fixed-width byte pairs should use as_chunks for a constant chunk size

`cargo clippy --all-targets -- -D warnings` on Rust 1.100 rejects
`slice.chunks_exact(2)` because the chunk width is constant. After validating
that the input length is divisible by two, use `slice.as_chunks::<2>()` to
express fixed-width byte parsing directly and avoid the lint.
