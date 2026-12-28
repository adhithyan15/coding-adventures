# PRN09 — `print-queue`: durable jobs, one per device at a time, confirmed

| Field | Value |
|---|---|
| Crate | `print-queue` |
| Layer | L9, over DQ02 `durable-queue` and DQ03 ordering, under [PRN11](PRN11-print-pool.md) |
| Parent | [PRN00](PRN00-composable-print-stack.md). Uses [PRN02](PRN02-printer-model.md), DQ00, DQ02, DQ03, DQ04 (through a sink), IDM00, DIO01 |
| Status | Build, wave H (milestone 2, including priority: an urgent job submitted after a normal one prints first, and `reprioritize` works) |
| `no_std` | `no_std + alloc`, `#![forbid(unsafe_code)]` |

## Purpose

Makes a cheap, unreliable printer into something that can be relied on: a job
survives a crash, a retried submission prints once, ambiguity is surfaced and
never guessed, and **every job ends only when it is confirmed printed or not
printed**, or when its submitter opted in to accept `Sent` and that is recorded
as an assumption. It is a thin layer: storage, ordering and idempotency belong to the
primitives below. It knows no content and no application stage.

## Dependencies and capabilities

`durable-queue`, `schedule-policy` (DQ03), `idempotency-store` (for `Key`,
`Fingerprint`, `Outcome`), `record-log` (the `LogMedium` trait), `printer-model`,
`mono-clock`, `event-hub`, `coding_adventures_sha256`. Dev: `fault-plan`, `test-bootstrap`.
`required_capabilities.json`: `"capabilities": []`; the medium, clocks, device,
materialiser, sink, DQ02's `LanePolicies` and the event hub are all parameters.

## Submission

```rust
pub enum Target { Device(DeviceKey), Shared(LaneId) }    // Shared: PRN11 assigns it later
pub enum Content {
    Inline { kind: u16, bytes: Vec<u8> },                  // application or PDC1 (PRN07) encoding, <= 48 KiB
    Blob   { kind: u16, blob: BlobRef },                   // larger content, in an injected blob store
}
pub struct Submission {
    pub key: Key,                        // idempotency key (IDM00)
    pub ticket: JobTicket,
    pub content: Content,
    pub target: Target,
    pub priority: Priority,              // DQ03 types, passed through to DQ02 unread
    pub deadline: Option<WallSecs>,
    pub cost: Cost,
    pub confirm_within: Option<u32>,     // DQ02: report as overdue if unconfirmed for this long
    pub requirements: Vec<u8>,           // <= 512 bytes, opaque here; PRN11 reads it for eligibility
    pub confirmation: ConfirmationPolicy, // default Required
    pub affinity: Option<Vec<u8>>,       // <= 64 bytes, PRN11
    pub app_ref: Vec<u8>,                // <= 128 bytes, returned with the confirmation
}
pub enum ConfirmationPolicy { Required, AutoAcceptSent }   // per-job ticket, opt-in
pub use durable_queue::ItemState as JobState;
pub enum Submitted {
    New       { job: JobKey, label: LabelId },
    Duplicate { job: JobKey, label: LabelId, state: JobState },
    Conflict,                            // same key, different request
}
```

`label_for(&Key) -> LabelId` depends only on the queue instance and the key, and
is available **before** `submit`, so the content can carry the identifier inside
a barcode:

```text
label = first 8 bytes of SHA-256("print-label-v1" || queue_instance[16] || len(key) || key)
```

`queue_instance` is 16 random bytes the program supplies when it creates the
queue; it is recorded in the log and checked at open. A retried submission
derives the same identifier. **Keys must not be reused after retention expires**
(IDM00): the reused key would mint the same label identifier for a new job.

The fingerprint is SHA-256 over ticket, content (kind and bytes or blob digest),
target, `requirements`, `confirmation`, affinity and `app_ref`. **`priority`,
`deadline`, `cost` and `confirm_within` are excluded**: a caller that recomputes
urgency before retrying must get `Duplicate`, not `Conflict`. Changing order is
`reprioritize`.

The DQ02 item holds the confirmation policy, label, affinity, `requirements` and
`app_ref`, the target and the encoded ticket in `meta` (so that a claim predicate
can read them), and the content in `payload`. The queue keeps an
in-memory label-to-item index, rebuilt at open from the live items and DQ02's
history.

## Public API

These are all the public operations of `PrintQueue`. Errors are
`QueueError<M::Error>`, written `..` below.

