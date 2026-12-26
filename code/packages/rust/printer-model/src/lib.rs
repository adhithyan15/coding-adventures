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
//! | [`PrinterCapabilities`] | what can this printer do |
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

mod caps;
pub mod compact;
mod device;
mod job;
mod label;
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
pub use job::{ByteSource, DeviceJob, JobSourceError, PageData};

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

/// Test-only switches, each bringing back one bug. Production always uses
/// [`Switches::SOUND`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Switches {
    pub swap_sides_orientation: bool,
    pub trust_length: bool,
    pub last_severity_wins: bool,
    pub no_cleared: bool,
    pub lowercase_alias: bool,
    pub delta_by_age: bool,
    pub apply_drops_system: bool,
    pub ready_when_stale: bool,
    pub drop_unmapped: bool,
    pub decode_keeps_reserved: bool,
}

impl Switches {
    pub(crate) const SOUND: Switches = Switches {
        swap_sides_orientation: false,
        trust_length: false,
        last_severity_wins: false,
        no_cleared: false,
        lowercase_alias: false,
        delta_by_age: false,
        apply_drops_system: false,
        ready_when_stale: false,
        drop_unmapped: false,
        decode_keeps_reserved: false,
    };
}

#[cfg(test)]
mod property_tests;

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
