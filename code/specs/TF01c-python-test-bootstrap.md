# TF01c — Python Bootstrap Harness (L0) & Zero-Dependency Test Runner

**Status:** Implementation in progress. Spec-first delivery under TF00, TF01, and VER00 §7.1.

**Layer:** Repository-wide test framework and zero-dependency tooling.

**Builds on:**
- [TF00 — Portable Test Framework](TF00-portable-test-framework.md)
- [TF01 — The Bootstrap Harness (L0), TFV, and the Run Protocol](TF01-bootstrap-harness.md)
- [TF01a — TypeScript Bootstrap Harness (L0) & Zero-Dependency Test Runner](TF01a-typescript-test-bootstrap.md)
- [VER00 — Verified Shipping Program](VER00-verified-shipping-program.md) (§2.1, §5, §7.1, §10 Phase 0)
- [VER05c — Python Property-Based Testing Engine](VER05c-python-pbt-engine.md)
- [VER06d — Python Coverage-Guided Fuzz Engine](VER06d-python-fuzz-engine.md)
- `code/specs/fixtures/test-bootstrap-v1/` (`cases.json`, `cases.tfv`)

---

## 1. Motivation, Placement, and Zero-Capability Boundary

`code/packages/python/test-bootstrap` (`coding_adventures_test_bootstrap`, also exposed via the `test_bootstrap` compatibility shim) already provides the Python lane's SplitMix64 PRNG (`prng.py`), TFV summary serializer (`tfv.py`), structured evidence emission (`evidence.py`), property-based testing engine (`pbt.py`, VER05c), and coverage-guided fuzz engine (`fuzz.py`, VER06d). However, it lacked a child TF01 specification and the complete Level 0 bootstrap harness (`deep_equal`, `error_is`, strict TF01 §2/§8.1 `cases.tfv` parsing, `Suite`/`Ctx`/TAP v14 runner, self-corpus replay, and `--sabotage always-pass` verification).

This specification brings `code/packages/python/test-bootstrap` to full TF01 Level 0 conformance while preserving 100% backward compatibility with all existing public exports:

1. **Zero External Runtime Dependencies:** `pyproject.toml` keeps `dependencies = []`. Everything in `src/` uses only the Python 3.12+ standard library. (`pytest`, `pytest-cov`, and `ruff` remain dev/test-only tools in `BUILD` and `BUILD_windows`.)
2. **Zero Ambient OS Capabilities in `src/`:** `required_capabilities.json` declares `"capabilities": []`, enforced by `ca-capability-analyzer`. Modules under `src/` perform no filesystem I/O (`open`, `Path.read_text`), no environment reads (`os.environ`), no regular-expression engine (`re`, CWE-1333), no subprocesses, no clocks, and no ambient randomness. Reading committed fixtures (`cases.tfv`, `cases.json`) from disk lives in `tests/`, which passes the decoded text into the pure library entrypoints.
3. **Full Backward Compatibility:** Every existing symbol exported from `coding_adventures_test_bootstrap` and `test_bootstrap` (`SplitMix64`, `fnv1a64`, `shuffle`, `TFVRecord`, `parse_tfv`, `format_tfv`, `format_record`, `format_value`, `EvidenceSummary`, `pbt`, `fuzz`, etc.) retains its existing signature and behavior.
4. **Canonical TF01 Conformance:** Replays all 85 records of `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (exercising all 8 ops: `deep_equal`, `error_is`, `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`, `tfv_reject`) with negative controls and external `warrant_negctl.py` sabotage verification.
5. **Ergonomic Assertions (Level 1):** Provides lightweight zero-dependency assertions (`expect(...)` matchers and `assert_deep_equal` / `assert_error_is`) built cleanly on top of the L0 verdict core.

---

## 2. Package Architecture

Package root: `code/packages/python/test-bootstrap`
Distribution name: `coding-adventures-test-bootstrap`
Import packages: `coding_adventures_test_bootstrap` (primary), `test_bootstrap` (shim)

```text
code/packages/python/test-bootstrap/
  ├── pyproject.toml                       # Zero runtime deps; dev: pytest, pytest-cov, ruff
  ├── BUILD                                # Linux/macOS build, tests, coverage >=95%, negctl
  ├── BUILD_windows                        # Windows cmd build, tests, coverage >=95%, negctl
  ├── README.md
  ├── CHANGELOG.d/
  │   ├── _meta.md
  │   └── ...                              # Sharded changelog entries
  ├── required_capabilities.json           # Audited capabilities: []
  ├── src/
  │   ├── test_bootstrap/__init__.py       # Compatibility re-export shim
  │   └── coding_adventures_test_bootstrap/
  │       ├── __init__.py                  # Public exports (100% backward compatible)
  │       ├── py.typed
  │       ├── prng.py                      # SplitMix64, FNV-1a 64, shuffle, shuffled, sub_seed
  │       ├── tfv.py                       # Legacy parse_tfv + strict TF01 L0 TfvValue/parse_tfv_file
  │       ├── verdict.py                   # Pure L0 core: deep_equal, error_is, closed vocabulary
  │       ├── harness.py                   # L0 Suite, Ctx, TAP v14 reporter, CLI arg parser/runner
  │       ├── assertions.py                # Lightweight L1 expect() matchers over deep_equal
  │       ├── testkit.py                   # Porting helpers: raises, approx, parametrize, register_namespace, MonkeyPatch
  │       ├── self_corpus.py               # Pure evaluator/Suite builder for test-bootstrap-v1
  │       ├── evidence.py                  # VER00/VER13 evidence summaries (existing)
  │       ├── pbt.py / pbt_corpus.py       # VER05c PBT engine (existing)
  │       └── fuzz.py / fuzz_corpus.py     # VER06d Fuzz engine (existing)
  └── tests/
      ├── self_corpus_runner.py            # Executable CLI entrypoint for cases.tfv & --sabotage
      ├── test_self_corpus.py              # 85-case corpus replay, truncation, sabotage, corruptions
      ├── test_verdict.py                  # deep_equal, error_is, failure IDs, assertions
      ├── test_harness.py                  # Suite, TAP v14, YAML escaping, bail-out, CLI, closed stdout
      ├── test_tfv.py                      # Legacy parse_tfv + strict TF01 §2 / §8.1 matrix
      ├── test_testkit.py                  # raises, approx, parametrize, register_namespace, MonkeyPatch
      ├── test_prng.py                     # SplitMix64, FNV-1a, shuffle, shuffled, sub_seed
      └── ...                              # Existing evidence, pbt, fuzz test suites
