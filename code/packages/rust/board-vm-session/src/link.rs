//! # One board link for hosts that build their own frames
//!
//! The Ruby and Python SDKs build request frames and decode response frames
//! themselves (through `board-vm-language-core`). What they must not do
//! themselves is talk to a serial port: everything that makes a real port
//! trustworthy lives in this crate. This module hands it to them as one call,
//! "here is a request frame, give me the response frame" (BVM04h 2.3).
//!
//! ```text
//!  SDK ── wire frame ──> WireLink::exchange ── raw frame ──> serial port
//!                          |  request id checked             |
//!  SDK <── wire frame ──-- |  any failure closes the port    |
//!                                                            v
//!            SerialLink = sync (in step) + console filter + deadline
//!                         + quiet close
//! ```
//!
//! Nothing is retried. After a failure the next call opens the port again,
//! which gets the line in step again.

use std::fmt;
use std::io::{self, Read, Write};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_protocol::{
    decode_frame, decode_wire_frame, encode_frame, encode_wire_frame, Frame, MessageType,
    FLAG_IS_ERROR_RESPONSE, FLAG_IS_RESPONSE, FLAG_RESPONSE_REQUIRED,
};
use board_vm_serial::{BoardSerialTransport, ClearBuffer, SerialConfig, SerialPort};

use crate::sync::{open_in_step, ConsoleTransport, Micros, TimedPort, Timing};
use crate::transport::{Connector, Link};

/// Largest frame the link carries, raw or on the wire.
const MAX_FRAME_BYTES: usize = 1024;
/// Request id of a `ping`: outside the ids an SDK counts up from 1 through in
/// any session short of 45,000 requests, and checked like any other.
const PING_REQUEST_ID: u16 = 0xB100;
/// The outer request id of the board's "invalid frame" ERROR: it could not
/// read the request, so it could not copy its id. (The id inside that error's
/// payload is 0xFFFF.) No request uses 0.
const UNREADABLE_REQUEST_ID: u16 = 0;
/// Longest silence an exchange may be given.
pub const MAX_TIMEOUT_MS: u64 = 600_000;
/// Time for a board that resets when its port is opened to boot.
pub const DEFAULT_SETTLE_MS: u64 = 2_000;
/// What the SDKs look for to tell a timeout from a broken link.
pub const TIMED_OUT: &str = "timed out waiting for Board VM response";

/// How to open a board's serial port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialOptions {
    pub path: String,
    pub baud_rate: u32,
    /// Longest silence from the board; see [`Timing::exchange_limit_us`].
    pub timeout: Duration,
    /// Text chunks to drop from the stream (BVM04h 2.1); empty drops none.
    pub console_prefix: String,
    /// How long to wait after opening, for a board that resets on open.
    pub settle: Duration,
    /// The path is a pseudo-terminal (tests): set no line rate and no DTR.
    pub pseudo_terminal: bool,
}

impl SerialOptions {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            baud_rate: 115_200,
            timeout: Duration::from_millis(5_000),
            console_prefix: String::new(),
            settle: Duration::from_millis(DEFAULT_SETTLE_MS),
            pseudo_terminal: false,
        }
    }

    /// What a session calls the connection.
    pub fn label(&self) -> String {
        format!("serial {} baud={}", self.path, self.baud_rate)
    }
}

/// The host's monotonic clock in microseconds, counted from now.
pub(crate) fn monotonic_micros() -> Micros {
    let start = Instant::now();
    Rc::new(move || u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX))
}

/// HELLO nonces no earlier session used: the wall clock's nanoseconds, then
/// a xorshift step per nonce. They need to differ from old ones still on the
/// line, not to be secret.
pub(crate) fn fresh_nonces() -> impl FnMut() -> u32 {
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
pub(crate) struct SerialLine {
    port: Box<dyn SerialPort>,
    send_limit: Duration,
    /// What `write_all` left of the limit, for the `flush` that follows.
    left: Option<Duration>,
}

impl SerialLine {
    /// `port`'s current timeout is the first send limit.
    pub(crate) fn new(port: Box<dyn SerialPort>) -> Self {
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

/// A transport whose silence limit can be changed between exchanges.
pub trait LinkTransport: RawFrameTransport {
    /// Bound the exchanges that follow, sends included.
    fn set_timeout(&mut self, timeout: Duration) -> io::Result<()>;

    /// The transport is about to be dropped by an owner that must not block.
    fn abandon(&mut self) {}
}

/// A serial port that is in step, filtered, bounded and quiet-closing.
pub struct SerialLink<P: TimedPort> {
    transport: ConsoleTransport<P>,
    baud_rate: u32,
}

impl<P: TimedPort> SerialLink<P> {
    /// Bring an already open `port` into step (BVM04h 2.2).
    pub fn start(
        port: P,
        prefix: &str,
        timing: &Timing,
        clock: Micros,
        nonces: &mut dyn FnMut() -> u32,
    ) -> Result<Self, String> {
        let transport =
            open_in_step(port, prefix, timing, clock, nonces).map_err(|error| error.to_string())?;
        Ok(Self {
            transport,
            baud_rate: timing.baud_rate,
        })
    }
}

impl<P: TimedPort> RawFrameTransport for SerialLink<P> {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        self.transport.exchange_raw_frame(request, response_out)
    }
}

impl<P: TimedPort> LinkTransport for SerialLink<P> {
    fn set_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        let timing = Timing {
            timeout,
            baud_rate: self.baud_rate,
        };
        let filter = self.transport.inner_mut();
        filter.set_exchange_limit_us(timing.exchange_limit_us());
        let port = filter.stream_mut();
        port.set_send_timeout(timeout)?;
        port.set_read_timeout(timeout)
    }

    fn abandon(&mut self) {
        self.transport.inner_mut().stream_mut().abandon();
    }
}

/// A serial port opened by the operating system, as [`SerialLink`] uses it.
pub struct OsSerialLink(SerialLink<SerialLine>);

impl RawFrameTransport for OsSerialLink {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        self.0.exchange_raw_frame(request, response_out)
    }
}

