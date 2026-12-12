# TF01e — Dart Bootstrap Harness (L0) & Zero-Dependency Test Runner

**Status:** Draft. Spec-first delivery under TF00, TF01, and VER00 §7.1 (completing `test-bootstrap` package presence across all 18 host languages).

**Layer:** Repository-wide test framework and zero-dependency Dart tooling.

**Builds on:**
- [TF00 — Portable Test Framework](TF00-portable-test-framework.md)
- [TF01 — The Bootstrap Harness (L0), TFV, and the Run Protocol](TF01-bootstrap-harness.md)
- [TF01a — TypeScript Bootstrap Harness (L0) & Zero-Dependency Test Runner](TF01a-typescript-test-bootstrap.md)
- [VER05b — Dart Property-Based Testing Engine](VER05b-dart-pbt-engine.md) (`code/packages/dart/pbt`)
- `code/specs/fixtures/test-bootstrap-v1/` (`cases.json`, `cases.tfv`)

---

## 1. Motivation and Boundary

This specification defines the **Dart lane** of the Level 0 bootstrap harness (`code/packages/dart/test-bootstrap`, package name `coding_adventures_test_bootstrap`), completing `test-bootstrap` package presence across all 18 host languages.

Design invariants:
1. **Zero Third-Party Runtime Dependencies:** The package depends only on the Dart SDK standard libraries (`dart:convert`, `dart:typed_data`, and `dart:io` for CLI/corpus I/O) and the sibling in-repo pure-Dart package `coding_adventures_pbt` (`path: ../pbt`, which itself has zero runtime dependencies). Rather than duplicating SplitMix64 or FNV-1a 64, `dart/test-bootstrap` imports `SplitMix64` and `fnv1a64` directly from `coding_adventures_pbt`.
2. **Full TFV v1 Typed AST, Parser, and Canonical Encoder:** Strict line-oriented parsing of `cases.tfv` with 64-level nesting bounds, arbitrary-precision integers up to 1,000 digits via Dart `BigInt`, strict UTF-8 validation, duplicate-key rejection via deep equality, and byte-exact canonical re-encoding.
3. **Bit-Exact Deep Equality:** Canonical IEEE-754 float64 bit comparison (all NaNs compare equal; `-0.0` does not equal `+0.0`) using portable big-endian 32-bit `ByteData` reads into unsigned 64-bit `BigInt`, exact `BigInt` integer comparison, distinct `Uint8List` bytes vs `String` text, ordered lists, and order-insensitive maps.
4. **Deterministic Run Protocol & TAP v14:** Byte-order sorting, Fisher-Yates shuffle with `SplitMix64(run_seed)`, isolated per-test sub-seeds, panic/exception containment without leaking exception messages into TAP, closed 15-ID failure vocabulary enforced at the TAP serialization boundary, YAML double-quoted escaping for all control and line-breaking scalars, and explicit `stdout` flush/error propagation.
5. **Ergonomic Level 1 Matchers:** `expect(actual)` with `.not` negation built on top of `valuesEqual` and `toValue`.
6. **Self-Corpus Replay & Sabotage Proof:** Standalone `bin/self_corpus_runner.dart` replaying all 85 cases in `code/specs/fixtures/test-bootstrap-v1/cases.tfv`, plus `--sabotage always-pass` verified externally by `code/scripts/warrant_negctl.py`.

---

## 2. Package Architecture

Package root: `code/packages/dart/test-bootstrap`
Package name: `coding_adventures_test_bootstrap`

```text
code/packages/dart/test-bootstrap/
  ├── pubspec.yaml                 # Zero third-party runtime deps; path dep on ../pbt; devDeps: test, coverage
  ├── .gitignore                   # .dart_tool/, coverage/, pubspec.lock
  ├── BUILD                        # pub get, test, format check, analyze --fatal-infos, coverage>=95%, CLI & negctl
  ├── BUILD_windows                # Windows equivalent using python + warrant_negctl.py
  ├── README.md
  ├── CHANGELOG.md
  ├── required_capabilities.json   # Pure computation profile (capabilities: [])
  ├── lib/
  │   ├── test_bootstrap.dart      # Public library barrel
  │   └── src/
  │       ├── types.dart           # TfvValue AST, TfvRecord, Verdict (Pass/Fail), 15-ID vocabulary
  │       ├── tfv.dart             # TFV v1 strict parser, TfvError, canonical encoder
  │       ├── verdict.dart         # canonicalF64, ByteData bit ops, valuesEqual, deepEqual, errorIs, toValue
  │       ├── prng.dart            # Re-uses coding_adventures_pbt SplitMix64 & fnv1a64; boundedStrict, subSeed, shuffleOrder
  │       ├── runner.dart          # Ctx, Suite, Options, Outcome, Summary, parseArgs, runMain, TAP v14 & yamlQuote
  │       ├── matchers.dart        # Level 1 expect() assertions & AssertionError
  │       └── corpus.dart          # Self-corpus evaluator (8 ops) & buildSelfCorpusSuite
  ├── bin/
  │   └── self_corpus_runner.dart  # Standalone CLI replaying test-bootstrap-v1/cases.tfv
  └── test/
      ├── tfv_test.dart            # TFV parser, encoder round-trip, rejection edge cases
      ├── verdict_test.dart        # deepEqual, errorIs, float64 bit edge cases, failure vocabulary
      ├── runner_test.dart         # parseArgs, Suite, Ctx, panic containment, TAP escaping, bail-outs, sabotage
      ├── matchers_test.dart       # Level 1 expect() matchers & .not negation
      └── corpus_test.dart         # Full 85-case test-bootstrap-v1 replay + sabotage parity check
```

