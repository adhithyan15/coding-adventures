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
| `Outbox` | `effect(e) -> EffectId`, `event(e)`, `wake_at(t)`, `cancel(id) -> bool` |
| `Driver` | how one host performs effects and waits |
| `run_blocking` | runs a machine on the calling thread, with a step budget |
| `Lapsed` | why an effect has no result: `NotStarted`, `InDoubt`, `Abandoned`, `Cancelled`; also `CommandLost` |
| `TableMachine` | a compiled control table and its data as a `Machine`; you write `TableData`, no `handle` |

## What the blocking driver promises

`run_blocking(machine, driver, out, &mut first, max_steps)`. **A step commits
when `handle` returns.** Each property is tested against a deliberate defect.

| Id | Property |
|---|---|
| EM-P1 | effect ids strictly increase; effects leave oldest first |
| EM-P2 | each effect is performed at most once; the driver never retries |
| EM-P3 | a call handles at most `max_steps` inputs |
| EM-P4 | a due timer and a waiting effect take turns, so neither starves |
| EM-P5 | a wake-up stays pending until the clock reaches it, even if a wait returns early |
| EM-P6 | `TableMachine` handles every state, event and guard answer: the listed step, or `rejected` |
| EM-P7 | every id issued by a handled or torn step gets exactly one committed report: its result, `NotStarted`, `InDoubt`, `Abandoned` or `Cancelled` |
| EM-P8 | a step commits when `handle` returns, and the commit is field writes only |
| EM-P9 | only effects queued by committed steps are performed, each at most once |
| EM-P10 | what a torn step queued is `Abandoned`: never performed, and the driver does not ask for it again |
| EM-P11 | `NotStarted`, `Abandoned` and `Cancelled` mean `perform` was not called; once it is, only the result or `InDoubt` follows. Nothing is performed at or after its deadline |
| EM-P12 | after any return or unwind `first` is untouched, accepted or torn, and a handled `first` is never handled again |
| EM-P13 | owed reports and waiting events go before `first` |
| EM-P14 | an event leaves only after the sink returns (at least once, in order); `accepted` is written before delivery |
| EM-P15 | a wake-up is cleared only in the write that hands its timer to a step; a torn timer step owes it again |
| EM-P16 | exactly the effects cancelled by a committed step (or between calls) are `Cancelled`: never performed, never asked for again by the driver |
| EM-P17 | after a torn step no previously queued effect is performed until the machine has reacted: a torn timer step is given a timer again, and a torn command is reported `CommandLost`, both before `first` and any effect; `TableMachine` moves only when every effect function of the row has returned |

**Resending.** Look at `first` after a return or a caught panic:

| `first` | `accepted()` | do |
|---|---|---|
| `Some` | unchanged | nothing happened to it: pass it again |
| `None` | one more | done: never send it again |
| `None` | unchanged | torn: a person decides |

**In doubt.** If the host cannot say whether an effect happened (an unknown
outcome, a late or lost result), nothing here performs it again. The machine
reports it; asking for a new effect is a person's decision. A result that was
being handled when `handle` panicked comes back as `InDoubt`, and so goes to a
person.

**Cancelling.** `out.cancel(id)` takes a queued effect back, for instance the
rest of a job whose first part is in doubt. Inside `handle` it is part of the
step: it applies when `handle` returns, and a torn step cancels nothing. The
machine gets to cancel again before anything queued is performed: a torn report
or result is reported again, a torn timer is given again, and a torn command
(which is not replayed) is reported `Lapsed::CommandLost`. A machine that
cannot tell what the lost command wanted should cancel what it has queued or
ask a person. That works only if the machine meets the redelivered input in
the state it was in before: in a hand-written machine, **change your own state
only after queuing and cancelling**. `TableMachine` does this for the table
state, which moves after the row's effect functions return; data they changed
is not undone. A shell that calls a `TableMachine`'s `handle` itself and catches
a panic must take no effects before handling again: that call first withdraws
what the torn one queued (`Abandoned`), so it is not sent twice. A hand-written
machine driven that way has no such protection. `cancel` returns `false` for an effect that is no longer queued,
and after an unwound `handle` until `out.recover()` (which `run_blocking` also
does on entry) has sorted it out; call that to cancel by hand before running
again.

**Deadlines.** Every effect of a `Machine` implements `Timed`; make the
deadline with `mono_clock`'s `Wait::after`, so it is never early. It is reached
when `now >= deadline`. Every machine says what `Lapsed` means to it:

| What happened | The machine hears |
|---|---|
| the deadline was reached while the effect was queued | `NotStarted` |
| the step that queued it did not return | `Abandoned` |
| a step cancelled it while it was queued | `Cancelled` |
| the step handling a command did not return | `CommandLost` (no effect id) |
| `perform` returned at or after the deadline | `InDoubt` with the late result |
| an unwind lost the result, and the host caught it | `InDoubt` with no result, on the next run with the same `Outbox` |

The blocking driver cannot interrupt a `perform` that never returns, so
`Driver::perform` must honour the deadline itself. A clock that stalls expires
nothing; the step budget ends the run and the work stays in the outbox.
`next_effect` and `take_effects` take effects by hand and give up every promise
above (they give nothing while a step is running or torn). A shell driver that
uses them must supply its own deadlines, its own report of an effect in doubt
and its own handling of a step that unwound.

**Limits.** This is memory, not a journal: a process crash, abort or power cut
loses the outbox. Where that matters, write a durable `Began` before the effect
and `Ended` after it (PRN32 I-1), map a restored "sending" state to in doubt,
never back to queued, and restore ids with `Outbox::starting_after`. Owed
reports are held as id ranges, so a step torn over and over costs no memory,
but `owed_reports()` grows by what each torn step queued until the machine can
handle them.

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
