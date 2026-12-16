# TF01f — Java Bootstrap Harness (L0) & Zero-Dependency Test Runner

**Status:** Specification (specs-first delivery under TF00, TF01, and VER00 §7.1).

**Parent:**
- [TF00 — Portable Test Framework](TF00-portable-test-framework.md)
- [TF01 — The Bootstrap Harness (L0), TFV, and the Run Protocol](TF01-bootstrap-harness.md)
- [VER00 — Verified Shipping Program](VER00-verified-shipping-program.md) (§2.1, §5, §7.1, §7.3)
- [VER05e — Java Property-Based Testing Engine](VER05e-java-pbt-engine.md)
- [VER06f — Java Coverage-Guided Fuzz Engine](VER06f-java-fuzz-engine.md)
- [TF01a — TypeScript Bootstrap Harness (L0)](TF01a-typescript-test-bootstrap.md)
- `code/specs/fixtures/test-bootstrap-v1/` (`cases.json`, `cases.tfv`)

---

## 1. Motivation and Boundary

`code/packages/java/test-bootstrap` already hosts the Java lane's deterministic PRNG (`prng.SplitMix64`), Level 2 property-based testing engine (`pbt`, VER05e), Level 2 coverage-guided fuzz engine (`fuzz`, VER06f), strict corpus JSON helpers (`corpusjson`), and a TFV v1 validator (`tfv.Tfv`). Previously, it lacked the **Level 0 bootstrap harness** of TF01: typed TFV AST parsing and canonical encoding, canonical IEEE-754 float64 bit equality, the closed 15-ID failure vocabulary, the `Suite`/`Ctx`/`L0Runner` TAP v14 run protocol, Level 1 `expect(...)` matchers, and the 85-case `test-bootstrap-v1` self-corpus runner with `--sabotage always-pass`.

This specification completes TF01 Level 0 conformance in `code/packages/java/test-bootstrap` with these constraints:

1. **Zero Third-Party Runtime Dependencies:** Only the JDK 21 standard library (`java.math.BigInteger`, `java.nio`, `java.util`, `java.io`). The package's own unit tests run on its own L0 runner (`SelfTest`, with a built-in failure canary and case-count check); JaCoCo (`0.8.14`) is coverage-verification-time only.
2. **100% Backward Compatibility:** All existing public types and methods in `prng`, `pbt`, `fuzz`, `corpusjson`, and `tfv` (`Tfv.validate`, `Tfv.isValid`, `Tfv.InvalidTfvException`) remain intact so `code/packages/kotlin/test-bootstrap` (which imports `java/test-bootstrap` as a Gradle composite build) continues to compile and pass unchanged.
3. **Pure Library Core:** The L0 verdict core, TFV parser/encoder, PRNG, `Suite`/`L0Runner`, `Expect`, and `SelfCorpus` evaluator perform no filesystem, network, process, environment, or clock I/O. Only the standalone CLI entry point `SelfCorpusRunner` locates and reads `code/specs/fixtures/test-bootstrap-v1/cases.tfv` from the repository checkout. `required_capabilities.json` retains `"capabilities": []`.
4. **Fast Standalone Sabotage Execution:** `SelfCorpusRunner` runs directly via `java -cp gradle-build/classes/java/main com.codingadventures.testbootstrap.l0.SelfCorpusRunner` so `code/scripts/warrant_negctl.py` executes cleanly without Gradle daemon startup overhead or shell `.bat`/`.cmd` shims.

---

## 2. Package Architecture

Package root: `code/packages/java/test-bootstrap` (Gradle build directory: `gradle-build/`, avoiding case-insensitive collision with `BUILD`).

