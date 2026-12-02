## 0.3.0 - TF01j C bootstrap harness (L0) & Level 1 assertions

### Added
- Specification `code/specs/TF01j-c-test-bootstrap.md` defining the C Level 0 bootstrap harness and Level 1 assertion API.
- Zero-dependency pure ISO C11/C17 L0 bootstrap harness (`include/test_bootstrap.h`, `tf_types.h`, `tf_tfv.h`, `tf_verdict.h`, `tf_prng.h`, `tf_harness.h`, `tf_corpus.h`, and `src/tf_*.c`):
  - Full TFV v1 typed AST, strict parser (64-level nesting limit, up to 1000-digit integers, strict UTF-8, O(n log n) duplicate record/field/map-key checks, CWE-400 safe growth), and byte-exact canonical encoder.
  - Bit-exact IEEE-754 float64 canonicalization via `memcpy` to `uint64_t`, `tf_values_equal`, `tf_deep_equal`, and `tf_error_is`.
  - SplitMix64, strict bounded draw `[1, 2^32]`, FNV-1a 64, sub-seed derivation, and UTF-8 byte-order sort + Fisher-Yates shuffle.
  - Closed 15-ID failure vocabulary enforced at the TAP serialization boundary (`Bail out! invalid failure id`).
  - `tf_suite_t`, `tf_ctx_t`, `setjmp`/`longjmp` panic/assertion containment with LIFO `tf_ctx_defer` cleanup, YAML scalar escaping, upfront flushed `1..N` TAP v14 output, `--seed`, `--sabotage always-pass`, `--nocapture`, and exit code 2 on usage errors.
- Level 1 assertion macros (`include/tf_assert.h`, `src/tf_assert.c`) providing `TF_EXPECT_*` checks and capture mode.
- 85-case `test-bootstrap-v1` self-corpus evaluator (`tf_corpus.c`) and standalone CLI (`tools/self_corpus_runner.c`), gated externally via `code/scripts/warrant_negctl.py`.
- Unit and contract test suites (`tests/test_tf_tfv.c`, `test_tf_verdict.c`, `test_tf_harness.c`, `test_tf_assert.c`, `test_tf_corpus.c`).

### Fixed
- Eliminated MSVC `/W4 /WX` constant-condition warnings (`C4127`) in `tests/test_prng.c` and `tests/test_fuzz_pinned.c` so `BUILD_windows` passes end-to-end under `cl.exe`.
