# PRN05 — `print-session`: one engine for every byte-stream printer

| Field | Value |
|---|---|
| Crate | `print-session` (was `printer`) |
| Layer | L4: `StreamDialect` + `ByteLink` = `PrintDevice` |
| Parent | [PRN00](PRN00-composable-print-stack.md). Uses [PRN02](PRN02-printer-model.md), [PRN03](PRN03-printer-dialect.md), DIO00, DIO01 |
| Status | Build, wave F (milestone 1) |
| `no_std` | `no_std + alloc`, `#![forbid(unsafe_code)]` |

## As built (2026-12-26)

Where this differs from the text below, the build does this. Every difference
claims less or sends less, never more.

| Below | Built |
|---|---|
| `Session::new(dialect, link, identity, clock, pacer, config)` | also takes a `ValidatorFactory` (PRN26); `new` is otherwise the same |
| preflight | ends with a **dry run**: the whole job is encoded into a validator and nothing is written; then a second encoder and a fresh validator gate every chunk before it is written |
| `Failed` kinds | adds `JobSource`: the job's page source failed before the first byte |
| test device: `usb-printer-class` over `usb-host-fake` | does not exist yet: the fakes are a scripted QL over `MemoryLink` that reads bytes with `brother-ql-lang` (`tests/common.rs`) and a toy printer (`tests/toy_printer/`, PRN03) |
| preflight step 4, model | built: a reply saying `ModelMatch::Other` is `WrongModel`, latched for the session; during a job it is `WrongModel` before the first byte and `InDoubt(BadStatus)` after. A write-only link cannot be checked |
| `JobDone` completes the job | counted as one `PageDone`: a job of several pages whose printer reports only `JobDone` ends `InDoubt`, never `Printed` |

### Divergence: four features are not built, and fail closed

| Specified below | Built instead | Why it is safe | Property |
|---|---|---|---|
| `Hold` keeps the job and waits up to `hold`; recovery signals `Resumed` (old PS-P9) | `Hold` ends the job `InDoubt(HeldByDevice)` at once, latched; nothing more is written; no `Held`/`Resumed` signal and no `hold` setting | a held job is never resumed or resent by software; a person looks | PS-P9 |
| `InferredFromIdle`: `idle_confirmations` idle replies give `Sent`; `poll_idle` monitoring every `idle_interval` | no monitor, no `idle_interval` or `idle_confirmations`: after the last byte, one look for an error, then `Sent` | the outcome is the same word, claimed on no more evidence; fewer writes | PS-P13 |
| `poll_busy`: a query at a command boundary while printing | no query is ever written while a job runs | a printer is never disturbed | PS-P7 |
| `PageFlow::Stream`: the next page before this one is reported | each page is awaited when completion is reported | less is in flight when something goes wrong | PS-P14 |

A dialect whose printer sends `Hold` for a condition that clears by itself, or
needs a query to make progress, cannot be served until these are built: its
jobs end `InDoubt`.

### What may write, and whose job it is

* **Connect bytes** may reset a printer, so `Connect` is `Busy` while a job
  runs, while latched, after a reply from another model, and while the printer
  may still be printing.
* **The job** is the one preflight passed, known by its `JobTag`. Stepped with
  any other, the session writes nothing and ends `InDoubt(JobSource)`. Two jobs
  under one tag cannot be told apart. A refused `Start` or `Print` leaves a
  running job as it was.
* **Completion** counts only for a page heard to start: "printing" is forgotten
  when a page is done, so a repeated "done" from the last page says nothing of
  this one.
* **"Printing" just before the first byte** refuses the job
  (`NotReady`, nothing sent) and the
  session then only listens.
* **Across restarts** the latch lives in memory only. A caller persists
  `needs_acknowledgement` before it lets the process end, and restores it with
  `Session::new_in_doubt` (which also holds back the connect bytes until a
  person has answered; if the printer may still be printing, `start` listens
  first, then connects, and refuses if it did not hear it stop, so no job byte
  goes ahead of the connect bytes) or `SessionCore::assume_in_doubt` before the first
  command. It should persist the doubt before the first `step` too: a process
  that dies mid-job cannot.

