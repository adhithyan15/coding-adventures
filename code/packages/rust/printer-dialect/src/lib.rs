//! # printer-dialect
//!
//! What differs between byte-stream printer languages (raster languages,
//! ESC/POS, ZPL, PCL): how a job is encoded and what a reply means
//! (specs `code/specs/PRN03-printer-dialect.md` and, for the validator seam,
//! `PRN26-printer-language-parsers.md`).
//!
//! A dialect is **pure**: no I/O, no clock, no link. One engine
//! (`print-session`) moves the bytes and asks the dialect what they mean:
//!
//! ```text
//!   job pages ──► JobEncoder ──bytes──► engine ──► link
//!                                   ▲
//!                  JobValidator ◄───┘ (a second opinion on every byte)
//!   reply bytes ──► frame_status ──► interpret ──► Verdict
//! ```
//!
//! ## Two writers, one job
//!
//! The encoder that writes a job can be wrong. So every job is also *read* by
//! a validator written separately from it, built through an injected
//! [`ValidatorFactory`]: once as a dry run before anything is sent, and again
//! chunk by chunk while sending.

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

/// A deliberate defect, named in `flaws.rs`, that the unit tests switch on to
/// show that a property would notice it. Outside `cfg(test)` it is `false`.
// Unused when the library is built without its fakes.
#[allow(unused_macros)]
macro_rules! flawed {
    ($name:ident) => {{
        #[cfg(test)]
        let on = crate::flaws::current().$name;
        #[cfg(not(test))]
        let on = false;
        on
    }};
}

#[cfg(test)]
extern crate std;

// Generated from the manifest and not edited by hand.
#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;

#[cfg(feature = "testing")]
pub mod testing;

#[cfg(test)]
mod flaws;
#[cfg(test)]
mod property_tests;

use command_stream::validate::{JobValidator, ValidationError};
use print_raster::RasterSpec;
use printer_model::{
    DeviceIdentity, DeviceJob, DialectRejection, JobSourceError, JobTag, JobTicket,
    PrinterCapabilities, PrinterStatus, StatusModel,
};

pub use print_media::ResolvedMedia;

/// The smallest output buffer an encoder or a status query is given.
pub const MIN_CHUNK: usize = 512;

/// Why a job cannot be encoded at all.
pub type DialectError = DialectRejection;

/// Where in a job the engine is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JobPhase {
    Idle,
    Preflight,
    Sending { page: u32 },
    Awaiting { page: u32, final_page: bool },
}

/// One step of framing a reply stream. `consumed == 0` with `None` means
/// "need more bytes": the engine keeps them and offers them again.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Framed<F> {
    pub consumed: usize,
    pub frame: Option<Result<F, FrameError>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameError {
    Unrecognised,
    Unexpected,
    TooLong,
}

/// What a reply means for the running job.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// Nothing decided.
    Continue,
    Busy,
    Idle,
    /// One page or copy reported complete.
    PageDone,
    /// The device will accept the next page.
    ReadyForNext,
    JobDone,
    /// Stopped by something the operator can clear; the job is kept.
    Hold,
    /// The device dropped or damaged the job.
    Error,
    /// A known long pause; lengthen the deadline.
    Extend,
    /// The device announced it is going away.
    Lost,
}

/// Whether a reply came from the model this dialect drives. Another model may
/// take the same commands and print something else, so the engine refuses a
/// job ([`printer_model::FailureKind::WrongModel`]) rather than hope.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModelMatch {
    /// The reply says it is the expected model.
    Expected,
    /// The reply says it is something else.
    Other,
    /// The language's replies do not say.
    Unstated,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Report {
    pub status: PrinterStatus,
    pub verdict: Verdict,
    /// Not optional: every dialect has to say what it knows.
    pub model: ModelMatch,
}

/// What may be written after a chunk.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Boundary {
    /// Nothing else may be written here.
    MidCommand,
    /// A real-time query may be inserted here.
    Command,
    PageEnd {
        page: u32,
        copy: u16,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Emit {
    Bytes { len: usize, boundary: Boundary },
    Done,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EncodeError {
    Source(JobSourceError),
    /// A page changed shape since the job was accepted.
    SpecChanged,
    BufferTooSmall,
}

pub trait JobEncoder {
    /// Writes the next piece of the job into `out` (at least [`MIN_CHUNK`]),
    /// pulling rows from `job` as needed. Never buffers a whole job.
    ///
    /// DI-P6: after any error but [`EncodeError::BufferTooSmall`] every later
    /// call returns that same error, and after [`Emit::Done`] every later call says `Done`. An
    /// encoder never resumes past a gap and never writes a job twice. This
    /// holds too for a panic out of the job source that the caller catches:
    /// mark the encoder failed before calling the source and clear the mark
    /// after, as `testing::toy::ToyEncoder` does. The kit is `no_std` and
    /// cannot check this; each dialect tests it.
    fn next(&mut self, job: &mut dyn DeviceJob, out: &mut [u8]) -> Result<Emit, EncodeError>;
}

/// What a dialect may know about a job before the first byte.
pub struct JobHeader<'a> {
    pub tag: &'a JobTag,
    pub page_count: u32,
    /// One per page; empty for pass-through pages.
    pub page_specs: &'a [RasterSpec],
}

/// What the finished job must contain, for the validator and the engine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Expectations {
    /// Pages times copies.
    pub pages: u32,
    /// Raster lines over all pages, if the language counts them.
    pub raster_lines: Option<u64>,
    /// What the device says is loaded, if it could be asked. Only the
    /// device's report may set it: a dialect returns `None` from
    /// [`StreamDialect::expectations`] and the engine fills it in. The chosen
    /// medium's width is not a report, and would let the gate claim a media
    /// check (`media_checked`) that nobody made.
    pub loaded_width_mm: Option<u8>,
}

