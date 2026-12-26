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

/// A host's way to ask one device a question.
pub trait StatusPort {
    /// Writes `query.bytes()` to the device at place `at` of the list given to
    /// [`probe_asking`], and returns what it answered. The port bounds its
    /// own wait.
    fn ask(&mut self, at: usize, query: StatusQuery) -> Result<StatusBytes, QueryError>;
}

/// [`probe`], after asking for the status of the printer it would name.
///
/// Only when exactly one attached device is a printable model in printer mode,
/// and the host gave no status for it, is anything asked: once, of that
/// device. A device we do not know is never written to. A request that fails
/// is not repeated, and the answer is then "no reply"; calling again asks
/// again.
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
        device.status = match port.ask(at, StatusQuery::new()) {
            Ok(reply) => Some(reply),
            Err(_) if flawed!(failed_query_ignored) => None,
            // An empty reply is read as no reply.
            Err(_) => Some(StatusBytes::default()),
        };
    }
    probe(&facts)
}
