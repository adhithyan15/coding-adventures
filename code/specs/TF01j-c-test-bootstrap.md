# TF01j — C Bootstrap Harness (L0) & Zero-Dependency Test Runner

**Status:** Draft. Spec-first delivery under TF00, TF01, and VER00 §7.1 (adding the TF01 Level 0 bootstrap harness and Level 1 assertion API to `code/packages/c/test-bootstrap`).

**Layer:** Repository-wide test framework and zero-dependency C tooling.

**Builds on:**
- [TF00 — Portable Test Framework](TF00-portable-test-framework.md)
- [TF01 — The Bootstrap Harness (L0), TFV, and the Run Protocol](TF01-bootstrap-harness.md)
- [TF01a — TypeScript Bootstrap Harness (L0) & Zero-Dependency Test Runner](TF01a-typescript-test-bootstrap.md)
- [TF01e — Dart Bootstrap Harness (L0) & Zero-Dependency Test Runner](TF01e-dart-test-bootstrap.md)
- [VER05i — C Property-Based Testing Engine](VER05i-c-pbt-engine.md) (`code/packages/c/test-bootstrap`)
- [VER06j — C Fuzz Engine](VER06j-c-fuzz-engine.md) (`code/packages/c/test-bootstrap`)
- `code/specs/fixtures/test-bootstrap-v1/` (`cases.json`, `cases.tfv`)

---

## 1. Motivation and Boundary

This specification defines the **C lane** (`LANE = "c"`) of the Level 0 bootstrap harness and Level 1 assertion helpers inside `code/packages/c/test-bootstrap`, alongside the existing pure-ISO C property-based testing (`pbt.h`) and coverage-guided fuzzing (`fuzz.h`) engines.

Design invariants:
1. **Zero External Runtime Dependencies:** Uses only the ISO C11/C17 standard library (`<stddef.h>`, `<stdint.h>`, `<stdbool.h>`, `<stdlib.h>`, `<string.h>`, `<stdio.h>`, `<setjmp.h>`, `<math.h>`, `<limits.h>`). Compiles cleanly with zero warnings under GCC (`-std=c11 -Wall -Wextra -Werror` and `-std=c17 -pedantic-errors -Wall -Wextra -Werror`), Clang, and MSVC/MinGW (`cl /std:c17 /permissive- /W4 /WX`) across Linux, macOS, and Windows. No GCC-only VLAs, GNU statement expressions, or `__int128` extensions are used.
2. **Coexistence with PBT & Fuzz:** All existing `pbt_*` and `fuzz_*` headers, sources, and tests remain intact and passing. The `tf_*` modules are self-contained and require no link-time dependency on `pbt_*` or `fuzz_*`.
3. **Full TFV v1 Typed AST, Parser, and Canonical Encoder:** Strict line-oriented parsing of `cases.tfv` with 64-level nesting bounds, arbitrary-precision integers up to 1,000 digits stored canonically, strict UTF-8 validation, O(n log n) duplicate record-ID and field-name rejection, duplicate map-key rejection via deep equality, CWE-400 safe allocation (never pre-allocating from untrusted counts), and byte-exact canonical re-encoding.
4. **Bit-Exact Deep Equality:** Canonical IEEE-754 float64 bit comparison via `memcpy` to `uint64_t` (strict-aliasing safe; all NaNs compare equal; `-0.0` does not equal `+0.0`), exact decimal integer comparison up to 1,000 digits, distinct `bytes` vs `text`, ordered lists, and order-insensitive maps.
5. **Deterministic Run Protocol & TAP v14:** UTF-8 byte-order sorting, Fisher-Yates shuffle with `SplitMix64(run_seed)`, isolated per-test sub-seeds, `setjmp`/`longjmp`-based panic/assertion containment with LIFO cleanup callbacks (`tf_ctx_defer`) without leaking unescaped panic messages into TAP, closed 15-ID failure vocabulary enforced at the TAP serialization boundary (`Bail out! invalid failure id`), YAML double-quoted escaping for all control and line-breaking scalars, upfront flushed `1..N` plan line, and explicit `fflush`/`ferror` write-error propagation.
6. **Ergonomic Level 1 Assertions (`tf_assert.h`):** Portable `TF_EXPECT_*` macros and helpers built on top of `tf_values_equal`, `tf_canonical_f64`, and `tf_error_is`.
7. **Self-Corpus Replay & Sabotage Proof:** Standalone CLI `tools/self_corpus_runner.c` replaying all 85 cases in `code/specs/fixtures/test-bootstrap-v1/cases.tfv`, supporting `--seed <u64>`, `--sabotage always-pass`, and `--nocapture`, verified externally by `code/scripts/warrant_negctl.py`.

