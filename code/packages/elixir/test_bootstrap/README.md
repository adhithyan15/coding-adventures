# elixir/test_bootstrap

The Elixir lane of the Level 0 bootstrap harness (TF01n), Level 1 `expect/1` matchers,
the Level 2 property-based testing engine (VER05m), and the coverage-guided fuzz engine
(VER06n). Pure Elixir/OTP, zero dependencies, no NIFs.

- **Level 0 (`test-bootstrap-v1`, 85 cases):** TFV v1 typed AST/parser/encoder,
  canonical IEEE-754 float64 bit equality, `Prng.shuffle_order/2`, closed 15-ID failure
  vocabulary, `Verdict`, TAP v14 `Harness` (`lane = "elixir"`), and standalone CLI
  `bin/self_corpus_runner.exs` verified with `--sabotage always-pass`.
- **Level 1 (`Expect`):** `expect/1` assertions with `negate/1` / `not_/1` built on TF01
  deep equality.
- **Level 2 PBT (`pbt-v1`, 25 cases):** Exact outputs, minimal witnesses, and shrink step
  counts.
- **Level 2 Fuzz (`fuzz-v1`, 25 cases):** Replays `fuzz-v1` and Go's 820 reference
  vectors.

## Where it fits

The same harnesses and engines exist across the repository's host languages; every lane
passes the same shared corpora and follows TF01 §5–6 and VER05 §7.1 honesty rules:
zero cases is never a pass, panics/throws/exits are contained without leaking input
bytes, and CI-redacted verdicts carry no seed, witness, or minimal.

## Level 0 & Level 1 Usage

```elixir
import CodingAdventures.TestBootstrap.Expect
alias CodingAdventures.TestBootstrap.{Harness, Tfv, Verdict}
alias CodingAdventures.TestBootstrap.Harness.{Ctx, Suite}

expect(%{a: 1, b: [1, 2]}) |> to_equal(%{b: [1, 2], a: 1})
expect(-0.0) |> not_() |> to_be(0.0)

suite =
  Suite.new()
  |> Suite.add("math/add", fn ctx ->
    Ctx.deep_equal(ctx, Tfv.to_value(1 + 2), Tfv.to_value(3))
  end)

Harness.run_main(System.argv(), suite)
```

Run the 85-case `test-bootstrap-v1` self-corpus CLI after `mix compile`:

```sh
mix compile --warnings-as-errors
mix run --no-compile bin/self_corpus_runner.exs
mix run --no-compile bin/self_corpus_runner.exs --sabotage always-pass
```

## Usage

```elixir
alias CodingAdventures.TestBootstrap.Pbt.{Gens, Options, Runner}

gen = Gens.list(Gens.integer(0, 100), 0, 20)

verdict =
  Runner.check(42, gen, Options.new(num_tests: 200, ci: :off), fn list ->
    Enum.sum(list) < 300
  end)

verdict.failure_id   #=> "property-counterexample"
verdict.minimal      #=> a 1-minimal falsifying list
verdict.shrink_steps
```

A property **passes only by returning exactly `true`**. `false`, `nil`, `:ok` and
every other term falsify (fail closed). `raise`, `throw` and `exit` are all
`property-panic`; a generator that fails in any way is `property-exhausted`.
`ci: :unset` (the default) is treated as CI and redacts.

## The shrink budget and spawned processes

Every check opens a scope in a tree of budgets (attempts and copied elements),
so a property that calls `Runner.check`, a shrinker that calls `Gen.shrink`, or a
filter predicate that does either cannot multiply work. The ambient scope lives
in the process dictionary and the counters in `:atomics`.

The process dictionary does not inherit: a plain `spawn` inside a property gets a
fresh root. To keep a spawned process inside the budget use `Budget.spawn/1`,
`Budget.spawn_link/1` or `Budget.async/1` (or `Budget.capture/0` and
`Budget.with_handle/2`).

## Conformance

```elixir
raw = File.read!("code/specs/fixtures/pbt-v1/cases.json")
report = CodingAdventures.TestBootstrap.Pbt.Corpus.evaluate(Corpus.parse(raw))
report.problems   #=> []
```

## Fuzzing (VER06n)

```elixir
alias CodingAdventures.TestBootstrap.Fuzz
alias CodingAdventures.TestBootstrap.Fuzz.{Handle, Options, Report}

target = fn data, handle ->
  Handle.edge(handle, Handle.edge_id("entered"))       # explicit coverage
  Handle.tick(handle)                                   # cooperative step budget
  if match?(<<0xDE, 0xAD, _::binary>>, data), do: raise("boom")
  :ok
end

options = Options.new(max_iterations: 2000, seed: 7, ci: :off)
report = Fuzz.run([<<0xDE, 0xAC, 0>>], options, target)

Report.clean?(report)                       #=> false: a crash was found
Fuzz.Signature.tap_failures(report, "my_target", 1)
#=> ["not ok 1 - my_target [fuzz-crash:xxxxxxxx]"]  (8 hex digits, never any input bytes)

verdict = Fuzz.verdict(report, options, Fuzz.executor(target, options), "my_target")
verdict.crashes   #=> [%{signature: ..., status: :reproduced, ...}]
```

Each execution runs in its **own monitored process** with a heap limit
(`mem_budget`), a step budget (`Handle.tick/2`) and a wall-clock kill
(`timeout_ms`). The handle is fresh per execution and retired afterwards, so a
handle that leaked to another process is inert. Budget exhaustion is sticky: a
target that catches the sentinel is still a timeout or an oom. Coverage is what the
target reports with `Handle.edge/2` (the BEAM's `:cover` is not used: it is global,
line-level and shared with `mix test --cover`); without any edge the report says
`black-box-uninstrumented`. A campaign with no executions is never clean; in CI mode
(`ci: :unset` is CI) a verdict carries no seed and no witness bytes.

```elixir
raw = File.read!("code/specs/fixtures/fuzz-v1/cases.json")
Fuzz.Corpus.evaluate(Fuzz.Corpus.parse(raw)).problems   #=> []
```

## Development

```
mix test --cover      # 95% coverage threshold in mix.exs
```