---

## 3. TFV v1 Typed AST, Parser, and Canonical Encoder

The parser implements every invariant of TF01 §2 and §8.1:

1. **Header and Line Structure:**
   - Input is split on `\n` (with one optional trailing empty segment removed if the input ends with `\n`).
   - The first line must be literally `tfv 1` (rejects empty input, single `\n`, BOM `U+FEFF`, and `tfv 1\r`).
   - Blank lines and lines starting with `#` after line 1 are skipped (while preserving 1-based line numbers). `\r` inside a `#` comment line is ignored; `\r` anywhere in a record line is rejected.
   - Tokens in a record line are separated by a single ASCII space (`' '`); leading, trailing, or consecutive spaces produce an empty token and are rejected.
2. **Record & Field Syntax:**
   - Record IDs match `^[A-Za-z0-9._/-]+$` (non-empty, ASCII only) and must be unique across the file.
   - Field count `R<n>` uses canonical non-negative integer syntax `^(0|[1-9][0-9]*)$` and is bounds-checked without pre-allocating memory from untrusted counts.
   - Field names `K<name>` match `^[a-z][a-z0-9_]*$`, preserve order, and must not repeat within a record.
3. **Typed Values (`TfvValue` sealed hierarchy):**
   - `TfvNull` (`N`)
   - `TfvBool` (`T`, `F`)
   - `TfvInt` (`I<int>`): arbitrary-precision `BigInt`, matching `^-?(0|[1-9][0-9]*)$`, rejecting `I-0`, leading zeros (`I007`), non-ASCII digits, and digit counts exceeding `1000` (sign excluded).
   - `TfvF64` (`D<16 hex>`): raw unsigned 64-bit IEEE-754 pattern stored as `BigInt` (`0 <= bits < 2^64`). Requires exactly 16 lowercase hex digits `[0-9a-f]`.
   - `TfvBytes` (`X<hex>`): `Uint8List` decoded from even-length lowercase hex (`X` for empty bytes).
   - `TfvText` (`S<hex>`): `String` decoded from even-length lowercase hex with strict UTF-8 validation (`utf8.decode(bytes, allowMalformed: false)`), rejecting overlong encodings, surrogates, code points above `U+10FFFF`, truncated sequences, and stray continuation bytes.
   - `TfvList` (`L<n> v1 ... vn`): ordered `List<TfvValue>`.
   - `TfvMap` (`M<n> k1 v1 ... kn vn`): ordered `List<(TfvValue, TfvValue)>`; rejects any duplicate key under `valuesEqual` (so two NaNs with different payloads are rejected as duplicate keys).
4. **Nesting Bound:** Outermost container (direct field value) is depth `1`. Depth `64` is accepted; depth `65` throws `TfvError`.
5. **Canonical Encoder:** `encodeValue`, `encodeRecord`, and `encodeFile` serialize AST values back to canonical TFV lines such that re-encoding parsed records reproduces each input record line byte-for-byte.

---

## 4. Bit-Exact Deep Equality & Verdict Core

### 4.1 IEEE-754 Float64 Bit Operations

To remain bit-exact on both the Dart VM and compiled JavaScript without signed 64-bit integer truncation:
- `doubleToF64Bits(double value)` writes `setFloat64(0, value, Endian.big)` into an 8-byte `ByteData` and reads two unsigned 32-bit halves `(BigInt.from(hi) << 32) | BigInt.from(lo)`.
- `f64BitsToDouble(BigInt bits)` writes the upper and lower 32-bit halves into `ByteData` and reads `getFloat64(0, Endian.big)`.
- `canonicalF64(BigInt bits)` masks to 64 bits; if `exponent == 0x7ff` and `mantissa != 0`, it returns `0x7ff8000000000000` (canonical quiet NaN). Otherwise it returns the masked bits unchanged, keeping `-0.0` (`0x8000000000000000`) distinct from `+0.0` (`0x0000000000000000`).

