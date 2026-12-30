# mosaic-host-vectors

Shared test vectors for Mosaic hosts
([UI96](../../../specs/UI96-fake-platforms-and-host-ports.md) section 10,
brick 1): the vector format, a bounded parser, the runner, and the shared
core and UI cases.

A vector is data. The same file is meant to be run by the Rust simulator, by a
fake written in each target language, and against real devices, so that a fake
and the thing it imitates answer the same question.

## Where it fits

```text
  vectors/*.json ──parse──▶ Vector ──run(drivers, clock)──▶ Report
                                          ▲
              tests/counter.rs (core driver for the real counter app)
```

The library depends on one in-repo crate, `coding_adventures_bounded_json`.
Its tests also use the conformance app, its runtime and `test-bootstrap`. It opens no
files and reads no clock: the caller passes bytes, drivers and a `Clock`.

## The format

JSON, read by the repository's own bounded parser.

```json
{
  "schema": 1,
  "vector": "counter_increments",
  "profiles": ["all"],
  "fixture": { "app": "mosaic-app-conformance/counter",
               "state": { "platform": "linux", "protocolVersion": 2 } },
  "steps": [ { "event": { "name": "increment", "payload": { "amount": 3 } } } ],
  "expect": {
    "dispatched": [ { "name": "increment", "payload": { "amount": 3 } } ],
    "portCalls": [],
    "props": { "count": 3, "platform": "linux",
               "status": "dispatched", "awaitedEffects": 0 }
  },
  "realizable": true,
  "origin": "profile"
}
```

| field | rules |
|---|---|
| `schema` | `1`; any other number is `UnknownVersion` |
| `vector` | `[a-z][a-z0-9_]*`, at most 64 |
| `profiles` | `["all"]`, or names from UI96 section 6.2 |
| `fixture` | `{app, state}` or `{component, props}` |
| `steps` | each has one key: `event` {name, payload?}, `act` {role, name, action, value?}, `advance` {millis}, `back` {}, `lifecycle` (a transition name). Environment changes and fault-plan entries are not in the format yet |
| `expect.dispatched`, `expect.portCalls` | required, exact and in order |
| `expect.props` | optional, the whole object |
| `expect`, as a whole | needs something positive: `props`, a `present` node, or a dispatched event or port call. `absent` alone is refused |
| `expect.tree` | optional: `{present: {role, name?, value?, states?}}` (an exact node; an omitted field means the node has none) or `{absent: {role, name?}}` |
| `realizable` | boolean |
| `drive` | `input`, `agent` or `both` (default). UI vectors only: a core vector may not narrow it |
| `origin` | `profile` or `escape #<issue>` |

Unknown fields, unknown words and duplicate keys are errors.

## Running vectors

```rust
use mosaic_host_vectors::corpus::COUNTER;
use mosaic_host_vectors::parse::parse;
use mosaic_host_vectors::run::{run, Clock, Drivers, NotLive, RunLimits, Status};
use mosaic_host_vectors::schema::Profile;

struct Stopped;
impl Clock for Stopped {
    fn now_millis(&self) -> u64 { 0 }
}

let vector = parse(COUNTER[0].1.as_bytes()).unwrap();
let report = run(&vector, Profile::NativeLinux, Drivers::default(), &Stopped,
                 RunLimits::default());
assert_eq!(report.status, Status::NotLive(NotLive::NoDriver));
```

Every vector has a **class**, taken from its steps and fixture:

| steps include | class | required modes |
|---|---|---|
| `act` or `back` | UI | input and agent (or what `drive` says); `core` is not run |
| `event` | core | `core` only |
| neither (only `advance`, `lifecycle`, or none) | UI for a component fixture, core for an app | as above |

A vector with both `event` and `act`/`back` is refused (`MixedClasses`).

| mode | applies steps by | actor |
|---|---|---|
| `core` | handing them to the app core | `Core` |
| `input` | simulated pointer and keys | `Person` |
| `agent` | the agent surface | `Agent` |

A vector passes only if every mode it needs ran and agreed. A missing or stub
driver gives `NotLive`, never `Pass`. A `Vector` built in code that mixes the
two kinds of step is `NotLive(MixedClasses)` and no driver is called.

