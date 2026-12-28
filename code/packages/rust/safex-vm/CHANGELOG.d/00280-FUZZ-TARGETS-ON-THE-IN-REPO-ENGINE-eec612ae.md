### Fuzz targets on the in-repo engine

- The four targets (`ir_bytes`, `smith_ops`, `differential`, `generate`) are
  now `tests/fuzz_targets.rs` on `coding_adventures_test_bootstrap::fuzz`:
  stable toolchain, deterministic, bounded campaigns in every test run, long
  ones ignored.
- A `trace` feature, on only for the tests, reports what each instruction did;
  it is the coverage signal, with IR node kinds and diagnostics.
- Negative controls: a planted fault is found, deduplicated and minimized, and
  the guided campaign reaches far more than a blind one.
- Seeds are in `tests/fuzz_seeds`, with the best of the old corpus.
