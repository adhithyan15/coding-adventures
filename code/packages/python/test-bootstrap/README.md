# coding-adventures-test-bootstrap

Zero-dependency Python test foundation providing the TF01 Level 0 bootstrap harness (`TF01c`), deterministic PRNG (`SplitMix64`), property-based testing with shrinking, coverage-guided fuzz harness, and structured TFV/evidence summaries compatible with VER00/VER13 verified shipping policies.

## Features

- **TF01 Level 0 Bootstrap Harness** (`TF01` / `TF01c`):
  - **Strict TFV v1 Parser & Value AST** (`parse_tfv_file`, `TfvValue`, `encode_tfv_file`): exact IEEE-754 float bit patterns (`-0.0 != +0.0`, canonical NaN), arbitrary-precision integers up to 1,000 digits, depth guard (`<= 64`), and arbitrary `TfvValue` map keys, while keeping legacy `parse_tfv` / `TFVRecord` 100% backward compatible.
  - **Pure Verdict Core** (`deep_equal`, `error_is`, `HarnessVerdict`, `REGISTERED_FAILURE_IDS`): closed 15-id failure vocabulary validated at the TAP serialization boundary.
  - **Deterministic TAP v14 Runner** (`Suite`, `Ctx`, `run_main`, `parse_args`): UTF-8 byte-sorted test IDs shuffled with `SplitMix64(run_seed)`, isolated per-test `sub_seed`, YAML-escaped failure diagnostics, exception containment (`panic`), upfront `1..N` plan flush, and `--sabotage always-pass` failure detection.
  - **Self-Corpus Conformance**: replays all 85 cases of `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (`tests/self_corpus_runner.py` and `tests/test_self_corpus.py`), verified externally by `code/scripts/warrant_negctl.py`.
  - **Level 1 Assertions** (`expect`, `assert_deep_equal`, `assert_error_is`): ergonomic matchers built on `values_equal`.
- **SplitMix64 PRNG**: Exact 64-bit deterministic pseudorandom generator, matching reference vectors (`seed 0 -> 0xe220a8397b1dcdaf`), unbiased rejection sampling in `bounded(n)`, `shuffled(seed, ids)`, `sub_seed(run_seed, id)`, and FNV-1a 64-bit hashing.
- **Property-Based Testing** (VER05 / VER05c): a `Gen` generator algebra (`gen_int`, `gen_bytes`, `gen_list`, `gen_tuple`, `frequency`, `map`, `filter`, `flat_map`, ...) with *integrated* shrinking, so a shrunk `gen_int(5, 10)` value never leaves `[5, 10]`; conforming shrinkers returning `(minimal, steps)`; an honest runner (`check_property`) and the convenience runner `for_all`. Conforms to the shared `pbt-v1` corpus (see below).
- **Fuzz Engine** (VER06d): coverage-guided and conforming to the shared `fuzz-v1` corpus: mutator algebra, 8,192-byte coverage bitmap, power schedule, crash dedup by `sig_hash`, minimisation, private TAP reporting, and real coverage for Python code through `sys.monitoring` (with a `sys.settrace` fallback). `fuzz_function(fn, corpus, options)` for plain functions, `fuzz_target` for caller-reported edges, `fuzz_bytes`/`fuzz_text` as thin shells.
- **Structured Test Evidence & TFV**: In-memory TFV (TF01 §2 format) parser and serializer, along with deterministic JSON/TFV assurance report emission (VER00/VER13).
- **CWE-400 Hardening**: Strict upper bounds on input sizes (`MAX_INPUT_BYTES`), case counts (`MAX_CASES`), shrink iterations (`MAX_SHRINK_STEPS`), and fuzz iterations (`MAX_ITERATIONS`), with strict input validation on all entrypoints.

## Porting helpers (`testkit`)

Pure, zero-capability helpers for suites that grew up on other runners:

```python
from coding_adventures_test_bootstrap import (
    Suite, approx, parametrize, raises, register_namespace, run_main, MonkeyPatch,
)

def test_close() -> None:
    assert 0.1 + 0.2 == approx(0.3)

class TestParse:
    def setup_method(self, method) -> None:
        self.text = "42"

    def test_bad(self) -> None:
        with raises(ValueError, match="invalid literal") as info:
            int("x")
        assert info.type is ValueError

if __name__ == "__main__":
    suite = Suite()
    register_namespace(suite, "demo", globals())          # test_* and Test* classes
    parametrize(suite, "demo/sq", [(2, 4), (3, 9)], lambda n, sq: None)
    raise SystemExit(run_main(suite))
