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
//! Both bounds below turn a board that prints without end into an error
//! rather than a session that never answers.

use std::collections::VecDeque;
use std::io::{self, Read, Write};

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
        }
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
        self.stream.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}
