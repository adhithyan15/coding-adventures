# mosaic-kit-fake

The recording kit, and the input driver for the shared host vectors
([UI96](../../../specs/UI96-fake-platforms-and-host-ports.md) sections 6.1 and
10, brick 7). **Test support only**: depend on it from `dev-dependencies`.

## Where it fits

```text
 vectors/*.json ──► mosaic-host-vectors::run ──► InputDriver
                                                     │ presses, Tabs
 Kit::button ──► RecordedNode ──► Mounted ───────────┘
                                    │ builds
                             mosaic-semantics ──read──► mosaic-a11y-check
```

**Why this is its own crate.** A shipped app links `mosaic-kit`. Keeping the
recorder and the vector driver here keeps the vector parser and every test
affordance out of an app (VER00 section 6.4). It declares no capabilities: the
clock and the dispatch sink are passed in.

## Use

```rust
use mosaic_kit::{authored_name, Button, DispatchSink, EventName, Kit, SinkRefused};
use mosaic_kit_fake::{ClockFault, Mounted, Press, RecordClock, RecordingKit};
use mosaic_semantics::Limits;

struct Zero;
impl RecordClock for Zero {
    fn now_millis(&mut self) -> Result<u64, ClockFault> { Ok(0) }
}
struct Ignore;
impl DispatchSink for Ignore {
    fn dispatch(&mut self, _: &EventName) -> Result<(), SinkRefused> { Ok(()) }
}

let save = RecordingKit.button(Button {
    name: authored_name!("Save"),
    disabled: false,
    on_click: EventName::new("onSave")?,
});
let mut ui = Mounted::new(1, Limits::default(), [save], Zero, Ignore)?;
let button = ui.buttons()[0];
assert_eq!(ui.press(button)?, Press::Dispatched);
# Ok::<(), Box<dyn std::error::Error>>(())
```

| Behaviour | Rule |
|---|---|
| A press on a disabled or hidden button | dispatches nothing, recorded as ignored |
| A pointer press | does not move keyboard focus |
| `Tab` | reading order, skipping disabled and hidden elements (UI81) |
| `Enter`, `Space` | press the focused button |
| A refused dispatch | recorded, returned, never retried |
| A failed clock, or a full log (`MAX_RECORDS`) | nothing happens |

## Vectors

`InputDriver` runs `HostButton` vectors in `input` mode. **There is no agent
driver.** The agent surface is brick 8, so the agent mode of every vector here
is `NotLive(NoDriver)` and none passes overall. The driver says `input` and is
refused in the agent slot.

## HostButton activation proof

For one pointer press on a named button in a group, the kit attempts exactly
one dispatch of the configured event when the button is enabled, the button
and group are visible, and the clock succeeds. In every other case it makes
zero attempts. A sink refusal is returned after one attempt.

`tests/hostbutton_sat.rs` runs the recording kit for all 32 combinations of
those conditions and sink refusal. It encodes the observed dispatch counts and
the independently stated contract as a SAT mismatch query, checks the UNSAT
certificate with `drat-check`, and replays counterexamples for five weakened
contracts. This is evidence for pointer activation in the recorder. Platform
rendering, keyboard input and agent activation have separate conformance work.

## Weakness matrix (UI96 F13)

Each negative control was run: the check was removed and the named test failed.

| CWE | Where it could bite | Test (in `tests/`) | Negative control |
|---|---|---|---|
| 862 operating what must not be operated | disabled or hidden press | `tier_a2.rs`: `mount_press_one_dispatch...`, `hidden_buttons_and_hidden_parents...` | dispatch on disabled, or ignore hidden parents |
| 862 a control left working inside a disabled one | `set_disabled` on a group | `only_a_button_can_be_disabled` | accept any node |
| 345 heard as a button, is not one | a transcript without the node | `each_expectation_can_fail` | report the role as `text` (the mutant is in the test) |
| 672 stale or foreign id | `press`, `remove`, `set_disabled` | `removed_foreign_and_unpressable_ids_are_typed_errors` | none of its own: the tree refuses (its matrix) |
| 20, 1284 bad fixture props | `InputDriver::start` | `vectors.rs`: `a_misspelt_or_hostile_fixture_is_never_mounted` | ignore unknown keys |
| 441 a confused target | `act` | `steps_the_recorder_cannot_do...`, `two_buttons_of_one_name...` (driver unit test) | take the first match |
| 290, 346 an input run passed off as an agent | driver slots | `the_input_driver_in_the_agent_slot_is_refused` | report `agent` as the mode |
| 754 ignored failure | sink, clock | `faults.rs`: `a_refused_dispatch...`, `a_failed_clock...`; `vectors.rs` | record a refused dispatch as sent |
| 770, 400 exhaustion | the log, the node list | `a_full_log_refuses...`, `a_screen_past_the_node_limit_is_refused` | remove the log cap |
| 190 time arithmetic | records | `a_clock_that_runs_backwards...` (times are stored, never subtracted) | |
| 532 text in logs and errors | `Debug`, `KitError` | `errors_and_debug_output_carry_no_text` | none of its own: names redact themselves, and records hold event names only |
| 248, 129 panics | all of it | `properties.rs`: random operations, hostile fixtures | none of its own |

Not applicable: 22 and 59 (no paths); 74, 79 and 94 (nothing is emitted as
code); 250, 269 and 732 (no capabilities); 362 (every change takes
`&mut self`); 674 (walks are loops bounded by the tree's depth limit).

## Fault plan (UI96 F14)

| Fault | Outcome |
|---|---|
| the sink refuses | `KitError::Sink`, logged `DispatchFailed`; the vector fails at that step |
| the clock fails | `KitError::Clock`, nothing dispatched or logged |
| the clock runs backwards or jumps | stored as read |
| the log fills | `KitError::LogFull` before anything happens |
| the node limit is reached, or the node source never ends | `TooManyNodes` |
| a hostile, empty or misspelt fixture | the driver fails to start; nothing of the last vector remains |
| a button is removed, hidden or disabled while focused | focus is dropped |

A sink that **panics** or blocks is not caught by the recorder; the vector
runner catches panics.

## Limits

- `set_disabled` takes buttons only (`NotPressable` otherwise). `disabled` is
  not inherited yet; containers must pass it down when they become primitives.
- `InputDriver` builds every tree with tree tag 1, so ids from two of its
  vectors are not told apart by their tag. Do not mix them.

## Not here yet

The agent surface and driver (brick 8), primitives other than `HostButton`,
`labelled-by` through the kit, `back`, lifecycle and clock steps, per-profile
behaviour, and IME or pointer geometry.

## Development

```sh
cargo test -p mosaic-kit-fake --locked
cargo clippy -p mosaic-kit-fake --locked --all-targets -- -D warnings
```