---

## 2. Package Architecture

Package root: `code/packages/c/test-bootstrap`

```text
code/packages/c/test-bootstrap/
  ├── BUILD                        # # needs-toolchain: python, # build-tool: deps=c/iso-harness
  ├── BUILD_windows                # # needs-toolchain: python, # build-tool: deps=c/iso-harness
  ├── README.md
  ├── CHANGELOG.d/
  │   └── 00050-0-3-0-tf01j-bootstrap.md
  ├── required_capabilities.json   # Pure computation profile (capabilities: [])
  ├── include/
  │   ├── test_bootstrap.h         # Umbrella public header for TF01 L0 + L1
  │   ├── tf_types.h               # tf_value_t AST, tf_record_t, tf_doc_t, tf_verdict_t, 15-ID vocab
  │   ├── tf_tfv.h                 # TFV v1 strict parser & canonical encoder
  │   ├── tf_verdict.h             # memcpy f64 bit ops, canonical_f64, values_equal, deep_equal, error_is
  │   ├── tf_prng.h                # SplitMix64, bounded_strict, fnv1a64, sub_seed, shuffle_order
  │   ├── tf_harness.h             # tf_options_t, tf_ctx_t, tf_suite_t, tf_summary_t, tf_run_main, TAP v14
  │   ├── tf_corpus.h              # Self-corpus evaluator (8 ops) & tf_build_self_corpus_suite
  │   ├── tf_assert.h              # Level 1 TF_EXPECT_* assertion macros & helpers
  │   └── (existing pbt*.h, fuzz*.h)
  ├── src/
  │   ├── tf_internal.h            # Checked allocator & UTF-8 helpers for tf_* units
  │   ├── tf_types.c               # Value/record/doc constructors, clones, destructors, 15-ID vocab
  │   ├── tf_tfv.c                 # TFV v1 parser & canonical encoder
  │   ├── tf_verdict.c             # IEEE-754 f64 bit ops, deep_equal, error_is
  │   ├── tf_prng.c                # SplitMix64, bounded_strict, fnv1a64, sub_seed, shuffle_order
  │   ├── tf_harness.c             # Arg parsing, Suite, Ctx, setjmp/longjmp, YAML quoting, TAP v14
  │   ├── tf_corpus.c              # 8-op self-corpus evaluator
  │   ├── tf_assert.c              # Level 1 assertion runtime support
  │   └── (existing pbt_*.c, fuzz_*.c)
  ├── tools/
  │   ├── self_corpus_runner.c     # Standalone CLI replaying test-bootstrap-v1/cases.tfv
  │   ├── run.sh                   # POSIX compiler + ASan/UBSan + self_corpus_runner + negctl
  │   ├── run.ps1                  # Windows MSVC + self_corpus_runner.exe + negctl
  │   └── coverage.sh              # Optional llvm-cov report
  └── tests/
      ├── test_tf_tfv.c            # TFV parser, encoder round-trip, rejection vectors, CWE-400 bounds
      ├── test_tf_verdict.c        # deep_equal, error_is, f64 bit edge cases, 15-ID vocab
      ├── test_tf_harness.c        # CLI args, sorting, shuffling, sub-seed, setjmp panic, YAML, bail-out, sink errors
      ├── test_tf_assert.c         # Level 1 TF_EXPECT_* macros (pass, fail, negated, panic expectations)
      ├── test_tf_corpus.c         # Full 85-case test-bootstrap-v1 replay + sabotage parity + malformed records
      └── (existing test_*.c)
```

