//! The seam between the job owner and a printer driver.
//!
//! ```text
//!   start  (preflight, no job byte)
//!     │
//!   step, step, step ...  ──► Finished(Printed | Sent | Failed | InDoubt)
//! ```
//!
//! | Outcome | What it means |
//! |---|---|
//! | `Printed` | the device itself reported completion |
//! | `Sent` | every byte was accepted; **not** proof of printing |
//! | `Failed` | it did not work, and why is known |
//! | `InDoubt` | it may or may not be on paper; never retried |

// A status is kept inline (PrinterStatus is a few hundred bytes): jobs finish
// rarely, and an outcome must be constructible without allocating.
#![allow(clippy::large_enum_variant, clippy::result_large_err)]

use alloc::boxed::Box;

use device_identity::{DeviceIdentity, DeviceMode};
use device_link::{ByteLink, ConnectError, LinkError, Progress};
use mono_clock::Wait;

use crate::{DeviceJob, JobTag, JobTicket, PrinterCapabilities, PrinterStatus, VendorStatus};

/// Why a dialect refused a job before any byte was sent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DialectRejection {
    EmptyPage,
    BadCopies,
    UnsupportedInput,
    UnsupportedMedia,
    UnsupportedOption,
    WrongResolution {
        page: u32,
    },
    TooWide {
        page: u32,
        max: u32,
    },
    TooLong {
        page: u32,
        max: u32,
    },
    WrongLength {
        page: u32,
        required: u32,
    },
    /// The encoder's own output failed the second-opinion validator. A bug in
    /// this stack, caught before anything was sent.
    InvalidEncoding {
        rule: &'static str,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FailureKind {
    PreviousJobInDoubt,
    DeadlinePassed,
    Rejected(DialectRejection),
    Unreachable,
    NotReady,
    WrongMedia,
    WrongModel,
    WrongMode(DeviceMode),
    /// The job's own page source failed before any byte was sent.
    JobSource,
    ReportedByDevice,
    Cancelled,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Failure {
    pub kind: FailureKind,
    /// Any job byte was handed to the link: paper may show partial output.
    pub effect_started: bool,
    /// Counting copies.
    pub pages_completed: u32,
    pub status: Option<PrinterStatus>,
}

impl Failure {
    /// A failure with no effect.
    pub fn before_effect(kind: FailureKind, status: Option<PrinterStatus>) -> Self {
        Failure {
            kind,
            effect_started: false,
            pages_completed: 0,
            status,
        }
    }
}

/// A failure from [`PrintDevice::start`]; `effect_started` is false.
pub type StartError = Failure;

/// Why nobody knows whether it printed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Doubt {
    Write {
        error: LinkError,
        progress: Progress,
    },
    Read(LinkError),
    NoCompletion,
    BadStatus,
    TurnedOff,
    Deadline,
    HeldByDevice,
    JobSource,
    Encoder,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum JobOutcome {
    Printed,
    Sent,
    Failed(Failure),
    InDoubt(Doubt),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeviceError {
    Busy,
    Disconnected,
    Timeout,
    Protocol,
    Unsupported,
    Os(i64),
}

impl From<LinkError> for DeviceError {
    fn from(e: LinkError) -> Self {
        match e {
            LinkError::Busy => DeviceError::Busy,
            LinkError::Timeout => DeviceError::Timeout,
            LinkError::Disconnected | LinkError::Closed => DeviceError::Disconnected,
            LinkError::Os(code) => DeviceError::Os(code),
            LinkError::Unsupported | LinkError::AccessDenied => DeviceError::Unsupported,
            LinkError::Protocol | LinkError::TooLarge => DeviceError::Protocol,
        }
    }
}

/// `Finished` is reported once, then `Idle`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Step {
    Idle,
    Working,
    Finished(JobOutcome),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Reconcile {
    Unknown,
    StillRunning,
    Finished(JobOutcome),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CancelOutcome {
    Cancelled,
    Requested,
    TooLate,
    NoJob,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConnectionKind {
    Discovered,
    Opened { epoch: u32 },
    Lost { epoch: u32 },
    WrongMode(DeviceMode),
    Removed,
}

/// What a driver emits, untimed. The job owner stamps and publishes it.
#[derive(Clone, PartialEq, Eq, Debug)]
#[allow(clippy::large_enum_variant)] // the frame is inline on purpose
pub enum DeviceSignal {
    /// Only when it differs from the last one.
    Status(PrinterStatus),
    PageDone {
        page: u32,
        copy: u16,
    },
    Held(PrinterStatus),
    Resumed,
    VendorFrame(VendorStatus),
    Connection(ConnectionKind),
}

/// One printer, as the job owner sees it.
///
/// ## The latch every driver keeps
///
/// A driver sets [`needs_acknowledgement`](PrintDevice::needs_acknowledgement)
/// when:
///
/// * a job ends `InDoubt` (a page that fails once anything may have been sent
///   is one such end);
/// * a job is cancelled after anything may have been sent (`effect_started` is
///   true);
/// * [`reconcile`](PrintDevice::reconcile) answers with an in-doubt outcome.
///
/// Only [`acknowledge_in_doubt`](PrintDevice::acknowledge_in_doubt), called
/// after that outcome has been delivered, clears it. An acknowledgement given
/// earlier does not: the latch is set again on delivery. While it is set,
/// `start` answers `PreviousJobInDoubt`.
pub trait PrintDevice {
    fn identity(&self) -> &DeviceIdentity;
    fn capabilities(&self) -> &PrinterCapabilities;
    /// A solicited status query. `Busy` when the device may not be asked now.
    fn status(&mut self, wait: Wait) -> Result<PrinterStatus, DeviceError>;
    /// Preflight: sends no job byte and has no physical effect. `limit` bounds
    /// the whole job.
    fn start(
        &mut self,
        job: &mut dyn DeviceJob,
        ticket: &JobTicket,
        limit: Wait,
    ) -> Result<(), StartError>;
    /// Drives the started job by a bounded amount. Pass the same job again.
    fn step(&mut self, job: &mut dyn DeviceJob, wait: Wait) -> Step;
    fn drain_events(&mut self, out: &mut dyn FnMut(DeviceSignal));
    fn reconcile(&mut self, tag: &JobTag, wait: Wait) -> Result<Reconcile, DeviceError>;
    fn cancel(&mut self) -> Result<CancelOutcome, DeviceError>;
    /// True after an in-doubt job until [`Self::acknowledge_in_doubt`].
    fn needs_acknowledgement(&self) -> bool;
    fn acknowledge_in_doubt(&mut self);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Match {
    No,
    ByFamily,
    ByCommandSet,
    ExactModel,
    WrongMode { hint: &'static str },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpenError {
    NoLink(ConnectError),
    NotAPrinter(DeviceMode),
    NotSupported,
    Session(DeviceError),
}

/// Opens the link a driver needs; transports implement it.
pub trait LinkOpener {
    fn open_bytes(&mut self, id: &DeviceIdentity) -> Result<Box<dyn ByteLink>, OpenError>;
}

/// What a driver adapter implements.
pub trait DriverFactory {
    fn name(&self) -> &'static str;
    fn probe(&self, id: &DeviceIdentity) -> Match;
    fn open(
        &mut self,
        id: &DeviceIdentity,
        links: &mut dyn LinkOpener,
    ) -> Result<Box<dyn PrintDevice>, OpenError>;
}