### Lapsed effects (effect-machine, PRN32 section 6)

A lapsed effect is never asked for again.

| What lapsed | While a job runs | Otherwise |
|---|---|---|
| a write or read never performed, or performed with no result in time | `InDoubt`, latched (also before the first byte) | the command fails |
| a step abandoned or cancelled, or a command lost | `InDoubt`, latched | latched |
| a read that came back at its deadline empty or with `Timeout` | not a lapse of anything: "nothing yet" (DIO00) | the same |
| a write that came back late **failed** | taken at its word: one look, then `InDoubt(Write)` | the command fails |
| a write that came back late **successful**, or a read with late bytes | not believed: `InDoubt`, latched | the command fails |

A read is given at least 10 ms, however small `poll_pause` is.

A host should give a link less time than the effect's deadline, or a reply
that arrives at the last moment costs a person's look. A driver that gives up
(its own bound ran out) also ends the job `InDoubt`, latched.

### Loaded media

The request chooses a medium, and the loaded one must be that very piece:
width, supply form, cut length and outline (PS-P16). So a request for a roll is
refused when a die-cut label of the same width is loaded. The gate can only
compare a roll's width, so `loaded_width_mm` is set for a continuous medium
only and it claims no media check otherwise (PS-P17).

### Known coupling to one printer family

Two rules of the generic engine were learned from the QL and apply to every
dialect. Both only make the engine send less and claim less:

- **The busy latch.** A printer heard printing and not heard to stop is not
  written to, not even a status query.
- **`Hold` is terminal.** The QL never sends `Hold` (its errors are `Error`),
  and the engine does not wait for one to clear (the divergence above).

A dialect that needs real-time queries while printing, or resumption after a
hold, needs that work first.

## Purpose

Drives a job through a dialect and a link and says what is known about the
result. It works the same for Brother raster, ESC/POS, ZPL and PCL; what
differs is the dialect's `StatusModel`. It knows nothing about content and
nothing about USB.

It does not decide whether a job is *done*. `Printed` means the device said so.
`Sent` means only that every byte was accepted; the queue keeps such a job
awaiting confirmation (PRN09).

## Dependencies and capabilities

`printer-dialect`, `printer-model`, `print-media`, `device-link`, `mono-clock`.
Dev, for the device simulation: `fault-plan`, `brother-ql-raster`,
`usb-host-core`, `usb-host-fake`, `usb-printer-class`, `test-bootstrap`. No
font, text, layout or paint crate. `required_capabilities.json`:
`"capabilities": []` (link, clock and pacer are injected).

## API

```rust
pub struct SessionConfig {
    pub status: Duration,            // default 5 s: one query and its reply
    pub send: Duration,              // default 30 s: one chunk write
    pub completion: Duration,        // default 60 s: per page or copy awaiting a report
    pub hold: Duration,              // NOT BUILT (no hold wait)
    pub poll_pause: Duration,        // default 20 ms
    pub idle_interval: Duration,     // NOT BUILT (no idle monitoring)
    pub idle_confirmations: u8,      // NOT BUILT (no inferred completion)
    pub max_polls: u32,              // default 10_000 per phase
    pub max_extensions: u8,          // default 5 (cooling)
    pub chunk_bytes: usize,          // default 16 KiB, at least MIN_CHUNK
}

pub struct Session<D: StreamDialect, L: ByteLink, C: MonoClock, P: Pacer> { .. }
impl<..> Session<D, L, C, P> {
    pub fn new(dialect: D, link: L, identity: DeviceIdentity, clock: C, pacer: P,
               config: SessionConfig) -> Result<Self, DeviceError>; // sends connect_bytes
    pub fn last_job(&self) -> Option<&JobDetail>;
    pub fn close(&mut self) -> Result<(), LinkError>;
}
impl<..> PrintDevice for Session<D, L, C, P> { .. }

pub struct JobDetail {
    pub pages_completed: u32, pub bytes_accepted: u64,
    pub last_status: Option<PrinterStatus>, pub doubt: Option<Doubt>,
}
```