```text
code/packages/java/test-bootstrap/
  ├── BUILD                      # Gradle test/check, SelfCorpusRunner, warrant_negctl.py, conformance check
  ├── BUILD_windows              # Windows parity recipe (# needs-toolchain: python)
  ├── build.gradle.kts           # Java 21, zero runtime deps, self-hosted L0 tests, JaCoCo >= 95% LINE
  ├── settings.gradle.kts
  ├── required_capabilities.json # capabilities: []
  ├── README.md
  ├── CHANGELOG.d/
  └── src/
      ├── main/java/com/codingadventures/testbootstrap/
      │   ├── prng/
      │   │   └── SplitMix64.java        # Existing PRNG + FNV-1a + subSeed + new shuffleOrder
      │   ├── tfv/
      │   │   ├── TfvValue.java          # Sealed TFV v1 AST (Null, Bool, Int, F64, Bytes, Text, ListVal, MapVal)
      │   │   ├── TfvRecord.java         # Record (id, ordered fields)
      │   │   └── Tfv.java               # Existing validate/isValid + parseFile, encode, valuesEqual, f64 helpers
      │   ├── l0/
      │   │   ├── FailureIds.java        # Closed 6-ID L0 + 15-ID full TF01 vocabulary & predicate
      │   │   ├── Verdict.java           # Sealed Verdict (Pass, Fail) + deepEqual / errorIs core
      │   │   ├── RunOptions.java        # CLI parser (--seed, --sabotage always-pass, --nocapture)
      │   │   ├── Ctx.java               # Per-test sub-seed & sabotage-intercepted core
      │   │   ├── Outcome.java           # Recorded (id, verdict)
      │   │   ├── Summary.java           # Run tally (passed, failed, bailed, exitCode)
      │   │   ├── RunResult.java         # Summary + ordered outcomes
      │   │   ├── Suite.java             # Test registry, byte-order sort + SplitMix64 shuffle, TAP v14 runner
      │   │   ├── L0Runner.java          # Process-level runner & exit codes (0, 1, 2)
      │   │   ├── Expect.java            # Level 1 expect(...) entry point & BootstrapAssertionError
      │   │   ├── Expectation.java       # Fluent Level 1 matchers built on TF01 deep equality
      │   │   ├── SelfCorpus.java        # Pure 85-case test-bootstrap-v1 evaluator
      │   │   └── SelfCorpusRunner.java  # Standalone CLI main class for self-corpus & sabotage
      │   ├── pbt/                       # Existing VER05e engine (unchanged)
      │   ├── fuzz/                      # Existing VER06f engine (unchanged)
      │   └── corpusjson/                # Existing strict JSON helpers (unchanged)
      └── test/java/com/codingadventures/testbootstrap/
          ├── tfv/TfvTest.java           # Existing validator tests + AST/encoder/equality/limits tests
          └── l0/
              ├── L0ContractsTest.java   # Failure IDs, TAP v14, bail-out, YAML quoting, CLI args, I/O errors
              ├── ExpectTest.java        # Level 1 matcher unit tests
              └── SelfCorpusTest.java    # 85-case corpus replay + --sabotage always-pass set-equality check
```

---

## 3. PRNG Extensions (`prng.SplitMix64`)

`SplitMix64` already implements:
- `nextU64()`, `bounded(long n)` (unsigned `n >= 1`), `boundedBig(BigInteger)`
- `fnv1a64(byte[])`, `fnv1a64(String)` (UTF-8 bytes)
- `subSeed(long runSeed, String id)` (`new SplitMix64(runSeed ^ fnv1a64(id)).nextU64()`)

TF01f adds:
- `public static List<String> shuffleOrder(long runSeed, List<String> ids)`:
  1. Validates `ids` and every element are non-null.
  2. Copies `ids` and sorts by **unsigned UTF-8 byte order** (`Arrays.compareUnsigned(a.getBytes(UTF_8), b.getBytes(UTF_8))`), never Java UTF-16 `String.compareTo` (which diverges on supplementary code points vs BMP `0xE000..0xFFFF`).
  3. Runs Fisher–Yates from `i = n - 1` down to `1`: draws `j = (int) rng.bounded(i + 1L)` using `new SplitMix64(runSeed)` and swaps `i` and `j`.
  4. Returns an unmodifiable copy `List.copyOf(...)`.

---

## 4. TFV v1 Typed AST, Strict Parser, Encoder, and Equality (`tfv`)

### 4.1 Typed Value AST (`TfvValue`)

