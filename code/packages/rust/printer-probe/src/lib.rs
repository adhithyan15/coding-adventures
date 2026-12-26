//! Which printer is attached, what state it is in, and what would fix it.
//!
//! Every host (edge box, phone, browser, a desktop app) has the same question
//! and can gather the same facts without any printer-specific code:
//!
//! ```text
//!   USB descriptors ─┐
//!   1284 device ID  ─┼─► probe() ─► kind + advice + can_print ─► caller decides
//!   status reply    ─┘      ▲
//!                        MODELS table (everything brand-specific lives here)
//! ```
//!
//! The rule for hosts: **gather facts, move bytes, and hold no printer logic
//! of your own.** The answer is made of typed values ([`Kind`], [`Advice`],
//! [`Problem`]); the caller owns every word a person reads. Which advice a
//! printer needs lives in a table next to its maker's product ids.
//!
//! # The decision, for one device
//!
//! | maker  | looks like                          | answer                       |
//! |--------|-------------------------------------|------------------------------|
//! | Brother| a disk, no printer interface        | wrong mode                   |
//! | Brother| a model we can print to             | supported / needs attention  |
//! | Brother| any other printer                   | unsupported                  |
//! | other  | a printer interface or a device ID  | unsupported                  |
//! | other  | anything else                       | unsupported (not a printer)  |
//! | any    | a hub                               | ignored                      |
//!
//! With several devices the most useful one wins: a printer that can print
//! beats one that needs help, which beats a keyboard.
//!
//! # Privacy
//!
//! There is deliberately **no field for a serial number**. A host need not read
//! it, and the one inside an IEEE 1284 device ID is never copied into the
//! result: names that contain it are left out, even when the id is malformed.
//! `Debug` of [`UsbFacts`] (defined in `host-ports`) shows no raw bytes. A serial that appears
//! only in a product name, under no serial key, cannot be recognised.
//!
//! Nothing here does I/O: facts in, a value out.

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;

mod advice;

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use brother_ql_raster::{
    parse_status, to_printer_status, MediaKind, Phase, QlStatus, StatusKind, USB_PRODUCT_PRINTER,
    USB_PRODUCT_STORAGE, USB_VENDOR,
};
use device_identity::{parse_device_id, BoundedText, DeviceId1284};

pub use advice::{Advice, FileModeStep, Problem};

/// USB interface class numbers (USB-IF "Defined Class Codes").
pub const CLASS_PRINTER: u8 = 7;
pub const CLASS_MASS_STORAGE: u8 = 8;
pub const CLASS_HUB: u8 = 9;

/// The raster language of the only models we can print to.
pub const DIALECT_QL: &str = "brother-ql-raster";

/// The model named for a disk of a known maker whose model cannot be told.
const UNKNOWN_BROTHER_MODEL: &str = "unknown";

/// The only roll width this probe accepts today.
const ROLL_MM: u8 = 62;

/// The facts a host gathers. They are the hardware port's own types, so what a
/// port returns goes straight into [`probe`], and their `Debug` hides serial
/// numbers. [`DeviceIdBytes::expose`] is the one way to the raw ID.
pub use host_ports::{DeviceIdBytes, Interface, UsbFacts};

/// Why a device cannot be used.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    /// A printer we do not know.
    UnknownPrinter,
    /// A printer we know by name but cannot print to yet.
    NotYetSupported,
    /// Not a printer at all.
    NotAPrinter,
}

/// A mode in which a printer is present but cannot print.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// It poses as a USB disk (Brother calls this "Editor Lite").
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
        }
    }

    /// The model, when we know it.
    pub const fn model(&self) -> Option<&'static str> {
        match self {
            Kind::Supported { model, .. }
            | Kind::WrongMode { model, .. }
            | Kind::NeedsAttention { model, .. } => Some(model),
            Kind::None | Kind::Unsupported { .. } => None,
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
    /// tables and may be wrong; the class fallback does not depend on it.
    pub verified: bool,
    /// We have an encoder that is meant for it.
    pub printable: bool,
    /// How to leave file-transfer mode.
    pub leave_file_mode: &'static [FileModeStep],
}

