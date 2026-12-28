# mosaic-kit-fake

The recording kit, and the input and agent drivers for the shared host vectors
([UI96](../../../specs/UI96-fake-platforms-and-host-ports.md) sections 6.1 and
10, bricks 7 and 8). **Test support only**: depend on it from `dev-dependencies`. The one exception
is `mosaic-kit-dump`, a developer tool that ships in no app.

## Where it fits

```text
 vectors/*.json ──► mosaic-host-vectors::run ──► InputDriver ── presses, Tabs ──┐
                                             └─► AgentDriver ──► AgentSurface ──┤
                                                                 (mosaic-agent) │
 Kit::button ──► RecordedNode ──► Mounted ◄─────────────────────────────────────┘
                                    │ builds
                             mosaic-semantics ──read──► mosaic-a11y-check
```

**Why this is its own crate.** A shipped app links `mosaic-kit`. Keeping the
recorder and the vector driver here keeps the vector parser and every test
affordance out of an app (VER00 section 6.4). It declares no capabilities: the
clocks, the dispatch sink and the audit sink are
passed in.

## Use

```rust
use mosaic_kit::{authored_name, Actor, Button, DispatchSink, EventName, Kit, NoAgent, SinkRefused};
use mosaic_kit_fake::{ClockFault, Mounted, Press, RecordClock, RecordingKit};
use mosaic_semantics::Limits;

struct Zero;
impl RecordClock for Zero {
    fn now_millis(&mut self) -> Result<u64, ClockFault> { Ok(0) }
}
struct Ignore;
impl DispatchSink<NoAgent> for Ignore {
    fn dispatch(&mut self, _: &EventName, _: &Actor<NoAgent>) -> Result<(), SinkRefused> { Ok(()) }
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
| `Enter`, `Space` | press the focused button; once an agent has placed focus, every activation is `PersonAtAgentFocus` |
| `focus_by_person(id)` | click-to-focus or a screen reader cursor: moves focus, activates nothing, and is the only thing that clears the agent mark |
| A refused dispatch | recorded, returned, never retried |
| A failed clock, or a full log (`MAX_RECORDS`) | nothing happens |

## Text and headings

`text` and `heading` are recorded, mounted and read like buttons. `drawn_text(id)` says what an element draws (kept
apart from the name in the tree, so a test can compare them) and
`set_content(id, content)` renders new bound text; the element is replaced, so
it returns a new id. Neither is a tab stop, and a press is `NotPressable`.

## Containers

`column`, `row` and `group` are recorded and mounted with their children in the
order given. A column, a row and an unnamed group are unnamed `group` nodes.
`items()` lists the top-level nodes; `tree().children(id)` lists what is inside
one. `buttons()` is in reading order. A container cannot be pressed, focused or
disabled; hiding or removing one takes its contents with it.

## Vectors

Both drivers run `HostButton`, `Text` (`{content}`), `Heading`
(`{content, level}`), `Column` and `Row` (`{children}`) and `Group`
(`{name?, children}`, each child `{component, props}`) fixtures. A vector string is at most 1,024 bytes, so longer
content is tested directly, not by vector. Text and headings offer nothing: the
input driver refuses a press or a focus on one, and the agent surface answers
`out-of-grant`.

| | `InputDriver` | `AgentDriver` |
|---|---|---|
| applies `act` by | pointer press, or Tab | `AgentSurface::act` under the vector's `grant` |
| finds the element | role and name on the screen | the same: **the harness** resolves it in the host's own tree; the grant is never widened to make a name readable |
| a disabled button | ignored, `refused-disabled` | refused, `refused-disabled` |
| a removed one | `stale` | `stale` |
| observes | the recorder's log, tree and transcript | the same, plus its own snapshot |

The actor in an observation is read from the recorder's log, which wrote down
the actor the sink was told. A driver that pressed like a person and called
itself an agent gets `WrongActor`. All three `HostButton` vectors pass with
both drivers live.

A `Mounted<C, S>` is an `AgentHost` when `S: DispatchSink<AgentStamp>`. A
person's press on such a screen is `press::<AgentStamp>` and still stamps
`Person`.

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
| 290, 346 an input run passed off as an agent | driver slots; dispatch actor | `the_input_driver_in_the_agent_slot_is_refused`, `a_persons_press_cannot_pass_as_an_agents` | report `agent` as the mode; hard-code the actor |
| 441 an agent aiming a person's key | focus placed by the agent | `agent_host.rs`: `a_key_on_agent_placed_focus_says_so...`, `a_focus_only_safe_grant_cannot_redirect...` | do not mark; do not clear the mark; drop the surface's focus check |
| 345 a pass without asking the surface | recorded outcomes | `vectors.rs`: `a_driver_that_never_acts_passes_no_agent_vector` | report no recorded outcomes |
| 862 a vector's refusal not really given | agent driver | `each_refusal_vector_fails_without_its_cause` | the test is the control |
| 672 a reference kept too long | held references | `agent_host.rs`: `a_held_reference_lasts_one_vector` | keep `held` across `start` |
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
| the sink refuses | `KitError::Sink` (agent: `ActFault::Host`), logged `DispatchFailed`; the vector fails at that step |
| the audit sink fails | the agent's vector fails; nothing is dispatched |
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
  not inherited, and no container has a `disabled` prop.
- `InputDriver` builds every tree with tree tag 1, so ids from two of its
  vectors are not told apart by their tag. Do not mix them. `AgentDriver`
  numbers its trees and grants.

## Not here yet

Primitives other than `HostButton`, `Text`, `Heading`, `Column`, `Row` and
`Group`, input and live-region primitives,
`labelled-by` through the kit, `back`, lifecycle and clock steps, per-profile
behaviour, and IME or pointer geometry.

## Development

```sh
cargo test -p mosaic-kit-fake --locked
cargo clippy -p mosaic-kit-fake --locked --all-targets -- -D warnings
```
