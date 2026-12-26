//! The bytes of device provisioning (PRV00 sections 5.1, 5.3 to 5.5, 12 and 20).
//!
//! A new device is given its network name and passphrase over a serial cable,
//! a Bluetooth bridge or a temporary access point. This crate is the part that
//! turns values into bytes and back. It holds no key, does no cryptography,
//! keeps no session and does no I/O.
//!
//! # Three layers of bytes
//!
//! ```text
//!   datagram :  0x50 | msg_seq (2) | index | count | part of a message     [fragment]
//!   message  :  type (1) | body                                           [handshake], [request]
//!   sealed   :  0x10 | session id (8) | counter (8) | ciphertext and tag  [sealed]
//! ```
//!
//! A *message* too long for one datagram is cut into *fragments* and put
//! together again by a [`fragment::Reassembler`]. A handshake message is read
//! as it is. After the handshake every message travels *sealed*: its bytes are
//! the plaintext inside the envelope.
//!
//! # One encoding per value
//!
//! A body is a list of fields, `tag (1) | length (2) | value`, and the rules of
//! section 5.3 leave no choice in how a value is written: tags ascend, integers
//! have their exact width, a boolean is `0` or `1`, nothing follows the last
//! field. A decoder refuses everything else. So two parties never read one
//! byte string differently, and a value has one byte string.
//!
//! The one freedom the specification gives: tags `0x80` to `0xFF` are
//! *optional*, and an unknown one is skipped. Each decoder says how many it
//! skipped; when that is zero, encoding the value again gives the same bytes.
//!
//! # Reserved means refused
//!
//! Every number on the wire is in PRV00's registry (section 20); [`values`]
//! and [`ProvisionError`] are that registry as types. A type byte, value
//! or bit it does not assign is refused, never read as something else.
//!
//! [fragment]: fragment
//! [handshake]: handshake::Handshake
//! [request]: request::Request
//! [sealed]: sealed::Sealed

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

/// A deliberate defect, for the unit tests: `false` in every build but theirs.
macro_rules! flawed {
    ($name:ident) => {{
        #[cfg(test)]
        let on = crate::flaws::current().$name;
        #[cfg(not(test))]
        let on = false;
        on
    }};
}

mod error;
pub mod fragment;
pub mod handshake;
pub mod reply;
pub mod request;
pub mod scan;
pub mod sealed;
mod tlv;
pub mod values;

#[cfg(test)]
mod example_tests;
#[cfg(test)]
mod flaws;
#[cfg(test)]
mod hostile_tests;
#[cfg(test)]
mod property_tests;

#[allow(dead_code)]
#[rustfmt::skip]
pub mod capabilities;

pub use error::{CodecError, ProvisionError, TimeoutStage, Warning};
pub use tlv::{Decoded, MAX_FIELDS};

/// The longest message, in bytes (section 5.1).
pub const MAX_MESSAGE_LEN: usize = 2048;
