//! What would fix the printer, as typed values.
//!
//! This crate holds no sentence. A caller maps each value below to its own
//! words, in its own language; the stable [`Problem::code`] is there for hosts
//! that pass answers across a wire.

use alloc::vec::Vec;
use device_identity::BoundedText;

/// A problem a printer can report.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Problem {
    NoMedia,
    WrongMedia,
    EndOfMedia,
    ReplaceMedia,
    MediaCannotBeFed,
    CoverOpen,
    CutterJam,
    StillPrinting,
    PrinterInUse,
    NoReply,
    PrinterError,
    /// The model is known but it shows no printer interface.
    NoPrinterInterface,
}

impl Problem {
    pub const fn code(self) -> &'static str {
        match self {
            Problem::NoMedia => "no_media",
            Problem::WrongMedia => "wrong_media",
            Problem::EndOfMedia => "end_of_media",
            Problem::ReplaceMedia => "replace_media",
            Problem::MediaCannotBeFed => "media_cannot_be_fed",
            Problem::CoverOpen => "cover_open",
            Problem::CutterJam => "cutter_jam",
            Problem::StillPrinting => "printer_still_printing",
            Problem::PrinterInUse => "printer_in_use",
            Problem::NoReply => "no_reply",
            Problem::PrinterError => "printer_error",
            Problem::NoPrinterInterface => "no_printer_interface",
        }
    }
}

/// One step out of file-transfer mode.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileModeStep {
    /// Hold the maker's "Editor Lite" button until its light goes off.
    HoldEditorLiteButton,
    /// Turn off the file-transfer mode, however this model does it.
    TurnOffFileMode,
    /// Unplug the printer and plug it in again.
    Reconnect,
}

/// One thing to do, or to know.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Advice {
    /// Plug a label printer into this device.
    ConnectPrinter,
    /// A printer we can print to is attached.
    Connected {
        model: &'static str,
    },
    /// The printer poses as a disk. `None`: a model we cannot tell.
    InFileMode {
        model: Option<&'static str>,
    },
    LeaveFileMode(FileModeStep),
    /// The status reply reports this.
    Fix(Problem),
    /// Known by name, not printable yet.
    NotYetSupported {
        model: &'static str,
    },
    /// Attach one of these instead.
    UseSupported {
        models: Vec<&'static str>,
    },
    /// Not a printer. `name` is the device's own, bounded and only if it
    /// cannot identify the unit; the ids are in [`crate::Kind::Unsupported`].
    NotAPrinter {
        name: Option<BoundedText>,
    },
    /// A printer we do not know. `name` as above.
    UnknownPrinter {
        name: Option<BoundedText>,
    },
    /// What the device says about itself does not agree. Nothing is chosen.
    Conflicting,
    /// Two or more printers we could drive are attached. Leave one.
    ConnectOnlyOne,
}