/// Makes the second-opinion validator. Injected into the engine.
pub trait ValidatorFactory {
    type Validator: JobValidator;
    fn for_job(&self, expect: &Expectations) -> Result<Self::Validator, ValidationError>;
}

pub trait StreamDialect {
    type Frame;
    type Encoder: JobEncoder;

    fn name(&self) -> &'static str;
    /// Whether a "completed" report counts only after the device reported,
    /// for this job, that it began to print ([`Verdict::Busy`]). A second
    /// guard against believing an earlier job's completion.
    ///
    /// Required, like [`Report::model`]: a default of `false` would fail open.
    /// Say `false` only for a printer that never reports being busy.
    fn completion_needs_busy(&self) -> bool;
    fn capabilities(&self, id: &DeviceIdentity) -> PrinterCapabilities;
    fn status_model(&self, id: &DeviceIdentity) -> StatusModel;

    /// Sent once when a link opens. No physical effect. May be empty.
    fn connect_bytes(&self, id: &DeviceIdentity) -> &[u8];
    /// Writes the next status query of the current round, or `None` when the
    /// round is over or no query may be sent in this phase.
    fn status_request(
        &mut self,
        id: &DeviceIdentity,
        phase: JobPhase,
        out: &mut [u8],
    ) -> Option<usize>;
    /// Starts a query round.
    fn reset_framing(&mut self);
    /// Looks for one frame at the front of `bytes`.
    fn frame_status(&mut self, bytes: &[u8]) -> Framed<Self::Frame>;
    /// The full current status and what it means now.
    fn interpret(&mut self, frame: &Self::Frame, phase: JobPhase) -> Report;

    /// Refuses everything that can be refused before the first job byte.
    fn begin_job(
        &mut self,
        header: &JobHeader<'_>,
        media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Result<Self::Encoder, DialectError>;

    /// What the job [`begin_job`](Self::begin_job) accepted must contain.
    fn expectations(
        &self,
        header: &JobHeader<'_>,
        media: &ResolvedMedia,
        ticket: &JobTicket,
    ) -> Expectations;
}

/// [`StreamDialect::completion_needs_busy`] has no default: a dialect that
/// forgot it would let an earlier job's "completed" confirm this one. This
/// compiles:
///
/// ```
/// # use printer_dialect::*;
/// # use printer_model::*;
/// struct D;
/// struct E;
/// # impl JobEncoder for E {
/// #     fn next(&mut self, _: &mut dyn DeviceJob, _: &mut [u8]) -> Result<Emit, EncodeError> {
/// #         Ok(Emit::Done)
/// #     }
/// # }
/// impl StreamDialect for D {
///     type Frame = ();
///     type Encoder = E;
///     fn completion_needs_busy(&self) -> bool { true }
/// #   fn name(&self) -> &'static str { "d" }
/// #   fn capabilities(&self, _: &DeviceIdentity) -> PrinterCapabilities { unimplemented!() }
/// #   fn status_model(&self, _: &DeviceIdentity) -> StatusModel { unimplemented!() }
/// #   fn connect_bytes(&self, _: &DeviceIdentity) -> &[u8] { &[] }
/// #   fn status_request(&mut self, _: &DeviceIdentity, _: JobPhase, _: &mut [u8]) -> Option<usize> { None }
/// #   fn reset_framing(&mut self) {}
/// #   fn frame_status(&mut self, _: &[u8]) -> Framed<()> { unimplemented!() }
/// #   fn interpret(&mut self, _: &(), _: JobPhase) -> Report { unimplemented!() }
/// #   fn begin_job(&mut self, _: &JobHeader<'_>, _: &ResolvedMedia, _: &JobTicket) -> Result<E, DialectError> { unimplemented!() }
/// #   fn expectations(&self, _: &JobHeader<'_>, _: &ResolvedMedia, _: &JobTicket) -> Expectations { unimplemented!() }
/// }
/// ```
///
/// The same without that one method does not:
///
/// ```compile_fail,E0046
/// # use printer_dialect::*;
/// # use printer_model::*;
/// struct D;
/// struct E;
/// # impl JobEncoder for E {
/// #     fn next(&mut self, _: &mut dyn DeviceJob, _: &mut [u8]) -> Result<Emit, EncodeError> {
/// #         Ok(Emit::Done)
/// #     }
/// # }
/// impl StreamDialect for D {
///     type Frame = ();
///     type Encoder = E;
/// #   fn name(&self) -> &'static str { "d" }
/// #   fn capabilities(&self, _: &DeviceIdentity) -> PrinterCapabilities { unimplemented!() }
/// #   fn status_model(&self, _: &DeviceIdentity) -> StatusModel { unimplemented!() }
/// #   fn connect_bytes(&self, _: &DeviceIdentity) -> &[u8] { &[] }
/// #   fn status_request(&mut self, _: &DeviceIdentity, _: JobPhase, _: &mut [u8]) -> Option<usize> { None }
/// #   fn reset_framing(&mut self) {}
/// #   fn frame_status(&mut self, _: &[u8]) -> Framed<()> { unimplemented!() }
/// #   fn interpret(&mut self, _: &(), _: JobPhase) -> Report { unimplemented!() }
/// #   fn begin_job(&mut self, _: &JobHeader<'_>, _: &ResolvedMedia, _: &JobTicket) -> Result<E, DialectError> { unimplemented!() }
/// #   fn expectations(&self, _: &JobHeader<'_>, _: &ResolvedMedia, _: &JobTicket) -> Expectations { unimplemented!() }
/// }
/// ```
pub struct CompletionNeedsBusyIsRequired;

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
