# PRN05 — `print-session`: one engine for every byte-stream printer

| Field | Value |
|---|---|
| Crate | `print-session` (was `printer`) |
| Layer | L4: `StreamDialect` + `ByteLink` = `PrintDevice` |
| Parent | [PRN00](PRN00-composable-print-stack.md). Uses [PRN02](PRN02-printer-model.md), [PRN03](PRN03-printer-dialect.md), DIO00, DIO01 |
| Status | Build, wave F (milestone 1) |
| `no_std` | `no_std + alloc`, `#![forbid(unsafe_code)]` |

## As built (2026-12-23)

Where this differs from the text below, the build does this. Every difference
claims less or sends less, never more.

| Below | Built |
|---|---|
| `Session::new(dialect, link, identity, clock, pacer, config)` | also takes a `ValidatorFactory` (PRN26); `new` is otherwise the same |
| preflight | ends with a **dry run**: the whole job is encoded into a validator and nothing is written; then a second encoder and a fresh validator gate every chunk before it is written |
| `Failed` kinds | adds `JobSource`: the job's page source failed before the first byte |
| `Hold` waits for the operator, `hold` timeout, PS-P9 | **not built**: `Hold` is `InDoubt(HeldByDevice)` at once |
| `InferredFromIdle`, `poll_idle` monitoring, `poll_busy` queries, `idle_interval`, `idle_confirmations` | **not built**: without reported completion the outcome is at best `Sent` |
| `PageFlow::Stream` | treated as `AwaitEachPage` when completion is reported |
| `Ok(0)` pause "if allowed by Wait" | a waiting step always pauses `poll_pause`, so that the poll bound measures time; `Wait` in `step` and `status` is not otherwise used |
| test device: `usb-printer-class` over `usb-host-fake` | does not exist yet: the fakes are a scripted QL over `MemoryLink` that reads bytes with `brother-ql-lang` (`tests/common.rs`) and a toy printer (`tests/toy_printer/`, PRN03) |
| preflight step 4, model | built: a reply saying `ModelMatch::Other` is `WrongModel`, latched for the session; during a job it is `WrongModel` before the first byte and `InDoubt(BadStatus)` after. A write-only link cannot be checked |
| `JobDone` completes the job | counted as one `PageDone`: a job of several pages whose printer reports only `JobDone` ends `InDoubt`, never `Printed` |

### Known coupling to one printer family

Two rules of the generic engine were learned from the QL and apply to every
dialect. Both only make the engine send less and claim less:

- **The busy latch.** A printer heard printing and not heard to stop is not
  written to, not even a status query.
- **`Hold` is terminal.** The QL never sends `Hold` (its errors are `Error`),
  but the engine does not yet wait for one to clear (PS-P9 above).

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
    pub hold: Duration,              // default 300 s: how long a held job is waited for
    pub poll_pause: Duration,        // default 20 ms
    pub idle_interval: Duration,     // default 2 s: status monitor when idle
    pub idle_confirmations: u8,      // default 3 (inferred completion)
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
  +-- status monitor: read unsolicited; poll every idle_interval if poll_idle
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
| between chunks | read whatever is pending (never blocking); insert a query only at a `Command`/`PageEnd` boundary and only if `poll_busy` |
| at `PageEnd`, `page_flow = AwaitEachPage`, completion reported | await `PageDone`, then `ReadyForNext`, before the next page |
| after `Done` | await according to `completion` |

The effective completion is `None` whenever the link is write-only.

| `completion` | Finished when |
|---|---|
| `Reported` | `PageDone` for every page and copy, or `JobDone` → `Printed`. The trailing `ReadyForNext` after the last page is read, and a failure to read it is ignored |
| `InferredFromIdle` | `Idle` seen `idle_confirmations` times in a row, spanning at least `2 x poll_pause x idle_confirmations` → `Sent` |
| `None` | all bytes accepted; one non-blocking read for errors → `Sent` |

### Decisions on verdicts

| Verdict while a job runs | Result |
|---|---|
| `Error`, or a status with error reasons and no `Hold` | `Failed(ReportedByDevice)` with the status |
| `Hold` | signal `Held`; keep the job, stop writing, wait up to `hold`; on recovery signal `Resumed` and continue; on expiry `InDoubt(HeldByDevice)` |
| `Lost` | `InDoubt(TurnedOff)` |
| `Extend` | lengthen the current deadline by `completion`, at most `max_extensions`, never past `limit` |
| `PageDone`, `ReadyForNext`, `JobDone` | progress as above; an unasked-for `PageDone` is `InDoubt(BadStatus)` |
| `Busy`, `Idle`, `Continue` | keep reading |
| unparsable frame while a job runs | `InDoubt(BadStatus)` |
| link error, deadline, `max_polls` | `InDoubt` |
| job source or encoder failure after the first write | `InDoubt(JobSource)` / `InDoubt(Encoder)` |

`Held` is not `Failed`: the printer still holds the data and may print it later,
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

PS-P1..P6 are the phase-0 PR-P1..P6 restated for the generic engine.

| ID | Property | Mutant it kills |
|---|---|---|
| PS-P1 | each job byte appears on the wire at most once per job | retries the write after `Timeout` |
| PS-P2 | a fault before the first job write sends no job byte and returns `StartError` | sends before checking media |
| PS-P3 | `Printed` only if a completion frame was read for every page and copy | treats a successful write as printed |
| PS-P4 | without a device error report, a link failure after the first write is `InDoubt` | maps write timeout to `Failed` |
| PS-P5 | after `InDoubt`, `start` performs no I/O until acknowledged | latch cleared by the next call |
| PS-P6 | every job ends within a bounded number of `step`s with a frozen clock | loop bounded by deadline only |
| PS-P7 | queries are written only at boundaries and phases the `StatusModel` allows | polls a QL while printing |
| PS-P8 | a write-only link never yields `Printed` | ignores link direction |
| PS-P9 | a `Hold` followed by recovery writes the remaining bytes once and completes | restarts the job after `Hold` |

E3 uses generated scripts, random rasters, every `StatusModel` combination and a
reference model. Mutants are alternative loop functions in the test.

### Differential model

`tests/model.rs` runs the session over the toy printer against a reference model
of a few dozen lines, written from the tables above and sharing no code with the
engine: every page behaviour at every page of a job under each completion model,
every query behaviour, and 1,500 random cases. It compares the outcome and the
pages on paper, then checks that a job needing a person sends nothing more and
that a new link prints. Negative controls: models that believe accepted bytes
are proof, that a held job failed, or that a lost completion is success, must
disagree.

### Device-stack simulation

`tests/stack_sim.rs` (no text crates): `Session<Ql800, ..>` over
`usb-printer-class` over `usb-host-fake`'s simulated printer, at least 2,000
seeded cases with random rasters, 1..=3 copies, 1..=3 pages, a fault plan and
one or two jobs.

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

- E4: arbitrary incoming bytes plus fault plans, for each `StatusModel`; 10,000
  iterations, 4 KiB, 1 MiB heap, 1,000,000 steps.
- Hostile: every error bit during preflight, sending and awaiting; status split
  into 1-byte reads; endless empty reads; garbage before a reply; a link that
  accepts and never answers; `chunk_bytes` below `MIN_CHUNK`.
- Proof candidate: the decision function `(state, verdict, event) -> action`
  (finite; Warrant preferred, exhaustive at minimum and labelled).
- Coverage 95%.