---

## 3. TFV v1 Typed AST, Parser, and Canonical Encoder

The parser implements every invariant of TF01 §2 and §8.1:

1. **Header and Line Structure:**
   - Input bytes `[0..len)` are validated as strict UTF-8 before parsing.
   - The first line (up to `\n` or end of input) must be literally `"tfv 1"` (rejects empty input, single `\n`, BOM `U+FEFF`, and `"tfv 1\r"`).
   - Blank lines and lines starting with `#` after line 1 are skipped (while preserving 1-based line numbers). `\r` inside a `#` comment line is ignored; `\r` anywhere in a record line is rejected.
   - Tokens in a record line are separated by a single ASCII space (`' '`); leading, trailing, or consecutive spaces are rejected.
2. **Record & Field Syntax:**
   - Record IDs match `^[A-Za-z0-9._/-]+$` (non-empty ASCII) and must be unique across the file (checked via `qsort` + adjacent comparison in O(n log n)).
   - Field count `R<n>` uses canonical non-negative integer syntax `^(0|[1-9][0-9]*)$`. Containers (`R`, `L`, `M`) grow dynamically as elements are actually parsed and never pre-allocate memory from an untrusted count (CWE-400).
   - Field names `K<name>` match `^[a-z][a-z0-9_]*$`, preserve order, and must not repeat within a record.
3. **Typed Values (`tf_value_t` tagged union):**
   - `TF_VAL_NULL` (`N`)
   - `TF_VAL_BOOL` (`T`, `F`)
   - `TF_VAL_INT` (`I<int>`): canonical decimal string matching `^-?(0|[1-9][0-9]*)$`, rejecting `I-0`, `I007`, non-ASCII digits, and digit counts exceeding `1000` (sign excluded).
   - `TF_VAL_F64` (`D<16 hex>`): raw `uint64_t` IEEE-754 bit pattern decoded from exactly 16 lowercase hex digits `[0-9a-f]`.
   - `TF_VAL_BYTES` (`X<hex>`): raw `uint8_t *` + `size_t len` decoded from even-length lowercase hex (`X` for empty).
   - `TF_VAL_TEXT` (`S<hex>`): strict UTF-8 byte buffer (`char *data` + `size_t len`, NUL-terminated while preserving embedded NUL bytes) decoded from even-length lowercase hex.
   - `TF_VAL_LIST` (`L<n> v1 ... vn`): ordered array of `tf_value_t`.
   - `TF_VAL_MAP` (`M<n> k1 v1 ... kn vn`): ordered array of `(key, value)` pairs; rejects any duplicate key under `tf_values_equal` (so two NaNs with different payloads are rejected as duplicate keys).
4. **Nesting Bound:** Outermost container (direct field value) is depth `1`. Depth `64` is accepted; depth `65` is rejected.
5. **Canonical Encoder:** `tf_tfv_encode_value`, `tf_tfv_encode_record`, and `tf_tfv_encode_doc` serialize AST values back to canonical TFV lines such that re-encoding parsed records reproduces each input record line byte-for-byte.

---

## 4. Bit-Exact Deep Equality & Verdict Core

### 4.1 IEEE-754 Float64 Bit Operations

To avoid strict-aliasing undefined behavior and remain portable across GCC, Clang, and MSVC on little-endian and big-endian targets:
- `tf_double_to_f64_bits(double value)` copies the 8-byte IEEE-754 representation into a `uint64_t` using `memcpy` (`_Static_assert(sizeof(double) == sizeof(uint64_t))`).
- `tf_f64_bits_to_double(uint64_t bits)` copies the `uint64_t` back into a `double` using `memcpy`.
- Encoding/decoding `D<16 hex>` writes and reads the 64-bit integer in big-endian nibble order (`bits >> 60` down to `bits & 0xf`).
- `tf_canonical_f64(uint64_t bits)` extracts `exponent = (bits >> 52) & 0x7ffu` and `mantissa = bits & 0x000fffffffffffffull`; if `exponent == 0x7ffu && mantissa != 0`, it returns `0x7ff8000000000000ull` (canonical quiet NaN). Otherwise it returns `bits` unchanged, keeping `-0.0` (`0x8000000000000000ull`) distinct from `+0.0` (`0x0000000000000000ull`).

