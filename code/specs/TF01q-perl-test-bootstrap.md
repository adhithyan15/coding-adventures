# TF01q — Perl Bootstrap Harness (L0) & Zero-Dependency Test Runner

**Status:** Draft. Spec-first delivery under TF00, TF01, and VER00 §7.1 (completing `test-bootstrap` L0 + L1 harness presence on the Perl lane).

**Layer:** Repository-wide test framework and zero-dependency Perl tooling.

**Builds on:**
- [TF00 — Portable Test Framework](TF00-portable-test-framework.md)
- [TF01 — The Bootstrap Harness (L0), TFV, and the Run Protocol](TF01-bootstrap-harness.md)
- [TF01a — TypeScript Bootstrap Harness (L0) & Zero-Dependency Test Runner](TF01a-typescript-test-bootstrap.md)
- [TF01e — Dart Bootstrap Harness (L0) & Zero-Dependency Test Runner](TF01e-dart-test-bootstrap.md)
- [VER05p — Perl Property-Based Testing Engine](VER05p-perl-pbt-engine.md) (`code/packages/perl/test-bootstrap`)
- [VER06q — Perl Coverage-Guided Fuzz Engine](VER06q-perl-fuzz-engine.md) (`code/packages/perl/test-bootstrap`)
- `code/specs/fixtures/test-bootstrap-v1/` (`cases.json`, `cases.tfv`)

---

## 1. Motivation and Boundary

This specification defines the **Perl lane** of the Level 0 bootstrap harness and Level 1 matchers inside `code/packages/perl/test-bootstrap` (distribution `CodingAdventures::TestBootstrap`, minimum Perl `5.026000` with 64-bit `ivsize == 8 && uvsize == 8`). The package already hosts the Perl L2 property-based testing engine (VER05p) and L2/L3 coverage-guided fuzz engine (VER06q); TF01q adds the L0 bootstrap harness and L1 `expect()` matchers alongside them while keeping every existing PBT and Fuzz export and test 100% intact.

Design invariants:
1. **Zero Third-Party Runtime Dependencies:** Uses only Perl core standard library modules (`B`, `Config`, `Cwd`, `Encode`, `Exporter`, `File::Spec`, `FindBin`, `IO::Handle`, `Math::BigInt`, `Scalar::Util`). `Makefile.PL` keeps `PREREQ_PM => {}`.
2. **Full TFV v1 Typed AST, Parser, and Canonical Encoder:** Strict line-oriented parsing of `cases.tfv` with 64-level nesting bounds, arbitrary-precision integers up to 1,000 digits via `CodingAdventures::TestBootstrap::Int` (`IV` / `Math::BigInt`), strict UTF-8 validation via `Canon::utf8_valid`, duplicate-key rejection via `values_equal`, and byte-exact canonical re-encoding, while preserving existing `Tfv::validate` and `Tfv::valid`.
3. **Bit-Exact Deep Equality:** Canonical IEEE-754 float64 bit comparison (all NaNs compare equal; `-0.0` does not equal `+0.0`) using Perl's big-endian IEEE-754 binary packing (`pack('d>', ...)` / `unpack('Q>', ...)`), exact `Int` comparison, distinct `Tfv::Bytes` vs `Tfv::Text`, ordered lists, and order-insensitive maps.
4. **Deterministic Run Protocol & TAP v14:** Exact UTF-8 byte-order sorting, Fisher-Yates shuffle with `SplitMix64(run_seed)`, isolated per-test sub-seeds, `eval {}` / `Safe::call` panic/die/non-local-exit containment without leaking exception messages into TAP, closed 15-ID failure vocabulary enforced at the TAP serialization boundary (`Bail out! invalid failure id`), YAML double-quoted escaping for all control and line-breaking scalars, and explicit upfront `1..N` plan flush with write-error propagation.
5. **Ergonomic Level 1 Matchers:** `expect($actual)` with `not` negation built on top of `values_equal` and `to_value`.
6. **Self-Corpus Replay & Sabotage Proof:** Standalone `bin/self_corpus_runner.pl` replaying all 85 cases in `code/specs/fixtures/test-bootstrap-v1/cases.tfv`, plus `--sabotage always-pass` verified externally by `code/scripts/warrant_negctl.py`.
7. **Library Hygiene:** No module under `lib/CodingAdventures/TestBootstrap/*.pm` uses `->can(` (enforced by `t/10-security.t`), and L0/L1 core packages are sealed read-only via `Safe::seal` when `CodingAdventures::TestBootstrap` loads.