const EDITOR_LITE_OFF: &[FileModeStep] =
    &[FileModeStep::HoldEditorLiteButton, FileModeStep::Reconnect];

/// The models we know by name. All are Brother's (vendor `0x04F9`).
pub const MODELS: [Model; 3] = [
    Model {
        name: "QL-800",
        printer_product: USB_PRODUCT_PRINTER,
        storage_product: Some(USB_PRODUCT_STORAGE),
        verified: true,
        printable: true,
        leave_file_mode: EDITOR_LITE_OFF,
    },
    Model {
        name: "QL-810W",
        printer_product: 0x209C,
        storage_product: None,
        verified: false,
        printable: false,
        leave_file_mode: EDITOR_LITE_OFF,
    },
    Model {
        name: "QL-820NWB",
        printer_product: 0x209D,
        storage_product: None,
        verified: false,
        printable: false,
        leave_file_mode: EDITOR_LITE_OFF,
    },
];

/// For a Brother disk whose model we cannot tell.
const BROTHER_FILE_MODE: &[FileModeStep] =
    &[FileModeStep::TurnOffFileMode, FileModeStep::Reconnect];

/// The answer for all the attached devices.
pub fn probe(devices: &[UsbFacts]) -> Report {
    devices
        .iter()
        .enumerate()
        .filter(|(_, d)| !is_hub(d))
        .map(|(at, d)| {
            let mut report = probe_one(d);
            report.device = Some(at);
            report
        })
        // `min_by_key` keeps the first of equals.
        .min_by_key(rank)
        .unwrap_or_else(nothing)
}

