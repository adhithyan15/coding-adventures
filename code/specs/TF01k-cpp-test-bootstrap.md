# TF01k — C++ Bootstrap Harness (L0), L1 Assertions & Zero-Dependency Test Runner

**Status:** Draft. Spec-first delivery under TF00, TF01, and VER00 §7.1 (adding the TF01 Level 0 bootstrap harness and Level 1 assertion API to `code/packages/cpp/test-bootstrap`, binding over `code/packages/c/test-bootstrap`).

**Layer:** Repository-wide test framework and zero-dependency C++17 tooling.

**Builds on:**
- [TF00 — Portable Test Framework](TF00-portable-test-framework.md)
- [TF01 — The Bootstrap Harness (L0), TFV, and the Run Protocol](TF01-bootstrap-harness.md)
- [TF01a — TypeScript Bootstrap Harness (L0) & Zero-Dependency Test Runner](TF01a-typescript-test-bootstrap.md)
- [TF01j — C Bootstrap Harness (L0) & Zero-Dependency Test Runner](TF01j-c-test-bootstrap.md) (`code/packages/c/test-bootstrap`)
- [VER05j — C++ Property-Based Testing Binding](VER05j-cpp-pbt-binding.md) (`code/packages/cpp/test-bootstrap`)
- [VER06k — C++ Fuzz Binding](VER06k-cpp-fuzz-binding.md) (`code/packages/cpp/test-bootstrap`)
- `code/specs/fixtures/test-bootstrap-v1/` (`cases.json`, `cases.tfv`)

---

## 1. Motivation and Boundary

This specification defines the **C++ lane** (`# tf-lane: cpp`) of the Level 0 bootstrap harness and Level 1 assertion DSL inside `code/packages/cpp/test-bootstrap`, coexisting alongside the existing C++17 property-based testing (`ca::pbt` in `include/test_bootstrap.hpp`) and coverage-guided fuzzing (`ca::fuzz` in `include/fuzz_bootstrap.hpp`) bindings.

Per policy **WD-901**, C++ binds over the authoritative C engine (`code/packages/c/test-bootstrap`, TF01j) rather than re-implementing a second TFV parser, PRNG, verdict evaluator, or TAP serializer:

1. **Zero External Runtime Dependencies:** Header-only C++17 RAII wrappers using only the ISO C++17 standard library and the `extern "C"` modules of `c/test-bootstrap` (`tf_types.h`, `tf_tfv.h`, `tf_verdict.h`, `tf_prng.h`, `tf_harness.h`, `tf_corpus.h`, `tf_assert.h`). Compiles cleanly with zero warnings under GCC (`-std=c++17 -pedantic-errors -Wall -Wextra -Werror`), Clang, and MSVC (`cl /std:c++17 /permissive- /W4 /WX /EHsc`) across Linux, macOS, and Windows.
2. **100% Backwards Compatibility with `ca::pbt` and `ca::fuzz`:**
   - All existing `ca::pbt` (`include/test_bootstrap.hpp`) and `ca::fuzz` (`include/fuzz_bootstrap.hpp`) symbols, signatures, and behaviors remain unchanged.
   - `include/test_bootstrap.hpp` includes the new `tf_*.hpp` headers using pure `inline` functions/templates with zero static-initialization calls to `tf_*` C symbols, so existing downstream C++ consumers (e.g., `cpp/historical-web`) that include `test_bootstrap.hpp` and link only `pbt_*.c` / `fuzz_*.c` continue compiling and linking with zero link-time dependency on `tf_*.c`.
3. **Exception Boundary & RAII Safety:** C++ exceptions never cross C stack frames (`extern "C"` callbacks are `noexcept` trampolines). Escaping `std::exception` or unknown C++ exceptions inside tests are caught cleanly in C++, allowing stack RAII destructors to unwind completely before returning `Verdict::fail("panic", "the test panicked")` to the C engine without copying exception messages into TAP.
4. **Canonical Lane Tag (`# tf-lane: cpp`):** `tf_options_t` / `tf_suite_t` in `c/test-bootstrap` accept an optional `lane` string (`NULL` defaults to `"c"`), and `ca::tf` passes `"cpp"` so every TAP stream emitted through the C runner carries `# tf-lane: cpp`.
5. **Ergonomic L0 Suite DSL & L1 Expectations:** Provides `describe`, `test`, `it`, `skip`, `test_skip`, `todo`, `before_each`, `after_each`, `before_all`, `after_all`, `run_tests(argc, argv)`, `expect(val)` (with `.not_()` and full matcher set), and `tf::fail(msg)`.
6. **Self-Corpus Replay & Sabotage Proof:** Standalone CLI `tools/self_corpus_runner.cpp` replaying all 85 canonical vectors in `code/specs/fixtures/test-bootstrap-v1/cases.tfv`, supporting `--seed <u64>`, `--sabotage always-pass`, and `--nocapture`, verified externally by `code/scripts/warrant_negctl.py`.

