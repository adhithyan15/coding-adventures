//! Port 6: facts about the machine. Raw facts and no decisions: what they
//! *mean* (is that a printer we can drive?) is the business of a driver, which
//! sits above this crate. A port never depends on a driver, so the types a
//! host fills in are defined here.
//!
//! ## Device text is hostile
//!
//! A USB device writes its own strings. They may be huge, carry terminal
//! escapes or characters that reverse the reading order, and may hold a serial
//! number (in the IEEE 1284 "device ID" under `SN:`, or anywhere at all).
//! So every one of them arrives here in a type that bounds it and that
//! `{:?}` does not show:
//!
//! | field | type | `{:?}` | to read it |
//! |---|---|---|---|
//! | `manufacturer`, `name` | [`BoundedText`]: at most 128 bytes, no control or direction characters | hidden | `shown_name()` to show a person; `as_str()` for matching |
//! | `device_id` | [`DeviceIdBytes`] | `***` | `expose_with_serial()` |
//! | `status` | [`StatusBytes`] | a byte count | `expose_with_serial()` |
//!
//! Facts travel inside `PortResult`, and a `{:?}` of that in a log line is how
//! serials escape. `expose_with_serial` is the one escape hatch for the raw
//! bytes, named so that every use stands out in review: a driver parses the
//! ID with it. Its result is never logged, printed or stored.

use alloc::vec::Vec;
use core::fmt;

pub use device_capabilities::DeviceFacts;
pub use device_identity::BoundedText;
use device_identity::{Serials, MAX_DEVICE_ID_BYTES};

/// One USB interface, as its descriptor says it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Interface {
    pub class: u8,
    pub subclass: u8,
    pub protocol: u8,
}

/// The most bytes of a device-ID answer kept: the longest ID and its two
/// length bytes.
pub const MAX_DEVICE_ID_ANSWER: usize = MAX_DEVICE_ID_BYTES + 2;
/// The most bytes of a status reply kept.
pub const MAX_STATUS_BYTES: usize = 4096;

/// The first `max` of `bytes`, in a buffer no larger than that.
fn cut(mut bytes: Vec<u8>, max: usize) -> Vec<u8> {
    if bytes.len() > max && !flawed!(device_bytes_unbounded) {
        bytes.truncate(max);
        bytes.shrink_to_fit();
    }
    bytes
}

/// The raw `GET_DEVICE_ID` answer, with or without its two length bytes, cut
/// at [`MAX_DEVICE_ID_ANSWER`] (a parser sees a cut answer as truncated).
/// `Debug` hides it.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct DeviceIdBytes(Vec<u8>);

impl DeviceIdBytes {
    pub fn new(bytes: impl Into<Vec<u8>>) -> DeviceIdBytes {
        DeviceIdBytes(cut(bytes.into(), MAX_DEVICE_ID_ANSWER))
    }

    /// **Escape hatch**: the bytes, serial number and all, for a driver to
    /// parse. Never log, print or store what it returns.
    pub fn expose_with_serial(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for DeviceIdBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if flawed!(debug_shows_device_bytes) {
            return write!(f, "{:?}", self.0);
        }
        f.write_str("DeviceIdBytes(***)")
    }
}

/// A status reply, cut at [`MAX_STATUS_BYTES`]. It is opaque here and may
/// repeat the serial number, so `Debug` shows only how long it is.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct StatusBytes(Vec<u8>);

impl StatusBytes {
    pub fn new(bytes: impl Into<Vec<u8>>) -> StatusBytes {
        StatusBytes(cut(bytes.into(), MAX_STATUS_BYTES))
    }

    /// **Escape hatch**, as [`DeviceIdBytes::expose_with_serial`].
    pub fn expose_with_serial(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for StatusBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if flawed!(debug_shows_device_bytes) {
            return write!(f, "{:?}", self.0);
        }
        write!(f, "StatusBytes({} bytes)", self.0.len())
    }
}

/// Everything a host can learn about one USB device without a driver. There is
/// deliberately no field for the descriptor's serial number string.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct UsbFacts {
    pub vendor: u16,
    pub product: u16,
    /// The device descriptor's class (0 means "see the interfaces").
    pub class: u8,
    pub interfaces: Vec<Interface>,
    /// Make these with [`BoundedText::cut`].
    pub manufacturer: Option<BoundedText>,
    pub name: Option<BoundedText>,
    /// The raw `GET_DEVICE_ID` answer.
    pub device_id: Option<DeviceIdBytes>,
    /// A status reply, if the host asked for one.
    pub status: Option<StatusBytes>,
}

impl UsbFacts {
    /// The serial numbers the device ID declares, for code that must keep them
    /// out of text it makes from these facts.
    ///
    /// Read from the raw bytes, not from a parsed ID, so that an ID a parser
    /// refuses still hides them; and read with and without the two length
    /// bytes, which would otherwise join the first key.
    pub fn serials(&self) -> Serials {
        let raw = self
            .device_id
            .as_ref()
            .map_or(&[][..], |id| id.expose_with_serial());
        // Read as if cut short: a transfer may have been, and treating a whole
        // serial as a prefix only hides more.
        let mut found = Serials::from_id_text(raw, true);
        found.merge(Serials::from_id_text(
            raw.get(2..).unwrap_or_default(),
            true,
        ));
        found
    }

    /// The manufacturer's name as it may be shown to a person: withheld if it
    /// repeats a serial number the device ID declares. A serial that the ID
    /// does not declare cannot be recognised, so this is not for logs.
    pub fn shown_manufacturer(&self) -> Option<&str> {
        self.shown(&self.manufacturer)
    }

    /// The product name, as [`shown_manufacturer`](Self::shown_manufacturer).
    pub fn shown_name(&self) -> Option<&str> {
        self.shown(&self.name)
    }

    fn shown<'a>(&self, text: &'a Option<BoundedText>) -> Option<&'a str> {
        let text = text.as_ref()?.as_str();
        if flawed!(names_not_scrubbed) {
            return Some(text);
        }
        Some(self.serials().scrub(text))
    }
}

/// Why the host could not say.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FactsError {
    /// The person has not (yet) allowed this; ask, then try again.
    PermissionNeeded,
    /// Nothing to ask, or it went away while being asked.
    Unavailable,
    /// The device answered with something that cannot be a descriptor.
    Malformed,
    Os(i64),
}

/// The hardware facts port.
pub trait HardwareFacts {
    /// Cameras, radios and so on. A fact not learned stays `Unknown`/`None`.
    fn device(&mut self) -> Result<DeviceFacts, FactsError>;
    /// The USB devices attached now. An empty list means none.
    fn usb(&mut self) -> Result<Vec<UsbFacts>, FactsError>;
}
