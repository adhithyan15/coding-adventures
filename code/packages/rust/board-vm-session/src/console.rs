//! # Boards that print on the protocol's own wire
//!
//! Board VM frames are COBS encoded, so a frame never contains a `00` byte
//! except the one that ends it. Some firmware uses the same wire for text:
//! the BVM20 bench's live build prints a `#BVMTRACE ...` chunk after every
//! RUN, also ended by `00`. A plain frame reader takes that chunk for the
//! next response and fails.
//!
//! [`ConsoleFilter`] sits between the serial port and the frame reader and
//! drops every chunk that contains a chosen prefix:
//!
//! ```text
//! wire    [response frame]00 [#BVMTRACE ... #SUM 12]00 [response frame]00
//! reader  [response frame]00                           [response frame]00
//! ```
//!
//! "Contains", not "starts with": a board's boot ROM prints text with no
//! terminator, so it arrives glued to the front of the first chunk.
//!
//! An empty chunk (a `00` with nothing before it) is dropped too. It cannot
//! be a frame, and a line that was idle low or a host driver replaying old
//! input delivers runs of them; passed on, the first one would be reported
//! as a response that is "too short".
//!
//! Three bounds turn a board that prints without end into an error rather
//! than a session that never answers. Two count bytes and chunks. They are
//! not enough alone: the port's read timeout is per byte, so a board that
//! sends one byte just inside every timeout keeps one request waiting for
//! 65,536 timeouts, and a board flooding console text at 115200 baud takes
//! 90 s to reach the chunk bound whatever the timeout says. The third bound
//! is therefore time ([`ConsoleFilter::with_exchange_limit`]):
//!
//! ```text
//!  write(request) ............ every byte read is checked ............
//!  ^ deadline = now + limit                         past it: TimedOut ^
//! ```
//!
//! The clock is passed in, so tests run hours of dribbling in microseconds.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::rc::Rc;

/// Microseconds on a clock that never goes back.
pub type Micros = Rc<dyn Fn() -> u64>;

/// Longest chunk held while looking for its terminator.
pub const MAX_CHUNK_BYTES: usize = 65_536;
/// Most chunks (console or empty) dropped in a row, without one passed through.
pub const MAX_SKIPPED_CHUNKS: usize = 16;

pub struct ConsoleFilter<S> {
    stream: S,
    prefix: Vec<u8>,
    /// The chunk being collected; kept across a timed-out read.
    partial: Vec<u8>,
    /// A chunk that passed, being handed to the reader.
    ready: VecDeque<u8>,
    skipped: usize,
    /// The clock and how long one exchange may take; `None`: no time bound.
    limit: Option<(Micros, u64)>,
    /// When the exchange in progress must be over.
    deadline: Option<u64>,
}

impl<S> ConsoleFilter<S> {
    /// `prefix` must not be empty; an empty one would match everything, so it
    /// matches nothing instead.
    pub fn new(stream: S, prefix: &str) -> Self {
        Self {
            stream,
            prefix: prefix.as_bytes().to_vec(),
            partial: Vec::new(),
            ready: VecDeque::new(),
            skipped: 0,
            limit: None,
            deadline: None,
        }
    }

    /// Bound each exchange in time: from a write (the request) until
    /// `limit_us` later, after which reads fail with `TimedOut`. A read can
    /// overrun by one read timeout of the stream below, never more.
    ///
    /// Without this the filter is bounded in bytes only, which is right for
    /// a stream that ends (a file, a test script) and wrong for a port.
    pub fn with_exchange_limit(mut self, clock: Micros, limit_us: u64) -> Self {
        self.limit = Some((clock, limit_us));
        self
    }

    /// Change the time allowed for the exchanges that follow.
    pub fn set_exchange_limit_us(&mut self, limit_us: u64) {
        if let Some((_, limit)) = &mut self.limit {
            *limit = limit_us;
        }
    }

    /// The stream below, for settings such as its read timeout.
    pub fn stream_mut(&mut self) -> &mut S {
        &mut self.stream
    }

    /// Start the time allowed for one exchange.
    fn start_exchange(&mut self) {
        if let Some((clock, limit_us)) = &self.limit {
            self.deadline = Some(clock().saturating_add(*limit_us));
        }
    }

    /// `TimedOut` once the exchange has used its time.
    fn check_deadline(&mut self) -> io::Result<()> {
        let Some((clock, _)) = &self.limit else {
            return Ok(());
        };
        let Some(deadline) = self.deadline else {
            // A read with no request before it: its time starts here.
            self.start_exchange();
            return Ok(());
        };
        if clock() < deadline {
            return Ok(());
        }
        // What was collected belongs to an exchange that is over.
        self.partial.clear();
        self.skipped = 0;
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "the board did not finish its answer in time",
        ))
    }

    fn is_console(&self) -> bool {
        !self.prefix.is_empty()
            && self
                .partial
                .windows(self.prefix.len())
                .any(|window| window == self.prefix)
    }
}

impl<S: Read> Read for ConsoleFilter<S> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        while self.ready.is_empty() {
            // Before every byte, so neither a dribble nor a flood of
            // console text can outlast the exchange.
            self.check_deadline()?;
            let mut byte = [0_u8; 1];
            if self.stream.read(&mut byte)? == 0 {
                return Ok(0);
            }
            self.partial.push(byte[0]);
            if byte[0] != 0 {
                if self.partial.len() >= MAX_CHUNK_BYTES {
                    self.partial.clear();
                    return Err(io::Error::other("an unterminated chunk from the board"));
                }
                continue;
            }
            // `partial` ends with the `00`, so length 1 is an empty chunk.
            if self.partial.len() == 1 || self.is_console() {
                self.partial.clear();
                self.skipped += 1;
                if self.skipped > MAX_SKIPPED_CHUNKS {
                    self.skipped = 0;
                    return Err(io::Error::other(
                        "the board sends only console text or empty chunks",
                    ));
                }
            } else {
                self.skipped = 0;
                self.ready.extend(self.partial.drain(..));
            }
        }
        let mut length = 0;
        while length < out.len() {
            match self.ready.pop_front() {
                Some(byte) => out[length] = byte,
                None => break,
            }
            length += 1;
        }
        Ok(length)
    }
}

impl<S: Write> Write for ConsoleFilter<S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        // A request is going out: its answer's time starts now.
        self.start_exchange();
        self.stream.write(bytes)
    }

    /// Forwarded whole. The default `write_all` calls `write` once per
    /// partial write, which would restart both this exchange's deadline and
    /// the stream's own each time a board took one more byte.
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.start_exchange();
        self.stream.write_all(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}