`TfvValue` is a Java 21 `sealed interface` permitting:
- `Null()` — singleton `TfvValue.NULL` (`N`)
- `Bool(boolean value)` — singletons `TfvValue.TRUE` (`T`), `TfvValue.FALSE` (`F`)
- `Int(BigInteger value)` — arbitrary-precision mathematical integer up to **1,000 decimal digits** (`MAX_INT_DIGITS = 1000`, sign excluded). Factories validate the 1,000-digit bound.
- `F64(long bits)` — exact 64-bit IEEE-754 bit pattern (`D<16 lowercase hex>`). `TfvValue.f64(double d)` converts via `Double.doubleToRawLongBits(d)` so `-0.0` (`0x8000000000000000L`) and distinct NaN payloads are preserved; `TfvValue.f64Bits(long bits)` wraps raw parsed patterns without any FP conversion.
- `Bytes(byte[] value)` — defensively copied byte sequence (`X<lowercase even hex>`)
- `Text(String value)` — UTF-8 text (`S<lowercase even hex>`)
- `ListVal(List<TfvValue> items)` — ordered unmodifiable list (`L<n> ...`)
- `MapVal(List<Entry> entries)` — ordered unmodifiable key/value pairs (`M<n> ...`) where `Entry(TfvValue key, TfvValue value)` and no two keys are `valuesEqual`.

### 4.2 Strict Parser (`Tfv.parseFile`) and Validator (`Tfv.validate`)

`Tfv.parseFile(String text)` parses a TFV v1 document into `List<TfvRecord>` and throws `Tfv.InvalidTfvException` (with 1-based `line()` and `@Serial private static final long serialVersionUID = 1L`) on any violation of TF01 §2 and §8.1:
- Rejects `null`, missing header, leading BOM (`U+FEFF`), CRLF header (`tfv 1\r`), empty input, or trailing `\r` on any record line (`#` comment lines are skipped whole).
- Rejects leading, trailing, or doubled spaces, tabs, or non-ASCII whitespace.
- Enforces record ID `[A-Za-z0-9._/-]+` and uniqueness across the file (tracked via `HashSet<String>` in linear time).
- Enforces field name `[a-z][a-z0-9_]*` and uniqueness within each record.
- Enforces `R<n>`, `L<n>`, `M<n>` canonical non-negative counts (`0` or `[1-9][0-9]*`, fitting `int`) without pre-allocating memory from untrusted counts.
- Enforces `I-?(0|[1-9][0-9]*)`, never `I-0` or `I007`, ASCII digits only, at most 1,000 digits.
- Enforces `D` with exactly 16 lowercase hex digits.
- Enforces `X` and `S` with even-length lowercase hex, and strict UTF-8 decoding (`CodingErrorAction.REPORT`) on `S` (and on the whole input).
- Enforces container nesting depth `<= 64` (outermost container is depth 1; depth 65 rejected).
- Enforces map key distinctness under `valuesEqual` (two distinct NaN bit patterns in the same map are rejected as duplicate keys).
- Enforces no trailing tokens after a record's fields.

`Tfv.validate(String text)` retains the `MAX_INPUT` (`1 << 20`) guard and delegates to `parseFile(text)`, keeping `Tfv.isValid(String)` and all existing `TfvTest` assertions compatible.

### 4.3 Canonical Encoder & Deep Equality

- `Tfv.encode(TfvValue)` emits canonical TFV token notation (`N`, `T`, `F`, `I<int>`, `D<16 lowercase hex>`, `X<lowercase hex>`, `S<lowercase utf8 hex>`, `L<n> ...`, `M<n> ...`), round-tripping parsed records byte for byte.
- `Tfv.canonicalF64Bits(long rawBits)` collapses every IEEE-754 NaN (`(bits & 0x7ff0_0000_0000_0000L) == 0x7ff0_0000_0000_0000L && (bits & 0x000f_ffff_ffff_ffffL) != 0L`) to `0x7ff8_0000_0000_0000L`, leaving `-0.0`, `+0.0`, infinities, and all finite numbers unchanged.
- `Tfv.f64Equals(double a, double b)` compares `canonicalF64Bits(Double.doubleToRawLongBits(a)) == canonicalF64Bits(Double.doubleToRawLongBits(b))`.
- `Tfv.valuesEqual(TfvValue a, TfvValue b)` implements TF01 §3.1:
  - Different variants are never equal (`Int(1)` != `F64(1.0)`, `Bytes([0x61])` != `Text("a")`).
  - `Null`: equal.
  - `Bool`: same boolean.
  - `Int`: `BigInteger.equals`.
  - `F64`: `canonicalF64Bits` equality (`NaN == NaN`, `-0.0 != +0.0`).
  - `Bytes`: `Arrays.equals`.
  - `Text`: `String.equals`.
  - `ListVal`: same size and pairwise `valuesEqual`.
  - `MapVal`: same size and every entry's key matches a unique `valuesEqual` key in the other map with `valuesEqual` values.
