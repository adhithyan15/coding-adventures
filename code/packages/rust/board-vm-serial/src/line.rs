//! # The operating system's serial port, ready for [`crate::sync`]
//!
//! [`SerialLine`] turns a bounded port into the [`TimedPort`] start-up needs;
//! the clock and nonce source here are what a host passes beside it. They
//! live in this crate so that every Rust front end that opens a port gets in
//! step the same way (BVM04h 2.2).

use std::io::{self, Read, Write};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serialport::{ClearBuffer, SerialPort};

use crate::sync::{Micros, TimedPort};

/// The host's monotonic clock in microseconds, counted from now.
pub fn monotonic_micros() -> Micros {
    let start = Instant::now();
    Rc::new(move || u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX))
}

/// HELLO nonces no earlier session used: the wall clock's nanoseconds, then
/// a xorshift step per nonce. They need to differ from old ones still on the
/// line, not to be secret.
pub fn fresh_nonces() -> impl FnMut() -> u32 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    // Fold all 128 bits in; xorshift must not start at zero.
    let mut state = (nanos as u32) ^ ((nanos >> 32) as u32) | 1;
    move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    }
}

/// The operating system's serial port, as start-up sees it.
///
/// A send is `write_all` followed by `flush`, and the two share one budget:
/// the send limit. The port underneath must be one from `board_vm_serial`,
/// whose `write_all` and `flush` stop at the port's timeout; a plain
/// `serialport` port would wait for ever on a board that stopped reading.
///
/// ```text
///  |<------------------- send limit ------------------->|
///  | write_all: as long as it takes | flush: what is left |
/// ```
///
/// A send that fails discards what is still queued: the frame is broken or
/// stale either way, and closing the port must not wait for it to drain.
pub struct SerialLine {
    port: Box<dyn SerialPort>,
    send_limit: Duration,
    /// What `write_all` left of the limit, for the `flush` that follows.
    left: Option<Duration>,
}

impl SerialLine {
    /// The port underneath, to look at: what is queued and which timeout it
    /// is left with.
    pub fn port(&self) -> &dyn SerialPort {
        self.port.as_ref()
    }

    /// `port`'s current timeout is the first send limit.
    pub fn new(port: Box<dyn SerialPort>) -> Self {
        let send_limit = port.timeout();
        Self {
            port,
            send_limit,
            left: None,
        }
    }

    /// Run one part of a send under `limit`, then put the read timeout back.
    fn sending(
        &mut self,
        limit: Duration,
        part: impl FnOnce(&mut Box<dyn SerialPort>) -> io::Result<()>,
    ) -> io::Result<()> {
        let read_timeout = self.port.timeout();
        self.port.set_timeout(limit)?;
        let sent = part(&mut self.port);
        if sent.is_err() {
            // Best effort: the send has already failed.
            let _ = self.port.clear(ClearBuffer::Output);
        }
        let restored = self.port.set_timeout(read_timeout);
        sent?;
        Ok(restored?)
    }
}

impl Read for SerialLine {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.port.read(out)
    }
}

impl Write for SerialLine {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.port.write(bytes)
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        let limit = self.send_limit;
        let started = Instant::now();
        self.left = None;
        self.sending(limit, |port| port.write_all(bytes))?;
        self.left = Some(limit.saturating_sub(started.elapsed()));
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        let limit = self.left.take().unwrap_or(self.send_limit);
        self.sending(limit, |port| port.flush())
    }
}

impl TimedPort for SerialLine {
    fn set_read_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        self.port.set_timeout(timeout).map_err(io::Error::from)
    }

    fn set_send_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        self.send_limit = timeout;
        Ok(())
    }

    fn discard_output(&mut self) -> io::Result<()> {
        self.port
            .clear(ClearBuffer::Output)
            .map_err(io::Error::from)
    }
}