---

## 2. Package Architecture

Package root: `code/packages/perl/test-bootstrap`
Distribution: `CodingAdventures::TestBootstrap`

```text
code/packages/perl/test-bootstrap/
  ├── Makefile.PL                  # PREREQ_PM => {}, MIN_PERL_VERSION => '5.026000'
  ├── cpanfile                     # Core Perl only; Test::More for t/
  ├── BUILD                        # # needs-toolchain: python; prove, self_corpus_runner.pl, negctl, coverage
  ├── BUILD_windows                # # needs-toolchain: python; Windows equivalent using -Ilib (no PERL5LIB) and python
  ├── README.md
  ├── CHANGELOG.d/                 # Sharded changelog (_meta.md + numbered entry shards)
  ├── required_capabilities.json
  ├── bin/
  │   └── self_corpus_runner.pl    # Standalone CLI replaying test-bootstrap-v1/cases.tfv
  ├── lib/CodingAdventures/
  │   ├── TestBootstrap.pm         # Top-level loader & Safe::seal
  │   └── TestBootstrap/
  │       ├── ...                  # Existing VER05p (PBT) & VER06q (Fuzz) modules preserved intact
  │       ├── Tfv.pm               # Extended with TFV v1 AST, parse_file, encode_value/record/file
  │       ├── Prng.pm              # Extended with bounded_strict and shuffle_order
  │       ├── Verdict.pm           # Closed 15-ID vocabulary, canonical_f64, values_equal, deep_equal, error_is, to_value, Verdict
  │       ├── Harness.pm           # L0 Suite, Ctx, Options, Outcome, Summary, parse_args, run_main, TAP v14, yaml_quote
  │       ├── Expect.pm            # Level 1 expect() assertions, not negation & AssertionError
  │       └── SelfCorpus.pm        # Self-corpus evaluator (8 ops) & build_self_corpus_suite
  └── t/
      ├── 00-load.t .. 15-fuzz-engine.t  # All existing PBT & Fuzz tests intact
      ├── 16-tfv-ast.t             # TFV AST parser, canonical encoder round-trip, rejection vectors
      ├── 17-verdict.t             # deep_equal, error_is, f64 bit edge cases, 15-ID vocabulary
      ├── 18-harness.t             # parse_args, Suite, Ctx, panic containment, TAP escaping, bail-outs, sabotage, exit codes
      ├── 19-expect.t              # Level 1 expect() matchers & .not negation
      └── 20-self-corpus.t         # Full 85-case test-bootstrap-v1 replay + sabotage parity + CLI subprocess checks
```

---

## 3. TFV v1 Typed AST, Parser, and Canonical Encoder

`CodingAdventures::TestBootstrap::Tfv` preserves `validate($text)` and `valid($text)` unchanged and adds the typed AST, `parse_file($text)`, `encode_value($value)`, `encode_record($record)`, and `encode_file($records)`.

1. **Header and Line Structure:**
   - Input is validated as strict UTF-8 bytes (via `Canon::utf8_valid`) and bounded by `MAX_INPUT` (`1 << 20`).
   - Input is split on `\n` (`split /\n/, $text, -1`) with one optional trailing empty segment popped if the input ends with `\n`.
   - The first line must be literally `tfv 1` (rejects empty input, single `\n`, BOM `U+FEFF`, and `tfv 1\r`).
   - Blank lines and lines starting with `#` after line 1 are skipped while preserving 1-based line numbers. `\r` inside a `#` comment line is ignored; `\r` anywhere in a record line is rejected.
   - Tokens in a record line are separated by a single ASCII space (`' '`); leading, trailing, or consecutive spaces produce an empty token and are rejected.