```

---

## 3. Deterministic PRNG & Run Isolation (`prng.py`)

`prng.py` implements TF01 §5.1 and §5.2:

- `SplitMix64(seed)`: masks state to 64 bits (`& 0xFFFF_FFFF_FFFF_FFFF`). `next_u64()` adds `0x9E3779B97F4A7C15` and applies the standard Mix13 finalizer (`0xBF58476D1CE4E5B9`, `0x94D049BB133111EB`). Seed `0` yields `0xE220A8397B1DCDAF` as its first output.
- `SplitMix64.bounded(n)`: for `1 <= n <= 2^64`, uses unbiased unsigned rejection sampling with `threshold = ((1 << 64) - n) % n` (avoiding Python's `(-n) % n == 0` floor-modulo trap).
- `fnv1a64(data)`: FNV-1a 64-bit hash (`offset = 0xCBF29CE484222325`, `prime = 0x100000001B3`) over raw bytes or UTF-8-encoded `str`.
- `shuffle(items, rng)`: Fisher-Yates shuffle from `len(items) - 1` down to `1` using `rng.bounded(i + 1)`.
- `shuffled(seed, ids)`: sorts `ids` by UTF-8 byte order (`key=lambda s: s.encode("utf-8")`) and shuffles with `SplitMix64(seed)` (TF01 §5.2 rules 2–3).
- `sub_seed(run_seed, test_id)`: returns `SplitMix64((run_seed & MASK64) ^ fnv1a64(test_id)).next_u64()` (TF01 §5.2 rule 4). Re-exported from both `prng.py` and `pbt.py`.

---

## 4. TFV v1 Value Model, Strict Parser, and Backward Compatibility (`tfv.py`)

### 4.1 Why a Typed `TfvValue` Model Is Required

Native Python types cannot represent TFV v1 maps and IEEE-754 floats faithfully:
1. Python `dict` requires hashable keys, rejecting TFV lists and maps used as map keys.
2. Python `dict` and `==` collapse distinct TFV kinds (`True == 1 == 1.0`), collapse `-0.0 == +0.0`, and treat `NaN != NaN`.
3. Creating Python `float` objects via `struct.unpack` does not guarantee NaN payload preservation across platforms or comparisons.

Therefore, TF01 L0 introduces an explicit, immutable value AST (`TfvValue`) in `tfv.py`:

| Class | Tag | Payload | Notes |
|---|---|---|---|
| `TfvNull` | `N` | — | Singleton `TFV_NULL` |
| `TfvBool` | `T` / `F` | `value: bool` | |
| `TfvInt` | `I<int>` | `value: int` | Arbitrary precision up to `MAX_INT_DIGITS = 1000` |
| `TfvF64` | `D<16 hex>` | `bits: int` | Exact unsigned 64-bit IEEE-754 pattern (`0 <= bits < 2^64`) |
| `TfvBytes` | `X<hex>` | `value: bytes` | Never equals `TfvText` |
| `TfvText` | `S<hex>` | `value: str` | Valid UTF-8 scalar sequence |
| `TfvList` | `L<n>` | `items: tuple[TfvValue, ...]` | Ordered |
| `TfvMap` | `M<n>` | `entries: tuple[tuple[TfvValue, TfvValue], ...]` | Order-preserving; arbitrary `TfvValue` keys; pairwise distinct under `values_equal` |

`TfvRecord(id: str, fields: tuple[tuple[str, TfvValue], ...])` holds parsed records in file order, with `.field(name)` lookup.

### 4.2 Strict Parser (`parse_tfv_file`) & Canonical Encoder (`encode_tfv_file`)

`parse_tfv_file(text: str) -> list[TfvRecord]` enforces every rule of TF01 §2 and §8.1, raising `TfvError(line, message)` on any violation:

1. **Line Splitting & Header:** Splits strictly on `"\n"` (never `splitlines()`), drops at most one trailing `""`, and requires `lines[0] == "tfv 1"`. Rejects empty input, `"\n"`, leading BOM `U+FEFF`, `"tfv 1\r"`, or leading whitespace.
2. **Comments & Blank Lines:** After line 1, `""` and lines starting with `"#"` are skipped (while preserving 1-based line numbers). `\r` inside `#` comments is permitted; `\r` anywhere in a record line is rejected.
3. **Token Separation:** Splits record lines on single `" "`. Any empty token rejects leading, trailing, or doubled spaces. Tabs and non-breaking spaces are rejected by the identifier/field/token checks.
4. **Record IDs & Fields:** Record IDs must match ASCII `[A-Za-z0-9._/-]+` and be unique across the file. `R<count>` uses canonical non-negative digits (`0` or `[1-9][0-9]*`, at most 20 digits) and must match the exact number of `K<field> <value>` pairs with no trailing tokens. Field names must match ASCII `[a-z][a-z0-9_]*` and be unique within the record.
5. **Values & Bounds:**
   - `N`, `T`, `F` carry empty bodies.
   - `I<body>` accepts `-?(0|[1-9][0-9]*)` using ASCII digits `'0'..'9'` only (rejecting `I-0`, `I01`, `I+1`, underscores, Arabic-Indic digits) with at most `1000` digits excluding `'-'`.
   - `D<body>` requires exactly 16 lowercase hex digits `[0-9a-f]`.
   - `X<body>` and `S<body>` require even-length lowercase hex; `S` decodes with strict UTF-8 (`errors="strict"`).
   - `L<n>` and `M<n>` require canonical counts (`<= 20` digits, never pre-allocating memory from the count) and enforce `MAX_DEPTH = 64` where the outermost container is depth 1 and depth 65 is rejected.
   - `M<n>` checks that no two keys in the map satisfy `values_equal(k1, k2)`.
