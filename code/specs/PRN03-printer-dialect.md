# PRN03 — `printer-dialect`: the contract for byte-stream printer languages

| Field | Value |
|---|---|
| Crate | `printer-dialect` |
| Layer | L4, between [PRN02](PRN02-printer-model.md) and [PRN05](PRN05-print-session.md) |
| Parent | [PRN00](PRN00-composable-print-stack.md) |
| Status | Build, wave D (milestone 1) |
| `no_std` | `no_std + alloc`, `#![forbid(unsafe_code)]` |

## Purpose

Many printers are driven by writing bytes and, sometimes, reading bytes back:
Brother raster, ESC/POS, ZPL, PCL. What differs between them is how a job is
encoded and what a reply means. `StreamDialect` captures exactly that and is
**pure**: no I/O, no clock, no link. The one engine that moves the bytes is
PRN05. A dialect may keep small state (partial status, what it last asked),
which is why some methods take `&mut self`.

Request/response protocols such as IPP are not dialects.

## Dependencies and capabilities

`printer-model`, `print-media`, `print-raster`, `command-stream` (the validator
seam); `fault-plan` with feature `testing`. Dev: `test-bootstrap`.
`required_capabilities.json`: `"capabilities": []`.

## Types and traits

```rust
pub enum JobPhase {
    Idle,
    Preflight,
    Sending { page: u32 },
    Awaiting { page: u32, final_page: bool },
}

pub struct Framed<F> {
    pub consumed: usize,                         // 0 with `None` means "need more bytes"
    pub frame: Option<Result<F, FrameError>>,
}
pub enum FrameError { Unrecognised, Unexpected, TooLong }

pub enum Verdict {
    Continue,        // nothing decided
    Busy,            // the device says it is working
    Idle,            // the device says it has nothing left
    PageDone,        // one page or copy reported complete
    ReadyForNext,    // the device will accept the next page
    JobDone,         // the whole job reported complete
    Hold,            // stopped by a condition the operator can clear; the job is kept
    Error,           // the device reported an error and dropped or damaged the job
    Extend,          // a known long pause (cooling); lengthen the deadline
    Lost,            // the device announced it is going away
}
pub enum ModelMatch { Expected, Other, Unstated }   // does the reply come from the model driven?
pub struct Report { pub status: PrinterStatus, pub verdict: Verdict, pub model: ModelMatch }

pub enum Boundary {
    MidCommand,                      // nothing else may be written here
    Command,                         // a real-time query may be inserted here
    PageEnd { page: u32, copy: u16 },
}
pub enum Emit { Bytes { len: usize, boundary: Boundary }, Done }

pub trait JobEncoder {
    /// Writes the next piece of the job into `out` (at least `MIN_CHUNK`).
    /// Pulls rows or bytes from `job` as needed. Never buffers a whole job.
    fn next(&mut self, job: &mut dyn DeviceJob, out: &mut [u8]) -> Result<Emit, EncodeError>;
}

pub const MIN_CHUNK: usize = 512;

pub trait StreamDialect {
    type Frame;
    type Encoder: JobEncoder;

    fn name(&self) -> &'static str;
    /// A "completed" report counts only after the device reported, for this
    /// job, that it began to print (`Verdict::Busy`). Required: no default.
    fn completion_needs_busy(&self) -> bool;
    fn capabilities(&self, id: &DeviceIdentity) -> PrinterCapabilities;
    fn status_model(&self, id: &DeviceIdentity) -> StatusModel;

    /// Sent once when a link opens (for example to switch on automatic status).
    /// No physical effect. May be empty.
    fn connect_bytes(&self, id: &DeviceIdentity) -> &[u8];
    /// Writes the next status query of the current round, or returns `None` when
    /// the round is complete or no query may be sent in this phase. A round
    /// begins at `reset_framing`. Records what reply to expect.
    fn status_request(&mut self, id: &DeviceIdentity, phase: JobPhase, out: &mut [u8])
        -> Option<usize>;
    fn reset_framing(&mut self);                         // starts a query round; drops partial input
    fn frame_status(&mut self, bytes: &[u8]) -> Framed<Self::Frame>;
    fn interpret(&mut self, frame: &Self::Frame, phase: JobPhase) -> Report;

    /// Validates everything that can be validated before the first job byte.
    fn begin_job(&mut self, header: &JobHeader<'_>, media: &ResolvedMedia, ticket: &JobTicket)
        -> Result<Self::Encoder, DialectError>;
    /// What the job `begin_job` accepted must contain.
    fn expectations(&self, header: &JobHeader<'_>, media: &ResolvedMedia, ticket: &JobTicket)
        -> Expectations;
}

pub struct Expectations {
    pub pages: u32,                      // page_count x copies
    pub raster_lines: Option<u64>,       // all pages and copies, if the language counts them
    pub loaded_width_mm: Option<u8>,     // from the device's report only; a dialect says None
}
pub trait ValidatorFactory {
    type Validator: JobValidator;
    fn for_job(&self, expect: &Expectations) -> Result<Self::Validator, ValidationError>;
}

pub struct JobHeader<'a> { pub tag: &'a JobTag, pub page_count: u32, pub page_specs: &'a [RasterSpec] }

pub enum DialectError {
    EmptyPage, BadCopies, UnsupportedInput, UnsupportedMedia, UnsupportedOption,
    WrongResolution { page: u32 }, TooWide { page: u32, max: u32 },
    TooLong { page: u32, max: u32 }, WrongLength { page: u32, required: u32 },
    InvalidEncoding { rule: &'static str },   // pass-through bytes refused
}
pub enum EncodeError { Source(JobSourceError), SpecChanged, BufferTooSmall }
```