### 4.2 `valuesEqual`, `deepEqual`, and `errorIs`

- `valuesEqual(TfvValue a, TfvValue b)`:
  - Different kinds never compare equal (`TfvInt` != `TfvF64`, `TfvBytes` != `TfvText`).
  - `TfvNull`: always equal.
  - `TfvBool`: boolean equality.
  - `TfvInt`: mathematical `BigInt` equality.
  - `TfvF64`: `canonicalF64(a.bits) == canonicalF64(b.bits)`.
  - `TfvBytes`: identical length and byte-for-byte equality.
  - `TfvText`: exact `String` code-unit equality.
  - `TfvList`: same length and pairwise `valuesEqual`.
  - `TfvMap`: same entry count and bijective `valuesEqual` match on `(key, value)` pairs regardless of entry order.
- `deepEqual(TfvValue actual, TfvValue expected)` returns `Pass()` if equal, else `Fail('not-deep-equal', 'expected ${encodeValue(expected)}, got ${encodeValue(actual)}')`.
- `errorIs(String? raised, String expectedId)` returns `Fail('no-error', ...)` when `raised == null`, `Pass()` when `raised == expectedId`, else `Fail('wrong-error', ...)`.
- `toValue(Object? value)` converts native Dart values (`null`, `bool`, `int`, `BigInt`, `double`, `Uint8List`, `String`, `List`/`Iterable`, `Map`) to `TfvValue`, checking `Uint8List` before `List` because `Uint8List` implements `List<int>` in Dart.

---

## 5. Deterministic PRNG, Shuffle, and Sub-Seeds

`lib/src/prng.dart` imports `SplitMix64` and `fnv1a64` directly from `package:coding_adventures_pbt/coding_adventures_pbt.dart`:
- `boundedStrict(SplitMix64 rng, int n)`: enforces TF01 §8.5 (`1 <= n <= 2^32`, throwing `ArgumentError` on `n < 1` or `n > 0x100000000`) and delegates to `rng.bounded(n)`.
- `subSeed(BigInt runSeed, String testId)`: computes `SplitMix64((runSeed & mask64) ^ fnv1a64(Uint8List.fromList(utf8.encode(testId)))).nextU64()`. Note that `coding_adventures_pbt.subSeed` computes only the XOR for VER05 property streams, whereas TF01 §5.2 rule 4 runs one step of `SplitMix64` over that XORed seed; `test-bootstrap` implements the TF01 §5.2 rule 4 formula.
- `shuffleOrder(BigInt seed, List<String> ids)`: sorts a copy of `ids` lexicographically by UTF-8 bytes, then applies Fisher-Yates from `i = order.length - 1` down to `1` swapping `order[i]` with `order[boundedStrict(rng, i + 1)]`.

---

## 6. Closed 15-ID Failure Vocabulary

`isRegisteredFailureId(String id)` returns `true` iff `id` is in the complete TF01 §5.3 closed vocabulary:

| Layer | Registered IDs |
|---|---|
| L0 Core & Runner | `not-deep-equal`, `no-error`, `wrong-error`, `panic`, `corpus-mismatch`, `corpus-malformed` |
| L2 Property (VER05) | `property-counterexample`, `property-exhausted`, `property-timeout`, `property-panic` |
| L3 Fuzz (VER06) | `fuzz-crash`, `fuzz-timeout`, `fuzz-oom`, `fuzz-leak`, `fuzz-panic` |

The runner enforces `isRegisteredFailureId` at the TAP serialization boundary before emitting any `not ok` line or YAML diagnostic block, guarding even directly constructed `Fail(...)` values. An unregistered ID emits `Bail out! invalid failure id`, preserves prior counts, halts execution without printing the offending ID or message, and returns exit status `1`.

---

## 7. Run Protocol, TAP v14, and Sabotage Mode

1. **CLI Arguments (`parseArgs`):**
   - `--seed <decimal u64>`: ASCII digits `[0-9]+`, fitting unsigned 64-bit `[0, 2^64 - 1]`. Repeated `--seed` keeps the last value; leading zeros (`007`) are accepted.
   - `--sabotage always-pass`: enables sabotage mode; any other value or missing argument is a usage error.
   - `--nocapture`: accepted and ignored.
   - Any unknown flag or positional token throws `UsageException`, causing `runMain` to write diagnostics to `stderr`, write nothing to `stdout`, and exit with code `2`.
