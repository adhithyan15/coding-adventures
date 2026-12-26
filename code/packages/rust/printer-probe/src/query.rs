//! The one thing this crate may send to a printer.
//!
//! [`probe`](crate::probe) does no I/O. A host that wants the printer's status
//! in the answer can let [`probe_asking`] ask for it. The request is a
//! [`StatusQuery`]: its bytes are fixed here and it has no public
//! constructor, so a port is never handed anything else by this crate.
//!
//! What a port writes is the port's own code; this crate cannot see it. The
//! guarantee is about what the port is *asked* to write.

use alloc::vec::Vec;

use crate::{candidates, probe, Report, StatusBytes, UsbFacts};

/// "Send me your status": `ESC i S` in the raster command reference. It
/// prints, feeds, cuts and sets nothing.
const STATUS_REQUEST: &[u8] = &[0x1B, 0x69, 0x53];

/// A read-only status request.
///
/// ```compile_fail,E0423
/// let forged = printer_probe::StatusQuery(());
/// ```
pub struct StatusQuery(());

impl StatusQuery {
    fn new() -> Self {
        StatusQuery(())
    }

    /// What to write, exactly.
    pub fn bytes(&self) -> &'static [u8] {
        if flawed!(query_prints) {
            return &[0x1B, 0x69, 0x53, 0x1A];
        }
        STATUS_REQUEST
    }
}

/// Why no reply came.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum QueryError {
    Timeout,
    Disconnected,
    /// Another program holds the device.
    Busy,
    /// The host may not open it.
    Denied,
    Os(i64),
}

/// How much waiting input a port may throw away before the request.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DrainLimit {
    pub max_bytes: usize,
    pub max_millis: u32,
}

/// The limit [`probe_asking`] gives: a status reply is 32 bytes, so this is
/// far more than a quiet printer has waiting.
pub const DRAIN_LIMIT: DrainLimit = DrainLimit {
    max_bytes: 4096,
    max_millis: 250,
};

/// What a drain did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Drained {
    /// How many bytes were read and thrown away.
    pub bytes: usize,
    /// True only if the last read found nothing more waiting. False when a
    /// limit was reached first.
    pub quiet: bool,
}

/// A host's way to ask one device a question.
pub trait StatusPort {
    /// Reads and throws away whatever the device at `at` has already sent, so
    /// that an old status frame is not taken as the answer to the request.
    /// Stops at either limit and then says `quiet: false`. It writes nothing.
    fn drain(&mut self, at: usize, limit: DrainLimit) -> Result<Drained, QueryError>;

    /// Writes `query.bytes()` to the device at place `at` of the list given to
    /// [`probe_asking`], and returns what it answered. The port bounds its
    /// own wait.
    fn ask(&mut self, at: usize, query: StatusQuery) -> Result<StatusBytes, QueryError>;
}

/// [`probe`], after asking for the status of the printer it would name.
///
/// **Do not call this while a print session holds the device.** A printer
/// that has received part of a raster line takes the 3 bytes of the request
/// as job data, which corrupts the job. This crate cannot know who holds a
/// device; the host must.
///
/// Only when exactly one attached device is a printable model in printer mode,
/// and the host gave no status for it, is anything asked: once, of that
/// device. A device we do not know is never written to. Its waiting input is
/// drained first; if that fails or the input does not go quiet, nothing is
/// written and the answer is "no reply". A request that fails is not
/// repeated, and the answer is then "no reply"; calling again asks again.
pub fn probe_asking(devices: &[UsbFacts], port: &mut dyn StatusPort) -> Report {
    let mut facts: Vec<UsbFacts> = devices.to_vec();
    let asked = match flawed!(asks_every_device) {
        true => (0..facts.len()).collect(),
        false => candidates(devices),
    };
    let alone = asked.len() == 1 || flawed!(asks_every_device);
    for at in asked.into_iter().filter(|_| alone) {
        let Some(device) = facts.get_mut(at) else {
            continue;
        };
        if device.status.is_some() {
            continue;
        }
        let quiet = flawed!(drain_skipped)
            || port.drain(at, DRAIN_LIMIT).is_ok_and(|d| {
                flawed!(noisy_input_ignored) || (d.quiet && d.bytes <= DRAIN_LIMIT.max_bytes)
            });
        if !quiet {
            device.status = Some(StatusBytes::default());
            continue;
        }
        device.status = match port.ask(at, StatusQuery::new()) {
            Ok(reply) => Some(reply),
            Err(_) if flawed!(failed_query_ignored) => None,
            // An empty reply is read as no reply.
            Err(_) => Some(StatusBytes::default()),
        };
    }
    probe(&facts)
}