2. **Record & Field Syntax:**
   - Record IDs match `/\A[A-Za-z0-9._\/-]+\z/` (ASCII only) and must be unique across the file.
   - Field count `R<n>` uses canonical non-negative integer syntax `/\A(?:0|[1-9][0-9]*)\z/` (max 9 digits) and never pre-allocates memory from untrusted counts.
   - Field names `K<name>` match `/\A[a-z][a-z0-9_]*\z/`, preserve insertion order (`fields_order` + `fields` map), and must not repeat within a record.
3. **Typed Values (`CodingAdventures::TestBootstrap::Tfv::Value` hierarchy):**
   - `Tfv::Null` (`N`)
   - `Tfv::Bool` (`T`, `F`)
   - `Tfv::Int` (`I<int>`): normalized `Int` (`IV` or `Math::BigInt`) via `Int::parse`, matching `/\A-?(?:0|[1-9][0-9]*)\z/`, rejecting `I-0`, leading zeros (`I007`), non-ASCII digits, and digit counts exceeding `1000` (sign excluded).
   - `Tfv::F64` (`D<16 hex>`): raw unsigned 64-bit IEEE-754 bit pattern stored as a native 64-bit `UV` (`0 <= bits < 2^64`). Requires exactly 16 lowercase hex digits `[0-9a-f]`.
   - `Tfv::Bytes` (`X<hex>`): raw octet string decoded from even-length lowercase hex (`X` for empty bytes).
   - `Tfv::Text` (`S<hex>`): raw UTF-8 octet string decoded from even-length lowercase hex and validated via strict UTF-8 (`Canon::utf8_valid`), rejecting overlong encodings, surrogates, code points above `U+10FFFF`, truncated sequences, and stray continuation bytes.
   - `Tfv::List` (`L<n> v1 ... vn`): ordered arrayref of `Tfv::Value`.
   - `Tfv::Map` (`M<n> k1 v1 ... kn vn`): ordered arrayref of `[key, value]` pairs; rejects any duplicate key under `Verdict::values_equal` (so two NaNs with different payloads are rejected as duplicate keys).
4. **Nesting Bound:** Outermost container (direct field value) is depth `1`. Depth `64` is accepted; depth `65` throws `CodingAdventures::TestBootstrap::Tfv::Error`.
5. **Canonical Encoder:** `encode_value`, `encode_record`, and `encode_file` serialize AST values back to canonical TFV lines such that re-encoding parsed records reproduces each input record line byte-for-byte.

---

## 4. Bit-Exact Deep Equality & Verdict Core

### 4.1 IEEE-754 Float64 Bit Operations

On 64-bit Perl (`ivsize == 8 && uvsize == 8`, enforced at load time by `Int.pm`):
- `double_to_f64_bits($value)` returns `unpack('Q>', pack('d>', $value))` (an unsigned 64-bit `UV`).
- `f64_bits_to_double($bits)` returns `unpack('d>', pack('Q>', $bits & 0xFFFFFFFFFFFFFFFF))`.
- `canonical_f64($bits)` masks to 64 bits; if `(($bits >> 52) & 0x7FF) == 0x7FF` and `($bits & 0x000FFFFFFFFFFFFF) != 0`, it returns `0x7FF8000000000000` (canonical quiet NaN). Otherwise it returns the masked bits unchanged, keeping `-0.0` (`0x8000000000000000`) distinct from `+0.0` (`0x0000000000000000`).

### 4.2 `values_equal`, `deep_equal`, and `error_is`

