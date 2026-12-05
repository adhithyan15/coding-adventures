# coding_adventures_test_bootstrap (Ruby)

The Ruby lane of the verification harness stack:
- **Level 0 bootstrap harness (`TF01`)** ([TF01i](../../../specs/TF01i-ruby-test-bootstrap.md), parent [TF01](../../../specs/TF01-bootstrap-harness.md))
- **Level 1 expectation matchers** (`expect(...).to_equal(...)`, `.not`, `Matchers.verify`)
- **Level 2 property-based testing engine** ([VER05h](../../../specs/VER05h-ruby-pbt-engine.md), parent [VER05](../../../specs/VER05-property-engine.md))
- **Coverage-guided fuzz engine** ([VER06i](../../../specs/VER06i-ruby-fuzz-engine.md), parent [VER06](../../../specs/VER06-coverage-guided-fuzz-engine.md))

Zero third-party runtime dependencies; pure computation under `lib/` (`required_capabilities.json` declares `[]`).

## Where it fits

```text
TFV v1 (cases.tfv) -> Tfv.parse_file -> Verdict (deep_equal / error_is, 15 closed IDs)
                                            |
Warrant claims -> Harness::Suite (SplitMix64 shuffle, sub-seeds, TAP v14)
                       |
Level 1: Matchers::expect(...) -> Matchers.verify -> Verdict
Level 2: Pbt::Runner.check     -> generators + integrated shrinker -> Verdict
Fuzzer:  Fuzz.run              -> Coverage branch edges + mutators -> Report
```

## Level 0 Bootstrap Harness & TFV v1

```ruby
require "coding_adventures_test_bootstrap"
include CodingAdventures::TestBootstrap

suite = Harness::Suite.new
suite.add("math/addition") do |ctx|
  ctx.deep_equal(Tfv.int(2 + 2), Tfv.int(4))
end
suite.add("float/negative-zero") do |ctx|
  # -0.0 and +0.0 have distinct IEEE-754 bit patterns, so this fails with "not-deep-equal".
  ctx.deep_equal(Tfv.f64_from_float(-0.0), Tfv.f64_from_float(0.0))
end

exit_code = Harness.run_main(suite, ARGV) # emits TAP v14 with upfront 1..N plan
```

Standalone 85-case `test-bootstrap-v1` self-corpus CLI:

```sh
ruby -Ilib exe/self_corpus_runner --seed 0
ruby -Ilib exe/self_corpus_runner --sabotage always-pass
```

## Level 1 Matchers

```ruby
include CodingAdventures::TestBootstrap::Matchers

expect([1, -0.0, Float::NAN]).to_equal([1, -0.0, -Float::NAN])
expect(-0.0).not.to_equal(0.0)
expect(-> { raise ArgumentError, "bad" }).to_raise(ArgumentError, message: /bad/)
```

## Level 2 Property-Based Testing (VER05h)

```ruby
require "coding_adventures_test_bootstrap"
include CodingAdventures::TestBootstrap

gen = Pbt::Gens.list(Pbt::Gens.u8, 0, 20)
opts = Pbt::Options.new(num_tests: 200, ci: :off) # :unset (default) redacts, like CI
verdict = Pbt::Runner.check(42, gen, opts) { |xs| xs.sum <= 100 }

verdict.passed       # => false
verdict.failure_id   # => "property-counterexample"
verdict.minimal      # => a small list whose sum exceeds 100
verdict.shrink_steps
```

A property **holds iff its block returns a truthy value**; `false` and `nil`
falsify, a raise is `property-panic`. Zero evaluated cases is never a pass, the
reported witness is re-verified, and with `ci: :on` or `:unset` the verdict
carries no seed, witness or minimal (only an iteration, step count and digest).

Shrinking directly:

```ruby
Pbt::Shrink.shrink_int(54_321, 0, 0, 100_000) { |x| x <= 100 } # => [101, 15]
```

## Shrink budget

Every public entry point that runs user code opens a child of an ambient
budget tree; one `Mutex` at the outermost root guards all counters and each
charge is all-or-nothing, so a property that calls `Runner.check`, a custom
shrinker that calls `Gen#shrink`, or threads started inside a scope can never
exceed the root's cap. The ambient scope lives in Fiber storage: threads
created inside a scope share it; a thread that already existed does not.
See VER05h section 3.1.

## Fuzz engine (VER06i)

A deterministic, coverage-guided, budgeted byte-level fuzzer, in
`CodingAdventures::TestBootstrap::Fuzz` (spec
[VER06i](../../../specs/VER06i-ruby-fuzz-engine.md), parent
[VER06](../../../specs/VER06-coverage-guided-fuzz-engine.md)). It conforms to the
shared `fuzz-v1` corpus and to the 820 reference vectors of the Go lane.

```ruby
include CodingAdventures::TestBootstrap

# Real in-process coverage: the stdlib Coverage module, branch edges.  The files
# are `load`ed AFTER Coverage starts (Coverage only instruments later-compiled files).
source = Fuzz::CoverageSource.branches(load: [File.expand_path("parser.rb", __dir__)])
opts = Fuzz::Options.new(max_iterations: 5000, seed: 42, step_budget: 100_000)

report = Fuzz.run(["seed".b], opts, coverage: source) do |data, handle|
  Parser.parse(data)      # any exception escaping the block is a crash
  handle.tick             # optional: deterministic step budget (a timeout)
  handle.reserve(n)       # optional: deterministic memory budget (an OOM)
  handle.edge(7)          # optional: caller-reported edges (always available)
end

report.coverage_tier      # "ruby-coverage-branches" | "caller-reported" | "black-box-uninstrumented"
report.clean?             # true only if iterations ran and nothing failed
Fuzz::Signature.tap_failures(report, "parser")  # => ["not ok 1 - parser [fuzz-crash:3a8f19b2]"]
```

**Coverage and SimpleCov.** `Coverage` is process-global, so the source never touches
a run it did not start: under SimpleCov (or any other tool that started it) it falls
back to caller-reported edges (`source.mode == :fallback_active_coverage`). This gem's
own tests therefore test the source against a fake backend in-process and the real
module in subprocesses.

**Private by construction.** Reports, crash records, outcomes and handles never show
input bytes, seeds or exception messages in `inspect`/`to_s`; the only public failure
line is `not ok N - target [fuzz-*:hex8]` from a closed id set.

**Budgets.** `tick` and `reserve` exhaustion is sticky and is judged after the target
returns or raises, so a target that rescues `Exception` still times out. Each execution
gets a fresh handle, retired when it returns. A loop that never ticks cannot be stopped:
CI needs an external wall-clock limit.

## Conformance

`SelfCorpus.build_suite(tfv_text)` evaluates the 85-case `test-bootstrap-v1`
corpus through `Harness::Suite` and `Ctx`. `Pbt::Corpus.parse` / `Pbt::Corpus.evaluate`
evaluate `pbt-v1` (25 cases). `Fuzz::Corpus.parse` / `Fuzz::Corpus.evaluate`
evaluate `fuzz-v1` (25 cases).

## Tests

```sh
bundle install && bundle exec rake test   # simplecov enforces 95% line coverage
ruby -Ilib exe/self_corpus_runner
python3 ../../../scripts/warrant_negctl.py -- ruby -Ilib exe/self_corpus_runner --sabotage always-pass
```
