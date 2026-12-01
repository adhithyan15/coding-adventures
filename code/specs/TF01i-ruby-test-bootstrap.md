# TF01i — Ruby Bootstrap Harness (L0) & Zero-Dependency Test Runner

**Status:** Draft (spec-first delivery under TF00, TF01, and VER00 §7.1).

**Layer:** Repository-wide test framework and zero-dependency Ruby test tooling (`PT-RB-L0`).

**Parents:**
- [TF00 — Portable Test Framework](TF00-portable-test-framework.md)
- [TF01 — The Bootstrap Harness (L0), TFV, and the Run Protocol](TF01-bootstrap-harness.md)
- [TF01a — TypeScript Bootstrap Harness (L0)](TF01a-typescript-test-bootstrap.md)
- [VER05h — Ruby Property-Based Testing Engine](VER05h-ruby-pbt-engine.md)
- [VER06i — Ruby Fuzz Engine](VER06i-ruby-fuzz-engine.md)
- `code/specs/fixtures/test-bootstrap-v1/` (`cases.json`, `cases.tfv`)

---

## 1. Motivation and Backward Compatibility

The Ruby gem `coding_adventures_test_bootstrap` (`code/packages/ruby/test_bootstrap`)
already implements the Level 2 property-based testing engine (`VER05h`), the
coverage-guided fuzz engine (`VER06i`), a SplitMix64/FNV-1a PRNG (`Prng`),
and a strict TFV v1 validator (`Tfv.validate` / `Tfv.valid?`).

This specification adds the **Level 0 bootstrap harness (`TF01`)** and **Level 1
expectation matchers** to `coding_adventures_test_bootstrap` so Ruby packages can
run TF01-conformant suites and Warrant-generated evidence targets with **zero
third-party runtime dependencies** (`minitest`, `rake`, `simplecov`, and
`standard` remain development/test dependencies only).

All existing public modules, classes, constants, and methods under
`CodingAdventures::TestBootstrap` (`Prng`, `Pbt`, `Fuzz`, `CorpusJson`, `Safe`,
and `Tfv.validate` / `Tfv.valid?` / `Tfv::InvalidTfvError` / `Tfv::Reader`)
MUST remain **100% backward compatible**.

---

## 2. Package Architecture

Package root: `code/packages/ruby/test_bootstrap`<br>
Gem name: `coding_adventures_test_bootstrap`<br>
Entry point: `require "coding_adventures_test_bootstrap"`<br>
Namespace: `CodingAdventures::TestBootstrap`

```text
code/packages/ruby/test_bootstrap/
  ├── coding_adventures_test_bootstrap.gemspec   # Zero runtime dependencies
  ├── Gemfile
  ├── Rakefile
  ├── BUILD                                      # standardrb, rake test, self-corpus, warrant_negctl
  ├── BUILD_windows                              # Windows mirror (--except Layout/EndOfLine)
  ├── README.md
  ├── CHANGELOG.d/
  ├── required_capabilities.json                 # capabilities: [] (pure lib/)
  ├── exe/
  │   └── self_corpus_runner                     # Standalone TF01 self-corpus CLI
  ├── lib/
  │   ├── coding_adventures_test_bootstrap.rb    # Dependency-ordered require_relative entry point
  │   └── coding_adventures/test_bootstrap/
  │       ├── prng/splitmix64.rb                 # Existing SplitMix64, fnv1a64, sub_seed + shuffle_order
  │       ├── tfv/
  │       │   ├── value.rb                       # Typed TFV Value AST, Record, deep equality, Float64 bits
  │       │   ├── codec.rb                       # Canonical encoder & Ruby conversion helpers
  │       │   └── validator.rb                   # Strict parser & Tfv.validate / Tfv.valid?
  │       ├── verdict.rb                         # Closed 15-ID failure vocabulary, Verdict core
  │       ├── harness.rb                         # RunOptions, Ctx, Suite, TAP v14, parse_args, run_main
  │       ├── matchers.rb                        # Level 1 expect(...) assertions & verify bridge
  │       └── self_corpus.rb                     # Pure 85-case test-bootstrap-v1 corpus evaluator
  └── test/
      └── ...                                    # Unit tests, 85-case corpus replay, negative controls
```

### Capability Boundary

