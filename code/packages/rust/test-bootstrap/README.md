# test-bootstrap

The bottom rung of the repository's testing ladder: a tiny, dependency-free
test harness for Rust, specified by
[TF01](../../../specs/TF01-bootstrap-harness.md).

## Where it fits

The verified-shipping program ([VER00](../../../specs/VER00-verified-shipping-program.md))
checks every testing tool with the layer below it. Generated tests run on a
harness, the property engine is pinned by its corpus, and so on. This crate is
the layer with nothing below it, so it is kept small enough to verify by
reading, and pinned by data:

```text
  L3  property, fuzz, microbench, proofs ...
  L2  runtime support (shrinking, mutators)
  L1  Warrant: specs compiled into plain tests ─┐
  L0  test-bootstrap  ◄─────────────────────────┘  this crate
        ▲
        └── checked by code/specs/fixtures/test-bootstrap-v1 (85 cases),
            whose answers an independent Python reference re-derives
```

It is the first step of the [VER26](../../../specs/VER26-ct-compare-pilot.md)
`ct-compare` pilot.

## What it does

| Module    | Contents |
|-----------|----------|
| `tfv`     | A strict parser for TFV v1, the line format corpora travel in, and TF01 deep equality |
| `verdict` | The pure core: `deep_equal` and `error_is`, returning `Pass` or `Fail(failure_id, message)` |
| `prng`    | SplitMix64, FNV-1a 64, an unbiased bounded draw, the run shuffle, per-test sub-seeds |
| `run`     | `Suite`, seeded shuffled runs, panic isolation, TAP v14 output, `--seed`, `--sabotage`, optional preterminal finalizer |
| `pbt`     | Level 2 property-based testing engine (VER05): generators, integrated shrinking, closed PBT vocabulary |
| `fuzz`    | Level 2 coverage-guided fuzz engine (VER06): mutators, 65,536-bit bitmap, power schedule, crash deduplication |
| `capture` | Turning a panic in code under test into a bounded, normalised finding (VER06 §10.1) |
| `budget`  | Cooperative step and time budgets and the allocation ceiling (VER06 §10.2, §10.3) |
| `bench`   | Level 5 microbenchmark harness (VER07): warmup/calibration, robust statistics, deterministic cost counters, budgets |

## Guarded fuzzing

`fuzz::fuzz_target` trusts its target: a panic fails the test and a hang hangs
it. `fuzz::fuzz_target_guarded` takes the same corpus and options plus
`fuzz::Budgets`, and hands the target a `StepCounter`:

```rust
let budgets = Budgets {
    max_steps: Some(10_000),          // hang            -> Timeout
    max_alloc_bytes: Some(1 << 20),   // runaway memory  -> Oom
    wall_clock: Some((30_000, &clock)), // campaign limit, caller's Clock
    max_crash_records: NonZeroUsize::new(32), // distinct crashes kept
};
let found = fuzz_target_guarded(&corpus, &opts, &budgets, |input, cov, steps| {
    for byte in input {
        steps.tick(); // once per unit of work
        // ...
    }
    FuzzOutcome::Pass
})?;
assert!(found.is_clean(), "{:?}", found.failure_lines("my-target"));
```

- Panics become `Crash` findings and are minimized. All budgets default to
  off; panic capture is always on in this runner.
- The panic message is only used as a 32-bit hash, after numbers, hex runs,
  quoted text and bracketed lists are collapsed, so one defect usually stays
  one finding. Panic sites with the same message shape share a signature.
  Messages that still vary with the input make many signatures;
  `max_crash_records` bounds them, and the excess is counted in
  `unrecorded_crashes`.
- `GuardedReport::is_clean()` is false if the clock cut the campaign short.
  Use it rather than `found.report.is_clean()`.
- `CrashRecord`'s `Debug` output redacts the input.
- **Your CI log can still leak input.** The standard panic hook prints every
  panic message to stderr, and std's own panics quote input-derived data:
  char-boundary errors quote the string, and index and slice errors quote
  positions and lengths. So a crash found by the fuzzer can publish part of
  the crashing input even though the report does not. The engine does not
  replace the process-global hook; keep such logs private.