```rust
pub struct PrintQueueConfig {
    pub instance: [u8; 16],                 // queue_instance, below
    pub queue: QueueConfig,                 // DQ02
    pub max_unconfirmed: Option<u16>,       // per device lane
}
pub struct QueueDeps<M: LogMedium> {
    pub medium: M,
    pub log: LogLimits,                     // DQ00
    pub config: PrintQueueConfig,
    pub policies: Box<dyn LanePolicies>,    // DQ02
    pub time: Box<dyn TimeSource>,          // DQ02: leases, deadlines, confirm_by
    pub clock: Box<dyn MonoClock>,          // DIO01: event stamps and worker waits
    pub events: Hub<PrintEvent>,            // EVT00; the queue is its only publisher
}
pub struct JobView {
    pub job: JobKey, pub label: LabelId, pub state: JobState, pub held: bool,
    pub lane: LaneId,                       // where it is now
    pub target: Target,                     // as submitted
    pub ticket: JobTicket,
    pub priority: Priority, pub deadline: Option<WallSecs>, pub cost: Cost,
    pub attempts: u8, pub confirm_by: Option<WallSecs>,
    pub confirmation: ConfirmationPolicy,
    pub confirmed: Option<ConfirmKind>,     // once Done; Assumed is distinct
    pub last_reason: Option<Outcome>,
    pub requirements: Vec<u8>, pub affinity: Option<Vec<u8>>, pub app_ref: Vec<u8>,
}
pub struct JobFilter { pub lane: Option<LaneId>, pub state: Option<JobState> }
pub enum Resolution { Printed, Retry, Abandon }

impl<M: LogMedium> PrintQueue<M> {
    pub fn open(deps: QueueDeps<M>) -> Result<(Self, Reopened), ..>;
    pub fn label_for(&self, key: &Key) -> LabelId;
    pub fn submit(&mut self, s: Submission) -> Result<Submitted, ..>;
    pub fn get(&self, job: JobKey) -> Option<JobView>;
    pub fn find_label(&self, label: LabelId) -> Option<JobKey>;
    /// Ordered by lane, then job key. `state: None` means every state.
    pub fn list(&self, filter: &JobFilter) -> Vec<JobView>;
    pub fn reprioritize(&mut self, job: JobKey, p: Priority, d: Option<WallSecs>) -> Result<(), ..>;
    pub fn cancel(&mut self, job: JobKey) -> Result<(), ..>;               // Ready only
    /// A person's decision to let a job held after a torn or salvaged log run.
    pub fn release_torn_hold(&mut self, job: JobKey) -> Result<(), ..>;
    /// An operator's decision on an InDoubt job; any other state is an error.
    pub fn resolve(&mut self, job: JobKey, r: Resolution, sink: &mut dyn ConfirmedSink)
        -> Result<ConfirmResult, ..>;
    pub fn confirm(&mut self, c: ConfirmRequest, sink: &mut dyn ConfirmedSink)
        -> Result<ConfirmResult, ..>;                                      // record confirmation
    pub fn redeliver(&mut self, sink: &mut dyn ConfirmedSink, max: u32) -> Result<u32, ..>;
    pub fn maintain(&mut self) -> Result<Vec<Notice>, ..>;                 // DQ02
    pub fn events(&mut self) -> &mut Hub<PrintEvent>;                      // subscribe and poll
}
```

`resolve(Printed)` is `confirm` with `Printed` and source `Person` (so the sink
is told first); `Retry` and `Abandon` are DQ02 `resolve`. Terminal jobs stay
visible to `get` and `list` only within DQ02's `history`, with `ticket`,
`requirements`, `affinity` and `app_ref` as recorded there. At open the queue
`unhold`s every job held for **back-off** (`HoldReason::Backoff`): a back-off
does not survive a restart. It never lifts a `Torn` hold, and neither does
`return_to_shared` or anything else automatic.

### Pool operations

[PRN11](PRN11-print-pool.md) uses the queue only through this trait, which
`PrintQueue<M>` implements.