```

`raises(match=...)` takes a substring (`str`) or a compiled pattern you built
yourself (`re.compile(...)`): the bootstrap never imports `re`, so its capability
audit stays at zero. `MonkeyPatch` reverses `setattr`/`delattr`/`setitem`/`delitem` patches. Temp
directories, `chdir`, env patching and skip/xfail are intentionally absent: they
need host authority or widen the closed TAP vocabulary, so tests import `tempfile`
/ `os` themselves and return early with a comment when a precondition is missing.
Spec: `code/specs/TF01c-python-test-bootstrap.md` §8.

## L0 Bootstrap Harness (`TF01c`)

```python
from coding_adventures_test_bootstrap import Suite, TfvInt, parse_args, run_main

suite = Suite()
suite.add("math/add", lambda ctx: ctx.deep_equal(TfvInt(2 + 2), TfvInt(4)))
# Run with `--seed <u64>` or `--sabotage always-pass`
# exit_code = run_main(suite)
```

Replay the committed `test-bootstrap-v1` corpus directly and check sabotage mode:

```sh
python tests/self_corpus_runner.py
python ../../../scripts/warrant_negctl.py -- python tests/self_corpus_runner.py --sabotage always-pass
```

Spec: `code/specs/TF01c-python-test-bootstrap.md`. Independent oracle: `python code/scripts/bootstrap_harness_conformance.py`.

## Property testing

```python
from coding_adventures_test_bootstrap import (
    PbtOptions, check_property, for_all, gen_int, gen_list, ci_from_environ,
)
import os

# Convenience runner: returns the raw counterexample, shrunk inside the bounds.
result = for_all(lambda x: x < 10, gen_int(0, 100), count=200, seed=7)
assert not result.passed and result.shrunken == (10,)

# Honest runner: closed failure ids, re-verified witness, CI redaction.
verdict = check_property(
    42,
    gen_list(gen_int(0, 9), 0, 8),
    lambda xs: sum(xs) <= 20,
    PbtOptions(num_tests=200, ci=ci_from_environ(os.environ)),
)
print(verdict.failure_id, verdict.message)
```

A property **fails** when it returns exactly `False`; returning `None` (assertion
style) passes, and an exception is `property-panic`. A run that evaluates zero
cases is `property-exhausted`, never a pass.

`PbtOptions.ci` defaults to `None`, which *redacts* (no witness, no seed in the
message; only the iteration, step count and a `repro-fnv` digest). The package
has zero capabilities, so it cannot read `CI` itself: pass
`ci=ci_from_environ(os.environ)`, or `ci=False` for local verbose output.

### Conformance

The engine reproduces all 25 cases of `code/specs/fixtures/pbt-v1/cases.json`
(generator outputs, shrink minimals **and** step counts, replay, filter
exhaustion, failure-id validation, strict-parser rejection).
`pbt_corpus.run_pbt_corpus(cases)` returns the list of problems (empty means
conformant); `tests/test_pbt_corpus.py` runs it against the committed fixture,
asserts 25 cases were evaluated, and contains negative controls proving a
corrupted expectation, a truncated list or an unknown op is reported. Spec:
`code/specs/VER05c-python-pbt-engine.md`. The independent reference is
`python code/scripts/pbt_conformance.py`.

### Breaking changes in 0.2.0

`shrink_int`/`shrink_list`/`shrink_bytes` now implement the corpus shrinkers and
return `(minimal, steps)`; `shrink_text` and `shrink_value` are gone.

## Fuzzing

```python
from coding_adventures_test_bootstrap import FuzzOptions, fuzz_function, tap_failures

def target(data: bytes) -> None:
    if len(data) >= 3 and data[0] == 0xFF and data[1] == 0x80 and data[2] == 0x7F:
        raise ValueError("bug")          # any Exception is a crash

report = fuzz_function(target, [b"\x00" * 4], FuzzOptions(max_iterations=5000, seed=7))
report.coverage_tier   # "sys.monitoring" | "sys.settrace" | "black-box-uninstrumented"
report.is_clean        # True only if >= 1 iteration ran and nothing failed
tap_failures(report, "my_target")   # ["not ok 1 - my_target [fuzz-crash:1a2b3c4d]"]
```

A campaign is a pure function of its inputs: the same corpus, options and
target give the same report. Crash inputs (`CrashRecord.minimal_input`) are
private: public output is only the opaque `not ok N - target [fuzz-crash:hex8]`
line. The corpus runner `run_fuzz_corpus(cases)` checks the engine against
`code/specs/fixtures/fuzz-v1/cases.json`.
