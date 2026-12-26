//! # usb-wire
//!
//! The bytes a USB device describes itself with, as `command-stream` schemas
//! (USB 2.0 chapter 9; specs `code/specs/USB00-usb-host-core.md` and
//! `USB03-usb-host-fake-and-printer-class.md`).
//!
//! A device says what it is in **descriptors**: records that each start with
//! their own length and type. The host asks for them with an 8-byte **SETUP**
//! packet. A configuration descriptor is followed by all its interfaces and
//! endpoints in one run of bytes:
//!
//! ```text
//!   config (wTotalLength = all of it)
//!     interface 0
//!       endpoint 0x02 out
//!       endpoint 0x81 in
//! ```
//!
//! The device is untrusted: a length of zero must not loop for ever and a
//! length past the end must not be followed. This crate is bytes to values
//! only; it opens no device. Every parser is total: any bytes give a value or
//! a typed error that holds no input text.
//!
//! String descriptors and device ids can hold a serial number. No `Debug` or
//! `Display` output here contains it: [`DescriptorString`] prints only its
//! length, [`DeviceId`] redacts, and the records whose raw values would carry
//! it are private. See [`serial`]. Descriptor records can hold other per-unit
//! identifiers, so a parsed [`Tree`] prints byte runs by length only.

#![forbid(unsafe_code)]
#![no_std]
#![cfg_attr(
    not(test),
    deny(
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects,
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::as_conversions
    )
)]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

pub mod descriptors;
pub mod id;
pub mod serial;
pub mod setup;

pub use descriptors::{
    configuration_total_length, parse_bos, parse_configuration, parse_configuration_tolerant,
    parse_other_speed, parse_string, DescriptorString, Schema, Tree, MAX_INTERFACES,
};
pub use id::{parse_device_id_response, parse_device_id_text, DeviceId, IdError};
pub use serial::{is_serial_key, Serials};
pub use setup::{SetupPacket, SETUP};

// The README examples are compiled and run with the tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
