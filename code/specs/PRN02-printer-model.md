# PRN02 — Printer model: the job-level device seam, status, outcomes and events

| Field | Value |
|---|---|
| Crate | `printer-model` |
| Layer | L4 (driver seam), used by L5 planning and above |
| Parent | [PRN00](PRN00-composable-print-stack.md) |
| Status | Build, wave C (milestone 1). **Frozen only after the paper checks of PRN20–PRN23** (done; results below) |
| `no_std` | `no_std + alloc`, `#![forbid(unsafe_code)]` |

## Build slices

The dependencies below are built in waves, so the crate is too.

| Slice | Content | Needs | State |
|---|---|---|---|
| 1 | common status, `diff_status`, `LabelId`, `JobTag`, `JobTicket` codec, the DIO09 `compact` module | `print-media` | built |
| 2 | capabilities, job data, the seam, outcomes, driver factory, events, `ScriptedDevice` | `print-raster`, `device-link`, `device-identity` | built |

The DIO09 codec and the derivation of a printer word from `PrinterStatus` live
here (`printer_model::compact`), so there is one derivation to test.

## Purpose

Every printer, whatever it speaks, is one thing to the layers above: a
`PrintDevice` that accepts a job, is driven in bounded steps, reports status and
ends with one of four outcomes. A label printer reached over USB, a receipt
printer on a write-only serial line and an office printer spoken to over IPP all
implement it. Byte-stream printers get it from the generic engine in
[PRN05](PRN05-print-session.md) plus a dialect ([PRN03](PRN03-printer-dialect.md));
request/response protocols implement it directly ([PRN22](PRN22-pwg-raster-and-ipp-driver.md)).

The crate is content-agnostic: a job is pages of rows or of already encoded
bytes. There is no text type anywhere in it.

## Dependencies and capabilities

Path dependencies: `mono-clock` (DIO01), `print-media` (PRN06), `print-raster`
(PRN01), `device-link` (DIO00: `LinkError`, `Progress`, `ByteLink`, `ConnectError`),
`device-identity` (DIO06).
Dev: `test-bootstrap`. No third-party crate.

`required_capabilities.json`: `"capabilities": []` (pure types and functions).

## Identity

`DeviceIdentity` and the types in it (`BoundedText`, `DeviceAddress`,
`DeviceMode`, `UsbIds`, `Redacted`) are defined in
[DIO06](DIO06-device-identity.md) `device-identity` and re-exported here, so a
transport adapter can build an identity without depending on this crate.

```rust
pub use device_identity::{BoundedText, DeviceAddress, DeviceIdentity, DeviceMode,
                          Redacted, UsbIds};
/// Stable name of one device, used for queue lanes and events. 1..=32 bytes,
/// assigned by the application (PRN12 gives a default derivation).
pub struct DeviceKey(/* bounded bytes; Debug hides them */);
```

## Label identifier and confirmation

Every job needs to be confirmed as printed. A device completion report is one
confirmation. Without it, an accepted job is **not** done: the layer that owns
jobs keeps it awaiting confirmation until a person or an external event (for
example a scan of the printed code) says printed or not printed (PRN09).

So that a later scan can name its job, each job has an identifier that the
content layer may print on the label:

```rust
/// 64 bits, derived by the queue from the submission key (PRN09).
pub struct LabelId(pub u64);
impl LabelId {
    /// 14 characters: 'J' then 13 Crockford base32 digits, upper case.
    pub fn to_text(&self) -> LabelText;
    pub fn parse(text: &str) -> Result<LabelId, LabelIdError>;  // strict: length, prefix, alphabet, range
}
```