### 4.2 `tf_values_equal`, `tf_deep_equal`, and `tf_error_is`

- `tf_values_equal(const tf_value_t *a, const tf_value_t *b)`:
  - Different kinds never compare equal (`TF_VAL_INT` != `TF_VAL_F64`, `TF_VAL_BYTES` != `TF_VAL_TEXT`).
  - `TF_VAL_NULL`: always true.
  - `TF_VAL_BOOL`: boolean equality.
  - `TF_VAL_INT`: exact canonical decimal string equality.
  - `TF_VAL_F64`: `tf_canonical_f64(a->as.f64_bits) == tf_canonical_f64(b->as.f64_bits)`.
  - `TF_VAL_BYTES`: identical length and `memcmp` equality.
  - `TF_VAL_TEXT`: identical length and `memcmp` equality.
  - `TF_VAL_LIST`: identical length and pairwise `tf_values_equal`.
  - `TF_VAL_MAP`: identical entry count and bijective `tf_values_equal` match on `(key, value)` pairs regardless of entry order.
- `tf_deep_equal(actual, expected)` returns `tf_verdict_pass()` if equal, else `tf_verdict_fail("not-deep-equal", "expected <expected_tfv>, got <actual_tfv>")`.
- `tf_error_is(raised, expected_id)` returns `tf_verdict_fail("no-error", ...)` when `raised == NULL`, `tf_verdict_pass()` when `strcmp(raised, expected_id) == 0`, else `tf_verdict_fail("wrong-error", ...)`.

---

## 5. Deterministic PRNG, Shuffle, and Sub-Seeds

- `tf_splitmix64_init(&rng, seed)`, `tf_splitmix64_next(&rng)`: standard SplitMix64 (`+ 0x9e3779b97f4a7c15ULL`, `0xbf58476d1ce4e5b9ULL`, `0x94d049bb133111ebULL`).
- `tf_splitmix64_bounded_strict(&rng, n, &out)`: enforces TF01 §8.5 (`1 <= n <= 0x100000000ULL`), returning nonzero on out-of-range `n`, otherwise computes `t = ((uint64_t)0 - n) % n` and rejection-samples `x >= t`.
- `tf_fnv1a64(data, len)`: FNV-1a 64-bit hash starting at `0xcbf29ce484222325ULL`, prime `0x100000001b3ULL`.
- `tf_sub_seed(run_seed, test_id)`: computes `SplitMix64(run_seed ^ tf_fnv1a64(test_id, strlen(test_id))).next()`.
- `tf_shuffle_order(seed, ids, count, &out_order)`: sorts a copy of `ids` lexicographically by unsigned UTF-8 byte order, then runs Fisher-Yates from `i = count - 1` down to `1` swapping `order[i]` with `order[bounded_strict(rng, i + 1)]`.

---

## 6. Closed 15-ID Failure Vocabulary

`bool tf_is_registered_failure_id(const char *id)` returns `true` iff `id != NULL` and `id` is in the complete TF01 §5.3 closed vocabulary:

| Layer | Registered IDs |
|---|---|
| L0 Core & Runner | `not-deep-equal`, `no-error`, `wrong-error`, `panic`, `corpus-mismatch`, `corpus-malformed` |
| L2 Property (VER05) | `property-counterexample`, `property-exhausted`, `property-timeout`, `property-panic` |
| L3 Fuzz (VER06) | `fuzz-crash`, `fuzz-timeout`, `fuzz-oom`, `fuzz-leak`, `fuzz-panic` |

The runner enforces `tf_is_registered_failure_id` at the TAP serialization boundary before emitting any `not ok` line or YAML diagnostic block, guarding even directly constructed `tf_verdict_t` values. An unregistered ID emits `Bail out! invalid failure id\n`, preserves prior counts, halts execution without printing the offending ID or message, and returns exit status `1`.