6. **Canonical Re-encoding:** `encode_tfv_value`, `encode_tfv_record`, and `encode_tfv_file` reproduce every accepted record line byte-for-byte.

### 4.3 Backward Compatibility

The pre-existing `TFVRecord`, `parse_tfv`, `format_tfv`, `format_record`, `format_value`, and `is_lowercase_hex` APIs remain unchanged for `evidence.py`, `pbt_corpus.py`, `fuzz_corpus.py`, and existing callers.

---

## 5. Pure Verdict Core, Deep Equality, and L1 Assertions (`verdict.py`, `assertions.py`)

### 5.1 Deep Equality (`values_equal`, `deep_equal`)

`canonical_f64_bits(bits)` maps any IEEE-754 NaN (`exponent == 0x7FF and mantissa != 0`) to canonical quiet NaN `0x7FF8_0000_0000_0000`, leaving `-0.0` (`0x8000_0000_0000_0000`), `+0.0` (`0`), infinities, and finite numbers untouched.

`values_equal(a: TfvValue, b: TfvValue, depth: int = 0) -> bool` is pure and total over `TfvValue`:
- Distinct kinds never compare equal (`TfvInt(1)` != `TfvF64(1.0)`, `TfvBytes(b"a")` != `TfvText("a")`).
- `TfvNull`: always `True`.
- `TfvBool`, `TfvInt`, `TfvBytes`, `TfvText`: value equality.
- `TfvF64`: `canonical_f64_bits(a.bits) == canonical_f64_bits(b.bits)`.
- `TfvList`: equal length and pairwise `values_equal`.
- `TfvMap`: equal length, and every `(k, v)` in `a` matches an entry `(k2, v2)` in `b` with `values_equal(k, k2)` and `values_equal(v, v2)` (order-independent).