```rust
pub struct LaneLoad { pub ready: u32, pub active: u32 /* Claimed or Started */,
    pub awaiting: u32, pub in_doubt: u32, pub blocked: bool, pub at_unconfirmed_limit: bool }
pub struct SharedClaim { token: ClaimToken, pub view: JobView }

pub trait PoolLane {
    type Error;
    fn lane_of(&self, device: &DeviceKey) -> LaneId;
    fn lane_load(&self, device: &DeviceKey) -> LaneLoad;
    fn ready_in(&self, lane: &LaneId) -> Vec<JobView>;
    /// Claims the first job, in the shared lane's order, that `accept` takes.
    fn claim_shared(&mut self, shared: &LaneId, accept: &dyn Fn(&JobView) -> bool)
        -> Result<Option<SharedClaim>, Self::Error>;
    /// `release` (not held) then `transfer` to the device lane. Publishes `Assigned`.
    fn assign_claimed(&mut self, claim: SharedClaim, device: &DeviceKey) -> Result<(), Self::Error>;
    /// `release` without moving.
    fn release_claimed(&mut self, claim: SharedClaim) -> Result<(), Self::Error>;
    /// Moves a Ready job back (`unhold` of a back-off hold only, then `transfer`).
    /// Refused if held `Torn`, and unless its `target` is `Shared(shared)`.
    fn return_to_shared(&mut self, job: JobKey, shared: &LaneId) -> Result<(), Self::Error>;
    /// Publishes `Held` for a job no device can take. No state change.
    fn report_held(&mut self, job: JobKey);
}
```

## Recovery after a torn log, and file modes

If `open` reports `Tail::Torn` or `salvaged` ([DQ00](DQ00-record-log.md)),
records were discarded, among them perhaps a `begin_effect` or a `cancel`. So,
before the worker can claim anything, every job replayed as `Claimed` becomes
`InDoubt`, not `Ready`, and every other unfinished job is held with reason
`Torn` ([DQ02](DQ02-durable-queue.md)). Both are written as the queue's one
`TornDoubt` record, which takes the place of DQ02's `TornHold` as the first
record appended, so a crash cannot lose it. A person resolves each
(`resolve`, or `release_torn_hold`); nothing is run again by itself.

The host adapters that hold the queue log and the blob store create their
directories with mode 0700 and their files with mode 0600, whatever the umask,
and refuse a directory that others can read or write. Each adapter has a test
that creates the files under a permissive umask and checks the modes (PQ-P10).
Job content is private.

## Lanes and ordering

One DQ02 lane per `DeviceKey` (both are at most 32 bytes), plus any shared
lanes (PRN11).

| `LaneSettings` | Value |
|---|---|
| `max_in_flight` | 1 for device lanes |
| `on_in_doubt` | `Block` (default); `Continue` available |
| ordering | the application's `LanePolicies`: DQ03 `Fifo` or any `OrderingPolicy` |

`max_unconfirmed` is this crate's own optional bound: the worker stops claiming
on a lane while `awaiting(lane)` holds that many items.

The worker only ever calls `claim_next`. It never sees priorities or deadlines
and does not know why a job came first. `reprioritize(job, priority, deadline)`
passes to DQ02 and costs one record. A passed deadline does not cancel a job:
that is an application decision (`cancel`).

## States

States are DQ02's; this crate adds no state.

```text
Ready --claim--> Claimed --begin_effect--> Started --+--> AwaitingConfirmation --confirm--> Done
  ^                 |                                +--> InDoubt --confirm--> Done | Ready | Dead
  |<---release------+                                +--> Ready (nothing sent) | Dead
Ready --cancel--> Cancelled
```

`AwaitingConfirmation` means the send is over and nothing has yet proved the
result. **It is not done** (a job with `AutoAcceptSent` passes through it only
until the sink has accepted the job, see the worker). It does not occupy the device, so later jobs flow
(default, pending confirmation; `max_unconfirmed` bounds it). `InDoubt`
means the send itself is ambiguous; it blocks the lane by default. `Done` needs
a `Confirmation`. This crate uses `ConfirmKind::Assumed` in one case only: a
`Sent` outcome of a job submitted with `AutoAcceptSent`.

## The worker

```rust
pub trait JobMaterializer {
    /// Turns stored content into device-ready pages (PRN07/PRN08). No effects.
    fn open(&mut self, content: &Content, ticket: &JobTicket, label: LabelId, tag: &JobTag,
            caps: &PrinterCapabilities) -> Result<Box<dyn DeviceJob>, MaterializeError>;
}
pub enum MaterializeError { Permanent(&'static str), Transient(&'static str) }

pub struct Worker { /* device key, current claim */ }
impl Worker {
    /// One bounded step: drives at most one job by one `PrintDevice::step`.
    /// Device signals and job events are published to the queue's hub.
    pub fn step<M: LogMedium>(&mut self, queue: &mut PrintQueue<M>, device: &mut dyn PrintDevice,
        content: &mut dyn JobMaterializer, sink: &mut dyn ConfirmedSink, wait: Wait)
        -> Result<WorkerState, QueueError<M::Error>>;
}
```