`DialectError` converts to `printer_model::FailureKind::Rejected`.
`page_specs` is empty for encoded (pass-through) pages.

`DialectError` is `printer_model::DialectRejection`.

**Divergence from the first version of this spec.** `completion_needs_busy`,
`expectations`, `Expectations`, `ValidatorFactory`, `InvalidEncoding` and the
`command-stream` dependency were added while the session (PRN05) and the gate
(PRN26) were built. The listing above is what is implemented.

`completion_needs_busy` first had a default of `false`. That failed open: a
dialect that forgot it would let an earlier job's "completed" confirm the next
one. Every dialect now has to say.

A symbology is not part of this contract in this effort: barcodes arrive as
rows like everything else (PRN10). Device-rendered barcodes are
`InputForm::Native`, specified only.

## Contract

1. `begin_job` catches every fault that does not need row data. After it
   succeeds, `next` fails only if the job source fails or contradicts its spec.
2. The concatenation of all `Emit::Bytes` does not depend on the sizes of `out`.
3. `boundary` is honest: the engine writes a query only after `Command` or
   `PageEnd`. A dialect whose printer scans binary data for real-time commands
   must disable or escape them (PRN20).
4. `frame_status` consumes at least one byte on `Some(Err(_))`, so garbage
   cannot stall the engine.
5. `interpret` returns the full current status, accumulated across partial
   replies, not the delta.
6. A dialect with `completion: Reported` has a way to produce `PageDone` or
   `JobDone`; one without it never produces either, whatever bytes arrive
   (the toy reads them as `Continue`). The kit sends the printer's completion
   replies (`Fixture::completion_replies`) in every phase to check this. This matters beyond the
   session: only a reported completion confirms a job by itself (PRN09).