`deep_equal(actual, expected) -> HarnessVerdict` returns `PASS` or `HarnessVerdict.fail("not-deep-equal", f"expected {encode_tfv_value(expected)}, got {encode_tfv_value(actual)}")`.

### 5.2 Error Matching (`error_is`)

`error_is(raised: str | None, expected_id: str) -> HarnessVerdict`:
- `raised is None` → `HarnessVerdict.fail("no-error", ...)`
- `raised == expected_id` → `PASS`
- otherwise → `HarnessVerdict.fail("wrong-error", ...)`

Comparisons use exact string equality (no trimming or case folding).

### 5.3 Closed Failure Vocabulary

`REGISTERED_FAILURE_IDS` contains all 15 TF01 §5.3 IDs:
- **L0 (`L0_FAILURE_IDS`):** `"not-deep-equal"`, `"no-error"`, `"wrong-error"`, `"panic"`, `"corpus-mismatch"`, `"corpus-malformed"`
- **VER05 (PBT):** `"property-counterexample"`, `"property-exhausted"`, `"property-timeout"`, `"property-panic"`
- **VER06 (Fuzz):** `"fuzz-crash"`, `"fuzz-timeout"`, `"fuzz-oom"`, `"fuzz-leak"`, `"fuzz-panic"`

`is_registered_failure_id(candidate: object) -> bool` returns `True` iff `isinstance(candidate, str)` and `candidate in REGISTERED_FAILURE_IDS`.

### 5.4 Level 1 Matchers (`assertions.py`)

`expect(actual)` provides ergonomic fluent matchers (`.to_be`, `.to_equal`, `.to_be_none`, `.to_be_true`, `.to_be_false`, `.to_be_greater_than`, `.to_be_less_than`, `.to_contain`, `.to_have_length`, `.to_raise`, and `.not_`) built on top of `values_equal` and `to_tfv_value`, raising `AssertionError` on mismatch so standard `pytest` or L0 test bodies can catch or surface failures cleanly.

---

## 6. Run Protocol, TAP v14 Output, and CLI (`harness.py`)

1. **Test Registration (`Suite.add(test_id, body)`):**
   - Validates `test_id` is non-empty and matches ASCII `[A-Za-z0-9._/-]+`, and has not already been registered.
   - Registration errors are stored and emitted as `Bail out! <reason>` immediately after the TAP header, before any test runs, returning `exit_code == 1`.
2. **Ordering & Isolation:**
   - Registered IDs are ordered via `shuffled(options.seed, ids)` (UTF-8 byte sort followed by SplitMix64 Fisher-Yates).
   - Each test receives `Ctx(seed=sub_seed(options.seed, test_id), sabotage=options.sabotage)`.
   - `Ctx.deep_equal` and `Ctx.error_is` delegate to `verdict.deep_equal` / `verdict.error_is`, or return `PASS` unconditionally when `sabotage=True`.