The text form fits Code 128 set B (the set the repo's `code128` crate has) at
three dots per module on the 62 mm print width (PRN10), and any 2-D symbology.
EAN-13, UPC-A and ITF carry their own fixed payloads and cannot hold it; a
label that uses them needs a second symbol if it is to be confirmed by scan.

## Capabilities

```rust
pub enum DocumentFormat { Pdf, PostScript, PwgRaster, Urf, Pcl, Zpl, EscPos, Other(BoundedText) }
pub struct RasterAccept {
    pub layouts: LayoutSet,               // of print_raster::PixelLayout
    pub resolutions: Vec<Resolution>,     // device preference order, at most 16
    pub max_width_px: u32,
    pub max_length_px: Option<u32>,       // None: unbounded (continuous)
}
impl DocumentFormat {
    pub fn mime(&self) -> &str;                       // one stable string per variant (PRN07 stores it)
    pub fn from_mime(mime: &str) -> Option<Self>;     // from_mime(mime(f)) == Some(f)
}
pub enum InputForm {                      // the driver's preference order
    Raster(RasterAccept),
    Document(DocumentFormat),             // sent as-is
    Native(NativeFeatures),               // device fonts, barcodes, label objects: specified only
}
pub struct MediaSupport {
    pub supported: Vec<Media>,            // print_media::Media, at most 64
    pub loaded: Option<Media>,            // None: the device does not report it
    pub custom: Option<CustomRange>,      // continuous or user-defined sizes
    pub resolved: Vec<ResolvedMedia>,     // one per (medium, resolution): printable dots and offsets
}
impl MediaSupport {
    /// Which resolved media satisfy a request, in driver preference order (PRN08).
    pub fn resolve(&self, request: &MediaRequest) -> Vec<ResolvedMedia>;
}
pub struct FeatureSet {
    pub cut: CutSupport,                  // None | EveryPage | EndOfJob | Both
    pub duplex: bool,
    pub native_copies: u16,               // 1: the stack must repeat pages itself
    pub colors: ColorModes,
    pub qualities: QualitySet,
    pub cancel_while_printing: bool,
}
pub struct PrinterCapabilities {
    pub inputs: Vec<InputForm>,
    pub media: MediaSupport,
    pub features: FeatureSet,
    pub status_model: StatusModel,
}
```

```rust
impl PrinterCapabilities { pub fn can_print_media(&self, media: &Media) -> bool; }
pub enum Loaded { Nothing, Medium(Media) }
pub struct CapabilityReport {            // None: the source says nothing
    pub inputs: Option<Vec<InputForm>>,
    pub supported: Option<Vec<Media>>,
    pub loaded: Option<Loaded>,          // Nothing is a statement, None is silence
    pub features: Option<FeatureSet>,
}
pub fn merge(fixed: &PrinterCapabilities, discovered: Option<&CapabilityReport>,
             live: Option<&CapabilityReport>) -> PrinterCapabilities;
```

Both are pure. **As built (diverges from the first draft, which said later
sources "narrow or fill in"):** inputs, media and features are only narrowed,
so a wrong report can refuse a job and never send what the model cannot take;
only `loaded` is filled in, and follows the latest source that says anything,
"nothing loaded" included (a medium that breaks a rule reads as unknown). A driver whose table knows
nothing puts what it discovered into `fixed`. `custom` and `status_model` are
the fixed table's, except that a report listing its
supported media also drops the custom range. `can_print_media` takes a valid medium that is supported
(margins and name aside) or a rectangle inside the custom range, black or in a
supported colorant.

`resolve` leaves out entries that fail `ResolvedMedia::validate`; `Loaded`
means the same width to 1 mm and the same kind of length.

### `StatusModel`

```rust
pub enum Completion { Reported, InferredFromIdle, None }
pub enum PageFlow { AwaitEachPage, Stream }   // may the next page be sent before this one completes?
pub struct StatusModel {
    pub unsolicited: bool,      // the device pushes status on its own
    pub poll_idle: bool,        // may be asked while idle
    pub poll_busy: bool,        // may be asked while printing
    pub completion: Completion,
    pub page_flow: PageFlow,
}
```

## Job ticket and job data

```rust
pub enum ColorMode { Auto, Monochrome, BlackRed, Color }
pub enum Quality { Draft, Standard, High }
pub struct Finishing { pub cut: CutChoice /* EachPage | EndOfJob | None */,
                       pub staple: bool, pub punch: bool }   // extensible by new fields + codec version
pub struct VendorOptions { /* at most 16 pairs; key <= 32 ASCII, value <= 128 bytes */ }
pub struct JobTicket {
    pub media: MediaRequest,      // from print_media
    pub orientation: Orientation,
    pub sides: Sides,
    pub copies: u16,              // 1..=999
    pub color: ColorMode,
    pub quality: Quality,
    pub finishing: Finishing,
    pub vendor: VendorOptions,
}
impl JobTicket {
    pub fn validate(&self) -> Result<(), TicketError>;
    pub fn encode(&self, out: &mut Vec<u8>);                  // version byte + fixed field order
    pub fn decode(bytes: &[u8]) -> Result<Self, TicketError>; // bounded, rejects trailing bytes
}
```

A ticket holds no content, no time and no scheduling attribute: urgency belongs
to the queue (PRN09, DQ03), and `Ticks` do not survive a restart.

```rust
/// Name a job carries to the device so that it can be asked about later.
/// 1..=48 printable ASCII bytes, unique per submission.
pub struct JobTag(/* bounded */);

pub trait ByteSource { fn read(&mut self, out: &mut [u8]) -> Result<usize, JobSourceError>; }
pub enum PageData {                                               // owned sources
    Rows(Box<dyn RowSource>),                                     // print_raster::RowSource
    Encoded { format: DocumentFormat, bytes: Box<dyn ByteSource> },
}
/// Device-ready pages. Produced above the content line (PRN08).
pub trait DeviceJob {
    fn tag(&self) -> &JobTag;
    fn page_count(&self) -> u32;                                  // 1..=10_000
    /// Opens page `index` from its beginning. May be called again for copies.
    fn open_page(&mut self, index: u32) -> Result<PageData, JobSourceError>;
}
```

`page_count` and re-openable pages are required: the QL marks the last page in
the bytes that precede it, and copies need the rows again.

## The seam

```rust
pub trait PrintDevice {
    fn identity(&self) -> &DeviceIdentity;
    fn capabilities(&self) -> &PrinterCapabilities;
    /// A solicited status query. `Err(DeviceError::Busy)` when the device may
    /// not be asked now.
    fn status(&mut self, wait: Wait) -> Result<PrinterStatus, DeviceError>;
    /// Preflight. Sends no job byte and has no physical effect.
    fn start(&mut self, job: &mut dyn DeviceJob, ticket: &JobTicket, limit: Wait)
        -> Result<(), StartError>;
    /// Drives the started job by a bounded amount. The same `job` is passed again.
    fn step(&mut self, job: &mut dyn DeviceJob, wait: Wait) -> Step;
    fn drain_events(&mut self, out: &mut dyn FnMut(DeviceSignal));
    fn reconcile(&mut self, tag: &JobTag, wait: Wait) -> Result<Reconcile, DeviceError>;
    fn cancel(&mut self) -> Result<CancelOutcome, DeviceError>;
    fn needs_acknowledgement(&self) -> bool;
    fn acknowledge_in_doubt(&mut self);
}

pub enum Step { Idle, Working, Finished(JobOutcome) }   // Finished is reported once, then Idle
pub enum Reconcile { Unknown, StillRunning, Finished(JobOutcome) }
pub enum CancelOutcome { Cancelled, Requested, TooLate, NoJob }
```

`limit` bounds the whole job; `Wait` in `step` bounds one call, although a
blocking link may still take up to its own transfer timeout.

### Outcomes

```rust
pub enum JobOutcome {
    Printed,                 // the device reported completion of every page and copy
    Sent,                    // every byte accepted, no completion report: NOT proof of printing
    Failed(Failure),
    InDoubt(Doubt),
}
pub struct Failure {
    pub kind: FailureKind,
    pub effect_started: bool,              // any job byte was handed to the link
    pub pages_completed: u32,              // counting copies
    pub status: Option<PrinterStatus>,
}
pub enum FailureKind {
    PreviousJobInDoubt, DeadlinePassed, Rejected(DialectRejection), Unreachable,
    NotReady, WrongMedia, WrongModel, WrongMode(DeviceMode),
    JobSource, ReportedByDevice, Cancelled,
}
pub type StartError = Failure;             // with effect_started == false
pub enum Doubt {
    Write { error: LinkError, progress: Progress }, Read(LinkError), NoCompletion,
    BadStatus, TurnedOff, Deadline, HeldByDevice, JobSource, Encoder,
}
pub enum DeviceError { Busy, Disconnected, Timeout, Protocol, Unsupported, Os(i64) }
```

Rules every implementation keeps (the effect line):

1. `Printed` only on a completion report from the device. Idleness inferred
   from polling is `Sent`, never `Printed`. No layer treats `Sent` as done on
   its own: it waits for confirmation (PRN09), unless the job's submitter opted
   in to `AutoAcceptSent`, which is recorded as an assumption.
2. From the first job byte handed to a link, a failure that is not an error
   reported by the device is `InDoubt`.
3. Nothing retries `InDoubt`. After it, `start` returns `PreviousJobInDoubt`
   until `acknowledge_in_doubt` is called. A driver latches this way after an
   `InDoubt` outcome (including a page that fails once anything may have been
   sent), after a job is cancelled after anything may have been sent
   (`effect_started` is true), and after a `reconcile` that
   answers in doubt. Only an `acknowledge_in_doubt` given after the outcome
   was delivered clears the latch; an earlier one does not.
4. `Failed` with `effect_started` means partial output may exist. PRN09 treats
   it as in doubt: nothing retries or reprints it without a person.
5. `Reconcile::Unknown` is the answer for every device with no job history, and
   for "no such job" on a device whose history can be purged.

## Driver factory contract

The contract a driver adapter implements. It is declared here, beside
`PrintDevice`, so that an adapter ([PRN14](PRN14-brother-ql-driver.md)) does not
depend on discovery or on any transport. Selection, `OpenError` and the registry
are specified in [PRN12](PRN12-print-discovery.md).

```rust
pub enum Match { No, ByFamily, ByCommandSet, ExactModel, WrongMode { hint: &'static str } }
pub trait LinkOpener {
    fn open_bytes(&mut self, id: &DeviceIdentity) -> Result<Box<dyn ByteLink>, OpenError>;
}
pub trait DriverFactory {
    fn name(&self) -> &'static str;
    fn probe(&self, id: &DeviceIdentity) -> Match;
    fn open(&mut self, id: &DeviceIdentity, links: &mut dyn LinkOpener)
        -> Result<Box<dyn PrintDevice>, OpenError>;
}
pub enum OpenError { NoLink(ConnectError), NotAPrinter(DeviceMode), NotSupported,
                     Session(DeviceError) }                       // see PRN12
```

The DIO09 system word is defined by its bits only: deriving it needs journal,
disk, clock, budget and queue facts that belong to the application, so this
crate has no such function.

## Common status

Modelled on IPP `printer-state` and `printer-state-reasons`, with vendor detail
kept bit for bit.

```rust
pub enum DeviceState { Idle, Processing, Stopped, Unknown }
pub enum Severity { Report, Warning, Error }
pub enum ReasonKind {
    MediaEmpty, MediaEnd, MediaLow, MediaJam, MediaMismatch, CoverOpen, CutterFault,
    MarkerEmpty, MarkerLow, Overheated, Cooling, BufferFull, PoweredOff, Paused,
    CommunicationError, HardwareFault, Busy, Other,
}
pub struct Reason { pub kind: ReasonKind, pub severity: Severity }
pub struct ReasonList { /* at most 16, one per kind, highest severity wins, overflow flag */ }
pub struct VendorStatus {
    pub dialect: &'static str,
    pub raw: BoundedBytes<256>,   // the undecoded frame(s), unchanged
    pub truncated: bool,
}
pub struct PrinterStatus {
    pub state: DeviceState,
    pub reasons: ReasonList,
    pub loaded_media: Option<Media>,
    pub vendor: VendorStatus,
}
impl PrinterStatus {
    pub fn has_error(&self) -> bool;  // any Error reason, or an overflowed list
    pub fn is_ready(&self) -> bool;   // Idle and !has_error
}
pub fn diff_status(old: &PrinterStatus, new: &PrinterStatus) -> Vec<DeviceKind>;
// PrinterStatus::apply(&DeviceKind) replays a change; a change of the list's
// overflow flag is its own kind, emitted after the raises.
```

`MediaEnd` (the roll ran out) is apart from `MediaEmpty` (nothing loaded)
because DIO09 reports them apart. A list is kept sorted by kind; when full, the
least severe entry gives way to a worse one. An unknown vendor error bit maps to `Other` with severity `Error`, so that an
unexpected condition still stops a job. A device that reports nothing has state
`Unknown`, which is not ready and not an error.

## Events

```rust
pub enum DeviceSignal {                                 // what a driver emits, untimed
    Status(PrinterStatus),                              // only when it differs
    PageDone { page: u32, copy: u16 },
    Held(PrinterStatus), Resumed,
    VendorFrame(VendorStatus),
    Connection(ConnectionKind),
}
pub enum ConnectionKind { Discovered, Opened { epoch: u32 }, Lost { epoch: u32 },
                          WrongMode(DeviceMode), Removed }
pub struct JobKey(pub u64);
pub enum PrintEvent {
    Connection { device: DeviceKey, at: Ticks, kind: ConnectionKind },
    Device     { device: DeviceKey, at: Ticks, kind: DeviceKind },
    Job        { job: JobKey, device: Option<DeviceKey>, at: Ticks, kind: JobKind },
}
pub enum DeviceKind { StatusChanged { from: DeviceState, to: DeviceState },
    ReasonRaised(Reason), ReasonCleared(ReasonKind), MediaChanged(Option<Media>),
    VendorFrame(VendorStatus), ReasonsOverflowed(bool) }
pub enum JobKind { Queued, Held, Assigned, Started, PageDone(u32), Printed, Sent,
    AwaitingConfirmation, Confirmed(ConfirmSource), ConfirmedNotPrinted(ConfirmSource),
    Failed(FailureKind), InDoubt, Resolved, Cancelled }
pub enum ConfirmSource { Device, Person, Scan, External, Assumed }
```

This crate does not depend on `event-hub` (EVT00). The layer that owns a device
(the queue worker or the CLI) stamps signals into `PrintEvent`s, publishes them
to a `Hub<PrintEvent>` and keeps `Retained<PrinterStatus>` per device, so that a
new subscriber reads the latest state first. Publishing never blocks a driver.

## Paper checks against other printer families

The trait was walked against [PRN20](PRN20-esc-pos-dialect.md) (ESC/POS),
[PRN21](PRN21-zpl-dialect.md) (ZPL),
[PRN22](PRN22-pwg-raster-and-ipp-driver.md) (PWG raster over IPP) and
[PRN23](PRN23-pcl-and-postscript-notes.md) (PCL, PostScript). Changes forced on
the memo's `PrintDevice`:

| Change | Forced by |
|---|---|
| `step` takes the job; `start` no longer has to keep a borrow | Rust: a `&mut dyn DeviceJob` passed only to `start` cannot be used by `step` |
| `DeviceJob` has `page_count` and re-openable pages | QL last-page marker; copies; IPP `Create-Job`/`Send-Document` `last-document` |
| `reconcile` takes a `Wait` and returns `Result`, with `StillRunning` | IPP reconcile is a network exchange and the job may still run |
| `PageData::Encoded` streams through `ByteSource` | PDF and PostScript pass-through |
| `PageFlow` in `StatusModel` | QL must wait for each page; ESC/POS, ZPL and PCL stream |
| `Doubt::HeldByDevice`, signals `Held`/`Resumed` | ZPL and ESC/POS keep a job through a paper-out and resume it |

`needs_acknowledgement` on the trait is the phase-0 latch carried over.

## Slice 2 as built

`PageData` owns its source (**changed** while building PRN04): a borrowed
source tied to `&mut dyn DeviceJob` cannot be kept across the bounded `step`
calls, so a streaming encoder would have had to reopen and skip.

`FailureKind::Rejected` carries `DialectRejection` (PRN03's `DialectError` is
an alias of it) with one more variant, `InvalidEncoding { rule }`: the
encoder's own output failed the validator and nothing was sent. `LayoutSet`,
`ColorModes` and `QualitySet` are plain lists. `MediaSupport::resolve` with
`Loaded` returns nothing while the loaded medium is unknown. The `testing`
feature also has `ScriptedJob`, a `DeviceJob` whose pages fail on demand.

## Fake

`ScriptedDevice` in `printer_model::testing` (feature `testing`): a
`PrintDevice` driven by a script of `(StartError | Vec<Step result and
signals>)`, used by PRN09 and PRN11. It can inject every outcome, a panic-free
"never finishes", a status sequence, `Reconcile` answers, and it records every
call and every page opened: it opens a page before reporting it done, and a
page that will not open ends the job as `Failed(JobSource)` in the first step
with no page done, and as `InDoubt(JobSource)` after any step or page. A cancel
answered `Cancelled` after a step ends in `Failed(Cancelled)` with
`effect_started` and latches the fake; so does a `reconcile` that answers
in doubt.

## Properties

| ID | Property | Mutant it kills |
|---|---|---|
| PM-P1 | `JobTicket::decode(encode(t)) == t` for every valid ticket | swapped `sides` and `orientation` bytes |
| PM-P2 | `decode` of any bytes returns, within 4 KiB of allocation | trusts a length field |
| PM-P3 | `ReasonList` keeps the highest severity per kind and reports overflow | keeps the last severity |
| PM-P4 | replaying `diff_status` over a status sequence reconstructs the reason set | omits `ReasonCleared` |
| PM-P5 | `merge` never adds an input form, medium or feature, and `loaded` follows the latest source | static table overrides live media |
| PM-P8 | `from_mime(f.mime()) == Some(f)` for every format | two variants share a string |
| PM-P7 | `LabelId::parse(to_text(x)) == x`, and any one-character change either fails or yields another id | accepts lower case or look-alike letters as aliases |
| PM-P9 | applying a full frame and then each change set reproduces the sender's words | a delta drops the system word |
| PM-P10 | a delta lists exactly the printers whose word changed | an age change counts |
| PM-P11 | `READY` is never beside a fault, `STALE` or `PRINTING` | a stale status may be ready |
| PM-P12 | a status with an error, or stopped, always sets some fault bit | reasons without a bit are dropped; stopped without a reason is silent |
| PM-P13 | reserved bits are ignored on input | kept |
| PM-P14 | `resolve` returns only valid entries, of the loaded medium's kind of length | matches width only; skips validation |
| PM-P15 | `can_print_media` is true only for a valid medium that is supported or in the custom range | skips validation |

## Fuzz, hostile, proofs, coverage

- E4: `JobTicket::decode`, `LabelId::parse`, the DIO09 frame and the seam's
  text constructors; at least 10,000 iterations,
  4 KiB input, 1 MiB heap, 1,000,000 steps.
- Hostile: truncation at every offset; unknown version; copies 0 and 65535; 17
  vendor pairs; non-UTF-8 and control bytes; 17 distinct reasons.
- Proof candidates: severity merge and reason-set update; outcome classification
  `(effect_started, device_error)`. Fallback: exhaustive tests, labelled
  `not-yet-provable` for collection code.
- Coverage target 95%.
- Mutant switches exist under `cfg(test)` only (`tests/no_test_hooks.rs`).