Every module under `lib/` is **pure computation**: it performs no filesystem,
network, clock, or environment access (`required_capabilities.json` stays
`"capabilities": []`). The `Harness` writes only to the `output` / `err_output`
streams supplied via `RunOptions` (defaulting to `$stdout` and `$stderr`).
Reading `code/specs/fixtures/test-bootstrap-v1/cases.tfv` lives strictly in
`exe/self_corpus_runner` and the test suite.

---

## 3. TFV v1 Typed AST, Strict Parser, Encoder, and IEEE-754 Equality

`CodingAdventures::TestBootstrap::Tfv` extends the existing strict validator into
a full TFV v1 parser, AST, and canonical encoder:

1. **Typed Value AST (`Tfv::Value`):** Immutable value objects representing the
   eight TFV kinds:
   - `:null` (`Tfv.null`)
   - `:bool` (`Tfv.bool(b)`)
   - `:int` (`Tfv.int(n)` — Ruby `Integer`, arbitrary precision, decimal digit
     count excluding `-` sign at most `MAX_INT_DIGITS = 1000`)
   - `:f64` (`Tfv.f64(bits)` — unsigned 64-bit integer `0..2**64 - 1`, or
     `Tfv.f64_from_float(x)` via `[x].pack("G").unpack1("Q>")` so IEEE-754
     big-endian bit patterns are portable across host endianness)
   - `:bytes` (`Tfv.bytes(str)` — `Encoding::BINARY` `String`; never equals text)
   - `:text` (`Tfv.text(str)` — strict valid `Encoding::UTF_8` `String`; never
     equals bytes)
   - `:list` (`Tfv.list(items)` — frozen `Array` of `Tfv::Value`)
   - `:map` (`Tfv.map(pairs)` — frozen `Array` of `[key_value, val_value]`
     pairs; rejects duplicate keys under `Tfv.values_equal?`)
2. **Strict Parser (`Tfv.parse_file(text) -> Array<Tfv::Record>`):**
   - Header must be exactly `"tfv 1"` (no leading BOM, no `\r`).
   - Blank lines and `#` comment lines are skipped; record lines reject `\r`.
   - Record lines tokenize with `line.split(/ /, -1)` (regexp, never `" "`
     which in Ruby performs awk-style whitespace collapsing and would silently
     accept doubled spaces).
   - Enforces `[A-Za-z0-9._/-]+` ASCII record IDs, unique record IDs,
     `[a-z][a-z0-9_]*` field names, unique field names per record, canonical
     non-negative counts `0|[1-9][0-9]*`, `I-?(0|[1-9][0-9]*)` without `-0` or
     leading zeros (max 1000 digits), 16-char lowercase hex `D`, even-length
     lowercase hex `X`/`S` with strict UTF-8 validation on `S`, container
     nesting limit `MAX_DEPTH = 64` (outermost container is depth 1; depth 65 is
     rejected before recursing), duplicate map-key rejection under `values_equal?`
     (so distinct NaN payloads collide as duplicate map keys), and no trailing
     tokens.
   - `Tfv.validate(text)` delegates to `Tfv.parse_file(text)` and returns `nil`,
     preserving `Tfv::InvalidTfvError` and `Tfv.valid?`.
3. **Canonical Encoder (`Tfv.encode`, `Tfv.encode_record`, `Tfv.encode_file`):**
   - Re-encoding any parsed record reproduces the canonical TFV line byte for
     byte (`D` padded to 16 lowercase hex digits, `X`/`S` lowercase hex, `I`
     decimal).
4. **Canonical Deep Equality (`Tfv.values_equal?(a, b)`):**
   - Exact kind match (`I1` never equals `D3ff0000000000000`; `X61` never equals
     `S61`).
   - `:f64`: canonicalizes all NaNs (`exponent == 0x7FF && mantissa != 0`) to
     `0x7FF8_0000_0000_0000`; preserves `-0.0` (`0x8000_0000_0000_0000`) `!=`
     `+0.0` (`0x0000_0000_0000_0000`).
   - `:list`: same length and pairwise `values_equal?`.
   - `:map`: same size and order-independent bijection over `values_equal?` keys
     and values.

---

## 4. Deterministic Ordering & Sub-Seeds (`Prng`)

`CodingAdventures::TestBootstrap::Prng` already provides `SplitMix64`,
`fnv1a64`, and `sub_seed(run_seed, id)`. This spec adds:

- `Prng.shuffle_order(seed, ids)`:
  1. Validates `seed` is an `Integer` (`check_int!`) and `ids` is an `Array` of
     `String`s.
  2. Sorts a copy of `ids` by UTF-8 byte order (`id.encode(Encoding::UTF_8).b`).
  3. Performs a Fisher-Yates shuffle from `len - 1` down to `1`, swapping index
     `i` with `rng.bounded(i + 1)` where `rng = SplitMix64.new(seed)`.

`SplitMix64#bounded` continues to support `1 <= n <= 2**64` for `VER05h`
compatibility while matching TF01 §5.1 identically for all `1 <= n <= 2**32`.

---

## 5. Closed 15-ID Failure Vocabulary & Verdict Core (`Verdict`)

`CodingAdventures::TestBootstrap::Verdict`:

1. **Closed 15-ID Vocabulary:**
   - `L0_FAILURE_IDS` (6): `"not-deep-equal"`, `"no-error"`, `"wrong-error"`,
     `"panic"`, `"corpus-mismatch"`, `"corpus-malformed"`.
   - `REGISTERED_FAILURE_IDS` (15): `L0_FAILURE_IDS` + `Pbt::FailureIds::ALL`
     (`"property-counterexample"`, `"property-exhausted"`, `"property-timeout"`,
     `"property-panic"`) + `Fuzz::FailureIds::ALL` (`"fuzz-crash"`,
     `"fuzz-timeout"`, `"fuzz-oom"`, `"fuzz-leak"`, `"fuzz-panic"`).
   - `Verdict.registered_failure_id?(id)`: returns `true` iff `id.is_a?(String)`
     and `REGISTERED_FAILURE_IDS.include?(id)` (exact byte/string equality; no
     trimming, case folding, or Symbol coercion).
2. **Verdict Outcomes (`Verdict::Outcome`):**
   - `Verdict.pass` (singleton frozen pass verdict) and
     `Verdict.fail(failure_id, message)` (constructs a fail verdict without
     suppressing invalid IDs so the TAP serialization boundary can be tested
     directly per TF01 §5.3).
3. **Pure Verdict Core:**
   - `Verdict.deep_equal(actual, expected)` -> `Pass` or
     `Fail("not-deep-equal", "expected <expected>, got <actual>")`.
   - `Verdict.error_is(raised, expected_id)` -> `Pass`,
     `Fail("no-error", ...)`, or `Fail("wrong-error", ...)`.

---

## 6. Run Protocol & TAP v14 Harness (`Harness`)

`CodingAdventures::TestBootstrap::Harness`:

- `LANE = "ruby"`, `USAGE_EXIT = 2`.
- `RunOptions`: `seed:` (Integer in `0..2**64 - 1`, default `0`), `sabotage:`
  (Boolean, default `false`), `output:` (default `$stdout`), `err_output:`
  (default `$stderr`), `silent:` (Boolean, default `false`).
- `Harness.parse_args(argv)`:
  - `--seed <decimal u64>` (ASCII digits `/\A[0-9]+\z/`, leading zeros allowed,
    fits `0..2**64 - 1`; repeated `--seed` uses last value).
  - `--sabotage always-pass` (any other mode is `UsageError`).
  - `--nocapture` (ignored, per TF01 §5.3).
  - Any unknown flag or missing value raises `UsageError`.
- `Ctx`: exposes `seed` (per-test `Prng.sub_seed(run_seed, test_id)`, unchanged
  by sabotage), `sabotage?`, `deep_equal(actual, expected)`, and
  `error_is(raised, expected_id)`. Under `sabotage`, `Ctx#deep_equal` and
  `Ctx#error_is` return `Verdict.pass`.