- `Tfv.fromJava(Object)` converts common Java values (`null`, `Boolean`, `Byte`/`Short`/`Integer`/`Long`/`BigInteger`, `Float`/`Double` via `Double.doubleToRawLongBits`, `byte[]`, `String`, `List<?>`, `Map<?, ?>`, or `TfvValue`) into `TfvValue` for Level 1 matchers.

---

## 5. Verdict Core & Closed 15-ID Failure Vocabulary (`l0`)

### 5.1 `FailureIds`

| Group | IDs | Count |
|---|---|---|
| L0 (`L0_FAILURE_IDS`) | `not-deep-equal`, `no-error`, `wrong-error`, `panic`, `corpus-mismatch`, `corpus-malformed` | 6 |
| PBT (`pbt.FailureIds.ALL`) | `property-counterexample`, `property-exhausted`, `property-timeout`, `property-panic` | 4 |
| Fuzz (`fuzz.FailureIds.ALL`) | `fuzz-crash`, `fuzz-timeout`, `fuzz-oom`, `fuzz-leak`, `fuzz-panic` | 5 |

`REGISTERED_FAILURE_IDS` is the unmodifiable 15-element union in canonical order. `FailureIds.isRegisteredFailureId(String candidate)` returns `true` iff `candidate != null` and is a member of `REGISTERED_FAILURE_IDS`.

### 5.2 `Verdict`

`Verdict` is a `sealed interface` with `Pass` (`Verdict.PASS` / `Verdict.pass()`) and `Fail(String failureId, String message)` (`Verdict.fail(...)`). Constructing `Verdict.Fail` does **not** restrict `failureId` so that `Suite`/`L0Runner` can enforce the closed vocabulary at the TAP serialization boundary even for caller-constructed values.

Pure verdict functions:
- `Verdict.deepEqual(TfvValue actual, TfvValue expected)`: `Pass` if `Tfv.valuesEqual(actual, expected)`, else `Fail("not-deep-equal", "expected " + Tfv.encode(expected) + ", got " + Tfv.encode(actual))`.
- `Verdict.errorIs(String raised, String expectedId)`:
  - `raised == null` -> `Fail("no-error", "expected error \"" + escapeDebug(expectedId) + "\", none raised")`
  - `raised.equals(expectedId)` -> `Pass`
  - otherwise -> `Fail("wrong-error", "expected error \"" + escapeDebug(expectedId) + "\", got \"" + escapeDebug(raised) + "\"")`

---

## 6. Run Protocol (`Suite`, `Ctx`, `RunOptions`, `L0Runner`)

1. **CLI Arguments (`RunOptions.parseArgs`)**:
   - `--seed <decimal u64>`: ASCII digits `[0-9]+` only, parsed unsigned via `Long.parseUnsignedLong` (leading zeros accepted; repeated `--seed` takes the last value; defaults to `0`).
   - `--sabotage always-pass`: enables sabotage mode; any other value or missing value is a usage error.
   - `--nocapture`: accepted and ignored for build-tool compatibility.
   - Any other flag or positional argument throws `IllegalArgumentException`, causing `L0Runner` to print usage to `stderr`, leave `stdout` empty, and exit `2`.
2. **Test Registration (`Suite.add`)**:
   - Test IDs must be non-empty and match `[A-Za-z0-9._/-]+`, with no duplicates.
   - Invalid or duplicate IDs are recorded as registration problems and emitted as `Bail out! <reason>` before any test runs, exiting `1`.
3. **TAP v14 Output & Upfront Flushed Plan**:
   - Emits `TAP version 14`, `# tf-lane: java`, `# tf-seed: <Long.toUnsignedString(seed)>`.
   - Sorts IDs by unsigned UTF-8 byte order and shuffles with `SplitMix64.shuffleOrder(seed, ids)`.
   - Writes `1..<N>` and **flushes** the output stream before executing any test (so mid-run process exit leaves an incomplete stream detectable by `warrant_negctl.py`).