7. An encoder that failed stays failed: after any error but `BufferTooSmall`
   (a caller's mistake, nothing moved) every later call returns the same error.
   A panic out of the job source, caught by the caller, also leaves it failed
   (the kit, being `no_std`, cannot check that; the toy's tests do). After `Done`
   every later call says `Done`. So a job with a gap in it is never finished
   and no job is written twice by one encoder. Printing again is a new job that
   the caller asks for; what happens to a job in doubt is the driver's latch
   (PRN02), not the dialect's.

## Changes to the advisor's shape

| Change | Forced by the paper checks |
|---|---|
| `status_model` takes the identity | ESC/POS completion support differs by model |
| `status_request(&mut self, id, phase, out)` | ESC/POS `DLE EOT n` replies are one unlabelled byte; the dialect must remember what it asked |
| `connect_bytes` | ESC/POS automatic status must be switched on per connection |
| `reset_framing`, `frame_status(&mut self)` with `FrameError` | ZPL multi-line replies, ESC/POS mixed unsolicited and solicited bytes |
| `Verdict::Hold` | ZPL and ESC/POS resume a held job after the condition is cleared |
| `Verdict::{Busy, Idle, ReadyForNext, JobDone}` | ZPL infers completion from polls; QL waits between pages; PJL reports job end |
| `Boundary` on each chunk | queries during ESC/POS or ZPL graphics data would corrupt the image |
| `JobHeader` with the tag | PJL job name; ZPL and QL ignore it |

## Fake: the toy language

`ToyDialect` (`testing::toy`, feature `testing`) is a minimal framed language,
specified completely here, with a configurable `StatusModel`. It drives the
branches of PRN05 and gives the conformance kit a second language unrelated to
any real printer. One 40 mm continuous tape, 320 dots wide, 203 dpi, 1 to
10,000 lines a page, model code `0x54`.

Host to printer: `A5 op len_lo len_hi payload[len]`.

| op | payload |
|---|---|
| `Q` query | none |
| `J` job | pages x copies, `u32` LE, at least 1 |
| `P` page | width `u16` LE, height `u16` LE |
| `R` row | `ceil(width / 8)` bytes, bit 7 first |
| `E` end of page | 1 on the last page of the job, else 0 |

A job is `J { P R x height E }`. Printer to host, eight bytes:
`5A model event errors width_mm 00 00 xor-of-the-first-seven`. Events 0..9 are
`Continue, Busy, Idle, PageDone, ReadyForNext, JobDone, Hold, Error, Extend,
Lost`. Error bits: 0 cover open, 1 media out, 2 jam, 3 cooling (a warning).
Any of bits 0..2 makes every event but `Hold` and `Lost` an `Error`. A bad
check byte or first byte costs one byte. An error bit 4..7 is unknown and counts
as an error. The gate also refuses a job whose page count or raster lines differ
from the `Expectations`, and the encoder refuses a source with more or fewer
rows than the accepted page.

`ToyGate` is its `ValidatorFactory`; `toy_reply` builds replies for fakes.
`FaultyDialect` wraps any dialect and makes its encoder fail or lie. Garbage
and partial frames are made by the fake printer that carries the replies
(PRN05).

## Properties

Every dialect runs these from the shared kit, `testing::conformance`: it
describes itself in a `Fixture` (a constructor, the gate, sample pages, sample
replies with their meanings, another model's reply, and an independent command
decoder) and calls `check_dialect`, which returns what was exercised or the
first `Violation`. A fixture with nothing to check is a violation. The kit also
checks that each sample reply means what is claimed, that completion replies
exist exactly when the status model says `Reported`, that another model is told
apart, that impossible jobs are refused, that the gate accepts the encoder's
job and refuses damaged ones and another page count, and that neither the
dialect nor the gate claims a media check. It fails one page at a time (will
not open, changes shape, loses or ends at its first, middle or last row, has a
row over) on the first page and on the last, on the first opening and, with two
copies, on the second: the encoder must stop without ending that copy of the
page and return the same error from then on, however often it is asked
(contract item 7, DI-P7). Under `Reported`, a dialect whose printer says busy
must set `completion_needs_busy`. The fixture lists the completion replies
(`CompletionReplies::Sends`) or states `PrinterHasNone`; an empty list is
refused. The kit runs DI-P1 to DI-P7. DI-P8 is run in part (page counts, not
raster lines, which not every gate counts) and DI-P9 not at all: it cannot know
a dialect's unknown bits. Both are shown on the toy only, and each dialect owes
its own tests of them.
`ToyDialect` and `Ql800` pass it; broken dialects, one per check, are rejected.

| ID | Property | Mutant it kills |
|---|---|---|
| DI-P1 | job bytes are identical for any `out` sizes >= `MIN_CHUNK` | resets the row index per call |
| DI-P2 | framing any chunking of a reply stream yields the same frames | assumes a whole frame per read |
| DI-P3 | `frame_status` never returns `consumed > len`, and errors consume >= 1 | returns 0 on garbage |
| DI-P4 | `Command`/`PageEnd` boundaries fall only between commands, per the dialect's decoder | marks every chunk `Command` |
| DI-P5 | `status_request` returns `None` in phases the `StatusModel` forbids | ignores the phase |
| DI-P6 | a failed encoder stays failed | forgets the failure |
| DI-P7 | a page with more or fewer rows than accepted never becomes a job | ignores leftover rows |
| DI-P8 | the gate accepts only the expected pages and lines | ignores the line count |
| DI-P9 | an error the dialect does not know is still an error | ignores unknown bits |

Each is shown on the toy in `src/property_tests.rs`, with its mutant behind a
`cfg(test)` switch that no build of a dependent can reach
(`tests/no_test_hooks.rs`).

## Fuzz, hostile, proofs, coverage

- E4 (in each dialect's tests): `frame_status`/`interpret` on arbitrary bytes;
  10,000 iterations, 4 KiB, 1 MiB heap; progress is asserted per frame.
- Hostile: empty input, one byte at a time, 64 KiB without a frame end, a job
  source that changes width between openings.
- No proofs here beyond the dialects' own (`not-yet-provable`: trait crate).
  Coverage 95%.