`Pacer` and `Wait` are DIO01's. A session owns **one link epoch**: after
`Disconnected` it is dead. Whoever owns the job (the queue) may build a new
session through a `Connector`; a new session never resumes a job.

## State machine

```text
Idle --start--> Preflight --ok--> Ready --first step--> Sending <--> Awaiting --> Finished --> Idle
  ^                 |                                      |            |
  |                 +--> StartError (no job byte sent)     +------------+--> Finished(InDoubt)
  +-- status monitor: read unsolicited; poll every idle_interval if poll_idle   [NOT BUILT]
```

The session is the only reader of its link, so monitoring and job driving are
one machine. It compares consecutive statuses and emits `DeviceSignal`s.

### Preflight (`start`)

| Step | Action | On failure |
|---|---|---|
| 0 | a previous job is in doubt, or `limit` has passed | `PreviousJobInDoubt` / `DeadlinePassed`, no I/O |
| 1 | check ticket against capabilities; `begin_job` (headers from each page's spec) | `Rejected`, no I/O |
| 2 | drain input (bounded: 16 reads, 1 KiB), parsing whole frames into status | `Unreachable` |
| 3 | if the link is bidirectional and `poll_idle`: run one query round: `reset_framing`, then send `status_request` and read until a frame (short reads reassembled; `Ok(0)` pauses and repeats), until it returns `None` (at most 8 queries) | `Unreachable` |
| 4 | error reasons, readiness, loaded media, model | `NotReady` / `WrongMedia` / `WrongModel` |

On a write-only link (or a dialect with no status query) steps 3 and 4 are
skipped; the media is then unchecked and the outcome can be at best `Sent`.
`start` never writes a job byte.

### Sending and awaiting (`step`)

One `step` performs at most one of: read and interpret, write one chunk, or
(if allowed by `Wait`) one poll pause.

| Rule | |
|---|---|
| first write of job bytes | **the point of no return**; `effect_started` from here on |
| each emitted byte | written **once**; a `WriteError` ends the job, whatever its `progress` |
| between chunks | read whatever is pending (never blocking). The `poll_busy` query at a `Command`/`PageEnd` boundary is NOT BUILT: no query is written while a job runs |
| at `PageEnd`, `page_flow = AwaitEachPage`, completion reported | await `PageDone`, then `ReadyForNext`, before the next page |
| after `Done` | await according to `completion` |

The effective completion is `None` whenever the link is write-only.

| `completion` | Finished when |
|---|---|
| `Reported` | `PageDone` for every page and copy, or `JobDone` → `Printed`. The trailing `ReadyForNext` after the last page is read, and a failure to read it is ignored |
| `InferredFromIdle` | NOT BUILT. As built: `Sent` after the last byte and one look for an error |
| `None` | all bytes accepted; one non-blocking read for errors → `Sent` |

### Decisions on verdicts

| Verdict while a job runs | Result |
|---|---|
| `Error`, or a status with error reasons and no `Hold` | `Failed(ReportedByDevice)` with the status |
| `Hold` | NOT BUILT as a wait. As built: `InDoubt(HeldByDevice)` at once, latched |
| `Lost` | `InDoubt(TurnedOff)` |
| `Extend` | lengthen the current deadline by `completion`, at most `max_extensions`, never past `limit` |
| `PageDone`, `ReadyForNext`, `JobDone` | progress as above; an unasked-for `PageDone` is `InDoubt(BadStatus)` |
| `Busy`, `Idle`, `Continue` | keep reading |
| unparsable frame while a job runs | `InDoubt(BadStatus)` |
| link error, deadline, `max_polls` | `InDoubt` |
| job source or encoder failure after the first write | `InDoubt(JobSource)` / `InDoubt(Encoder)` |

NOT BUILT (there is no `Held` signal or wait; a hold is `InDoubt` at once). As specified: `Held` is not `Failed`: the printer still holds the data and may print it later,
so declaring failure would invite a duplicate.

No step writes a chunk twice, resets the device, sends a cancel sequence on its
own or reconnects. `cancel` before the first write is `Cancelled`; afterwards it
is `TooLate` unless the dialect gains a cancel command (none in this effort).
`reconcile` always returns `Unknown`: stream printers keep no job history. The
QL, verified on hardware, has no queue and no job ids.

### The 0-byte read rule

`ByteLink::read` returning `Ok(0)` means "nothing yet", not end of stream; on
the QL it returns immediately. Every loop on it is bounded three ways: a
deadline on the `MonoClock`, `max_polls`, and a `Pacer` pause of `poll_pause`
between empty reads. The poll bound makes the loop terminate even with a frozen
clock.

`Err(LinkError::Timeout)` from a **read** says only that the `Wait` passed to
that call expired with nothing received (DIO00). The engine treats it as it
treats `Ok(0)`: it is not a link failure, and the phase deadline above decides
whether the job is in doubt. A write `Timeout` is a failure.

## The Brother QL instance

With PRN04: query only in idle and preflight; write one page; expect phase
change (printing), completed, phase change (receiving). Before a further page
the receiving phase change must arrive, else `InDoubt`. A cooling printer
refuses OUT data, so a chunk write can time out while cooling; that is
`InDoubt` even though the notification explains it. Extending the write timeout
on a cooling status that arrived before the write is allowed; resending is not.
Unverified on hardware.

## Fake

`MemoryLink` (DIO00) with scripted incoming bytes, `SimClock` as clock and
pacer, and `ToyDialect` (PRN03). `FaultPlan` injects write timeout, partial
write, disconnect at any byte, short and empty reads, slowness.

## Properties

PS-P1..P8 restate the phase-0 PR-P1..P6 for the generic engine. Each has one
`cfg(test)` defect in `src/flaws.rs` that falsifies it
(`src/property_tests.rs`); no feature or dependent build can switch one on
(`tests/no_test_hooks.rs`).

| ID | Property | Defect it rejects |
|---|---|---|
| PS-P1 | nothing is written after a failed write, so no job byte goes twice | carries on after a failed write |
| PS-P2 | a refused start sends no job byte | readiness not checked |
| PS-P3 | accepted bytes alone give `Sent`, never `Printed` | accepted bytes count as printed |
| PS-P4 | a link failure after the first write is `InDoubt` | maps it to a clean failure |
| PS-P5 | after `InDoubt`, nothing is written until a person answers | latch ignored |
| PS-P6 | every job ends with a stopped clock | polls not counted |
| PS-P7 | no query is written while a job runs, whatever `poll_busy` says | queries between chunks |
| PS-P8 | a write-only link never yields `Printed` | link direction ignored |
| PS-P9 | a `Hold` is `InDoubt` at once and nothing more is written | `Hold` ignored |
| PS-P10 | a lapsed job effect is `InDoubt`, latched, and nothing more is asked | lapses ignored; late write or reply believed |
| PS-P11 | a torn or cancelled step latches even with no job; a stale lapse does nothing | torn step forgotten |
| PS-P12 | after an unwound call, the next call reports the job's end | end overwritten by "idle" |
| PS-P13 | `InferredFromIdle` gives at best `Sent` | taken as a report |
| PS-P14 | a streaming model is still awaited page by page | pages not awaited |
| PS-P15 | a result with another effect's id is ignored | any result accepted |
| PS-P16 | the loaded piece must be the one chosen | width alone compared |
| PS-P17 | a cut piece is not shown to the gate as a roll | die-cut told as a roll |
| PS-P18 | a job the gate would refuse sends no byte | no dry run |
| PS-P19 | another model's reply is refused | model not checked |
| PS-P20 | "completed" without "printing" confirms nothing | stale completion counted |
| PS-P21 | a printer heard printing is only listened to | busy latch ignored |
| PS-P22 | a driver that gives up leaves the job `InDoubt`, latched, sent or not | an unsent job given up is called clean |
| PS-P23 | no connect bytes while a job runs, while latched, or while it may be printing | connect while held |
| PS-P24 | a refused start leaves the running job alone | a refused start takes over |
| PS-P25 | a running job reads from no other job | another job accepted |
| PS-P26 | restored doubt keeps a new session from writing | persisted doubt dropped |
| PS-P27 | each page has to be heard to start before its "done" counts | "printing" counts for every page |
| PS-P28 | "printing" before the first byte sends nothing | last-look busy ignored |
| PS-P29 | a page whose end was never marked is not `Printed` | missing pages taken as printed |
| PS-P30 | another model's reply during a job stops it | other model accepted |
| PS-P31 | no job byte goes ahead of the connect bytes of a restored session | connect skipped when printing |

### Sweep

`tests/sweep.rs`: seeded link faults, printer behaviour, stale replies before
and (one, at most) during a job, crashes, and a second session over the saved
latch. Two stale replies that are exactly a page's own "printing" and "done"
are indistinguishable from the real ones, so they are not injected.

### Differential model

`tests/model.rs` runs the session over the toy printer against a reference model
of a few dozen lines, written from the tables above and sharing no code with the
engine: every page behaviour at every page of a job under each completion model,
every query behaviour, and 1,500 random cases. It compares the outcome and the
pages on paper, then checks that a job needing a person sends nothing more and
that a new link prints. Negative controls: models that believe accepted bytes
are proof, that a held job failed, or that a lost completion is success, must
disagree.

### Second implementation

`tests/differential.rs` runs a plain blocking loop (ask, check, write each page,
wait for its reports), sharing only the encoder and reply parser, beside the
session on the same scripted QL and the same printer and link faults. Outcomes
are compared as printed, refused or in doubt. The session may only differ by
being more careful, in a difference the test names. A reference that believed
otherwise must be noticed.

### Device-stack simulation

Not built as specified (no `usb-printer-class` over `usb-host-fake` yet).
`tests/sim.rs` runs `Session<Ql800, ..>` over the scripted QL for 2,000 seeded
cases with random rasters, 1..=3 copies, 1..=3 pages, link and printer faults
and one or two jobs.

| ID | Invariant |
|---|---|
| SIM-1 | no panic |
| SIM-2 | every started job finishes, within a bounded number of steps, with exactly one outcome |
| SIM-3 | one job produces at most `pages x copies` complete prints |
| SIM-4 | after `Failed`, complete prints equal `pages_completed` and are fewer than requested |
| SIM-5 | `start` after `InDoubt` without acknowledgement sends no bytes |
| SIM-6 | on `Printed`, each decoded page equals the input padded to media width and minimum length |
| SIM-7 | with an empty fault plan the outcome is `Printed` |

Mutant check: a loop that retries after a lost completion must violate SIM-3.

## Fuzz, hostile, proofs, coverage

- E4: arbitrary incoming bytes, 10,000 iterations for the QL (with link
  faults) and for each status model (reported, inferred, none, streaming with
  `poll_busy`, no idle query); inputs of 400 bytes, 16 MiB allocated per case.
- Hostile: every error bit during preflight, sending and awaiting; status split
  into 1-byte reads; endless empty reads; garbage before a reply; a link that
  accepts and never answers; `chunk_bytes` below `MIN_CHUNK`.
- Proof candidate: the decision function `(state, verdict, event) -> action`
  (finite; Warrant preferred, exhaustive at minimum and labelled).
- Coverage 95%.
