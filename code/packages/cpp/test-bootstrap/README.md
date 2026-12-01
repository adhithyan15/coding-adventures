# test-bootstrap (C++)

Three C++17 bindings over the authoritative C engines of [`c/test-bootstrap`](../../c/test-bootstrap/):

- **L0 Bootstrap Harness & L1 Assertions (`ca::tf` / `tf`)** — spec `code/specs/TF01k-cpp-test-bootstrap.md` (TF01 `# tf-lane: cpp`).
- **Property-Based Testing (`ca::pbt`)** — spec `code/specs/VER05j-cpp-pbt-binding.md`.
- **Coverage-Guided Fuzzing (`ca::fuzz`)** — spec `code/specs/VER06k-cpp-fuzz-binding.md`.

Per policy WD-901, C++ binds over C rather than implementing a second engine: TFV parsing, IEEE-754 float64 canonicalization, SplitMix64/FNV-1a/sub-seeds/Fisher-Yates shuffle, TAP v14 emission, shrinking, mutators, and crash signatures all come from `c/test-bootstrap`, unchanged. All `ca::pbt` and `ca::fuzz` APIs remain 100% backwards-compatible, and `tf_*.hpp` functions are pure `inline` so downstream packages linking only `pbt_*.c`/`fuzz_*.c` incur no link-time dependency on `tf_*.c`.

---

## Level 0 Harness & Level 1 Assertions (`ca::tf` / `tf`)

```cpp
#include "test_bootstrap.hpp"

int main(int argc, char** argv) {
    tf::describe("math", [] {
        tf::it("adds integers", [] {
            tf::expect(2 + 2).to_be(4);
            tf::expect(0.0).not_().to_be(-0.0);
        });
        tf::it("catches exceptions", [] {
            tf::expect([] { throw std::runtime_error("boom"); }).to_throw("boom");
        });
    });
    return tf::run_tests(argc, argv);
}
```

- **RAII & Core Types**: `Value` (`tf_value_t`), `TfvDoc` / `TfvRecordView` (`tf_doc_t`), `[[nodiscard]] Verdict` (`tf_verdict_t`), `Prng` (`tf_splitmix64_t`), `Ctx`, `Suite`, `Runner`.
- **Exception Boundary**: every C callback is a `noexcept` trampoline; escaping C++ exceptions allow stack RAII objects to unwind cleanly in C++ and yield `Verdict::fail("panic", "the test panicked")` without leaking `what()` into TAP.
- **L0 DSL & CLI**: `describe`, `it`, `test`, `skip`, `test_skip`, `todo`, `before_each`, `after_each`, `before_all`, `after_all`, and `run_tests(argc, argv)` supporting `--seed <u64>`, `--filter <pattern>`, `--fail-fast`, `--list`, `--format=tap|pretty`, `--no-color`, `--sabotage always-pass`, and `--nocapture`.
- **L1 Matchers**: `expect(val)` with `.not_()`, `.to_be`, `.to_equal`, `.to_be_truthy`, `.to_be_falsy`, `.to_be_null`, `.to_be_defined`, `.to_be_nan`, `.to_be_greater_than`, `.to_be_greater_than_or_equal`, `.to_be_less_than`, `.to_be_less_than_or_equal`, `.to_be_close_to`, `.to_contain`, `.to_have_length`, `.to_match`, `.to_throw`, and `tf::fail(msg)`.
- **Self-Corpus**: `tools/self_corpus_runner.cpp` replays all 85 cases of `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (`# tf-lane: cpp`), verified in sabotage mode by `code/scripts/warrant_negctl.py`.

---

## Property-Based Testing (`ca::pbt`)

An idiomatic, header-only **C++17 binding** over the C property-based testing engine (`c/test-bootstrap`, spec VER05i), replaying the shared `pbt-v1` corpus (25 cases) through `ca::pbt`.

```cpp
#include "test_bootstrap.hpp"
namespace pbt = ca::pbt;

int main() {
    pbt::Gen xs = pbt::gen::list(pbt::gen::integer(0, 10), 0, 6);
    pbt::Options opts;
    opts.ci = pbt::CiMode::Off;  // the default REDACTS: no seed, no witness
    pbt::Verdict v = pbt::for_all(xs, [](pbt::ValueView list) {
        std::int64_t sum = 0;
        for (std::size_t i = 0; i < list.size(); ++i) sum += list.at(i).as_i64();
        return sum <= 20;
    }, /*seed=*/7, opts);
    if (!v.passed()) {
        return 1;
    }
}
```

---

## Fuzzing (`ca::fuzz`)

A header-only **C++17 binding** over the C coverage-guided fuzz engine (`include/fuzz_bootstrap.hpp`, spec VER06k / VER06j), replaying the `fuzz-v1` corpus (25 cases) and 820 Go reference vectors.

```cpp
#include "fuzz_bootstrap.hpp"
namespace fz = ca::fuzz;

int main() {
    fz::Options opts;
    opts.max_iterations = 2000;
    fz::Report r = fz::run({fz::Bytes{'A', 'B', 'C'}}, opts, [](fz::ByteView d, fz::Handle& h) {
        h.edge(1);
        if (d.size() > 0 && d[0] == 0xFF) throw fz::Crash("ff", {"parse"});
    });
    for (const std::string& line : r.tap_failures("my_target")) { (void)line; }
}
```

---

## Build and test

`BUILD` runs `tools/run.sh`: for every available C++ compiler (`g++`, `clang++`) it compiles the C engines in strict ISO C17 and the C++ tests + `tools/self_corpus_runner.cpp` in strict ISO C++17 (`-pedantic-errors -Wall -Wextra -Werror`), runs all 15 test suites (`test_tf_*`, `test_api`, `test_exceptions`, `test_alloc_throw`, `test_corpus`, `test_fuzz_*`), executes `self_corpus_runner` and `code/scripts/warrant_negctl.py -- <runner> --sabotage always-pass`, then repeats all test binaries + `self_corpus_runner` under AddressSanitizer + UndefinedBehaviorSanitizer. `BUILD_windows` runs `tools\run.ps1` under MSVC (`cl.exe` / `clang-cl.exe`, `/std:c++17 /permissive- /W4 /WX /EHsc`).

## Where it sits

Provides L0 (`ca::tf` harness), L1 (`expect` assertions), and L2 (`ca::pbt`, `ca::fuzz`) of the VER testing pyramid for C++ packages. Dependencies: the C++17 standard library and `c/test-bootstrap`. No runtime capabilities (`required_capabilities.json` is empty).