`Report.class` says which kind passed. **A core pass is never input or agent
coverage.** Rank results with `Report::standing()`, which reads
`Report.status` only and keeps "not asked of this profile" (`OffProfile`)
apart from "required but did not run" (`NotLive`). `Summary` counts the two
classes separately.

The three counter vectors are **core** vectors and pass as such
(`tests/counter.rs`). `corpus::BUTTON` contains two UI vectors for the
toolkit Button; `corpus::BUTTON_DISABLED_INVOKE` exposes the disabled invoke
case separately. Primary invokes the named button and expects one `onClick`.
Disabled mount observes the named, disabled button and expects zero dispatch.
Disabled invoke passes the normal invoke step to both drivers, accepts only the
typed `DriveError::RefusedDisabled` from the agent, then compares each driver's
observation and the two modes' results.
`tests/button.rs` checks both driver slots and exercises wrong observations and
injected failures using scripted drivers.

Platform coverage requires an adapter that actually mounts the fixture and
records what happened.

## Weakness matrix (UI96 rule F13)

| CWE | Where | Defence | Test (in `tests/`) | Negative control: remove this and the test fails |
|---|---|---|---|---|
| 451, 1007, 176 deceptive or unseeable names | `act`, `present` and `absent` names | no control, format (Cf) or bidi character (ZWNJ and ZWJ only between two visible characters), no noncharacter, and at least one visible character | `parse.rs`: `an_accessible_name_can_be_seen_and_cannot_reorder_text`, `a_joiner_is_allowed_only_between_two_visible_characters` | any of the three tests in `names.rs` |
| 20, 1284 improper input | every field | schema version, closed vocabularies, spelling rules, unknown and duplicate keys refused | `parse.rs`: `a_typo_in_any_word_or_name_is_refused`, `unknown_missing_duplicate_and_mistyped_fields_are_refused`, `contradictions_are_refused` | the unknown-field check; the duplicate-key check |
| 400, 770 exhaustion | file, strings, lists | 64 KiB, 1024, 64 | `parse.rs`: `each_budget_holds_at_its_boundary`; `budgets.rs` | each budget comparison |
| 400, 770 exhaustion | a driver's report | record, node, value and string budgets | `run.rs`: `an_oversized_observation_is_refused_before_it_is_compared` | `within_budget` |
| 674 recursion | a driver's deeply nested value | refused, then dropped without recursion | `run.rs`: `a_very_deep_value_is_refused_and_dropped_on_a_small_stack` | `dismantle` in `screen` (the test binary overflows its stack) |
| 674 recursion | nested JSON | depth 16 before any recursion of ours | `parse.rs` budgets; `budgets.rs`: `worst_case_inputs_are_refused_on_a_small_stack` (128 KiB) | the depth limit |
| 834 unbounded loop | a driver that stays `Pending` | time budget and poll cap | `run.rs`: `slow_hung_and_frozen_drivers_time_out_on_the_injected_clock` | the timeout; the poll cap (the test then hangs) |
| 190, 197 integers | `advance`, `escape #n`, time | checked conversions, ranges, saturating subtraction | `parse.rs`: `numbers_are_range_checked_and_never_wrap` | |
| 117, 150, 532 echo | errors and reports | errors carry a closed kind and a path of our own words; reports escape the name; `DriveError` carries no text | `parse.rs`: `errors_never_repeat_the_input`; `run.rs`: `reports_are_bounded_and_escaped` | quoting the unknown key in the path |
| 248, 674, 755 hostile panic payload | a caught panic | the payload is leaked, never dropped | `run.rs`: `a_panic_payload_that_panics_on_drop_does_not_escape`, `a_very_deep_panic_payload_does_not_overflow_the_stack` | `mem::forget` (the first test fails, the second aborts) |
| 248, 129 panics | parser and runner | total; driver panics caught | `fuzz.rs`; `run.rs`: `a_panicking_driver_is_a_failure_and_the_other_mode_still_runs` | `catch_unwind` |
| 670, 684 mis-wired driver | dispatched events, driver slots | detects a mis-wired or mislabelled driver; a dishonest driver is out of scope | `run.rs`: `a_wrong_actor_is_caught`, `a_driver_in_the_wrong_slot_is_refused_and_never_started` | either check |
| 359 sensitive data | tree expectations | a `sensitive` node may not carry a value | `parse.rs`: `contradictions_are_refused` | the check |
| 22, 59 paths | not applicable | no file is opened; the corpus is `include_str!`; `fixture.app` is compared, never used as a path | | |
| 74, 79, 94 injection into code | not applicable | nothing is emitted as code or markup | | |
| 250, 269, 732 authority | not applicable | no capabilities declared; drivers and clock are passed in | | |

