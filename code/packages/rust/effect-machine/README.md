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