---

## 2. Package Architecture & Namespaces

Package root: `code/packages/cpp/test-bootstrap`

Primary namespace: `ca::tf` (matching `ca::pbt` and `ca::fuzz`), with global namespace alias `namespace tf = ca::tf;` so callers may write either `ca::tf::...` or `tf::...`.

```text
code/packages/cpp/test-bootstrap/
  ├── BUILD                        # # needs-toolchain: python, # build-tool: deps=c/iso-harness c/test-bootstrap
  ├── BUILD_windows                # # needs-toolchain: python, # build-tool: deps=c/iso-harness c/test-bootstrap
  ├── README.md
  ├── CHANGELOG.d/
  │   └── 00040-0-3-0-tf01k-bootstrap.md
  ├── required_capabilities.json   # Empty capabilities (tests read committed fixtures only)
  ├── include/
  │   ├── test_bootstrap.hpp       # Existing ca::pbt + includes tf_*.hpp
  │   ├── fuzz_bootstrap.hpp       # Existing ca::fuzz (unchanged)
  │   ├── tf_types.hpp             # ValueKind, Value (RAII over tf_value_t), 15-ID vocab
  │   ├── tf_tfv.hpp               # TfvRecord, TfvDoc (RAII over tf_doc_t), parse/valid/encode
  │   ├── tf_verdict.hpp           # [[nodiscard]] Verdict, IEEE-754 f64 bit ops, deep_equal, error_is
  │   ├── tf_prng.hpp              # Prng (SplitMix64), fnv1a64, sub_seed, shuffle_order
  │   ├── tf_harness.hpp           # Ctx, Options, Summary, Suite, describe/it/test/skip/todo/hooks/run_tests
  │   ├── tf_corpus.hpp            # check_corpus_record, build_self_corpus_suite
  │   └── tf_assert.hpp            # L1 expect(val) / Expectation<T>, fail(msg), AssertionCapture
  ├── tools/
  │   ├── self_corpus_runner.cpp   # Standalone CLI replaying test-bootstrap-v1/cases.tfv
  │   ├── run.sh                   # POSIX g++/clang++ + ASan/UBSan + self_corpus_runner + negctl
  │   └── run.ps1                  # Windows MSVC cl/clang-cl + self_corpus_runner + negctl
  └── tests/
      ├── test_tf_tfv.cpp          # TFV parser, encoder round-trip, rejection vectors, Value RAII
      ├── test_tf_verdict.cpp      # deep_equal, error_is, f64 bit edge cases, 15-ID vocab, Prng
      ├── test_tf_harness.cpp      # L0 Suite/Ctx, DSL describe/it/skip/todo/hooks, CLI flags, TAP, bail-out
      ├── test_tf_assert.cpp       # L1 expect(...) matchers, .not_(), .to_throw, .to_match, fail()
      ├── test_tf_corpus.cpp       # Full 85-case test-bootstrap-v1 replay + sabotage parity
      └── (existing PBT & fuzz tests)
```

---

## 3. Typed AST, TFV v1 Parser & Canonical Encoder (`tf_types.hpp`, `tf_tfv.hpp`)

### 3.1 `ca::tf::Value` (RAII over `tf_value_t`)

- `enum class ValueKind { Null, Bool, Int, F64, Bytes, Text, List, Map };`
- Copy constructor / copy assignment perform deep clone via `tf_value_clone` (throwing `ca::tf::Error` on error/OOM).
- Move constructor / move assignment steal ownership and leave source as `Null` (`tf_value_init_null`).
- Destructor calls `tf_value_free`.
- Factories:
  - `Value::null()`, `Value::boolean(bool)`
  - `Value::integer(std::int64_t)`, `Value::integer_u64(std::uint64_t)`, `Value::integer_dec(std::string_view)`
  - `Value::f64_bits(std::uint64_t)`, `Value::f64(double)`
  - `Value::bytes(const std::uint8_t*, std::size_t)`, `Value::bytes(const std::vector<std::uint8_t>&)`
  - `Value::text(std::string_view)` (validates strict UTF-8 via `tf_value_init_text`)
  - `Value::list(std::vector<Value>)` (transfers elements cleanly without extra clones)
  - `Value::map(std::vector<std::pair<Value, Value>>)` (rejects duplicate keys under `tf_values_equal` via `Error`)
  - `Value::from_c(const tf_value_t&)`, `Value::adopt(tf_value_t&)`, `release()`