impl LinkTransport for OsSerialLink {
    fn set_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        self.0.set_timeout(timeout)
    }

    fn abandon(&mut self) {
        self.0.abandon();
    }
}

/// Open the port `options` names (8N1, DTR asserted, input cleared, settled)
/// and bring it into step. This is the one place the operating system's
/// serial port is named for both the session program and the SDKs.
pub fn open_serial_port(options: &SerialOptions) -> Result<OsSerialLink, String> {
    let path = &options.path;
    let baud = if options.pseudo_terminal {
        0
    } else {
        options.baud_rate
    };
    let mut config = SerialConfig::new(path)
        .baud_rate(baud)
        .timeout(options.timeout)
        .clear_on_open(false)
        .settle_on_open(options.settle);
    if !options.pseudo_terminal {
        config = config.dtr_on_open(true);
    }
    let port = BoardSerialTransport::<_, MAX_FRAME_BYTES>::open(&config)
        .map_err(|error| format!("{error:?} (serial {path})"))?
        .into_inner()
        .into_inner();
    port.clear(ClearBuffer::Input)
        .map_err(|error| format!("{error:?} (serial {path})"))?;
    let timing = Timing {
        timeout: options.timeout,
        baud_rate: options.baud_rate,
    };
    SerialLink::start(
        SerialLine::new(port),
        &options.console_prefix,
        &timing,
        monotonic_micros(),
        &mut fresh_nonces(),
    )
    .map(OsSerialLink)
    // What happened first, the port last: a long path must not push the
    // explanation out of the message.
    .map_err(|error| format!("{error} (serial {path})"))
}

/// Why an exchange gave no response frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkError {
    /// The port could not be opened or brought into step.
    Open(String),
    /// The request was not a frame; nothing was sent.
    BadRequest(&'static str),
    /// The board said nothing, or not all of it, in time.
    TimedOut,
    /// The link failed: a read or write error, or bytes that are no frame.
    Broken(&'static str),
    /// The response answers some other request.
    OutOfStep { expected: u16, got: u16 },
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open(message) => write!(f, "cannot open the board's port: {message}"),
            Self::BadRequest(why) => write!(f, "not a request frame: {why}"),
            Self::TimedOut => f.write_str(TIMED_OUT),
            Self::Broken(why) => write!(f, "the board link failed: {why}"),
            Self::OutOfStep { expected, got } => write!(
                f,
                "the response answers request {got}, not {expected}; the link was closed"
            ),
        }
    }
}

impl std::error::Error for LinkError {}

/// A board link that exchanges one frame at a time and reopens after a
/// failure.
pub struct WireLink<T: LinkTransport> {
    link: Link<T>,
    timeout: Duration,
    clock: Micros,
}

impl WireLink<OsSerialLink> {
    /// A link to a serial port, not yet open. `options.timeout` must be
    /// 1 ms to [`MAX_TIMEOUT_MS`].
    pub fn serial(options: SerialOptions) -> Result<Self, LinkError> {
        check_timeout(options.timeout)?;
        let timeout = options.timeout;
        let connect = Box::new(move || {
            open_serial_port(&options).map(|transport| (options.label(), transport))
        });
        Ok(Self::new(connect, timeout, monotonic_micros()))
    }
}

fn check_timeout(timeout: Duration) -> Result<(), LinkError> {
    if timeout >= Duration::from_millis(1) && timeout <= Duration::from_millis(MAX_TIMEOUT_MS) {
        Ok(())
    } else {
        Err(LinkError::BadRequest("the timeout must be 1..600000 ms"))
    }
}

impl<T: LinkTransport> WireLink<T> {
    /// A link over any connector; `timeout` is the one each new connection
    /// was opened with.
    pub fn new(connect: Connector<T>, timeout: Duration, clock: Micros) -> Self {
        Self {
            link: Link::new(connect),
            timeout,
            clock,
        }
    }

