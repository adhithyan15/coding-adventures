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
| `Machine` | `handle(input, now, &mut Outbox)` |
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

**In doubt.** If the host cannot say whether an effect happened (an unknown
outcome, or it died while performing it), nothing here performs it again. The
machine must report it for a person to resolve; asking for a new effect is that
person's decision, not an automatic one.

A machine that turns a duration into a deadline should use `mono_clock`'s
`Wait::after` rule (one extra tick for a nonzero duration), so the deadline is
never early.

`tests/properties.rs` and `tests/table_totality.rs` check EM-P1 to EM-P6, each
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