- Accessors: `kind()`, `is_*()`, `as_bool()`, `as_int_dec()`, `as_i64()`, `as_u64()`, `as_f64_bits()`, `as_f64()`, `as_bytes()`, `as_text()`, `size()`, `at(std::size_t)`, `items()`, `map_entries()`, `get(const Value&)`, `encode()`, `operator==` / `operator!=` (via `tf_values_equal`).

### 3.2 `ca::tf::TfvDoc` & `ca::tf::tfv`

- `TfvDoc` wraps `tf_doc_t` with move-only RAII (`tf_doc_free` on destruction), exposing:
  - `static TfvDoc parse(std::string_view text)` (calls `tf_tfv_parse`, throws `TfvError` on failure)
  - `record_count()`, `record(std::size_t)` (non-owning `TfvRecordView`), `find_record(std::string_view id)`, `encode()`
- Free helpers in `ca::tf::tfv`:
  - `parse(std::string_view text)` -> `TfvDoc`
  - `valid(std::string_view text, std::string* err_out = nullptr)` -> `bool`
  - `encode(const Value&)`, `encode(const TfvDoc&)` -> `std::string`

---

## 4. Pure Verdict Core, IEEE-754 Bit Ops, & Closed 15-ID Vocabulary (`tf_verdict.hpp`)

- `class [[nodiscard]] Verdict`: RAII owner over `tf_verdict_t` (`tf_verdict_free` in destructor; copyable and movable).
  - `Verdict::pass()`, `Verdict::fail(std::string_view failure_id, std::string_view message = {})`
  - `passed()`, `failed()`, `failure_id()`, `message()`, `raw()`, `release()`
- IEEE-754 & comparison helpers delegating directly to C:
  - `double_to_f64_bits(double)`, `f64_bits_to_double(std::uint64_t)`, `canonical_f64(std::uint64_t)`
  - `values_equal(const Value&, const Value&)` -> `bool`
  - `deep_equal(const Value& actual, const Value& expected)` -> `Verdict`
  - `error_is(std::optional<std::string_view> raised, std::string_view expected_id)` -> `Verdict`
- Closed 15-ID failure vocabulary (`TF01 §5.3`):
  - Constants `kFailNotDeepEqual`, `kFailNoError`, `kFailWrongError`, `kFailPanic`, `kFailCorpusMismatch`, `kFailCorpusMalformed`, `kFailPropertyCounterexample`, `kFailPropertyExhausted`, `kFailPropertyTimeout`, `kFailPropertyPanic`, `kFailFuzzCrash`, `kFailFuzzTimeout`, `kFailFuzzOom`, `kFailFuzzLeak`, `kFailFuzzPanic`.
  - `is_registered_failure_id(std::string_view id)` rejects embedded NULs and delegates to `tf_is_registered_failure_id`.

---

## 5. Deterministic PRNG, Shuffle, and Sub-Seeds (`tf_prng.hpp`)

- `class Prng` wrapping `tf_splitmix64_t`:
  - `explicit Prng(std::uint64_t seed = 0)`
  - `std::uint64_t next()`
  - `std::uint64_t bounded(std::uint64_t n)` (throws `Error` when `n == 0` or `n > 0x100000000ULL`, per TF01 §8.5)
- `fnv1a64(const std::uint8_t*, std::size_t)`, `fnv1a64(std::string_view)`, `fnv1a64(const std::vector<std::uint8_t>&)`
- `sub_seed(std::uint64_t run_seed, std::string_view test_id)`
- `shuffle_order(std::uint64_t seed, const std::vector<std::string>& ids)` (delegates to `tf_shuffle_order`, sorting by UTF-8 byte order and shuffling via Fisher-Yates)

---

## 6. Run Protocol, Exception Boundary, & Ergonomic DSL (`tf_harness.hpp`)

### 6.1 Low-Level TF01 Harness (`Suite`, `Ctx`, `Options`, `Summary`)

