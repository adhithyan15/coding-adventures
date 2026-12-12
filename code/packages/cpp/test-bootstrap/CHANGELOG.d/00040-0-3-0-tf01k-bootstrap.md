## 0.3.0 - TF01k C++ Level 0 Bootstrap Harness & Level 1 Assertions

C++17 RAII binding over the C Level 0 bootstrap harness (`c/test-bootstrap`, spec TF01j) and ergonomic Level 1 assertions (`expect(...)`). Spec: `code/specs/TF01k-cpp-test-bootstrap.md`. Policy WD-901: C++ binds over the authoritative C engine; there is no second TFV parser, PRNG, or verdict evaluator.

### Added
- `include/tf_types.hpp`, `include/tf_tfv.hpp`, `include/tf_verdict.hpp`, `include/tf_prng.hpp`, `include/tf_harness.hpp`, `include/tf_corpus.hpp`, `include/tf_assert.hpp` (included from `include/test_bootstrap.hpp` under `namespace ca::tf` with `namespace tf = ca::tf`):
  - RAII `Value`, `TfvDoc`, `[[nodiscard]] Verdict`, `Prng`, `Ctx`, `Suite`, `Runner`, and `AssertionCapture`.
  - Closed 15-ID failure vocabulary (`is_registered_failure_id`) and IEEE-754 float64 canonicalization (`double_to_f64_bits`, `f64_bits_to_double`, `canonical_f64`).
  - Exception-safe C++ boundary: `noexcept` trampolines unwind C++ RAII stack frames cleanly and map escaping `std::exception` / unknown exceptions to `Verdict::fail("panic", "the test panicked")` without leaking `what()` into TAP.
  - Ergonomic L0 DSL: `describe`, `it`, `test`, `skip`, `test_skip`, `todo`, `before_each`, `after_each`, `before_all`, `after_all`, and `run_tests(argc, argv)` (`--seed`, `--filter`, `--fail-fast`, `--list`, `--format=tap|pretty`, `--no-color`, `--sabotage always-pass`, `--nocapture`, exit codes `0`/`1`/`2`).
  - L1 Expectations: `expect(val)` with `.not_()`, `.to_be`, `.to_equal`, `.to_be_truthy`, `.to_be_falsy`, `.to_be_null`, `.to_be_defined`, `.to_be_nan`, `.to_be_greater_than`, `.to_be_greater_than_or_equal`, `.to_be_less_than`, `.to_be_less_than_or_equal`, `.to_be_close_to`, `.to_contain`, `.to_have_length`, `.to_match`, `.to_throw`, and `tf::fail(msg)`.
- `tools/self_corpus_runner.cpp`: standalone CLI replaying all 85 canonical vectors from `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (`# tf-lane: cpp`), verified in sabotage mode with `code/scripts/warrant_negctl.py`.
- Tests: `tests/test_tf_tfv.cpp`, `tests/test_tf_verdict.cpp`, `tests/test_tf_harness.cpp`, `tests/test_tf_assert.cpp`, `tests/test_tf_corpus.cpp`.

### Changed
- `c/test-bootstrap` (`include/tf_harness.h`, `src/tf_harness.c`): added backwards-compatible optional `lane` field on `tf_options_t` / `tf_suite_t` (`NULL` defaults to `"c"`), enabling `# tf-lane: cpp` through the single C engine.
- `tools/run.sh` and `tools/run.ps1`: compile the `tf_*.c` engine modules as ISO C17 alongside `pbt_*.c` / `fuzz_*.c`, run all 5 new TF01k test suites, existing PBT/fuzz suites, `self_corpus_runner`, and `warrant_negctl.py`.
- `BUILD` and `BUILD_windows`: declare `# needs-toolchain: python` on line 1 for `warrant_negctl.py`.
- `code/programs/go/build-tool/repository_inputs.go`: registered `cpp/test-bootstrap` as a consumer of `isTestBootstrapInput` (`testBootstrapPaths`).
