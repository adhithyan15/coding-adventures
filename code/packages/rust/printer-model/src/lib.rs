//! # printer-model
//!
//! What every printer looks like from above, whatever language it speaks
//! (specs `code/specs/PRN02-printer-model.md` and
//! `code/specs/DIO09-compact-status-bitsets.md`).
//!
//! ## What is here
//!
//! | Module | Answers |
//! |---|---|
//! | status | is it ready, and if not why ([`PrinterStatus`]) |
//! | label | which job does this printed code belong to ([`LabelId`]) |
//! | ticket | how should a job be printed ([`JobTicket`]) |
//! | [`compact`] | the same status in a dozen bytes |
//!
//! | [`PrinterCapabilities`] | what can this printer do ([`merge`]) |
//! | [`PrintEvent`] | what is published about devices and jobs |
//! | [`DeviceJob`] | the device-ready pages of one job |
//! | [`PrintDevice`] | the seam every driver implements |
//!
//! ## The effect line
//!
//! The one rule that matters for paper: from the first job byte handed to a
//! link, a failure the device did not report itself is **in doubt**, not
//! failed, and nothing retries it ([`JobOutcome`]).
//!
//! ## Three kinds of answer
//!
//! A device that says nothing is neither ready nor broken. Everything here
//! keeps "unknown" apart from "good": [`DeviceState::Unknown`] is not ready,
//! and in the compact form a good condition has its own bit which silence
//! leaves at 0.

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

// Generated from the manifest and not edited by hand (hence `rustfmt::skip`:
// the file must stay byte-identical to the generator's output).
#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;

/// Is the named deliberate defect switched on?
///
/// Each numbered property must be able to fail, so the crate's own unit tests
/// can bring back one bug at a time (see `flaws.rs`). Outside `cfg(test)` this
/// expands to the constant `false`: the list of defects and the switch do not
/// exist in the library anyone else builds, and no feature can turn them on.
macro_rules! flawed {
    ($name:ident) => {{
        #[cfg(test)]
        let on = crate::flaws::is_on(crate::flaws::Flaw::$name);
        #[cfg(not(test))]
        let on = false;
        on
    }};
}

#[cfg(test)]
extern crate std;

mod caps;
pub mod compact;
mod device;
mod events;
mod job;
mod label;
mod merge;
mod status;
mod ticket;

#[cfg(feature = "testing")]
pub mod testing;

pub use caps::{
    Completion, CustomRange, CutSupport, DocumentFormat, FeatureSet, InputForm, MediaSupport,
    NativeFeatures, PageFlow, PrinterCapabilities, RasterAccept, StatusModel,
};
pub use device::{
    CancelOutcome, ConnectionKind, DeviceError, DeviceSignal, DialectRejection, Doubt,
    DriverFactory, Failure, FailureKind, JobOutcome, LinkOpener, Match, OpenError, PrintDevice,
    Reconcile, StartError, Step,
};
pub use device_identity::{
    BoundedText, DeviceAddress, DeviceIdentity, DeviceMode, Redacted, UsbIds,
};
pub use events::{
    ConfirmSource, DeviceKey, DeviceKeyError, JobKey, JobKind, PrintEvent, MAX_DEVICE_KEY,
};
pub use job::{ByteSource, DeviceJob, JobSourceError, PageData};
pub use merge::{merge, CapabilityReport};

pub use label::{JobTag, JobTagError, LabelId, LabelIdError, LabelText};
pub use print_media as media;
pub use status::{
    diff_status, BoundedBytes, DeviceKind, DeviceState, PrinterStatus, Reason, ReasonKind,
    ReasonList, Severity, VendorStatus, MAX_REASONS,
};
pub use ticket::{
    ColorMode, CutChoice, Finishing, JobTicket, Quality, TicketError, VendorOptions, MAX_COPIES,
    MAX_VENDOR_KEY, MAX_VENDOR_OPTIONS, MAX_VENDOR_VALUE,
};

#[cfg(test)]
mod flaws;
#[cfg(test)]
mod property_tests;

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
