//! Which printer is attached, what state it is in, and what would fix it.
//!
//! Every host has the same question and can gather the same facts without any
//! printer-specific code:
//!
//! ```text
//!   USB descriptors ─┐
//!   1284 device ID  ─┼─► probe() ─► kind + advice + can_print ─► caller decides
//!   status reply    ─┘      ▲
//!                        MODELS table (everything model-specific lives here)
//! ```
//!
//! The rule for hosts: **gather facts, move bytes, and hold no printer logic
//! of your own.** The answer is made of typed values ([`Kind`], [`Advice`],
//! [`Problem`]); the caller owns every word a person reads.
//!
//! # The decision, for one device
//!
//! "Ours" means the maker whose printers the [`MODELS`] table lists. A model
//! is known by its product id, or by the model its device ID names, which is
//! only ever *compared* with the table ([`device_identity::ModelKey`]).
//!
//! | looks like                                             | answer            |
//! |--------------------------------------------------------|-------------------|
//! | a hub                                                  | ignored           |
//! | ours, known model, and its two names disagree          | conflicting       |
//! | ours, known model, device ID cut or unreadable         | conflicting       |
//! | ours, a disk and no printer interface                  | wrong mode        |
//! | ours, a printable model, no printer interface          | needs attention   |
//! | ours, a printable model                                | supported / needs attention |
//! | ours, a printable model, reply names another model     | conflicting       |
//! | ours, a model known by name only                       | unsupported       |
//! | anything else with a printer interface or a device ID  | unsupported       |
//! | anything else                                          | not a printer     |
//!
//! Anything unclear is refused: no dialect is chosen. That includes two or
//! more printable models at once, which gives [`Kind::Several`]; a host that
//! wants to let the person choose asks [`probe_each`] and calls [`probe`] with
//! the one device.
//!
//! # Read only
//!
//! [`probe`] does no I/O. [`probe_asking`] may send one thing, a
//! [`StatusQuery`], through a [`StatusPort`]. The query's bytes are fixed and
//! its value cannot be made outside this crate, so there is no way to ask this
//! crate to send anything that prints, feeds, cuts or changes a setting.
//!
//! # Privacy
//!
//! There is no field for a serial number, and no model text from a device is
//! in any answer except inside a name that passed
//! [`device_identity::admit_name`]. That name is a [`BoundedText`], which
//! `Debug` does not print.

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

/// `true` while a unit test has switched a deliberate defect on, so that it can
/// show that a property would notice it. Outside `cfg(test)` it is `false`.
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
#[cfg(test)]
mod flaws;
#[cfg(test)]
mod property_tests;

// Generated from the manifest and not edited by hand.
#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;

mod advice;
mod query;
pub mod testing;

use alloc::vec;
use alloc::vec::Vec;

use brother_ql_raster::{
    media_continuous, parse_status, to_printer_status, MediaKind, ModelLimits, Phase, QlStatus,
    StatusKind, MODEL_QL800, USB_PRODUCT_PRINTER, USB_PRODUCT_STORAGE, USB_VENDOR,
};
use device_identity::{admit_name, parse_device_id, parse_device_id_response, DeviceId1284};

pub use advice::{Advice, FileModeStep, Problem};
/// The type of the names in [`Advice`] and in [`UsbFacts`].
pub use device_identity::BoundedText;
pub use query::{
    probe_asking, DrainLimit, Drained, QueryError, StatusPort, StatusQuery, DRAIN_LIMIT,
};

/// USB interface class numbers (USB-IF "Defined Class Codes").
pub const CLASS_PRINTER: u8 = 7;
pub const CLASS_MASS_STORAGE: u8 = 8;
pub const CLASS_HUB: u8 = 9;
/// The one subclass the printer class defines.
const SUBCLASS_PRINTER: u8 = 1;

/// The raster language of the only models we can print to.
pub const DIALECT_QL: &str = "brother-ql-raster";

/// The model named for a disk of a known maker whose model cannot be told.
const UNKNOWN_MODEL: &str = "unknown";

/// The facts a host gathers. They are the hardware port's own types, so what a
/// port returns goes straight into [`probe`], and their `Debug` hides what a
/// device said about itself.
pub use host_ports::{DeviceIdBytes, Interface, StatusBytes, UsbFacts};

/// Why a device cannot be used.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    /// A printer we do not know.
    UnknownPrinter,
    /// A printer we know by name but cannot print to yet.
    NotYetSupported,
    /// Not a printer at all.
    NotAPrinter,
    /// What it says about itself does not agree with itself.
    Conflicting,
}

