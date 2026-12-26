## Fuzz targets on the in-repo engine

- `parse_source` and `parse_modules` run on the repository's VER06 engine
  (`tests/fuzz_targets.rs`), on stable Rust, with a short campaign of each in
  the tests and long ones marked `#[ignore]`. Their oracles are unchanged.
- The cargo-fuzz project (`fuzz/`) is gone; its seeds are in
  `tests/fuzz_seeds/`.
- New `observe` feature, on only in the crate's own tests: what the front end
  did with a source, as the fuzzer's coverage signal.