1. `claim_next`; `open`; `device.start`. Nothing has been sent, so a
   `NotReady`, `WrongMedia`, `Unreachable` or transient failure is
   `release(token, hold = true)`, followed by `unhold` after a back-off. This is
   safe to repeat. `Rejected`, `WrongModel` or a permanent materialiser error
   becomes `begin_effect` then `settle(Failed { retry: false })`, so the job is
   `Dead` with its reason (DQ02 has no `Claimed` to `Dead` step; the crash
   window leaves it in doubt, which is conservative).
2. `begin_effect`, **synced before the first `step`**. The worker calls `renew`
   while it steps, if DQ02 leases are configured.
3. Drive `step` to an outcome and record it:

| Outcome | DQ02 record |
|---|---|
| `Printed` | `settle(Sent(DEVICE_PRINTED))`, then hand off and `resolve(Confirm(Device))` (below) |
| `Sent`, `Required` | `settle(Sent(evidence))`: awaiting confirmation |
| `Sent`, `AutoAcceptSent` | `settle(Sent(AUTO_ACCEPT))`, then hand off and `resolve(Confirm(Assumed))` (below) |
| `Failed`, `effect_started == false` | `settle(Failed { retry: true })` |
| `Failed`, `effect_started == true` | `settle(Unknown)` with the status: **in doubt** |
| `InDoubt` | `settle(Unknown)`; publish; lane blocked |

Retries are bounded by DQ02 `max_attempts` (default 3 here), then `Dead`.

**A job that may have produced output is never retried or reprinted
automatically.** `Failed` with `effect_started` and `InDoubt` both wait for a
person (`resolve`, or `confirm` with source `Person`). No ticket, queue or
device setting changes this. A later revision may add an opt-in only for a
device that can **prove** that zero output was produced for that job.

4. After a restart, `Claimed` is `Ready` and `Started` is `InDoubt` (DQ02). For
   each in-doubt job, `device.reconcile(tag)`: `Finished(Printed)` confirms it.
   Every other answer, including "no effect", leaves it in doubt and is shown to
   the person who resolves it. A stream printer answers `Unknown`, so a person
   or a scan decides.

The tag is the label text plus the attempt count. With `on_in_doubt =
Continue` the worker calls `acknowledge_in_doubt` before the next job; with
`Block` it does so only after the job is resolved.

## Confirmation

```rust
pub enum JobRef { Job(JobKey), Label(LabelId) }
pub enum ConfirmVerdict { Printed, NotPrinted { reprint: bool } }
pub struct ConfirmRequest { pub job: JobRef, pub verdict: ConfirmVerdict, pub source: ConfirmSource }
pub enum ConfirmResult {
    Applied, AlreadyApplied, Conflict(JobState), TooEarly, NotSufficient, Unknown,
}
pub fn confirm(&mut self, c: ConfirmRequest, sink: &mut dyn ConfirmedSink)
    -> Result<ConfirmResult, QueueError<E>>;
```

| Job state | `Printed` | `NotPrinted` |
|---|---|---|
| AwaitingConfirmation, InDoubt | `resolve(Confirm)` | `resolve(Retry)` if `reprint`, else `resolve(Abandon)` |
| Done | `AlreadyApplied` | `Conflict` |
| Claimed, Started | `TooEarly` (ask again) | `TooEarly` |
| Ready, Dead, Cancelled | `Conflict` (a label may exist that the queue did not expect; publish it) | `AlreadyApplied` for the same earlier verdict, else `Conflict` |

`AutoAcceptSent` applies only to a `Sent` outcome returned by `step`. It never
applies to `InDoubt`, `Failed`, or a reconciled job. The stored kind `Assumed`
stays distinct from `Device`, `Person` and `Observation` in job views and in
events (`Confirmed(ConfirmSource::Assumed)`), for as long as the queue keeps the
job. A caller cannot pass `Assumed` or `Device`: both are the worker's own
evidence, and `confirm` answers `NotSufficient` and changes nothing.
`NotPrinted { reprint: true }` is accepted only from `Person`; from `Scan` or
`External` it is `NotSufficient`.

`Person` maps to `ConfirmKind::Person`; `Scan` and `External` map to
`Observation`, told apart in the evidence bytes. Every `resolve` carries a DQ02
**event key** built from the item id and attempt count, with the verdict as its
fingerprint, so a double scan applies once, even after the job is `Done`, and a
contradicting verdict for the same attempt is `Conflict`. A job that DQ02 has
already forgotten is `Unknown`; nothing changes, and the application's tracker
(DQ04) still holds the item. Rules:

- a `Scan` may only say `Printed` (not seeing a label proves nothing);
- a `Scan` confirms only a job that produces **one** label (one page, one copy);
  otherwise `NotSufficient`. An application that wants every label tracked
  submits one job per label, with keys derived from its batch key and the index;
- `Device` and `Assumed` are used only by the worker, which records them through
  its own private path and never through `confirm`.

A scan of an `InDoubt` job resolves it: the label exists.

## Hand-off to lifecycle tracking

After printing, items move through stages the application defines. That is
DQ04's job; this crate knows no stage names.

```rust
pub struct ConfirmedJob {
    pub job: JobKey, pub label: LabelId, pub source: ConfirmSource,
    pub confirmed_at: Option<u64>,      // wall seconds, if any
    pub labels: u32,                    // pages x copies
    pub app_ref: Vec<u8>,
}
pub trait ConfirmedSink { fn accept(&mut self, job: &ConfirmedJob) -> Result<(), SinkError>; }
```

`confirm`, `resolve`, `redeliver` and the worker take the sink. Two logs cannot be updated together, so the order is
DQ04's rule: **the sink first, then the queue's `resolve(Confirm)`**.

- External confirmation: if `accept` fails, `confirm` returns `SinkUnavailable`
  and changes nothing; the caller repeats it.
- Device completion: `settle(Sent(DEVICE_PRINTED))` is written first, so the
  knowledge survives anything; then `accept`; then `resolve(Confirm(Device))`.
  `redeliver(sink, max)` finishes any awaiting item whose evidence is
  `DEVICE_PRINTED` or `AUTO_ACCEPT`, after a restart or a sink failure.
- Auto-accepted `Sent` follows the same three steps with `AUTO_ACCEPT` and
  `resolve(Confirm(Assumed))`.

A crash between `accept` and `resolve` repeats `accept`, so delivery is **at
least once** and the sink (the program's DQ04 adapter, which calls
`Tracker::start` keyed by the label) must be idempotent. `event-hub` is not the
delivery path, because it may drop events; `JobKind::Confirmed` is also
published there for observers.

## Errors

```rust
pub enum QueueError<E> { Queue(durable_queue::QueueError<E>), PayloadTooLarge, BadPayload,
                         UnknownJob, SinkUnavailable, WrongInstance }
```

## Fake

`MemoryMedium`/`FaultyMedium` (DQ00), `ScriptedDevice` (PRN02), a
`CountingMaterializer`, and a `FailingSink`.

## Properties

A model-based test runs submit, worker steps, confirm, reprioritize, cancel and
restarts, and for every medium call injects each crash kind, reopens and checks:

| ID | Property | Mutant it kills |
|---|---|---|
| PQ-P1 | the device is started with effect at most once per job unless a person's `resolve(Retry)` or `NotPrinted{reprint}` happened | `step` before `begin_effect` is synced; `Failed` with effect retried |
| PQ-P2 | no job is `Done` without a `Printed` outcome, a `Printed` confirmation, or a `Sent` outcome under `AutoAcceptSent` recorded as `Assumed` | maps `Sent` to done under `Required` |
| PQ-P3 | confirmations are idempotent and a repeat changes no state | second scan re-queues the hand-off |
| PQ-P4 | every `Done` job reached the sink at least once, across crashes | `resolve` before `accept` |
| PQ-P5 | one key gives one job and one label identifier, whatever the ordering attributes say | priority in the fingerprint |
| PQ-P6 | at most one job per device lane is Claimed or Started | two workers claim on one lane |
| PQ-P7 | no `Scan` ever makes a job not printed or confirms a multi-label job | accepts scan for `copies = 3` |
| PQ-P8 | `confirm` with source `Device` or `Assumed` changes nothing | accepts `Device` |
| PQ-P9 | after a `Tail::Torn` open no job that had been claimed is offered to a worker again without a person | replays `Claimed` as `Ready` |
| PQ-P10 | every directory the host adapters create for the queue and blobs has mode 0700 and every file 0600 | relies on the umask |

## Fuzz, hostile, proofs, coverage

- E4: decoding the stored payload and meta; operation sequences from bytes.
  10,000 iterations, 4 KiB, 2 MiB heap, 1,000,000 steps.
- Hostile: oversize content, app_ref and affinity; truncated payload records;
  wrong instance id; unknown label; confirmation storms; a sink that always fails
  (bounded work per call).
- Proof candidates: the outcome-to-record table and the confirmation table
  (finite; Warrant preferred). The crash enumeration is testing, not proof.
- Coverage 95%.