/// A mode in which a printer is present but cannot print.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// It poses as a USB disk.
    FileTransfer,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Kind {
    None,
    Supported {
        model: &'static str,
        dialect: &'static str,
        /// True only when a status reply was read and it was clean.
        ready: bool,
        /// The width of the loaded continuous roll, when a reply said so.
        roll_mm: Option<u8>,
    },
    WrongMode {
        model: &'static str,
        mode: Mode,
    },
    NeedsAttention {
        model: &'static str,
        problems: Vec<Problem>,
    },
    Unsupported {
        vendor: u16,
        product: u16,
        why: Why,
    },
    /// Two or more printers we could drive: which one is meant is not known.
    Several {
        count: usize,
    },
}

impl Kind {
    /// The stable name of the state, for hosts that speak JSON.
    pub const fn code(&self) -> &'static str {
        match self {
            Kind::None => "none",
            Kind::Supported { .. } => "supported",
            Kind::WrongMode { .. } => "wrong_mode",
            Kind::NeedsAttention { .. } => "needs_attention",
            Kind::Unsupported { .. } => "unsupported",
            Kind::Several { .. } => "several",
        }
    }

    /// The model, from our table, when we know it.
    pub const fn model(&self) -> Option<&'static str> {
        match self {
            Kind::Supported { model, .. }
            | Kind::WrongMode { model, .. }
            | Kind::NeedsAttention { model, .. } => Some(model),
            Kind::None | Kind::Unsupported { .. } | Kind::Several { .. } => None,
        }
    }
}

/// What a host learns: the state, and what would fix it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Report {
    pub kind: Kind,
    /// What to do, in order.
    pub advice: Vec<Advice>,
    /// Whether the host may try to print. The print session still asks the
    /// printer for its status before sending a single job byte.
    pub can_print: bool,
    /// Which entry of the input this is about.
    pub device: Option<usize>,
}

/// One printer model. Everything that differs between printers is here.
#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub name: &'static str,
    pub printer_product: u16,
    /// The product id it shows in file-transfer mode, if known.
    pub storage_product: Option<u16>,
    /// Seen on real hardware by us. If not, the id comes from public driver
    /// tables and may be wrong.
    pub verified: bool,
    /// We have an encoder that is meant for it.
    pub printable: bool,
    /// How to leave file-transfer mode.
    pub leave_file_mode: &'static [FileModeStep],
}

const HOLD_BUTTON: &[FileModeStep] = &[FileModeStep::HoldEditorLiteButton, FileModeStep::Reconnect];

/// The models we know by name. All are of one maker (vendor `0x04F9`).
pub const MODELS: [Model; 3] = [
    Model {
        name: "QL-800",
        printer_product: USB_PRODUCT_PRINTER,
        storage_product: Some(USB_PRODUCT_STORAGE),
        verified: true,
        printable: true,
        leave_file_mode: HOLD_BUTTON,
    },
    Model {
        name: "QL-810W",
        printer_product: 0x209C,
        storage_product: None,
        verified: false,
        printable: false,
        leave_file_mode: HOLD_BUTTON,
    },
    Model {
        name: "QL-820NWB",
        printer_product: 0x209D,
        storage_product: None,
        verified: false,
        printable: false,
        leave_file_mode: HOLD_BUTTON,
    },
];

/// For a disk of our maker whose model we cannot tell.
const ANY_FILE_MODE: &[FileModeStep] = &[FileModeStep::TurnOffFileMode, FileModeStep::Reconnect];

/// The answer for all the attached devices.
pub fn probe(devices: &[UsbFacts]) -> Report {
    let count = candidates(devices).len();
    if count > 1 && !flawed!(first_of_several_picked) {
        let kind = Kind::Several { count };
        return report(kind, vec![Advice::ConnectOnlyOne]);
    }
    probe_each(devices)
        .into_iter()
        // `min_by_key` keeps the first of equals.
        .min_by_key(rank)
        .unwrap_or_else(nothing)
}

/// One report for every device that is not a hub, in input order, for a host
/// that lets the person choose.
pub fn probe_each(devices: &[UsbFacts]) -> Vec<Report> {
    devices
        .iter()
        .enumerate()
        .filter(|(_, d)| !is_hub(d))
        .map(|(at, d)| {
            let mut report = probe_one(d);
            report.device = Some(at);
            report
        })
        .collect()
}