- Step and allocation budgets are checked inside `tick`, which unwinds out of
  an over-budget input. A loop that never ticks cannot be stopped. A `tick`
  made while the thread is already unwinding only records the trip.
- An allocation budget counts bytes requested on the calling thread and needs
  `install_counting_allocator!()`; without it the campaign refuses to start.
  It detects an overrun, it does not prevent the allocation.
- The wall clock is checked between executions and is injected through
  `fuzz::Clock`; the library reads no host time for it.
- A panic may leave the target's captured state half-updated, so build state
  afresh per input. Aborts, stack overflows, failed allocations and
  `panic = "abort"` builds cannot be caught.

## Rust source snapshots

`manifest::source_tree_framing` provides the stable `warrant-src-v1` frame
used to bind Rust evidence to the complete `src/**/*.rs` tree. Ordinary
accepted trees retain the same sorted path/content framing. Reads now reject a
symlinked or reparse-point source root, links inside the tree, more than 4,096
Rust files or 8,192 total entries, more than 64 MiB of Rust source in total,
files above the existing 8 MiB limit, or nesting deeper than 32 directories.
These limits are applied while collecting files, before the frame is
allocated, so consumers can hash and inspect one bounded snapshot.

## Evidence manifest paths

`manifest::write` checks every existing parent before creating the missing
directories one at a time, rejects symlinks and Windows reparse points in the
parent chain or final entry, and keeps its same-directory atomic rename.
`manifest::validate_regular_file` applies the same static checks before a
consumer reads a manifest. `manifest::remove_if_present` removes only a
regular final file, never creates parents, and treats a missing parent or file
as success. These checks catch links already present during validation; they
do not claim to prevent another process from swapping a directory between
validation and use.

`manifest::Json::Null` renders the JSON literal `null` using the same sorted,
escaped, two-space deterministic encoding as the other manifest values. Use it
when a declared field is present but its value is unavailable; omit a field
only when the schema says the field is not declared.

## Usage

A test binary is a plain `main` with Cargo's libtest turned off:

```toml
[[test]]
name = "conformance"
path = "tests/conformance.rs"
harness = false
```

```rust
use coding_adventures_test_bootstrap::{run, Suite, Value};

fn main() {
    let mut suite = Suite::new();
    suite.add("math/two-plus-two", |ctx| {
        ctx.deep_equal(&Value::from_u64(2 + 2), &Value::from_u64(4))
    });
    std::process::exit(run::main(&suite));
}
```

`main_recorded_with_preterminal` is an explicit alternative for a harness that
must finish bounded cleanup before its last TAP result. Its callback runs once
before the terminal result; an error leaves the TAP plan incomplete and skips
the evidence `finish` callback. An opt-in protocol bailout also returns an
error instead of a partial successful result. The default `main_recorded` path
has no hook and retains its existing output.

```text
$ cargo test --test conformance -- --seed 7
TAP version 14
# tf-lane: rust
# tf-seed: 7
1..1
ok 1 - math/two-plus-two
```

- Tests run in an order shuffled by `--seed` (default 0). The same seed always
  gives the same order, in every language that implements TF01.
- `ctx.seed()` is the test's own seed, which depends only on the run seed and
  the test's id.
- A panic fails that test and the run continues. Its message is not copied
  into TAP, because it may quote inputs.