- `Suite#run(options)`:
  1. Emits TAP v14 header (`TAP version 14`, `# tf-lane: ruby`,
     `# tf-seed: <seed>`).
  2. Validates every registered ID (`/\A[A-Za-z0-9._\/-]+\z/` and unique); on
     invalid or duplicate ID emits a single `Bail out! ...` line, flushes, and
     returns `Summary(bailed: true, exit_code: 1)` before running any test.
  3. Sorts IDs by UTF-8 byte order, emits and **flushes** `1..N` before running
     the first test (empty suite emits `1..0` and exits `0`).
  4. Shuffles IDs with `Prng.shuffle_order(seed, sorted_ids)` and runs each
     test with `Ctx.new(Prng.sub_seed(seed, id), sabotage)`.
  5. **Exception containment:** Rescues `Exception` (`StandardError`,
     `Minitest::Assertion`, `SystemStackError`, etc.) except non-recoverable
     process signals (`!Safe.recoverable?(e)`: `NoMemoryError`,
     `SignalException`, `SystemExit`, `Timeout::ExitException`) which are
     re-raised. Escaping recoverable exceptions become
     `Verdict.fail("panic", "the test panicked")` without copying raw exception
     messages or inputs into TAP. Returning any non-`Verdict::Outcome` value
     also fails as `"panic"` (never a vacuous pass).
  6. **Serialization-boundary check:** Before emitting `not ok` for any failure,
     checks `Verdict.registered_failure_id?(verdict.failure_id)`. If `false`,
     emits `Bail out! invalid failure id`, flushes, stops immediately without
     printing the offending ID or callback message, preserves prior counts, and
     returns `exit_code: 1`.
  7. Escapes `failure_id` and `message` as YAML double-quoted single-line
     scalars escaping backslash, double-quote, C0 (`\n`, `\r`, `\t`, `\uXXXX`),
     DEL, C1 (`U+0080..U+009F`), `U+2028`, and `U+2029`.
  8. Propagates any `IOError` / `SystemCallError` (`EBADF`, `EPIPE`, `ENOSPC`)
     during stdout write/flush as `exit_code: 1`.
- `Harness.run_main(suite, argv, ...)`: parses args (writing usage errors to
  `err_output` and returning `USAGE_EXIT = 2` with empty stdout), runs `suite`,
  and returns `summary.exit_code`.

---

## 7. Level 1 Matchers (`Matchers`)

`CodingAdventures::TestBootstrap::Matchers` provides `expect(actual)` returning
an `Expectation` with `.not` negation and `ExpectationError < StandardError`:

- `to_be(expected)` (strict object identity `equal?`)
- `to_equal(expected)` (canonical deep equality via `Tfv.values_equal?` when
  convertible, preserving `-0.0 != +0.0`, `NaN == NaN`, `Integer != Float`,
  `BINARY != UTF-8`)
- `to_be_truthy`, `to_be_falsy`, `to_be_nil`, `to_be_nan`
- `to_be_a(klass)`, `to_be_instance_of(klass)`
- `to_be_greater_than(n)`, `to_be_greater_than_or_equal(n)`,
  `to_be_less_than(n)`, `to_be_less_than_or_equal(n)`
- `to_be_close_to(expected, precision = 2)`
- `to_contain(item)`, `to_have_length(len)`, `to_match(pattern)`
- `to_raise(klass = Exception, message: nil)`
- `Matchers.verify { ... }` runs a block and returns `Verdict.pass` or
  `Verdict.fail("not-deep-equal", e.message)` on `ExpectationError`.

---

## 8. Self-Corpus Evaluator & Sabotage Verification (`SelfCorpus` & `exe/self_corpus_runner`)

`SelfCorpus.build_suite(tfv_text)` parses `tfv_text` with `Tfv.parse_file` and
registers every record in a `Harness::Suite`. Each record is evaluated strictly
against its closed field shape (`corpus-malformed` on missing/extra/wrong-typed
fields or unknown `op`, `corpus-mismatch` on wrong result):

- `deep_equal` (29 cases) -> `ctx.deep_equal(actual, expected)`
- `error_is` (3 cases) -> `ctx.error_is(raised, expected)`
- `splitmix64` (3 cases) -> `Prng::SplitMix64.new(seed)`
- `fnv1a64` (3 cases) -> `Prng.fnv1a64(input)`
- `shuffle` (5 cases) -> `Prng.shuffle_order(seed, ids)`
- `sub_seed` (4 cases) -> `Prng.sub_seed(seed, test_id)`
- `tfv_reject` (25 cases) -> `Tfv.parse_file(text)` must raise `Tfv::InvalidTfvError`
- `failure_id_valid` (13 cases) -> `Verdict.registered_failure_id?(input)`

Both `BUILD` and `BUILD_windows`:
1. Lint with `standardrb` (`--except Layout/EndOfLine` on Windows).
2. Run `bundle exec rake test` (SimpleCov enforces `>= 95%` line coverage).
3. Run `ruby -Ilib exe/self_corpus_runner` (85/85 `ok`, exit `0`).
4. Run `warrant_negctl.py -- ruby -Ilib exe/self_corpus_runner --sabotage always-pass`
   (declaring `# needs-toolchain: python`).