- `Options`: `{ std::uint64_t seed = 0; bool sabotage = false; std::string lane = "cpp"; }`
- `Ctx`: non-owning handle to `tf_ctx_t*`, exposing:
  - `seed()`, `sabotage()`
  - `deep_equal(const Value&, const Value&)`, `error_is(std::optional<std::string_view>, std::string_view)`
  - `panic(std::string_view detail)` (writes `detail` to `err_out` if attached, unwinds via internal C++ exception caught by the `noexcept` trampoline, emitting `Verdict::fail("panic", "the test panicked")` without leaking `detail` into TAP)
- `Suite`: owns registered C++ test closures and executes them through `tf_suite_t` + `tf_suite_run` with `lane = "cpp"`:
  - `add(std::string id, Fn fn)` supporting `Verdict(Ctx&)`, `void(Ctx&)`, and `void()`.
  - Every callback passed to `tf_suite_add` is a `noexcept` C trampoline catching:
    - `AssertionFailed` -> `tf_verdict_fail(e.failure_id().c_str(), e.message().c_str())`
    - `PanicSignal` -> `tf_verdict_fail_unowned(TF_FAIL_PANIC, "the test panicked")` (detail written only to `err_out`)
    - `std::exception` -> writes `e.what()` only to `err_out` (never into TAP), returns `tf_verdict_fail_unowned(TF_FAIL_PANIC, "the test panicked")`
    - `...` -> writes `"unknown C++ exception"` to `err_out`, returns `tf_verdict_fail_unowned(TF_FAIL_PANIC, "the test panicked")`
  - `run(const Options& opts, std::ostream& out, std::ostream* err = nullptr)` and `run(const Options& opts, std::string* tap_out = nullptr)` returning `Summary` (`total`, `passed`, `failed`, `bailed`, `exit_code`, `outcomes`).
  - `run_main(int argc, const char* const* argv, std::ostream& out = std::cout, std::ostream& err = std::cerr)` parsing TF01 CLI args via `tf_parse_args` (`--seed`, `--sabotage always-pass`, `--nocapture`), setting `lane = "cpp"`, and returning exit code `0`, `1`, or `2` (`kUsageExit`).

### 6.2 Ergonomic Suite DSL & `run_tests(argc, argv)`

Built on the same C PRNG, byte-order sort, Fisher-Yates shuffle, sub-seed derivation, YAML quoting (`tf_yaml_quote`), and 15-ID vocabulary:

- `describe(std::string_view name, Fn fn)`: creates a lexical scope; nested `describe` blocks form `/`-joined full names (e.g. `math/addition`).
- `test(std::string_view name, Fn fn)` / `it(std::string_view name, Fn fn)`: registers a test (`void()` or `void(Ctx&)` or `Verdict(Ctx&)`) in the current scope, inheriting enclosing `before_each`/`after_each` and `before_all`/`after_all` hooks.
- `skip(std::string_view name, std::string_view reason = {})` / `test_skip(std::string_view name, std::string_view reason = {})`: registers a skipped test (`ok N - <name> # SKIP <reason>`).
- `todo(std::string_view name, std::string_view reason = {})`: registers a TODO test (`not ok N - <name> # TODO <reason>` without failing the run).
- `before_each(Fn fn)`, `after_each(Fn fn)`, `before_all(Fn fn)`, `after_all(Fn fn)`: registers lifecycle hooks scoped to the enclosing `describe` (or root suite). `before_each` runs outer-to-inner; `after_each` runs inner-to-outer even if the test body fails or throws; `after_all` runs even if tests fail.
- `run_tests(int argc, const char* const* argv, std::ostream& out = std::cout, std::ostream& err = std::cerr)` (and `run_tests()` convenience overload):
  - Flags:
    - `--seed <decimal u64>`
    - `--sabotage always-pass`
    - `--filter <pattern>` (substring or `*`-wildcard filter on full test name)
    - `--fail-fast` (stops after first failure)
    - `--list` (prints matching test names and exits `0`)
    - `--format=tap` / `--format tap` (TAP v14, default) or `--format=pretty` / `--format pretty`
    - `--no-color` (disables ANSI color in pretty mode; TAP is always plain ASCII/UTF-8)
    - `--nocapture` (accepted and ignored)
  - Unknown flags or invalid arguments write diagnostics to `err`, leave `out` empty, and return exit code `2`.
  - Returns `0` when all executed tests pass (and output flushes cleanly), `1` on any failure/bail-out/write-error, `2` on CLI usage error.

---

## 7. Level 1 Assertions API (`tf_assert.hpp`)