- Failure IDs are a closed vocabulary of fifteen values (TF01's six, VER05's
  four, VER06's five). The runner checks
  `verdict::is_registered_failure_id` at serialization, including directly
  constructed `Verdict::Fail` values. An unknown ID emits only
  `Bail out! invalid failure id`, stops remaining tests and exits nonzero;
  neither the invalid ID nor its message is printed. A valid reported prefix
  keeps its counts, and the malformed verdict is not counted as a result.
- Exit status: 0 when every test passed, 1 otherwise, 2 for a bad command line.

## Fuzzing: panics, hangs and memory

`fuzz_target` captures a panic in the target and reports it as a minimised
`Crash` of kind `panic`. The test run no longer stops by itself, so **always
check the report**:

```rust
let report = fuzz_target(&seeds, &FuzzOptions::default(), |input, coverage| {
    parse(input); // may panic
    FuzzOutcome::Pass
});
assert!(report.is_clean(), "{report:?}");
```

`fuzz_target_with` adds limits. Each is opt-in, and the default limits nothing.

```rust
coding_adventures_test_bootstrap::install_counting_allocator!(); // for the ceiling

let started = std::time::Instant::now();
let clock = move || started.elapsed(); // the engine never reads a clock itself

let limits = FuzzLimits::default()
    .max_steps(100_000)                                    // ticks per input
    .deadline(Deadline::new(Duration::from_secs(1), &clock))
    .max_alloc_bytes(16 << 20)                             // bytes requested per input
    .hang_shrink_probes(1_000)
    .private();                                            // do not echo crash inputs

let report = fuzz_target_with(&seeds, &options, &limits, |input, coverage, budget| {
    let mut parser = Parser::new(input);
    while parser.step() {
        budget.tick(); // every input-dependent loop
    }
    FuzzOutcome::Pass
});
```

| Finding | Reported as | Witness |
|---------|-------------|---------|
| panic | `crashes`, `kind == "panic"`; message via `panic_message()` | `minimal_input` |
| step or time budget exceeded | `timeouts` | `timeout_witness` |
| allocation ceiling exceeded | `ooms` | `oom_witness` |

`max_alloc_bytes` without the counting allocator returns no report to trust:
`fuzz_target_with` returns `Err(LimitError::AllocatorNotInstalled)` and runs
nothing.

### What this cannot do

- **A loop that never calls `tick()` and never returns is not detected.** Rust
  cannot stop a thread. The build tool's command timeout is the backstop.
- **The ceiling detects, it does not prevent.** It is read at each `tick()` and
  after the target returns, counts cumulative bytes requested on the executing
  thread, and cannot stop a single impossible request from aborting.
- **`panic = "abort"` builds, a panic during unwinding, stack overflow and
  allocation failure end the process.** Capture needs unwinding.
- **The process panic hook still runs** for every captured panic (CI-S16
  forbids replacing it), so messages reach standard error, and a message may
  quote the input. `private()` minimises nothing and stops at the first panic.
- **Panic signatures come from the message** with numbers and bracketed or
  quoted parts removed, not from the source location. Two sites with the same
  message share a record, so one signature may cover several defects. A
  private campaign's signature is a constant. At most 16 distinct panic records
  are kept; the rest are counted in `dropped_panics`.

## Property budgets

`check_property_with` takes the same `Limits` and honours `PbtOptions`:
`max_retries` redraws a case the generator rejected, `max_shrink_steps` caps
accepted shrink candidates, and a property that exceeds its budget fails with
`property-timeout`. In a verdict message `minimal=` means the shrinker stopped by
itself; `best=` means the budget cut it or it aborted.

```rust
let verdict = check_property_with(
    seed,
    &options,
    Limits::default().max_steps(10_000),
    |rng| Ok(gen_bytes_slice(rng, 0, 64)),
    |bytes, budget| round_trips(bytes, budget),
    |bytes, holds| shrink_bytes(&bytes, |b| holds(&b.to_vec()), 1000),
);
```

`check_property` honours the same two options; it only lacks the step and time
limits.

## Sabotage mode

`--sabotage always-pass` makes `ctx.deep_equal` and `ctx.error_is` always
return `Pass`. The self-corpus contains cases that must *fail*, so a sabotaged
run must print `not ok` lines. The BUILD checks that with `grep`, from outside
the harness. A harness that had lost the ability to report failure would pass
every normal run, but it fails this check.

## Its own tests

Everything here runs on libtest (or a spawned process), never on the harness
being tested, so the harness is not the thing reporting on itself.

- `src/**`: unit tests for the parts the corpus cannot reach.
- `tests/self_corpus.rs`: every record of `cases.tfv` run on this harness.
  The corpus is embedded with `include_str!`, so the crate reads no files and
  `required_capabilities.json` is empty. `pbt_corpus.rs` and `fuzz_corpus.rs`
  do the same for `pbt-v1` and `fuzz-v1`.
- `tests/l0_contracts.rs` (+ `exit_fixture.rs`): "fails when it should". Every
  verdict path yields a registered non-pass verdict; panics of every shape are
  failures; exact TAP bytes; real-process exit statuses 0, 1 and 2;
  `/dev/full` and a closed pipe are not passes; the sabotaged self-corpus fails
  *exactly* the expected-fail cases.
  `src/bin/exit_fixture.rs` and `src/bin/self_corpus.rs` expose the same
  harness-free test programs as Cargo binary targets so integration tests use
  Cargo's `CARGO_BIN_EXE_*` paths instead of assuming test executables share a
  directory.
- `tests/tfv_exhaustive.rs`: 364,413 bounded-exhaustive TFV documents and a
  220,900-pair deep-equality universe, with hand-written oracles and the
  canonical-spelling property. With `TFV_DIFFERENTIAL_OUT=<path>` it also dumps
  every verdict, which `code/scripts/tfv_differential.py` replays through the
  independent Python reference (`code/scripts/tfv.py`).
- `tests/prng_contracts.rs`: published SplitMix64 and FNV-1a vectors, an
  independent `u128` reference, `bounded` against the spec sampler, sub-seed
  independence.
- `tests/fuzz_guard.rs`: panic, step, allocation and wall-clock guards, each
  with a negative control.
- `tests/pbt_properties.rs`, `tests/fuzz_properties.rs`,
  `tests/bench_statistics.rs`: verdict honesty, generator distributions,
  exhaustive shrinking, campaign determinism and dedup, coverage feedback,
  mutator algebra, hand-computed statistics and budgets.
- `code/scripts/bootstrap_harness_conformance.py` re-derives every expected
  answer in standard-library Python and checks that `cases.tfv` is exactly
  what `cases.json` generates.

## Known limits

These are specified behaviour or open items, written down so nobody has to
rediscover them (TF01 §8, VER05 §7, VER06 §9, VER07 §8):

- **No assertion counting.** A test body that returns `Pass` without checking
  anything passes. `Verdict` is `#[must_use]`, which catches the common slip of
  computing a check and discarding it.
- **A test that calls `process::exit(0)` leaves a truncated report with exit
  status 0.** The plan line `1..N` is printed first so a supervisor can compare
  it with the result lines; do not trust the exit status alone for suites whose
  tests you do not control. The L0 runner has no timeouts; the fuzz and
  property budgets above are cooperative.
- **Independent `Bytes` draws almost never collide** (never at fixed length 16).
  An "equal inputs" claim needs a correlated generator; see VER05 §7.2.
- **`AllocCounter` measures the real heap, but only in a binary that installs
  the allocator.** Add `coding_adventures_test_bootstrap::install_counting_allocator!();`
  to the bench or test binary. Without it the counter reports `NotLive` and the
  `max_alloc_bytes` budget is listed as unchecked, never passed. Tallies are
  per thread: allocations on threads the closure spawns are not counted.
- **Standard output is checked, not trusted.** A closed (Linux, macOS) or read-only
  fd 1 makes the runner exit 1 instead of silently printing nothing (Rust std
  hides `EBADF`). Still undetectable: a stdout that discards bytes (`/dev/null`),
  a closed fd 1 on Unix systems other than Linux, Android and macOS, a read-only Windows handle, and an fd 1
  closed after start. Table in TF01 §8.3 item 9; supervisors must still require
  the `1..N` plan and `N` result lines.
- **`FuzzReport::is_clean()`**, not `crashes.is_empty()`, is the "found nothing"
  test: timeouts and out-of-memory outcomes are counted separately.
- **PBT CI redaction** uses a 64-bit FNV digest over a low-entropy string, not
  the SHA-256 of VER05 §5.2, and is brute-forceable for small input domains.

To change the corpus, edit `cases.json`, then regenerate:

```bash
python3 code/scripts/bootstrap_harness_conformance.py --write
```
