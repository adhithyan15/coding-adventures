# TF01g — Kotlin Bootstrap Harness (L0) & Zero-Dependency Test Runner

**Status:** Specification (specs-first delivery under TF00, TF01, and VER00 §7.1).

**Parent:**
- [TF00 — Portable Test Framework](TF00-portable-test-framework.md)
- [TF01 — The Bootstrap Harness (L0), TFV, and the Run Protocol](TF01-bootstrap-harness.md)
- [TF01f — Java Bootstrap Harness (L0) & Zero-Dependency Test Runner](TF01f-java-test-bootstrap.md)
- [VER00 — Verified Shipping Program](VER00-verified-shipping-program.md) (§2.1, §5, §7.1, §7.3)
- [VER05f — Kotlin Property-Based Testing Binding](VER05f-kotlin-pbt-binding.md)
- [VER06g — Kotlin Coverage-Guided Fuzz Binding](VER06g-kotlin-fuzz-binding.md)
- `code/specs/fixtures/test-bootstrap-v1/` (`cases.json`, `cases.tfv`)

---

## 1. Motivation and Boundary

`code/packages/kotlin/test-bootstrap` already hosts the Kotlin bindings for the Level 2 property-based testing engine (`VER05f`) and Level 2 coverage-guided fuzz engine (`VER06g`), reusing the JVM engine at `code/packages/java/test-bootstrap` via Gradle's composite build (`includeBuild("../../java/test-bootstrap")`). Previously, it lacked the **Level 0 bootstrap harness** of TF01 and **Level 1 `expect(...)` matchers**: typed Kotlin TFV v1 AST/parser/encoder wrappers, canonical IEEE-754 float64 bit equality, `shuffleOrder`, the closed 15-ID failure vocabulary, `Verdict`/`Ctx`/`Suite` (`Harness` with `LANE = "kotlin"`)/`runMain` TAP v14 run protocol, Level 1 `expect(...)` matchers, and the 85-case `test-bootstrap-v1` `SelfCorpus` and standalone `SelfCorpusRunner` with `--sabotage always-pass`.

This specification completes TF01 Level 0 + Level 1 conformance in `code/packages/kotlin/test-bootstrap` with these constraints:

1. **Zero Third-Party Runtime Dependencies:** Only Kotlin stdlib, the JDK 21 standard library, and the sibling `code/packages/java/test-bootstrap` composite build (`api("com.codingadventures:test-bootstrap")`, which itself has zero runtime dependencies). The package's own unit tests run on its own L0 runner (`SelfTest`, with a built-in canary and case-count guard; see B06a); JaCoCo (`0.8.14`) is coverage-verification-time only. JUnit 5 and `kotlin-test` were removed.
2. **Bind Pure Primitives, Own the Kotlin Runner & Surface:** Following `VER05f` §1 and `VER06g` §1, Kotlin shares the JVM with Java (`java/test-bootstrap` is never copied or modified) for the bit-exact SplitMix64 PRNG, FNV-1a 64 hash, TFV v1 strict parser/encoder, canonical IEEE-754 f64 bit operations, deep equality, and closed failure-ID table. Kotlin owns:
   - idiomatic Kotlin sealed types (`TfvValue`, `Verdict`), `ULong` PRNG/seed surfaces, and `Tfv.fromKotlin(Any?)` (handling `UByte`/`UShort`/`UInt`/`ULong`, `Pair`/`Triple`, Kotlin arrays, and collections);
   - its own `Suite` / `Harness` (`LANE = "kotlin"`), `Ctx`, `RunOptions`, `L0Runner.runMain`, and YAML scalar quoting enforcing the TAP v14 protocol;
   - Level 1 fluent matchers `expect(...)` and `expectThrown(...)` (`Expectation<T>`, `BootstrapAssertionError`);
   - an independent `SelfCorpus` evaluator (replaying all 85 `test-bootstrap-v1` cases through the Kotlin API only, never calling Java's `SelfCorpus.buildSuite`) and standalone CLI `SelfCorpusRunner`.
3. **100% Backward Compatibility:** All existing public types and functions in `com.codingadventures.testbootstrapkt` (`Check.kt`, `Gen.kt`, `Sampling.kt`, `Shrinking.kt`, `Convert.kt`, `Fuzz.kt`, `FuzzMutate.kt`, `FuzzSupport.kt`) remain intact and passing. L0/TFV symbols live in `com.codingadventures.testbootstrapkt.tfv` and `com.codingadventures.testbootstrapkt.l0` so PBT's `Verdict`, `FailureId`, and `Options` keep their existing names without collision.
4. **Pure Library Core:** The TFV wrapper, verdict core, `Suite`/`Harness`, `L0Runner`, `Expect`, and `SelfCorpus` perform no filesystem, network, process, environment, or clock I/O. Only `SelfCorpusRunner` locates and reads `code/specs/fixtures/test-bootstrap-v1/cases.tfv` from the repository checkout. `required_capabilities.json` retains `"capabilities": []`.
5. **Fast Standalone Sabotage Execution:** Gradle's `check` syncs the runtime JARs (Kotlin stdlib, annotations, `test-bootstrap`, `test-bootstrap-kt`) into `gradle-build/runtime-libs/`, so `SelfCorpusRunner` runs directly via `java -cp "gradle-build/runtime-libs/*" com.codingadventures.testbootstrapkt.l0.SelfCorpusRunner` for `warrant_negctl.py` without Gradle daemon startup overhead.

---

## 2. Package Architecture

Package root: `code/packages/kotlin/test-bootstrap` (Gradle build directory: `gradle-build/`, avoiding case-insensitive collision with `BUILD`).

```text
code/packages/kotlin/test-bootstrap/
  ├── BUILD                      # # needs-toolchain: python, # build-tool: deps=java/test-bootstrap
  ├── BUILD_windows              # Windows parity recipe (# needs-toolchain: python, # build-tool: deps=java/test-bootstrap)
  ├── build.gradle.kts           # Kotlin 2.1.20 / JVM 21, zero runtime deps, syncRuntimeJars, JaCoCo >= 95% LINE
  ├── settings.gradle.kts        # includeBuild("../../java/test-bootstrap")
  ├── required_capabilities.json # capabilities: []
  ├── README.md
  ├── CHANGELOG.d/
  └── src/
      ├── main/kotlin/com/codingadventures/testbootstrapkt/
      │   ├── Check.kt, Convert.kt, Gen.kt, Sampling.kt, Shrinking.kt  # Existing VER05f PBT binding (unchanged)
      │   ├── Fuzz.kt, FuzzMutate.kt, FuzzSupport.kt                   # Existing VER06g Fuzz binding (unchanged)
      │   ├── Seams.kt                                                 # Existing test-only seams + L0 seams
      │   ├── tfv/
      │   │   └── Tfv.kt             # Sealed TfvValue, TfvRecord, InvalidTfvException, parseFile, encode, valuesEqual, canonicalF64Bits, f64Equals, fromKotlin
      │   └── l0/
      │       ├── Prng.kt            # ULong SplitMix64 helpers: shuffleOrder, subSeed, fnv1a64
      │       ├── FailureIds.kt      # Closed 6-ID L0 + 15-ID full TF01 vocabulary & isRegisteredFailureId
      │       ├── Verdict.kt         # Sealed Verdict (Pass, Fail) + deepEqual / errorIs core
      │       ├── RunProtocol.kt     # RunOptions, Ctx, Outcome, Summary, RunResult, Suite (Harness alias, LANE = "kotlin"), L0Runner
      │       ├── Expect.kt          # Level 1 expect(...), expectThrown(...), Expectation<T>, BootstrapAssertionError
      │       ├── SelfCorpus.kt      # Pure 85-case test-bootstrap-v1 evaluator using Kotlin L0/TFV surface only
      │       └── SelfCorpusRunner.kt# Standalone CLI main object for self-corpus & --sabotage always-pass
      └── test/kotlin/com/codingadventures/testbootstrapkt/
          ├── ApiTest.kt, CorpusConformanceTest.kt                     # Existing VER05f tests (unchanged)
          ├── FuzzApiTest.kt, FuzzCorpusConformanceTest.kt, FuzzWrapperPinTest.kt  # Existing VER06g tests (unchanged)
          ├── tfv/TfvTest.kt         # TFV AST, strict parser, encoder round-trip, canonical f64, valuesEqual, fromKotlin, limits
          └── l0/
              ├── L0ContractsTest.kt # Failure IDs, TAP v14 (# tf-lane: kotlin), upfront flush, bail-out, YAML quoting, panic containment, CLI args, I/O errors
              ├── ExpectTest.kt      # Level 1 matcher unit tests (including unsigned, Pair/Triple, reified overloads)
              └── SelfCorpusTest.kt  # 85-case corpus replay, --sabotage always-pass set-equality, malformed/mismatch, CLI, L0 seams
```

---

## 3. PRNG Extensions (`l0.Prng`)

Delegating to `com.codingadventures.testbootstrap.prng.SplitMix64` (preserving exact bit patterns and unsigned UTF-8 ordering):
- `fnv1a64(data: ByteArray): ULong` — FNV-1a 64-bit hash.
- `subSeed(runSeed: ULong, id: String): ULong` — first output of `SplitMix64(runSeed xor fnv1a64(utf8(id)))`.
- `shuffleOrder(runSeed: ULong, ids: List<String>): List<String>`:
  1. Sorts a copy of `ids` by **unsigned UTF-8 byte order** (never UTF-16 `String.compareTo`), using `SplitMix64.shuffleOrder(runSeed.toLong(), ids)`.
  2. Shuffles with Fisher–Yates from `i = n - 1` down to `1` using `bounded(i + 1)`.
  3. Returns an immutable `List<String>`.

---

## 4. TFV v1 Typed AST, Strict Parser, Encoder, and Equality (`tfv`)

### 4.1 Typed Value AST (`TfvValue`)

`TfvValue` is a Kotlin `sealed interface` permitting:
- `Null` (`object Null : TfvValue`, `N`)
- `Bool(val value: Boolean)` (`TfvValue.TRUE` = `T`, `TfvValue.FALSE` = `F`)
- `Int(val value: BigInteger)` (`I<int>`, validated at construction to at most `Tfv.MAX_INT_DIGITS = 1000` decimal digits, sign excluded)
- `F64(val bits: Long)` (`D<16 lowercase hex>`, preserving `-0.0` `Long.MIN_VALUE` and distinct NaN payloads; `TfvValue.f64(Double)` uses `java.lang.Double.doubleToRawLongBits`, `TfvValue.f64Bits(Long)` wraps raw bits)
- `Bytes(val raw: ByteArray)` (`X<lowercase even hex>`, defensively copied via `bytes()` accessor)
- `Text(val value: String)` (`S<lowercase even hex>`, strict UTF-8)
- `ListVal(val items: List<TfvValue>)` (`L<n> ...`, defensively copied)
- `MapVal(val entries: List<Entry>)` (`M<n> ...`, ordered `Entry(key: TfvValue, value: TfvValue)` list, defensively copied)

`TfvRecord(val id: String, val fields: List<Field>)` holds a record's ID and ordered `Field(val name: String, val value: TfvValue)` list with `field(name: String): TfvValue?`.

### 4.2 Strict Parser (`Tfv.parseFile`) and Validator (`Tfv.validate`)

`Tfv.parseFile(text: String): List<TfvRecord>` delegates to `com.codingadventures.testbootstrap.tfv.Tfv.parseFile` and translates `InvalidTfvException` (preserving 1-based `line`) on any violation of TF01 §2 and §8.1:
- Missing header, leading BOM (`U+FEFF`), CRLF header (`tfv 1\r`), empty input, or trailing `\r` on any record line (`#` comment lines skipped whole).
- Leading, trailing, or doubled spaces, tabs, or non-ASCII whitespace.
- Record ID `[A-Za-z0-9._/-]+`, unique across the file.
- Field name `[a-z][a-z0-9_]*`, unique within each record.
- `R<n>`, `L<n>`, `M<n>` canonical non-negative counts (`0` or `[1-9][0-9]*`, fitting `Int`) without pre-allocating memory from untrusted counts.
- `I-?(0|[1-9][0-9]*)`, never `I-0` or `I007`, ASCII digits only, at most 1,000 digits.
- `D` with exactly 16 lowercase hex digits.
- `X` and `S` with even-length lowercase hex, and strict UTF-8 decoding on `S`.
- Container nesting depth `<= 64` (outermost container is depth 1; depth 65 rejected).
- Map key distinctness under `valuesEqual` (two distinct NaN bit patterns in the same map are rejected as duplicate keys).
- No trailing tokens after a record's fields.

`Tfv.validate(text: String)` retains the `MAX_INPUT` (`1 shl 20`) guard and `Tfv.isValid(text: String): Boolean` returns `false` without throwing on invalid input.

### 4.3 Canonical Encoder & Deep Equality

- `Tfv.encode(TfvValue): String` emits canonical TFV token notation (`N`, `T`, `F`, `I<int>`, `D<16 hex>`, `X<hex>`, `S<hex>`, `L<n> ...`, `M<n> ...`), round-tripping parsed records byte for byte.
- `Tfv.canonicalF64Bits(rawBits: Long): Long` collapses every IEEE-754 NaN to `0x7ff8_0000_0000_0000L`, leaving `-0.0`, `+0.0`, infinities, and all finite numbers unchanged.
- `Tfv.f64Equals(a: Double, b: Double): Boolean` compares `canonicalF64Bits(doubleToRawLongBits(a)) == canonicalF64Bits(doubleToRawLongBits(b))`.
- `Tfv.valuesEqual(a: TfvValue, b: TfvValue): Boolean` implements TF01 §3.1 (`Int(1) != F64(1.0)`, `Bytes([0x61]) != Text("a")`, `NaN == NaN`, `-0.0 != +0.0`, order-independent maps with deep-equal keys).
- `Tfv.fromKotlin(value: Any?): TfvValue` converts `null`, `TfvValue`, `Boolean`, `Byte`/`Short`/`Int`/`Long`/`BigInteger`, `UByte`/`UShort`/`UInt`/`ULong` (as exact unsigned `BigInteger`), `Float`/`Double` (via `doubleToRawLongBits`), `ByteArray`, `String`, `Pair`/`Triple` (as 2/3-element `ListVal`), `Iterable<*>` / `Array<*>` / primitive arrays, and `Map<*, *>` (depth-bounded to `MAX_DEPTH = 64`).

---

## 5. Verdict Core & Closed 15-ID Failure Vocabulary (`l0`)

### 5.1 `FailureIds`

| Group | IDs | Count |
|---|---|---|
| L0 (`L0_FAILURE_IDS`) | `not-deep-equal`, `no-error`, `wrong-error`, `panic`, `corpus-mismatch`, `corpus-malformed` | 6 |
| PBT | `property-counterexample`, `property-exhausted`, `property-timeout`, `property-panic` | 4 |
| Fuzz | `fuzz-crash`, `fuzz-timeout`, `fuzz-oom`, `fuzz-leak`, `fuzz-panic` | 5 |

`REGISTERED_FAILURE_IDS` is the immutable 15-element union in canonical order. `FailureIds.isRegisteredFailureId(candidate: String?)` returns `true` iff `candidate != null` and is a member of `REGISTERED_FAILURE_IDS`.

### 5.2 `Verdict`

`Verdict` is a Kotlin `sealed interface` with `Pass` (`Verdict.Pass`, `Verdict.PASS` / `Verdict.pass()`) and `Fail(val failureId: String?, val message: String?)` (`Verdict.fail(...)`). Constructing `Verdict.Fail` does **not** restrict `failureId` so that `Suite`/`L0Runner` can enforce the closed vocabulary at the TAP serialization boundary even for caller-constructed values.

Pure verdict functions:
- `Verdict.deepEqual(actual: TfvValue, expected: TfvValue): Verdict`: `Pass` if `Tfv.valuesEqual(actual, expected)`, else `Fail("not-deep-equal", "expected ${Tfv.encode(expected)}, got ${Tfv.encode(actual)}")`.
- `Verdict.errorIs(raised: String?, expectedId: String): Verdict`:
  - `raised == null` -> `Fail("no-error", "expected error \"${escape(expectedId)}\", none raised")`
  - `raised == expectedId` -> `Pass`
  - otherwise -> `Fail("wrong-error", "expected error \"${escape(expectedId)}\", got \"${escape(raised)}\"")`

---

## 6. Run Protocol (`Suite` / `Harness`, `Ctx`, `RunOptions`, `L0Runner`)

1. **CLI Arguments (`RunOptions.parseArgs`)**:
   - `--seed <decimal u64>`: ASCII digits `[0-9]+` only, parsed unsigned (`ULong`, leading zeros accepted; repeated `--seed` takes the last value; defaults to `0uL`).
   - `--sabotage always-pass`: enables sabotage mode; any other value or missing value is a usage error.
   - `--nocapture`: accepted and ignored for build-tool compatibility.
   - Any other flag or positional argument throws `IllegalArgumentException`, causing `L0Runner` to print usage to `stderr`, leave `stdout` empty, and exit `2`.
2. **Test Registration (`Suite.add`)**:
   - `typealias Harness = Suite`.
   - Test IDs must be non-empty and match `[A-Za-z0-9._/-]+`, with no duplicates.
   - Invalid or duplicate IDs are recorded as registration problems and emitted as `Bail out! <reason>` before any test runs, exiting `1`.
3. **TAP v14 Output & Upfront Flushed Plan**:
   - Emits `TAP version 14`, `# tf-lane: kotlin` (`Suite.LANE == "kotlin"`), `# tf-seed: <unsigned decimal>`.
   - Sorts IDs by unsigned UTF-8 byte order and shuffles with `shuffleOrder(seed, ids)`.
   - Writes `1..<N>` and **flushes** the output stream before executing any test (so mid-run process exit leaves an incomplete stream detectable by `warrant_negctl.py`).
4. **Isolation & Panic Containment**:
   - Each test receives `Ctx(subSeed(runSeed, id), sabotage)`.
   - Any `Throwable` escaping a test body (including `Error` and `kotlin.NotImplementedError` from `TODO()`) is caught and converted to `Verdict.Fail("panic", "the test panicked")` without copying the exception message into TAP output (VER00 §7.3).
   - Under `--sabotage always-pass`, `Ctx.deepEqual` and `Ctx.errorIs` return `Verdict.Pass` while `Ctx.seed`, panic containment, hand-constructed failures, and the failure-ID boundary check remain active.
5. **Serialization Boundary & YAML Escaping**:
   - Before printing `not ok <n> - <id>` for a non-`Pass` verdict, the runner checks `FailureIds.isRegisteredFailureId(failureId)`.
   - An unregistered or `null` failure ID immediately emits `Bail out! invalid failure id`, flushes, marks `Summary.bailed == true`, retains prior `passed`/`failed` counts (without counting the malformed verdict), stops the suite, and exits `1`, never printing the offending ID or message.
   - `failure_id` and `message` are emitted as YAML double-quoted scalars, escaping `"`, `\`, `\n`, `\r`, `\t`, all ISO control characters (`Character.isISOControl`), `U+2028`, `U+2029`, and `U+FEFF` as `\uXXXX`.
   - Any `IOException` writing or flushing TAP output propagates out of `Suite.run` and causes `L0Runner` to exit `1`.

---

## 7. Level 1 Matchers (`expect`, `expectThrown`, `Expectation`, `BootstrapAssertionError`)

`expect(actual)` provides fluent Level 1 assertions throwing `BootstrapAssertionError` (subclass of `AssertionError`):
- `.not()` negates the next assertion.
- `.toBe(expected)` (equality with canonical IEEE-754 bit-exact `Double`/`Float` comparison) and `.toBeSameAs(expected)` (reference identity `===`).
- `.toEqual(expected)` (converts via `Tfv.fromKotlin` and compares with `Tfv.valuesEqual`, preserving `-0.0 != +0.0` and `NaN == NaN`).
- `.toBeNull()`, `.toBeNotNull()`, `.toBeTrue()`, `.toBeFalse()`, `.toBeTruthy()`, `.toBeFalsy()`, `.toBeNaN()`.
- `.toBeGreaterThan`, `.toBeGreaterThanOrEqual`, `.toBeLessThan`, `.toBeLessThanOrEqual` (numeric comparisons on `Number` / `BigInteger` / `BigDecimal`, plus `ULong` / `UInt` overloads).
- `.toBeCloseTo(expected: Double, precision: Int = 2)` (tolerance `10^-precision / 2`).
- `.toContain(item)` (`String` substring, `Collection<*>`, `Map<*, *>` keys, `ByteArray`).
- `.toHaveLength(expected)` (`String`, `Collection<*>`, `Map<*, *>`, `ByteArray`, primitive arrays, `Array<*>`).
- `.toBeInstanceOf(Class<*>)` and `inline fun <reified E : Any> toBeInstanceOf()`.
- `expectThrown { ... }` / `.toThrow()`, `.toThrow(Class<out Throwable>)`, `.toThrow(String)`, and `inline fun <reified E : Throwable> toThrow()`.

---

## 8. Self-Corpus & Negative Control (`SelfCorpus`, `SelfCorpusRunner`)

`SelfCorpus.buildSuite(records: List<TfvRecord>): Suite` turns every record in `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (85 cases) into a named test covering all 8 `op`s: `deep_equal`, `error_is`, `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`, and `tfv_reject`, calling only the Kotlin L0/TFV surface. Missing or ill-typed fields fail with `corpus-malformed`; mismatched results fail with `corpus-mismatch`.

`SelfCorpusRunner` is the standalone CLI (`@JvmStatic fun main(args: Array<String>)`) that parses `RunOptions`, walks up from the working directory to find `code/specs/fixtures/test-bootstrap-v1/cases.tfv`, parses it via `Tfv.parseFile`, builds the suite via `SelfCorpus.buildSuite`, and runs `L0Runner`.

`BUILD` and `BUILD_windows` both declare `# needs-toolchain: python` on line 1 and `# build-tool: deps=java/test-bootstrap` on line 2, and execute:
1. `gradle --no-daemon --no-build-cache --max-workers=1 test check` (unit tests + 85-case corpus replay + >=95% JaCoCo line coverage gate + `syncRuntimeJars` into `gradle-build/runtime-libs/`)
2. `java -cp "gradle-build/runtime-libs/*" com.codingadventures.testbootstrapkt.l0.SelfCorpusRunner`
3. `python[3] ../../../scripts/warrant_negctl.py -- java -cp "gradle-build/runtime-libs/*" com.codingadventures.testbootstrapkt.l0.SelfCorpusRunner --sabotage always-pass`
4. `python[3] ../../../scripts/bootstrap_harness_conformance.py`