2. **Registration & Bail-out:** `Suite.add(id, body)` records invalid IDs (`!(^[A-Za-z0-9._/-]+$)` or empty) and duplicate IDs. When `Suite.run` executes, any registration problem emits `TAP version 14`, `# tf-lane: dart`, `# tf-seed: <seed>`, and `Bail out! <reason>` before emitting a plan or running any test, exiting `1`.
3. **Plan-First Streaming & Panic Containment:**
   - Writes and flushes `1..<N>` before executing any test.
   - Executes each test in shuffled order with `Ctx(seed: subSeed(runSeed, id), sabotage: options.sabotage)`.
   - Catches any thrown `Object` (`Exception`, `Error`, etc.), writes diagnostic detail to `stderr` when configured, and emits `Fail('panic', 'the test panicked')` without copying exception messages into TAP.
   - YAML diagnostic values (`failure_id`, `message`) are formatted with `yamlQuote`, escaping `"`, `\`, `\n`, `\t`, `\r`, C0/DEL/C1 controls (`U+0000..U+001F`, `U+007F..U+009F`), `U+2028`, `U+2029`, and `U+FEFF`.
4. **Exit Statuses:** `0` if every test passed and output flushed cleanly; `1` on any failure, bail-out, or output write error; `2` on CLI usage error.
5. **Sabotage Mode (`--sabotage always-pass`):** Overrides only `Ctx.deepEqual` and `Ctx.errorIs` to return `const Pass()`. Over `test-bootstrap-v1/cases.tfv`, every `deep_equal`/`error_is` record whose expected verdict is `"fail"` fails with `corpus-mismatch`, while all other cases remain `ok`, satisfying all five rules of `code/scripts/warrant_negctl.py`.

---

## 8. Level 1 Matchers API (`expect(...)`)

`expect<T>(T actual)` returns an `Expectation<T>` (with `.not` inversion) throwing `BootstrapAssertionError` (extending `dart:core`'s `AssertionError`) on failure:
- `.toBe(Object? expected)` (`Object.is` semantics: NaN equals NaN, `-0.0` != `+0.0`, `String` and `BigInt` by value, `int` != `double`, otherwise `identical`)
- `.toEqual(Object? expected)` (deep equality via `valuesEqual(toValue(actual), toValue(expected))`)
- `.toStrictEqual(Object? expected)` (deep equality plus runtime type compatibility across non-list objects)
- `.toBeTruthy()`, `.toBeFalsy()` (`actual == true` / `actual == false`, bool-strict in Dart)
- `.toBeNull()` (`actual == null`)
- `.toBeInstanceOf<E>()` (`actual is E`)
- `.toBeNaN()` (`actual is double && actual.isNaN`)
- `.toBeGreaterThan(num/BigInt/String)`, `.toBeGreaterThanOrEqual(...)`, `.toBeLessThan(...)`, `.toBeLessThanOrEqual(...)`
- `.toBeCloseTo(num expected, [int precision = 2])` (`(actual - expected).abs() < 10^-precision / 2`)
- `.toContain(Object? item)` (`String` substring or `Iterable`/`Map` key membership via `valuesEqual`)
- `.toHaveLength(int expectedLength)` (`String`, `Iterable`, `Map` length)
- `.toThrow([Object? expected])` (invokes `void Function()`, checking thrown substring, `RegExp`, `Type`, or `Object` match)

---

## 9. Conformance and Verification

1. **Unit & Contract Suites (`dart test`):**
   - Full TFV parser/encoder conformance and rejection suite (every rejection vector from TF01 §8.1 including BOM, CRLF, CR in comments vs records, strict UTF-8 overlongs/surrogates/out-of-range, 1000 vs 1001 digits, depth 64 vs 65, duplicate NaN map keys).
   - Pure verdict core, IEEE-754 float64 canonicalization, and 15-ID vocabulary checks.
   - `Suite` / `Ctx` / `runMain` contracts: CLI argument validation, deterministic byte-order sorting and shuffling, sub-seed isolation, panic containment, YAML line-safety across `U+0000..U+2FFF`, invalid/duplicate test ID bail-out, invalid failure ID bail-out at serialization boundary, and output-sink error handling.
   - Full Level 1 `expect(...)` matcher & `.not` test suite.
2. **85-Case Self-Corpus Replay (`dart run bin/self_corpus_runner.dart`):**
   - Replays all 85 records in `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (`deep_equal`, `error_is`, `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`, `tfv_reject`).
   - Verified in sabotage mode via `python3 ../../../scripts/warrant_negctl.py -- dart run bin/self_corpus_runner.dart --sabotage always-pass`.
3. **Quality Gates:**
   - `dart format --output=none --set-exit-if-changed lib bin test`
   - `dart analyze --fatal-infos`
   - `dart run coverage:test_with_coverage --branch-coverage --function-coverage --fail-under=95`
4. **Build-Tool Registration:**
   - Registered in `code/programs/go/build-tool/repository_inputs.go` under `isTestBootstrapInput` / `testBootstrapPaths` so edits to `code/specs/fixtures/test-bootstrap-v1/`, `code/scripts/tfv.py`, or `code/scripts/bootstrap_harness_conformance.py` re-trigger `dart/test-bootstrap`.
