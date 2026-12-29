### Fixed — hex pairs are decoded with `as_chunks`, so clippy 1.100 passes

`unhex` in `src/record.rs` split the record's hex text with
`chunks_exact(2)`. Clippy 1.100, the toolchain CI pins, adds the lint
`chunks_exact_to_as_chunks`, and the crate's lint runs with `-D warnings`,
so the Windows build failed although every test passed. It now uses
`as_chunks::<2>()`, which gives fixed `[u8; 2]` pairs. The length is checked
to be even first, so the remainder is always empty (a `debug_assert!` says
so). Behaviour is unchanged: the strict-inverse, round-trip and fuzz tests
of the record parser all pass.