/// Lower is more useful to the person.
fn rank(report: &Report) -> u8 {
    match report.kind {
        Kind::Supported { ready: true, .. } => 0,
        Kind::Supported { .. } => 1,
        Kind::NeedsAttention { .. } => 2,
        Kind::WrongMode { .. } => 3,
        Kind::Unsupported {
            why: Why::NotYetSupported,
            ..
        } => 4,
        Kind::Unsupported {
            why: Why::UnknownPrinter,
            ..
        } => 5,
        Kind::Unsupported { .. } => 6,
        Kind::None => 7,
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

/// The 1284 text, without the big-endian length the printer class puts first.
/// Text starts with a letter, so a first byte below a space is a length.
fn device_id(d: &UsbFacts) -> Option<DeviceId1284> {
    let raw = d.device_id.as_ref()?.expose();
    let text = match raw {
        [high, low, rest @ ..] if *high < 0x20 => {
            let announced = usize::from(u16::from_be_bytes([*high, *low])).saturating_sub(2);
            &rest[..announced.min(rest.len())]
        }
        _ => raw,
    };
    // Some hosts hand over the whole zero-filled transfer buffer.
    let end = text.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    parse_device_id(&text[..end]).ok()
}

fn model_of(d: &UsbFacts, id: Option<&DeviceId1284>) -> Option<&'static Model> {
    let by_product = MODELS
        .iter()
        .find(|m| m.printer_product == d.product || m.storage_product == Some(d.product));
    by_product.or_else(|| {
        let said = id?.model.as_deref()?.trim();
        MODELS.iter().find(|m| m.name.eq_ignore_ascii_case(said))
    })
}

fn probe_one(d: &UsbFacts) -> Report {
    let id = device_id(d);
    let printer_face = has(d, CLASS_PRINTER);

    if d.vendor == USB_VENDOR {
        let model = model_of(d, id.as_ref());
        let storage_id = model.is_some_and(|m| m.storage_product == Some(d.product));
        if !printer_face && (storage_id || has(d, CLASS_MASS_STORAGE)) {
            return wrong_mode(model);
        }
        match model {
            Some(m) if m.printable => return printable(m, d.status.as_deref()),
            Some(m) => return not_yet(d, m),
            None => {}
        }
    }
    let why = if printer_face || id.is_some() {
        Why::UnknownPrinter
    } else {
        Why::NotAPrinter
    };
    unsupported(d, id.as_ref(), why)
}

fn wrong_mode(model: Option<&'static Model>) -> Report {
    let (name, steps) = match model {
        Some(m) => (Some(m.name), m.leave_file_mode),
        None => (None, BROTHER_FILE_MODE),
    };
    let mut advice = vec![Advice::InFileMode { model: name }];
    advice.extend(steps.iter().map(|&step| Advice::LeaveFileMode(step)));
    let kind = Kind::WrongMode {
        model: name.unwrap_or(UNKNOWN_BROTHER_MODEL),
        mode: Mode::FileTransfer,
    };
    report(kind, advice)
}

fn printable(m: &'static Model, status: Option<&[u8]>) -> Report {
    let problems = status.map(problems_in).unwrap_or_default();
    if problems.is_empty() {
        let kind = Kind::Supported {
            model: m.name,
            dialect: DIALECT_QL,
            ready: status.is_some(),
        };
        return report(kind, vec![Advice::Connected { model: m.name }]);
    }
    let advice = problems.iter().map(|&p| Advice::Fix(p)).collect();
    let kind = Kind::NeedsAttention {
        model: m.name,
        problems,
    };
    report(kind, advice)
}

/// What a status reply says is wrong. Empty means ready.
fn problems_in(reply: &[u8]) -> Vec<Problem> {
    match parse_status(reply) {
        Ok(status) => ql_problems(&status),
        // Cut short or not a status reply: we don't know, so we don't print.
        Err(_) => vec![Problem::NoReply],
    }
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

fn ql_problems(s: &QlStatus) -> Vec<Problem> {
    let mut found: Vec<Problem> = ERROR_BITS
        .iter()
        .filter(|(bit, _)| s.errors.0 & (1 << bit) != 0)
        .map(|&(_, p)| p)
        .collect();
    if found.is_empty() {
        if to_printer_status(s).has_error() || s.kind == StatusKind::TurnedOff {
            found.push(Problem::PrinterError);
        } else if s.phase == Phase::Printing {
            found.push(Problem::StillPrinting);
        } else {
            match s.media {
                None => found.push(Problem::NoMedia),
                Some(m) if m.kind != MediaKind::Continuous || m.width_mm != ROLL_MM => {
                    found.push(Problem::WrongMedia)
                }
                Some(_) => {}
            }
        }
    }
    found
}

fn not_yet(d: &UsbFacts, m: &'static Model) -> Report {
    let kind = Kind::Unsupported {
        vendor: d.vendor,
        product: d.product,
        why: Why::NotYetSupported,
    };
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

/// The device's own words for itself, bounded and without its serial number.
fn seen_as(d: &UsbFacts, id: Option<&DeviceId1284>) -> Option<String> {
    let maker = id
        .and_then(|i| i.manufacturer.as_deref())
        .or(d.manufacturer.as_deref());
    let model = id.and_then(|i| i.model.as_deref()).or(d.name.as_deref());
    let hidden = d.serials();
    let mut joined = String::new();
    for word in [maker, model]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .filter(|w| !hidden.hides(w))
    {
        if !joined.is_empty() {
            // Between the device's own words, not words of ours.
            joined.push(' ');
        }
        joined.push_str(word);
    }
    let text = BoundedText::cut(&joined);
    // Checked again: two words may spell it between them.
    (!text.as_str().is_empty() && !hidden.hides(text.as_str())).then(|| text.as_str().to_string())
}

fn unsupported(d: &UsbFacts, id: Option<&DeviceId1284>, why: Why) -> Report {
    let name = seen_as(d, id);
    let advice = if why == Why::NotAPrinter {
        vec![Advice::NotAPrinter { name }, Advice::ConnectPrinter]
    } else {
        vec![Advice::UnknownPrinter { name }, use_supported()]
    };
    let kind = Kind::Unsupported {
        vendor: d.vendor,
        product: d.product,
        why,
    };
    report(kind, advice)
}

/// Compiles and runs the README's example with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