- `values_equal($a, $b)`:
  - Different kinds never compare equal (`Tfv::Int` != `Tfv::F64`, `Tfv::Bytes` != `Tfv::Text`).
  - `Tfv::Null`: always equal.
  - `Tfv::Bool`: boolean equality.
  - `Tfv::Int`: mathematical integer equality via `Int::eq`.
  - `Tfv::F64`: `canonical_f64($a->bits) == canonical_f64($b->bits)`.
  - `Tfv::Bytes`: exact length and byte-for-byte `eq` equality.
  - `Tfv::Text`: exact UTF-8 byte sequence `eq` equality.
  - `Tfv::List`: same length and pairwise `values_equal`.
  - `Tfv::Map`: same entry count and bijective `values_equal` match on `(key, value)` pairs regardless of entry order.
- `deep_equal($actual, $expected)` returns `Verdict::pass()` if equal, else `Verdict::fail('not-deep-equal', 'expected ' . Tfv::encode_value($expected) . ', got ' . Tfv::encode_value($actual))`.
- `error_is($raised, $expected_id)` returns `Verdict::fail('no-error', ...)` when `!defined $raised`, `Verdict::pass()` when `$raised eq $expected_id`, else `Verdict::fail('wrong-error', ...)`.
- `to_value($perl_value)` inspects scalars safely via `B` and `Scalar::Util::blessed` (checking `Tfv::Value`, `undef`, `Values::Bool`, `B::SPECIAL` / `builtin::is_bool`, `Math::BigInt`, `Canon::Text`, `B::SVf_IOK`, `B::SVf_NOK`, `B::SVf_POK` distinguishing UTF-8-flagged text from raw bytes, `ARRAY`, `HASH`) with active-path cycle collapse to `Tfv::Text('[Circular]')`.

---

## 5. Deterministic PRNG, Shuffle, and Sub-Seeds

`CodingAdventures::TestBootstrap::Prng` preserves all VER05p primitives (`SplitMix64`, `fnv1a64`, `sub_seed`, etc.) and adds:
- `bounded_strict($rng, $n)`: enforces TF01 §8.5 (`1 <= $n <= 2^32`, requiring an integer via `Int::check` and dying on `$n < 1` or `$n > 0x100000000`) and delegates to `$rng->bounded($n)`.
- `sub_seed($run_seed, $test_id)`: already computes `SplitMix64((run_seed & mask64) ^ fnv1a64(utf8(test_id)))->next_u64` per TF01 §5.2 rule 4.
- `shuffle_order($seed, $ids)`: validates `$seed` and copies `$ids`, sorts the copy lexicographically by UTF-8 bytes (`Canon::to_bytes`), then applies Fisher-Yates from `$i = $#$order` down to `1`, swapping `$order->[$i]` with `$order->[$rng->bounded_word($i + 1)]`.

---

## 6. Closed 15-ID Failure Vocabulary

`CodingAdventures::TestBootstrap::Verdict::is_registered_failure_id($id)` returns `1` iff `$id` is a non-reference, untied defined scalar matching one of the complete TF01 §5.3 closed 15-ID vocabulary:

| Layer | Registered IDs |
|---|---|
| L0 Core & Runner | `not-deep-equal`, `no-error`, `wrong-error`, `panic`, `corpus-mismatch`, `corpus-malformed` |
| L2 Property (VER05) | `property-counterexample`, `property-exhausted`, `property-timeout`, `property-panic` |
| L3 Fuzz (VER06) | `fuzz-crash`, `fuzz-timeout`, `fuzz-oom`, `fuzz-leak`, `fuzz-panic` |

The existing L2/L3 sub-vocabularies (`FailureIds::is_failure_id` with 4 PBT IDs and `Fuzz::FailureIds::is_fuzz_failure_id` with 5 Fuzz IDs) remain unchanged for VER05p/VER06q conformance.

`Harness::Suite::run` enforces `Verdict::is_registered_failure_id` at the TAP serialization boundary before emitting any `not ok` line or YAML diagnostic block, guarding even directly constructed `Verdict::fail(...)` values. An unregistered ID emits `Bail out! invalid failure id`, preserves prior counts, halts execution without printing the offending ID or message, and exits `1`.