    /// Open now instead of on the first exchange.
    pub fn open(&mut self) -> Result<(), LinkError> {
        self.link
            .ensure_connected()
            .map(|_| ())
            .map_err(LinkError::Open)
    }

    pub fn is_open(&self) -> bool {
        self.link.is_connected()
    }

    /// Close at once, without the quiet wait, throwing away unsent output.
    /// For a finaliser; everything else should call [`WireLink::close`].
    pub fn close_now(&mut self) {
        if let Some(transport) = self.link.current_mut() {
            transport.abandon();
        }
        self.link.drop_connection();
    }

    /// Close the port once the line is quiet. Safe to call twice.
    pub fn close(&mut self) {
        self.link.drop_connection();
    }

    /// Send one wire frame and return the wire frame that answers it.
    /// `timeout` replaces the link's own for this exchange.
    pub fn exchange(
        &mut self,
        wire: &[u8],
        timeout: Option<Duration>,
    ) -> Result<Vec<u8>, LinkError> {
        if wire.len() > MAX_FRAME_BYTES {
            return Err(LinkError::BadRequest("longer than 1024 bytes"));
        }
        let mut raw = [0_u8; MAX_FRAME_BYTES];
        let length = decode_wire_frame(wire, &mut raw)
            .map_err(|_| LinkError::BadRequest("bad byte stuffing"))?;
        let request = &raw[..length];
        let response = self.exchange_raw(request, timeout)?;
        let mut out = vec![0_u8; response.len() + response.len() / 254 + 2];
        let written = encode_wire_frame(&response, &mut out)
            .map_err(|_| LinkError::Broken("the response does not fit a frame"))?;
        out.truncate(written);
        Ok(out)
    }

    /// PING the board. A board that is printing answers once it has printed.
    pub fn ping(&mut self, timeout: Option<Duration>) -> Result<(), LinkError> {
        let frame = Frame {
            flags: FLAG_RESPONSE_REQUIRED,
            message_type: MessageType::PING,
            request_id: PING_REQUEST_ID,
            payload: &[],
        };
        let mut raw = [0_u8; 16];
        // A fixed, empty frame always fits.
        let length = encode_frame(&frame, &mut raw)
            .map_err(|_| LinkError::BadRequest("PING does not encode"))?;
        let response = self.exchange_raw(&raw[..length], timeout)?;
        match decode_frame(&response) {
            Ok(answer) if answer.message_type == MessageType::PONG => Ok(()),
            _ => {
                self.close();
                Err(LinkError::Broken("PING was not answered by PONG"))
            }
        }
    }

    fn exchange_raw(
        &mut self,
        request: &[u8],
        timeout: Option<Duration>,
    ) -> Result<Vec<u8>, LinkError> {
        let expected = decode_frame(request)
            .map_err(|_| LinkError::BadRequest("bad header or checksum"))?
            .request_id;
        let timeout = timeout.unwrap_or(self.timeout);
        check_timeout(timeout)?;
        self.open()?;
        let result = self.attempt(request, expected, timeout);
        if result.is_err() {
            // A late or stray answer must not be read by the next exchange.
            self.close();
        }
        result
    }

    fn attempt(
        &mut self,
        request: &[u8],
        expected: u16,
        timeout: Duration,
    ) -> Result<Vec<u8>, LinkError> {
        let transport = self
            .link
            .current_mut()
            .ok_or(LinkError::Broken("the port is closed"))?;
        transport
            .set_timeout(timeout)
            .map_err(|_| LinkError::Broken("cannot set the port's timeout"))?;
        let mut response = vec![0_u8; MAX_FRAME_BYTES];
        let start = (self.clock)();
        let length = match transport.exchange_raw_frame(request, &mut response) {
            Ok(length) => length,
            Err(error) => {
                let waited = (self.clock)().saturating_sub(start);
                let limit = u64::try_from(timeout.as_micros()).unwrap_or(u64::MAX);
                return Err(match error {
                    TransportError::ResponseTooLarge => {
                        LinkError::Broken("the response is too large")
                    }
                    TransportError::Io if waited >= limit => LinkError::TimedOut,
                    TransportError::Io => LinkError::Broken("read or write failed"),
                });
            }
        };
        if length > response.len() {
            return Err(LinkError::Broken("the response is too large"));
        }
        response.truncate(length);
        let answer = decode_frame(&response)
            .map_err(|_| LinkError::Broken("the response is not an intact frame"))?;
        if answer.flags & FLAG_IS_RESPONSE == 0 {
            return Err(LinkError::Broken("the frame is not a response"));
        }
        let unreadable = answer.flags & FLAG_IS_ERROR_RESPONSE != 0
            && answer.request_id == UNREADABLE_REQUEST_ID;
        if answer.request_id != expected && !unreadable {
            return Err(LinkError::OutOfStep {
                expected,
                got: answer.request_id,
            });
        }
        Ok(response)
    }
}

#[cfg(all(test, unix))]
mod tests;