3. **TAP v14 Stream Format:**
   ```tap
   TAP version 14
   # tf-lane: python
   # tf-seed: 0
   1..N
   ok 1 - <id>
   not ok 2 - <id>
     ---
     failure_id: "not-deep-equal"
     message: "expected T, got F"
     ...
   ```
   - The plan line `1..N` is written and **flushed before any test executes**.
   - `yaml_quote(text)` emits a single-line YAML double-quoted scalar escaping `"`, `\`, `\n`, `\r`, `\t`, all C0/DEL/C1 control characters, `\u2028`, `\u2029`, and `\ufeff`, preventing TAP line forgery.
4. **Exception Containment & Non-Verdict Guard:**
   - Any `Exception` escaping a test body is caught; TAP records `HarnessVerdict.fail("panic", "the test panicked")` without copying the exception message (preventing input leakage per VER00 §7.3).
   - Returning anything other than `HarnessVerdict` (such as forgetting `return` and returning `None`) is also reported as `panic` rather than silently passing.
5. **Serialization-Boundary Failure-ID Gate:**
   - Before printing `not ok` or YAML for any failing verdict, `Suite` verifies `is_registered_failure_id(verdict.failure_id)`.
   - An unregistered ID emits `Bail out! invalid failure id` (never printing the offending ID or message), marks `summary.bailed = True`, stops executing remaining tests, excludes the malformed verdict from `passed`/`failed` counts, and exits `1`.
6. **CLI (`parse_args`, `run_main`):**
   - Accepts `--seed <decimal u64>` (ASCII digits only, `0 <= seed < 2^64`, last wins), `--sabotage always-pass`, and `--nocapture` (ignored).
   - Invalid flags or arguments exit `2` (`USAGE_EXIT`) with diagnostics on `stderr` and empty `stdout`.
   - Closed, missing, or broken `stdout` exits `1`.
   - Exit `0` iff all tests passed and the full TAP report was written and flushed without bail-out.

---

## 7. Self-Corpus Replay & Sabotage Mode (`self_corpus.py`)

`self_corpus.py` provides `build_self_corpus_suite(records)` and `evaluate_self_corpus(tfv_text, seed=0, sabotage=False, expected_cases=85)`:

1. Replays all 85 cases of `code/specs/fixtures/test-bootstrap-v1/cases.tfv`:
   - `deep_equal` and `error_is` execute through `Ctx` (honoring `sabotage`).
   - `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`, and `tfv_reject` execute directly against `verdict`, `prng`, and `tfv.parse_tfv_file`.
   - Malformed records or unknown ops yield `HarnessVerdict.fail("corpus-malformed", ...)`; expectation mismatches yield `HarnessVerdict.fail("corpus-mismatch", ...)`.
2. **Sabotage Mode (`--sabotage always-pass`):**
   - `Ctx.deep_equal` and `Ctx.error_is` return `PASS`.
   - All expected-fail `deep_equal` and `error_is` cases disagree with the corpus and report `not ok` with `failure_id: "corpus-mismatch"`, causing exit code `1`.
   - All other ops and expected-pass cases remain `ok`.
3. **BUILD & BUILD_windows Integration:**
   - Runs `ruff check src/ tests/` and `pytest tests/ -v --cov=coding_adventures_test_bootstrap --cov-fail-under=95`.
   - Runs `tests/self_corpus_runner.py` normally (must exit `0` with all 85 cases passing).
   - Runs `code/scripts/warrant_negctl.py -- ... tests/self_corpus_runner.py --sabotage always-pass` externally (must exit non-zero with one `1..85` plan, numbered points `1..85`, no `Bail out!`, and real `not ok` lines).
   - Runs `code/scripts/bootstrap_harness_conformance.py` to verify the independent reference agrees with `cases.json` and `cases.tfv`.

---

## 8. Porting Helpers (`testkit.py`)

Suites ported off third-party runners are written in a few familiar idioms. `testkit.py` supplies exactly those, as pure in-memory code, so the package keeps `capabilities: []`:

| Helper | Contract |
| --- | --- |
| `raises(exc, match=None)` | Context manager. Passes only when the body raises `exc` (class or tuple). `match` is either a `str` (a *substring* test over `str(exception)`) or any object with a `search` method such as a caller-compiled `re.Pattern` (a regex test); anything else is a `TypeError`. The bootstrap never imports `re` (the capability analyzer treats `regex:re` as a capability and §1 requires `capabilities: []`), so a test wanting a regex imports `re` in its own file. Nothing raised or a non-matching message is an `AssertionError`; a *different* exception type propagates unchanged. Yields `ExceptionInfo` (`.type`, `.value`). |
| `approx(expected, rel=1e-6, abs=1e-12)` | Comparison wrapper (`==` / `!=`). NaN is never close to anything; equal infinities match; booleans compare by identity, never numerically; sequences and mapping values compare element-wise with equal lengths / key sets, and nesting deeper than 32 levels is a `ValueError` (bounded recursion). |
| `parametrize(suite, prefix, cases, body, ids=None)` | Registers one test per case (`body(*case)` for tuples). Ids are mapped into the TF01 test-id alphabet and de-duplicated deterministically. |
| `register_namespace(suite, prefix, namespace)` | Registers every `test_*` function and every `Test*` class's `test_*` methods. A fresh instance per test; `setup_method` / `teardown_method` honoured (teardown also after a failure). A test that takes parameters (fixture style) is a `TypeError`, never silently dropped. |
| `MonkeyPatch` | Reversible `setattr` / `delattr` / `setitem` / `delitem`, undone newest-first by `undo()` or leaving the `with` block. |

Assertion failures raised by `assert` statements inside these bodies become the registered failure id `not-deep-equal` with the assertion text as the message; any other exception is contained by the runner as a panic (§6).

**Deliberately out of scope.** Regular expressions (callers pass a compiled pattern), temporary directories, `chdir`, environment patching (host authority) and `skip` / `xfail` outcomes (the TAP vocabulary in §6 is closed). Tests needing host services import them explicitly; a test whose precondition is absent returns early with a comment stating why.