---

## 7. Run Protocol, TAP v14, and Sabotage Mode

1. **CLI Arguments (`parse_args`):**
   - `--seed <decimal u64>`: ASCII digits `/\A[0-9]+\z/`, fitting unsigned 64-bit `[0, 2^64 - 1]` (rejecting non-ASCII digits, whitespace, signs, references, or overflow above `18446744073709551615`). Repeated `--seed` keeps the last value; leading zeros (`007`) are accepted.
   - `--sabotage always-pass`: enables sabotage mode; any other value or missing argument dies with `UsageError`.
   - `--nocapture`: accepted and ignored.
   - Any unknown flag or positional token dies with `UsageError`, causing `run_main` to write diagnostics and `usage:` to `stderr`, write nothing to `stdout`, and exit with code `2`.
2. **Registration & Bail-out:** `Suite->add($id, $body)` records invalid IDs (`!/\A[A-Za-z0-9._\/-]+\z/` or non-scalar/empty) and duplicate IDs. When `Suite->run` executes, any registration problem emits `TAP version 14`, `# tf-lane: perl`, `# tf-seed: <seed>`, and `Bail out! <reason>` before emitting a plan or running any test, exiting `1`.
3. **Plan-First Streaming & Panic Containment:**
   - Verifies that `stdout` is open and writable (non-undef `fileno` when OS handle; write and flush return status checked on every line).
   - Writes and immediately flushes `1..<N>\n` before executing any test.
   - Executes each test in shuffled order with `Ctx` (`seed => sub_seed($run_seed, $id)`, `sabotage => $options->sabotage`).
   - Wraps the body invocation in `Safe::call` (`eval {}` with localized `$@`, `$_`, `$SIG{__DIE__} = 'DEFAULT'`, `$SIG{__WARN__} = 'DEFAULT'`, and `last`/`next`/`redo` escape detection). Any `die` (of string, object, or `undef`) or non-local exit writes a short kind-safe diagnostic to `err_out` if provided and produces `Verdict::fail('panic', 'the test panicked')` without copying exception text into TAP.
   - YAML diagnostic values (`failure_id`, `message`) are formatted with `yaml_quote`, escaping `"`, `\`, `\n`, `\t`, `\r`, C0/DEL/C1 controls (`U+0000..U+001F`, `U+007F..U+009F`), `U+2028`, `U+2029`, and `U+FEFF`.
4. **Exit Statuses:** `0` if every test passed and output flushed cleanly; `1` on any failure, bail-out, or output write/flush error; `2` on CLI usage error.
5. **Sabotage Mode (`--sabotage always-pass`):** Overrides only `Ctx->deep_equal` and `Ctx->error_is` to return `Verdict::pass()`. Over `test-bootstrap-v1/cases.tfv`, every `deep_equal`/`error_is` record whose expected verdict is `"fail"` fails with `corpus-mismatch`, while all other cases remain `ok`, satisfying all five rules of `code/scripts/warrant_negctl.py`.

---

## 8. Level 1 Matchers API (`expect(...)`)

`CodingAdventures::TestBootstrap::Expect::expect($actual)` returns an `Expectation` object (with `$exp->not` inversion) throwing `CodingAdventures::TestBootstrap::Expect::AssertionError` on failure:
- `->to_be($expected)` (strict identity: `undef` eq `undef`, `Object.is`-like float identity where `NaN` == `NaN` and `-0.0` != `+0.0`, exact boolean/int/string kind match without Perl numeric/string coercion)
- `->to_equal($expected)` (deep equality via `Verdict::values_equal(to_value($actual), to_value($expected))`)
- `->to_strict_equal($expected)` (deep equality plus Perl structural/kind parity across `undef`, `Bool`, `Int`, `F64`, `Bytes`, `Text`, `ARRAY`, `HASH`, blessed class)
- `->to_be_truthy()`, `->to_be_falsy()` (truthiness / falsiness, handling `Values::Bool` and native `builtin::is_bool` as well as Perl scalars)
- `->to_be_null()`, `->to_be_defined()`, `->to_be_undefined()` (`!defined $actual` / `defined $actual`)
- `->to_be_nan()` (numeric float `NV` with `$actual != $actual`)
- `->to_be_instance_of($class)` (`Scalar::Util::blessed($actual) && UNIVERSAL::isa($actual, $class)`)
- `->to_be_greater_than($n)`, `->to_be_greater_than_or_equal($n)`, `->to_be_less_than($n)`, `->to_be_less_than_or_equal($n)` (exact numeric comparison supporting `Int`/`Math::BigInt` and `NV`, or string `cmp`, refusing NaN and type-incompatible values)
- `->to_be_close_to($expected, $precision = 2)` (`abs($actual - $expected) < 10**(-$precision) / 2`)
- `->to_contain($item)` (substring inclusion on scalar string, element membership on `ARRAY` via `values_equal`, or key membership on `HASH`)
- `->to_have_length($expected_len)` (character/byte length on scalar string, element count on `ARRAY`, key count on `HASH`)
- `->to_throw([$expected])` (invokes `CODE` ref via `Safe::call`, checking thrown `Regexp`, substring, class name, or exact error)

---

## 9. Conformance and Verification

1. **Unit & Contract Suites (`prove -Ilib -v t/`):**
   - Full existing PBT & Fuzz suites (`t/00-load.t` .. `t/15-fuzz-engine.t`) pass without regression.
   - TFV AST parser/encoder conformance and rejection suite (`t/16-tfv-ast.t`).
   - Pure verdict core, IEEE-754 float64 canonicalization, and 15-ID closed vocabulary checks (`t/17-verdict.t`).
   - `Suite` / `Ctx` / `run_main` contracts (`t/18-harness.t`): CLI argument validation, deterministic UTF-8 byte-order sorting and shuffling, sub-seed isolation, `eval {}` / `Safe::call` panic & escape containment, YAML line-safety across `U+0000..U+2FFF`, invalid/duplicate test ID bail-out, invalid failure ID bail-out at serialization boundary, and output write/flush error handling.
   - Full Level 1 `expect()` matcher & `.not` test suite (`t/19-expect.t`).
2. **85-Case Self-Corpus Replay (`perl -Ilib bin/self_corpus_runner.pl` & `t/20-self-corpus.t`):**
   - Replays all 85 records in `code/specs/fixtures/test-bootstrap-v1/cases.tfv` (`deep_equal`, `error_is`, `failure_id_valid`, `splitmix64`, `fnv1a64`, `shuffle`, `sub_seed`, `tfv_reject`).
   - Verified in sabotage mode via `python3 ../../../scripts/warrant_negctl.py -- perl -Ilib bin/self_corpus_runner.pl --sabotage always-pass` (and `python` in `BUILD_windows`).
3. **Quality Gates:**
   - `BUILD` and `BUILD_windows` both declare `# needs-toolchain: python` on line 1.
   - `BUILD_windows` passes `-Ilib` directly to `perl` / `prove` and never uses `set PERL5LIB=...` (`audit_build_windows.py` rule `[B]`).
   - `LineCov.pm` line coverage >95% across all new/modified modules.
4. **Build-Tool Registration:**
   - Registered in `code/programs/go/build-tool/repository_inputs.go` under `isTestBootstrapInput` / `testBootstrapPaths` so edits to `code/specs/fixtures/test-bootstrap-v1/`, `code/scripts/tfv.py`, or `code/scripts/bootstrap_harness_conformance.py` re-trigger `perl/test-bootstrap`.
   - Build-tool tests updated in `code/programs/go/build-tool/repository_inputs_test.go` and `code/programs/go/build-tool/warrant_grammar_inputs_test.go`.