## Fault plan (rule F14)

| Fault | Outcome |
|---|---|
| truncated file (every prefix), non-UTF-8, BOM, trailing data, oversized | typed `ParseError` |
| hostile text in keys and values | refused, or kept as data; never echoed |
| no driver, stub driver, unsupported fixture, unlisted profile | `NotLive` |
| driver slow (clock moving forwards), or pending for ever | `Fail(TimedOut)` |
| clock stands still or runs backwards | a `Pending` loop still ends at the poll cap; a single late answer is **not** detected, because no time appears to pass |
| clock panics | unwinds out of `run`: the clock is trusted |
| driver panics | `Fail(Panicked)`, the other mode still runs |
| driver panics with a payload that panics on drop or is nested 2,000,000 deep | `Fail(Panicked)` |
| driver refuses or breaks | `Fail(Refused)` or `Fail(Broke)` with the step |
| driver mislabels its mode or an actor, or reports too much | `Fail` |
| the input and agent modes disagree | `Fail(ModesDisagree)` |
| unknown or missing schema version | typed `ParseError` |
| driver reports a value nested 200,000 deep, on time or late | `Fail`, no stack overflow |
| transcript differs (events, port calls, props, tree) | `Fail` naming the first differing index |
| a host that loses events | `Fail` (negative control in `tests/counter.rs`) |
| a Button mount fails, or an activation step is refused | `Fail(Broke)` or `Fail(Refused)` (scripted checks in `tests/button.rs`) |

## Compatibility

`Profile`, `Role`, `State`, `Action`, `Lifecycle`, `Step`, `ErrorKind`,
`FailureKind`, `NotLive` and `DriveError` are `#[non_exhaustive]`: they will
grow, so match them with a `_` arm. `src/growth.rs` checks this.

## Known gaps

- The name rule (`src/names.rs`) and `mosaic-semantics`' rule agree that ZWNJ
  and ZWJ are allowed in names. They converge fully when this crate adopts
  `mosaic-semantics`' `Name` in UI96 brick 7. Until then this rule also refuses
  other format characters and misplaced joiners.
- **CWE-346 and CWE-290 (forged actor) are not defended.** The actor and the
  slot's mode are what the driver says they are, so one input implementation
  can be relabelled as an agent. Brick 8 must read the actor from the host
  under test.
- A clock that stands still or runs backwards hides how long a call took.
- In a `panic = "abort"` build nothing is caught: a panicking driver ends the
  process.
- A caught panic's payload is leaked on purpose (at most one per mode per
  vector).
- A driver call that **blocks** cannot be preempted in-process.
- A driver that reports exactly what was expected without doing anything cannot
  be detected here. Real drivers need their own negative controls.
- A caught driver panic still prints its message through the panic hook.
- No platform Button driver is supplied here. The committed UI vectors have
  scripted runner checks.
- Accessibility and agent parity are **shaped** here (equal input and agent slots,
  semantic targets, closed roles and actions). Actual platform parity still
  needs observations from platform adapters and the agent surface.
- Line coverage is not measured or gated.

## Committed vectors

A committed vector with `drive` other than `both` needs a row, with a reason,
in `corpus::DRIVE_EXCEPTIONS`. The table is empty. `tests/corpus.rs` enforces
this and also refuses stale rows and vector files that are not embedded.

## Tests

```bash
cargo test -p mosaic-host-vectors
```