4. **Isolation & Exception Containment**:
   - Each test receives `Ctx(SplitMix64.subSeed(runSeed, id), sabotage)`.
   - Any `Throwable` escaping a test body is caught and converted to `Verdict.fail("panic", "the test panicked")` without copying the exception message into TAP output (VER00 §7.3).
   - Under `--sabotage always-pass`, `Ctx.deepEqual` and `Ctx.errorIs` return `Verdict.PASS` while `Ctx.seed()`, exception containment, hand-constructed failures, and the failure-ID boundary check remain active.
5. **Serialization Boundary & YAML Escaping**:
   - Before printing `not ok <n> - <id>` for a `Fail` verdict, the runner checks `FailureIds.isRegisteredFailureId(failureId)`.
   - An unregistered or `null` failure ID immediately emits `Bail out! invalid failure id`, flushes, marks `Summary.bailed() == true`, retains prior `passed`/`failed` counts (without counting the malformed verdict), stops the suite, and exits `1`, never printing the offending ID or message.
   - `failure_id` and `message` are emitted as YAML double-quoted scalars, escaping `"`, `\`, `\n`, `\r`, `\t`, all ISO control characters (`Character.isISOControl`), `U+2028`, `U+2029`, and `U+FEFF` as `\uXXXX`.
   - Any `IOException` writing or flushing TAP output propagates out of `Suite.run` and causes `L0Runner` to exit `1`.

---

## 7. Level 1 Matchers (`Expect`, `Expectation`)

`Expect.expect(T actual)` provides fluent Level 1 assertions throwing `BootstrapAssertionError` (subclass of `AssertionError` with `@Serial private static final long serialVersionUID = 1L`):
- `.not()` negates the next assertion.
- `.toBe(Object expected)` (equality with bit-exact `Double`/`Float` comparison) and `.toBeSameAs(Object expected)` (reference identity `==`).
- `.toEqual(Object expected)` (converts via `Tfv.fromJava` and compares with `Tfv.valuesEqual`, preserving `-0.0 != +0.0` and `NaN == NaN`).
- `.toBeNull()`, `.toBeNotNull()`, `.toBeTrue()`, `.toBeFalse()`, `.toBeTruthy()`, `.toBeFalsy()`, `.toBeNaN()`.
- `.toBeGreaterThan`, `.toBeGreaterThanOrEqual`, `.toBeLessThan`, `.toBeLessThanOrEqual` (numeric comparisons on `Number` / `BigInteger`).
- `.toBeCloseTo(double expected, int precision)` (default `precision = 2`, tolerance `10^-precision / 2`).
- `.toContain(Object item)` (`String` substring, `Collection<?>`, `Map<?, ?>` keys, `byte[]` byte/slice).
- `.toHaveLength(int expected)` (`String`, `Collection<?>`, `Map<?, ?>`, `byte[]`, arrays).
- `.toBeInstanceOf(Class<?> type)`.
- `Expect.expectThrown(ThrowingRunnable)` / `.toThrow(...)` (any throwable, specific class, or message substring).

---

## 8. Self-Corpus & Negative Control (`SelfCorpus`, `SelfCorpusRunner`)

`SelfCorpus.buildSuite(List<TfvRecord>)` turns every record in `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (85 cases) into a named test covering all 8 `op`s: `deep_equal`, `error_is`, `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`, and `tfv_reject`. Missing or ill-typed fields fail with `corpus-malformed`; mismatched results fail with `corpus-mismatch`.

`SelfCorpusRunner` is the standalone CLI (`public static void main(String[] args)`) that parses `RunOptions`, walks up from the working directory to find `code/specs/fixtures/test-bootstrap-v1/cases.tfv`, parses it via `Tfv.parseFile`, builds the suite via `SelfCorpus.buildSuite`, and runs `L0Runner`.

`BUILD` and `BUILD_windows` both declare `# needs-toolchain: python` and execute:
1. `gradle --no-daemon --no-build-cache --max-workers=1 test check` (unit tests + 85-case corpus replay + >=95% JaCoCo line coverage gate)
2. `java -cp gradle-build/classes/java/main com.codingadventures.testbootstrap.l0.SelfCorpusRunner`
3. `python[3] ../../../scripts/warrant_negctl.py -- java -cp gradle-build/classes/java/main com.codingadventures.testbootstrap.l0.SelfCorpusRunner --sabotage always-pass`
4. `python[3] ../../../scripts/bootstrap_harness_conformance.py`