/// The places of the devices that are a printable model in printer mode.
fn candidates(devices: &[UsbFacts]) -> Vec<usize> {
    devices
        .iter()
        .enumerate()
        .filter(|(_, d)| !is_hub(d))
        .filter(|(_, d)| matches!(assess(d, device_id(d).as_ref()), Face::Printable(_)))
        .map(|(at, _)| at)
        .collect()
}

/// Lower is more useful to the person.
fn rank(report: &Report) -> u8 {
    match report.kind {
        Kind::Supported { ready: true, .. } => 0,
        Kind::Supported { .. } => 1,
        Kind::NeedsAttention { .. } => 2,
        Kind::WrongMode { .. } => 3,
        Kind::Unsupported { why, .. } => match why {
            Why::NotYetSupported => 4,
            Why::Conflicting => 5,
            Why::UnknownPrinter => 6,
            Why::NotAPrinter => 7,
        },
        Kind::Several { .. } | Kind::None => 8,
    }
}

/// The one place a report is put together.
fn report(kind: Kind, advice: Vec<Advice>) -> Report {
    Report {
        can_print: matches!(kind, Kind::Supported { .. }),
        kind,
        advice,
        device: None,
    }
}

fn nothing() -> Report {
    report(Kind::None, vec![Advice::ConnectPrinter])
}

fn is_hub(d: &UsbFacts) -> bool {
    d.class == CLASS_HUB
        || (!d.interfaces.is_empty() && d.interfaces.iter().all(|i| i.class == CLASS_HUB))
}

fn has(d: &UsbFacts, class: u8) -> bool {
    d.class == class || d.interfaces.iter().any(|i| i.class == class)
}

/// The keys that show an answer begins with text, not a length.
const TEXT_KEYS: [&str; 15] = [
    "MFG:",
    "MANUFACTURER:",
    "MDL:",
    "MODEL:",
    "CMD:",
    "COMMAND SET:",
    "CLS:",
    "CLASS:",
    "DES:",
    "DESCRIPTION:",
    "CID:",
    "COMPATIBLEID:",
    "SN:",
    "SERN:",
    "SERIALNUMBER:",
];

/// The parsed device ID. A host hands over either the framed answer (two
/// length bytes, big end first, then the text) or the text alone.
///
/// ```text
///   first byte below 0x20          a length: parse the framed answer
///   starts with a key we know      text
///   anything else                  the two bytes may be a long length
///                                  (0x2000 or more), so it counts as text
///                                  only if it names a model and reading it
///                                  as framed names no other; else framed
/// ```
///
/// A long header read as framed announces more than arrived, so the answer is
/// marked cut, and a cut answer without a model is refused.
fn device_id(d: &UsbFacts) -> Option<DeviceId1284> {
    let raw = d.device_id.as_ref()?.expose_with_serial();
    let framed = || parse_device_id_response(raw).ok();
    if raw.first().is_some_and(|&first| first < 0x20) {
        return framed();
    }
    // Some hosts hand over the whole zero-filled transfer buffer.
    let end = raw.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    let text = &raw[..end];
    let read = parse_device_id(text).ok();
    let known = TEXT_KEYS.iter().any(|key| {
        text.get(..key.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(key.as_bytes()))
    });
    if known {
        return read;
    }
    let behind_header = text
        .get(2..)
        .and_then(|body| parse_device_id(body).ok())
        .and_then(|id| id.model_key);
    let named = read.as_ref().and_then(|id| id.model_key.as_ref());
    match named {
        Some(named) if behind_header.as_ref().is_none_or(|other| other == named) => read,
        _ => framed(),
    }
}