`expect(actual)` returns an `Expectation<T>` (with `.not_()` negation since `not` is an ISO C++ alternative token):

- **Identity / Equality:**
  - `.to_be(expected)`: exact value/pointer identity; for floating-point (`float`/`double`), bit-exact via `canonical_f64` (so all NaNs compare equal and `-0.0` != `+0.0`); for `Value`, delegates to `values_equal`.
  - `.to_equal(expected)`: deep structural equality; compares `Value` via `values_equal`, STL sequences/maps/tuples element-wise, floats via `canonical_f64`, and scalars via `==`.
- **Predicates:**
  - `.to_be_truthy()`, `.to_be_falsy()`
  - `.to_be_null()` (`nullptr`, null pointers, disengaged `std::optional`, `Value::is_null()`)
  - `.to_be_defined()` (non-null pointer, engaged `std::optional`, non-null `Value`)
  - `.to_be_nan()` (`std::isnan` for floating-point)
- **Numeric Order & Tolerance:**
  - `.to_be_greater_than(expected)`
  - `.to_be_greater_than_or_equal(expected)`
  - `.to_be_less_than(expected)`
  - `.to_be_less_than_or_equal(expected)`
  - `.to_be_close_to(expected, int precision = 2)`: `|actual - expected| < 0.5 * 10^-precision` (NaN fails; matches `tf_assert_close_f64`).
- **Strings, Collections & Regex:**
  - `.to_contain(item)`: substring search on `std::string` / `std::string_view` / `const char*`; `values_equal` membership on `Value` lists; element/key membership on containers (`std::vector`, `std::array`, `std::set`, `std::map`, etc.).
  - `.to_have_length(std::size_t expected_len)`: checks `.size()` on strings/containers/`Value` (`bytes`, `text`, `list`, `map`).
  - `.to_match(std::string_view pattern)`: `std::regex_search` match on string-like values.
- **Exceptions:**
  - `.to_throw()` (any exception)
  - `.to_throw<Ex>()` (exception of type `Ex`)
  - `.to_throw(std::string_view expected_substr)` (`std::exception` whose `what()` contains `expected_substr`)
- **Explicit Failure & Verdict Helpers:**
  - `fail(std::string_view message = "explicit failure")`
  - `expect_deep_equal(const Value& actual, const Value& expected)`
  - `expect_error_is(std::optional<std::string_view> raised, std::string_view expected_id)`
  - `AssertionCapture` RAII guard: captures failure count, last failure ID, and last message instead of throwing `AssertionFailed`, enabling direct unit tests of failing expectations.

---

## 8. Conformance and Verification

1. **Unit & Contract Suites (`tools/run.sh` and `tools/run.ps1`):**
   - Full TFV parser/encoder conformance and rejection suite (TF01 §8.1).
   - Pure verdict core, IEEE-754 float64 canonicalization, 15-ID vocabulary, and PRNG/shuffle/sub-seed checks.
   - `Suite` / `Ctx` / `run_main` and `describe`/`it`/`skip`/`todo`/hooks/`run_tests` contracts, C++ exception containment without leaking `what()` into TAP, YAML escaping, bail-out, and CLI exit codes `0/1/2`.
   - Full Level 1 `expect(...)`, `.not_()`, and `fail()` test suite.
   - All existing `ca::pbt` and `ca::fuzz` C++ tests remain intact and passing.
2. **85-Case Self-Corpus Replay (`tools/self_corpus_runner.cpp`):**
   - Replays all 85 records in `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (`# tf-lane: cpp`), exiting `0` with `1..85` and 85/85 `ok`.
   - Verified in sabotage mode via `python3 ../../../scripts/warrant_negctl.py -- <runner> --sabotage always-pass` (`python` on Windows).
3. **Quality Gates:**
   - Pure ISO C17 (`c/test-bootstrap`) + pure ISO C++17 (`-std=c++17 -pedantic-errors -Wall -Wextra -Werror`, MSVC `/std:c++17 /permissive- /W4 /WX /EHsc`) and ASan+UBSan on POSIX.
   - Both `BUILD` and `BUILD_windows` declare `# needs-toolchain: python` on line 1.
4. **Build-Tool Registration:**
   - Registered in `code/programs/go/build-tool/repository_inputs.go` under `isTestBootstrapInput` / `testBootstrapPaths` so edits to `code/specs/fixtures/test-bootstrap-v1/`, `code/scripts/tfv.py`, or `code/scripts/bootstrap_harness_conformance.py` re-trigger `cpp/test-bootstrap`.
