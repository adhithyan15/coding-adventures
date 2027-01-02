//! # device-link
//!
//! The pipe to one device, with deadlines
//! (spec `code/specs/DIO00-fault-plan-and-device-link.md`, part B).
//!
//! ## Two shapes of pipe
//!
//! A USB printer's bulk pair, a serial port or a TCP connection is a **stream**
//! of bytes: it has no idea where one command ends. Bluetooth LE or UDP moves
//! **packets**: each has a size limit and arrives whole or not at all.
//! Pretending one is the other either hides the size limit or invents
//! boundaries, so there are two traits, [`ByteLink`] and [`PacketLink`], and
//! one adapter, [`PacketStream`], that carries a byte stream over packets.
//!
//! ```text
//!   printer engine ──► ByteLink ◄── USB bulk, serial, TCP
//!                          ▲
//!                     PacketStream ◄── PacketLink ◄── BLE, UDP
//! ```
//!
//! ## One link, one connection
//!
//! A link object is one *connection epoch*. Once it says
//! [`Disconnected`](LinkError::Disconnected) it stays dead; a [`Connector`]
//! makes a new one with a larger epoch. This matters for paper: after a cable
//! is pulled nobody knows how much of a label arrived, so a new connection must
//! never quietly carry on where the old one stopped.
//!
//! ## Honesty about delivery
//!
//! A successful write proves very little. [`Delivery`] says how little: the
//! peer's transport acknowledged the bytes, or they sit in a buffer on this
//! side, or they went onto the wire and nothing is known. None of the three
//! means the device *did* anything. A failed write says how far it got
//! ([`Progress`]), and no link ever retries one.
//!
//! The crate knows nothing about printers or documents, does no I/O and reads
//! no clock. Real links are adapters elsewhere; the `fake` feature provides
//! in-memory links that fail on demand.

#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

// Generated from the manifest and not edited by hand.
#[rustfmt::skip]
pub mod capabilities;

mod bound;
mod packet_stream;

#[cfg(feature = "fake")]
pub mod fake;

use alloc::boxed::Box;
use core::fmt;

use mono_clock::Wait;

pub use bound::{BoundConnector, Fingerprint, Identified};
pub use packet_stream::{LossyTransport, PacketStream, MAX_BUFFERED_PACKET};

/// Why a link operation failed. Holds no data bytes, so it is safe to log.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LinkError {
    /// The deadline passed (or a non-blocking attempt could not proceed).
    Timeout,
    /// The connection is gone. This link object never works again.
    Disconnected,
    /// The device or endpoint refused for now.
    Busy,
    /// [`ByteLink::close`] was called.
    Closed,
    /// The host does not allow this.
    AccessDenied,
    /// The other end broke the transport's rules.
    Protocol,
    /// A packet or buffer is the wrong size; nothing was transferred.
    TooLarge,
    /// This link cannot do that (for example, reading a write-only link).
    Unsupported,
    /// Any other host error, by number.
    Os(i64),
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkError::Timeout => f.write_str("timed out"),
            LinkError::Disconnected => f.write_str("disconnected"),
            LinkError::Busy => f.write_str("busy"),
            LinkError::Closed => f.write_str("closed"),
            LinkError::AccessDenied => f.write_str("access denied"),
            LinkError::Protocol => f.write_str("protocol violation"),
            LinkError::TooLarge => f.write_str("too large"),
            LinkError::Unsupported => f.write_str("unsupported"),
            LinkError::Os(code) => write!(f, "operating system error {code}"),
        }
    }
}

/// How much of a failed write is known to have gone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Progress {
    /// Exactly this many bytes.
    Exact(usize),
    /// This many, and more may have arrived.
    AtLeast(usize),
}

impl Progress {
    /// The number of bytes known to have gone.
    pub fn at_least(self) -> usize {
        match self {
            Progress::Exact(n) | Progress::AtLeast(n) => n,
        }
    }
}

/// A write that did not finish.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WriteError {
    pub error: LinkError,
    pub progress: Progress,
}

impl WriteError {
    /// A failure before anything was sent.
    pub fn nothing_sent(error: LinkError) -> Self {
        WriteError {
            error,
            progress: Progress::Exact(0),
        }
    }
}

/// Which way bytes can flow.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    Bidirectional,
    WriteOnly,
}

/// Whether both directions can move at once.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Duplex {
    Full,
    Half,
}

/// What a successful write proves. Never that the device acted.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Delivery {
    /// The peer's transport layer acknowledged the bytes.
    Acked,
    /// The bytes are in a buffer on this side of the wire.
    Buffered,
    /// They were put on the wire and nothing is known.
    Unacked,
}

/// What a link can do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LinkProperties {
    pub direction: Direction,
    pub duplex: Duplex,
    pub delivery: Delivery,
    /// Which connection this is; a [`Connector`] only counts upwards.
    pub epoch: u32,
}

/// A stream of bytes to and from one device.
pub trait ByteLink {
    /// Writes all of `data`, or says how far it got.
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError>;
    /// Returns 1..=`buf.len()` bytes, or `Ok(0)` meaning "nothing yet" (never
    /// "end of stream"). Callers bound such loops by deadline *and* count.
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError>;
    fn properties(&self) -> LinkProperties;
    /// Idempotent. Later reads and writes return [`LinkError::Closed`].
    fn close(&mut self) -> Result<(), LinkError>;
}

/// Whole packets to and from one device.
pub trait PacketLink {
    /// The largest packet, at least 1.
    fn max_payload(&self) -> usize;
    /// Sends exactly one packet. Longer than `max_payload`: `TooLarge`,
    /// nothing sent.
    fn send(&mut self, packet: &[u8], wait: Wait) -> Result<(), LinkError>;
    /// Receives exactly one packet; `Ok(0)` is "nothing yet". A `buf` shorter
    /// than `max_payload` is `TooLarge` before any I/O: a packet is never
    /// truncated.
    fn recv(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError>;
    fn properties(&self) -> LinkProperties;
    fn close(&mut self) -> Result<(), LinkError>;
}

/// Why a new connection could not be made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConnectError {
    Timeout,
    NotFound,
    Busy,
    AccessDenied,
    Unsupported,
    Os(i64),
    /// A device answered, but not the one this connector is bound to.
    IdentityChanged,
}

/// Makes links. The only way past a dead one.
pub trait Connector {
    type Link;
    /// A new connection. Each success has a larger epoch than the last.
    fn connect(&mut self, wait: Wait) -> Result<Self::Link, ConnectError>;
}

/// A boxed link is a link, so an application can choose one at run time.
impl<L: ByteLink + ?Sized> ByteLink for Box<L> {
    fn write(&mut self, data: &[u8], wait: Wait) -> Result<(), WriteError> {
        (**self).write(data, wait)
    }
    fn read(&mut self, buf: &mut [u8], wait: Wait) -> Result<usize, LinkError> {
        (**self).read(buf, wait)
    }
    fn properties(&self) -> LinkProperties {
        (**self).properties()
    }
    fn close(&mut self) -> Result<(), LinkError> {
        (**self).close()
    }
}

/// Compiles and runs the README's examples with the documentation tests.
#[cfg(all(doctest, feature = "fake"))]
#[doc = include_str!("../README.md")]
pub struct ReadmeExamples;