---

## 7. Run Protocol, Containment, TAP v14, and Sabotage Mode

1. **CLI Arguments (`tf_parse_args`):**
   - `--seed <decimal u64>`: ASCII digits `[0-9]+`, fitting `uint64_t` (`0..18446744073709551615`). Repeated `--seed` keeps the last value; leading zeros (`007`) are accepted.
   - `--sabotage always-pass`: enables sabotage mode; any other value or missing argument is a usage error.
   - `--nocapture`: accepted and ignored.
   - Any unknown flag or positional token returns a usage error, causing `tf_run_main` to write diagnostics to `err_out` (`stderr`), write nothing to `out` (`stdout`), and exit with code `2`.
2. **Registration & Bail-out:** `tf_suite_add(&suite, id, body, user)` records invalid IDs (`!(^[A-Za-z0-9._/-]+$)` or empty) and duplicate IDs. When `tf_suite_run` executes, any registration problem emits `TAP version 14`, `# tf-lane: c`, `# tf-seed: <seed>`, and `Bail out! <reason>` before emitting a plan or running any test, exiting `1`.
3. **Plan-First Streaming & `setjmp`/`longjmp` Containment:**
   - Writes and flushes `1..<N>` before executing any test; any write/flush error immediately aborts and returns exit `1`.
   - Executes each test in shuffled order with `tf_ctx_t` (`seed = tf_sub_seed(run_seed, id)`, `sabotage = options.sabotage`).
   - `tf_ctx_panic(ctx, detail)` optionally writes `detail` to `err_out` and `longjmp`s to the runner's `jmp_buf`, emitting `Fail("panic", "the test panicked")` without copying `detail` into TAP.
   - Tests may register LIFO cleanup callbacks with `tf_ctx_defer(ctx, fn, ptr)` so allocations are freed even if an assertion or panic unwinds via `longjmp`.
   - `tf_yaml_quote` escapes `"`, `\`, `\n`, `\t`, `\r`, C0/DEL/C1 controls (`0x00..0x1F`, `0x7F..0x9F`), `U+2028`, `U+2029`, and `U+FEFF` as `\uXXXX` (and invalid raw high bytes safely).
4. **Exit Statuses:** `0` if every test passed without bailing and output flushed cleanly; `1` on any failure, bail-out, or output write error; `2` on CLI usage error.
5. **Sabotage Mode (`--sabotage always-pass`):** Overrides only `tf_ctx_deep_equal` and `tf_ctx_error_is` to return `Pass`. Over `test-bootstrap-v1/cases.tfv`, every `deep_equal`/`error_is` record whose expected verdict is `"fail"` fails with `corpus-mismatch`, while all other cases remain `ok`, satisfying all five rules of `code/scripts/warrant_negctl.py`.

---

## 8. Level 1 Assertions API (`tf_assert.h`)

Built on top of `tf_values_equal`, `tf_canonical_f64`, and `tf_error_is`:
- Inside an active `tf_suite_run` context, a failing `TF_EXPECT_*` formats a diagnostic (`<file>:<line>: ...`), sets the corresponding registered failure ID (`not-deep-equal`, `no-error`, `wrong-error`), and unwinds via `longjmp` (running registered `tf_ctx_defer` cleanups).
- Outside a suite (or inside an explicit `tf_assert_capture_begin` / `tf_assert_capture_end` scope), failures increment a failure counter and record the last failure ID and message without jumping, enabling direct unit testing of failure paths.

Assertion macros:
- `TF_EXPECT_TRUE(cond)`, `TF_EXPECT_FALSE(cond)`
- `TF_EXPECT_NULL(ptr)`, `TF_EXPECT_NOT_NULL(ptr)`
- `TF_EXPECT_EQ_INT(a, e)`, `TF_EXPECT_NE_INT(a, e)`, `TF_EXPECT_GT_INT(a, e)`, `TF_EXPECT_GE_INT(a, e)`, `TF_EXPECT_LT_INT(a, e)`, `TF_EXPECT_LE_INT(a, e)`
- `TF_EXPECT_EQ_UINT(a, e)`, `TF_EXPECT_NE_UINT(a, e)`
- `TF_EXPECT_EQ_F64_EXACT(a, e)`, `TF_EXPECT_NE_F64_EXACT(a, e)`, `TF_EXPECT_NAN(a)`, `TF_EXPECT_NOT_NAN(a)`
- `TF_EXPECT_CLOSE_F64(a, e, precision)`, `TF_EXPECT_GT_F64(a, e)`, `TF_EXPECT_GE_F64(a, e)`, `TF_EXPECT_LT_F64(a, e)`, `TF_EXPECT_LE_F64(a, e)`
- `TF_EXPECT_EQ_STR(a, e)`, `TF_EXPECT_NE_STR(a, e)`, `TF_EXPECT_CONTAINS_STR(haystack, needle)`, `TF_EXPECT_NOT_CONTAINS_STR(haystack, needle)`
- `TF_EXPECT_EQ_BYTES(a, alen, e, elen)`, `TF_EXPECT_LEN(actual_len, expected_len)`
- `TF_EXPECT_DEEP_EQ(actual_val, expected_val)`, `TF_EXPECT_NOT_DEEP_EQ(actual_val, expected_val)`
- `TF_EXPECT_CONTAINS_VAL(list_val, item_val)`, `TF_EXPECT_NOT_CONTAINS_VAL(list_val, item_val)`
- `TF_EXPECT_ERROR_IS(raised, expected_id)`
- `TF_EXPECT_PANICS(fn, user)`, `TF_EXPECT_NO_PANIC(fn, user)`

---

## 9. Conformance and Verification

1. **Unit & Contract Suites (`tools/run.sh` and `tools/run.ps1`):**
   - Full TFV parser/encoder conformance and rejection suite (every rejection vector from TF01 §8.1 including BOM, CRLF, CR in comments vs records, strict UTF-8 overlongs/surrogates/out-of-range, 1000 vs 1001 digits, depth 64 vs 65, duplicate NaN map keys, CWE-400 huge-count rejection without pre-allocation).
   - Pure verdict core, IEEE-754 float64 canonicalization, and 15-ID vocabulary checks.
   - `tf_suite_t` / `tf_ctx_t` / `tf_run_main` contracts: CLI argument validation, deterministic UTF-8 byte-order sorting and shuffling, sub-seed isolation, `setjmp`/`longjmp` panic containment, `tf_ctx_defer` cleanup, YAML line-safety across `U+0000..U+2FFF`, invalid/duplicate test ID bail-out, invalid failure ID bail-out at serialization boundary, and output-sink error handling.
   - Full Level 1 `TF_EXPECT_*` assertion suite.
   - All existing `pbt_*` and `fuzz_*` tests remain passing.
2. **85-Case Self-Corpus Replay (`tools/self_corpus_runner.c`):**
   - Replays all 85 records in `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (`deep_equal`, `error_is`, `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`, `tfv_reject`), exiting `0` with `1..85` and 85/85 `ok`.
   - Verified in sabotage mode via `python3 ../../../scripts/warrant_negctl.py -- <runner> --sabotage always-pass` (`python` on Windows).
3. **Quality Gates:**
   - Pure ISO C11/C17 compilation (`-std=c11 -Wall -Wextra -Werror`, `-std=c17 -pedantic-errors -Wall -Wextra -Werror`, MSVC `/std:c17 /permissive- /W4 /WX`) and ASan+UBSan on POSIX.
   - Both `BUILD` and `BUILD_windows` declare `# needs-toolchain: python` on line 1.
4. **Build-Tool Registration:**
   - Registered in `code/programs/go/build-tool/repository_inputs.go` under `isTestBootstrapInput` / `testBootstrapPaths` so edits to `code/specs/fixtures/test-bootstrap-v1/`, `code/scripts/tfv.py`, or `code/scripts/bootstrap_harness_conformance.py` re-trigger `c/test-bootstrap`.
