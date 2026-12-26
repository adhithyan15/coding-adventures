# effect-machine

Sans-IO state machines (spec PRN32 section 6): a machine takes an input and the
current instant, and answers with effects, events and an optional wake-up time.
It never blocks, reads a clock or calls a port, so one implementation runs on a
thread, in a browser tab and on bare metal.

## Where it sits

Layer L0 of the print stack. `host-ports` (L1) defines the effects for the six
host ports and the driver that performs them; `print-session`, the job engine
and the client core are built as machines on top.

| Item | What it is |
|---|---|
| `Machine` | `handle(input, now, &mut Outbox)` and `lapsed(..)`; its effects are `Timed` |
| `Outbox` | `effect(e) -> EffectId`, `event(e)`, `wake_at(t)` |
| `Driver` | how one host performs effects and waits |
| `run_blocking` | runs a machine on the calling thread, with a step budget |
| `TableMachine` | a compiled control table and its data as a `Machine`; you write `TableData`, no `handle` |

## What the blocking driver promises

| Id | Property |
|---|---|
| EM-P1 | effect ids strictly increase; effects leave oldest first |
| EM-P2 | each effect is performed at most once, whatever fails: the driver never retries |
| EM-P3 | a call handles at most `max_steps` inputs and never performs an effect whose result it could not hand over |
| EM-P4 | a due timer and a waiting effect take turns, so neither starves |
| EM-P5 | a wake-up stays pending until the clock reaches it, even if the host's wait returns early |
| EM-P6 | `TableMachine` handles every state, event and guard answer: the listed step, or `rejected` |
| EM-P7 | no effect is performed at or after its deadline, and each ends in one report |

**In doubt.** If the host cannot say whether an effect happened (an unknown
outcome, or it died while performing it), nothing here performs it again. The
machine must report it for a person to resolve; asking for a new effect is that
person's decision, not an automatic one.

**Deadlines.** Every effect of a `Machine` implements `Timed`; make the
deadline with `mono_clock`'s `Wait::after` (one extra tick for a nonzero
duration), so it is never early. It is reached when `now >= deadline`, on the
driver's clock. Every machine must say what `Lapsed` means to it:

| What happened | The machine hears |
|---|---|
| the deadline was reached while the effect was queued | `NotStarted`: it was not performed |
| `perform` returned at or after the deadline | `InDoubt` with the late result |
| something unwound after `perform` began and the host caught it | `InDoubt` with no result, on the next run with the same `Outbox` |

The blocking driver cannot interrupt a `perform` that never returns, so
`Driver::perform` must honour the deadline itself. A clock that stalls expires
nothing; the step budget ends the run and the queued effects stay in the
outbox. **This is memory, not a journal.** The last row, and every "stays owed" below,
holds only for a caught panic with the same `Outbox`. A process crash, abort or
power cut loses it all. Where that matters, write a durable `Began` before the
effect and `Ended` after it (PRN32 I-1), map a restored "sending" state to in
doubt, never back to queued, and restore ids with `Outbox::starting_after`.

A `handle` that panicked may be asked again with partly updated state; what it
had queued is discarded unperformed (`Outbox::dropped_effects`), so a redelivered
report cannot do the work twice. Waiting events are delivered before the next
input is handled, so a sink that always fails leaves them visible in
`Outbox::pending_events` without growing.

After a caught panic nothing owed is dropped: a result or lapse the machine had
not finished handling is reported again, undelivered events are delivered again
(at least once), and a wake-up stays pending.

A host that takes effects itself (`next_effect`) must call
`take_expired` and watch the ones in flight; nothing does that for it.

`tests/properties.rs` and `tests/table_totality.rs` check EM-P1 to EM-P7, each
against a broken mutant; `tests/faults.rs` injects each fault and recovers.

`mosaic-app-runtime` was considered as a base and not used: it is a UI
view-model protocol (props, render revisions, colour scheme), needs `std` and
`serde_json`, and has no time input.

## Usage

```rust
use effect_machine::Outbox;
use mono_clock::Ticks;

let mut out: Outbox<&str, &str> = Outbox::new();
let first = out.effect("read the status");
let second = out.effect("write the job");
out.wake_at(Ticks(5_000));
assert!(first < second);
assert_eq!(out.take_effects().len(), 2);
assert_eq!(out.wake(), Some(Ticks(5_000)));
```