/// What one device is, before its status reply is read.
enum Face {
    Conflicting,
    FileMode(Option<&'static Model>),
    NoInterface(&'static Model),
    Printable(&'static Model),
    NotYet(&'static Model),
    Other { printer: bool },
}

fn assess(d: &UsbFacts, id: Option<&DeviceId1284>) -> Face {
    let printer_face = has(d, CLASS_PRINTER);
    let other = Face::Other {
        printer: printer_face || id.is_some(),
    };
    if d.vendor != USB_VENDOR && !flawed!(any_vendor_is_ours) {
        return other;
    }
    let by_product = MODELS
        .iter()
        .find(|m| m.printer_product == d.product || m.storage_product == Some(d.product));
    let named = id.and_then(|i| i.model_key.as_ref());
    let by_name = named.and_then(|key| MODELS.iter().find(|m| key.matches(m.name)));
    let storage_id = by_product.is_some_and(|m| m.storage_product == Some(d.product));
    let disk = storage_id || has(d, CLASS_MASS_STORAGE);
    // The product id says one model and the device ID names another, or one
    // we have never heard of.
    let names_disagree = by_product
        .zip(named)
        .is_some_and(|(m, key)| !key.matches(m.name));
    let model = by_product.or(by_name);
    // A known model, told by its product id or its name, is a printer or a
    // disk, never both.
    let faces_disagree = model.is_some() && printer_face && disk;
    // The device ID names two different models itself.
    let id_conflicts = id.is_some_and(DeviceId1284::model_conflict);
    if (names_disagree && !flawed!(names_may_disagree)) || faces_disagree || id_conflicts {
        return Face::Conflicting;
    }
    // An ID that is there and cannot be read, or was cut before it named a
    // model, might have said anything.
    let id_said = d
        .device_id
        .as_ref()
        .is_some_and(|raw| raw.expose_with_serial().iter().any(|&b| b != 0));
    let unreadable = id_said && id.is_none_or(|i| i.truncated && i.model_key.is_none());
    if unreadable && printer_face && model.is_some() && !flawed!(unreadable_id_ignored) {
        return Face::Conflicting;
    }
    if disk && !printer_face && !flawed!(a_disk_may_print) {
        return Face::FileMode(model);
    }
    let Some(model) = model else {
        return other;
    };
    if !model.printable {
        return Face::NotYet(model);
    }
    let usable = d
        .interfaces
        .iter()
        .any(|i| i.class == CLASS_PRINTER && i.subclass == SUBCLASS_PRINTER);
    match usable || flawed!(interface_not_required) {
        true => Face::Printable(model),
        false => Face::NoInterface(model),
    }
}

fn probe_one(d: &UsbFacts) -> Report {
    let id = device_id(d);
    let id = id.as_ref();
    match assess(d, id) {
        Face::Conflicting => conflicting(d),
        Face::FileMode(model) => wrong_mode(model),
        Face::NoInterface(m) => needs(m, vec![Problem::NoPrinterInterface]),
        Face::Printable(m) => printable(d, m),
        Face::NotYet(m) => not_yet(d, m),
        Face::Other { printer } => unsupported(d, id, printer),
    }
}

fn unsupported_kind(d: &UsbFacts, why: Why) -> Kind {
    Kind::Unsupported {
        vendor: d.vendor,
        product: d.product,
        why,
    }
}

fn conflicting(d: &UsbFacts) -> Report {
    let kind = unsupported_kind(d, Why::Conflicting);
    report(kind, vec![Advice::Conflicting, use_supported()])
}

fn wrong_mode(model: Option<&'static Model>) -> Report {
    let (name, steps) = match model {
        Some(m) => (Some(m.name), m.leave_file_mode),
        None => (None, ANY_FILE_MODE),
    };
    let mut advice = vec![Advice::InFileMode { model: name }];
    advice.extend(steps.iter().map(|&step| Advice::LeaveFileMode(step)));
    let kind = Kind::WrongMode {
        model: name.unwrap_or(UNKNOWN_MODEL),
        mode: Mode::FileTransfer,
    };
    report(kind, advice)
}

fn needs(m: &'static Model, problems: Vec<Problem>) -> Report {
    let advice = problems.iter().map(|&p| Advice::Fix(p)).collect();
    let kind = Kind::NeedsAttention {
        model: m.name,
        problems,
    };
    report(kind, advice)
}

/// A printable model, judged by its status reply when one was read.
fn printable(d: &UsbFacts, m: &'static Model) -> Report {
    let mut roll_mm = None;
    if let Some(reply) = &d.status {
        match parse_status(reply.expose_with_serial()) {
            // Cut short or not a status reply: we don't know, so we don't
            // print.
            Err(_) if !flawed!(bad_reply_is_ready) => return needs(m, vec![Problem::NoReply]),
            Err(_) => {}
            Ok(status) => {
                // Only the answer to a request describes the printer now.
                // Anything it sends on its own may be old.
                if status.kind != StatusKind::Reply && !flawed!(other_kinds_accepted) {
                    return needs(m, vec![Problem::NoReply]);
                }
                if status.model_code != MODEL_QL800 && !flawed!(reply_model_ignored) {
                    return conflicting(d);
                }
                let problems = ql_problems(&status);
                if !problems.is_empty() && !flawed!(problems_ignored) {
                    return needs(m, problems);
                }
                roll_mm = status.media.map(|media| media.width_mm);
            }
        }
    }
    let kind = Kind::Supported {
        model: m.name,
        dialect: DIALECT_QL,
        ready: d.status.is_some(),
        roll_mm,
    };
    report(kind, vec![Advice::Connected { model: m.name }])
}

/// Error bit `n` of the reply (information 1 is bits 0..8).
const ERROR_BITS: [(u16, Problem); 7] = [
    (0, Problem::NoMedia),
    (1, Problem::EndOfMedia),
    (2, Problem::CutterJam),
    (4, Problem::PrinterInUse),
    (8, Problem::ReplaceMedia),
    (12, Problem::CoverOpen),
    (14, Problem::MediaCannotBeFed),
];

/// What a status reply says is wrong. Empty means ready.
fn ql_problems(s: &QlStatus) -> Vec<Problem> {
    let mut found: Vec<Problem> = ERROR_BITS
        .iter()
        .filter(|(bit, _)| s.errors.0 & (1 << bit) != 0)
        .map(|&(_, p)| p)
        .collect();
    if found.is_empty() {
        if to_printer_status(s, &ModelLimits::QL_800).has_error() {
            found.push(Problem::PrinterError);
        } else if s.phase != Phase::Receiving {
            found.push(Problem::StillPrinting);
        } else {
            match s.media {
                None => found.push(Problem::NoMedia),
                Some(m) if !takes(m.kind, m.width_mm) => found.push(Problem::WrongMedia),
                Some(_) => {}
            }
        }
    }
    found
}

/// Can the encoder print on this? Any continuous roll it has a layout for.
fn takes(kind: MediaKind, width_mm: u8) -> bool {
    let continuous = kind == MediaKind::Continuous || flawed!(die_cut_accepted);
    let known = match flawed!(one_width_only) {
        true => width_mm == 62,
        false => media_continuous(width_mm, &ModelLimits::QL_800).is_some(),
    };
    continuous && known
}

fn not_yet(d: &UsbFacts, m: &'static Model) -> Report {
    let kind = unsupported_kind(d, Why::NotYetSupported);
    report(
        kind,
        vec![Advice::NotYetSupported { model: m.name }, use_supported()],
    )
}

/// Names the models we can print to.
fn use_supported() -> Advice {
    Advice::UseSupported {
        models: MODELS
            .iter()
            .filter(|m| m.printable)
            .map(|m| m.name)
            .collect(),
    }
}

/// The device's own words for itself, for a person to read: bounded, and only
/// if they cannot identify the unit.
fn seen_as(d: &UsbFacts, id: Option<&DeviceId1284>) -> Option<BoundedText> {
    let raw = d.device_id.as_ref().map(DeviceIdBytes::expose_with_serial);
    let admit = |text: &str| match flawed!(names_unscrubbed) {
        true => Some(BoundedText::cut(text)),
        false => admit_name(raw, text),
    };
    let shown = |text: &Option<BoundedText>, judged| match flawed!(names_unscrubbed) {
        true => text.as_ref().map(|t| BoundedText::cut(t.as_str())),
        false => judged,
    };
    let maker = id
        .and_then(|i| i.manufacturer.as_deref())
        .and_then(admit)
        .or_else(|| shown(&d.manufacturer, d.shown_manufacturer().and_then(admit)));
    let model = id
        .and_then(|i| i.model.as_deref())
        .and_then(admit)
        .or_else(|| shown(&d.name, d.shown_name().and_then(admit)));
    let words: Vec<&str> = [&maker, &model]
        .into_iter()
        .flatten()
        .map(|t| t.as_str().trim())
        .filter(|w| !w.is_empty())
        .collect();
    // Between the device's own words, not words of ours. Judged again: two
    // words may spell a serial between them.
    let joined = words.join(" ");
    match joined.is_empty() {
        true => None,
        false => admit(&joined),
    }
}

fn unsupported(d: &UsbFacts, id: Option<&DeviceId1284>, printer: bool) -> Report {
    let name = seen_as(d, id);
    let (why, advice) = match printer {
        true => (
            Why::UnknownPrinter,
            vec![Advice::UnknownPrinter { name }, use_supported()],
        ),
        false => (
            Why::NotAPrinter,
            vec![Advice::NotAPrinter { name }, Advice::ConnectPrinter],
        ),
    };
    report(unsupported_kind(d, why), advice)
}

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
