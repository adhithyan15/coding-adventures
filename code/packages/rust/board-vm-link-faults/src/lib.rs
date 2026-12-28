//! # A fake wire that misbehaves on request
//!
//! Every Board VM transport sits on something that moves bytes: a socket, a
//! serial port, a UART. The interesting bugs live in the moments those things
//! misbehave, and real hardware will not misbehave on demand. So tests use a
//! *script*: a queue saying exactly what each `read` and `write` call will do.
//!
//! ```text
//!   reads :  [Data 05 01 ..] [Error Interrupted] [Data .. 00] [Eof]
//!   writes:  [Accept 3] [Fail BrokenPipe]        (then: accept everything)
//! ```
//!
//! One rule keeps tests honest: **a script that runs out reports `TimedOut`**.
//! That is what an idle port does, and it means a test that waits for bytes
//! that were never scripted fails quickly instead of hanging.

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};

use coding_adventures_test_bootstrap::prng::SplitMix64;

pub mod mutate;

/// A complete Board VM ping request on the wire, delimiter included.
pub const PING_WIRE: [u8; 10] = [0x02, 0x01, 0x04, 0x14, 0x01, 0x22, 0x03, 0x52, 0xCD, 0x00];
/// The reply a healthy device gives to [`PING_WIRE`].
pub const PONG_WIRE: [u8; 10] = [0x06, 0x01, 0x02, 0x15, 0x01, 0x22, 0x03, 0x65, 0xFF, 0x00];

/// One thing the next read (or reads) will do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Deliver these bytes, possibly across several reads.
    Data(Vec<u8>),
    /// `Ok(0)`: the peer closed, or the port returned nothing.
    Eof,
    /// One failed read with this kind.
    Error(ErrorKind),
    /// This byte, for ever: a line stuck with no frame delimiter (or stuck at
    /// zero). A reader without its own bound never gets past it.
    Stuck(u8),
}

/// One thing the next write will do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteStep {
    /// Take at most this many bytes. `Accept(0)` is a write that makes no
    /// progress.
    Accept(usize),
    /// Fail with this kind, taking nothing.
    Error(ErrorKind),
}

/// The other end of the link: given one complete wire frame (ending in its
/// zero delimiter), say what reads should see next.
pub type Peer = Box<dyn FnMut(&[u8]) -> Vec<Step>>;

/// `Read + Write` driven entirely by the test.
pub struct FaultyStream {
    reads: VecDeque<Step>,
    writes: VecDeque<WriteStep>,
    written: Vec<u8>,
    frame_start: usize,
    max_read: usize,
    flush_error: Option<ErrorKind>,
    peer: Option<Peer>,
    read_calls: usize,
}

impl Default for FaultyStream {
    fn default() -> Self {
        Self::new()
    }
}

impl FaultyStream {
    pub fn new() -> Self {
        Self {
            reads: VecDeque::new(),
            writes: VecDeque::new(),
            written: Vec::new(),
            frame_start: 0,
            max_read: usize::MAX,
            flush_error: None,
            peer: None,
            read_calls: 0,
        }
    }

    /// A stream whose reads deliver exactly `bytes`, then time out.
    pub fn with_read(bytes: &[u8]) -> Self {
        let mut stream = Self::new();
        stream.push(Step::Data(bytes.to_vec()));
        stream
    }

    /// Cap every read at `n` bytes; `1` is a slow trickle.
    pub fn max_read(mut self, n: usize) -> Self {
        self.max_read = n.max(1);
        self
    }

    /// Attach the device side of the conversation.
    pub fn with_peer(mut self, peer: impl FnMut(&[u8]) -> Vec<Step> + 'static) -> Self {
        self.peer = Some(Box::new(peer));
        self
    }

    pub fn push(&mut self, step: Step) {
        self.reads.push_back(step);
    }

    pub fn push_write(&mut self, step: WriteStep) {
        self.writes.push_back(step);
    }

    /// Fail the next `flush`.
    pub fn fail_next_flush(&mut self, kind: ErrorKind) {
        self.flush_error = Some(kind);
    }

    /// Every byte the writer managed to get through.
    pub fn written(&self) -> &[u8] {
        &self.written
    }

    /// How many times `read` has been called, to show that a loop is bounded.
    pub fn read_calls(&self) -> usize {
        self.read_calls
    }

    /// Bytes still scripted to arrive (a stuck line counts as none).
    pub fn pending_bytes(&self) -> usize {
        self.reads
            .iter()
            .map(|step| match step {
                Step::Data(bytes) => bytes.len(),
                _ => 0,
            })
            .sum()
    }

    /// Read outcomes still scripted, errors and ends of stream included.
    pub fn pending_steps(&self) -> usize {
        self.reads.len()
    }

    fn deliver_frames(&mut self) {
        let Some(peer) = self.peer.as_mut() else {
            return;
        };
        while let Some(end) = self.written[self.frame_start..]
            .iter()
            .position(|byte| *byte == 0)
        {
            let next = self.frame_start + end + 1;
            let steps = peer(&self.written[self.frame_start..next]);
            self.reads.extend(steps);
            self.frame_start = next;
        }
    }
}

impl Read for FaultyStream {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.read_calls += 1;
        if out.is_empty() {
            return Ok(0);
        }
        match self.reads.pop_front() {
            None => Err(ErrorKind::TimedOut.into()),
            Some(Step::Eof) => Ok(0),
            Some(Step::Error(kind)) => Err(kind.into()),
            Some(Step::Stuck(byte)) => {
                self.reads.push_front(Step::Stuck(byte));
                out[0] = byte;
                Ok(1)
            }
            Some(Step::Data(mut bytes)) => {
                let take = bytes.len().min(out.len()).min(self.max_read);
                out[..take].copy_from_slice(&bytes[..take]);
                bytes.drain(..take);
                if !bytes.is_empty() {
                    self.reads.push_front(Step::Data(bytes));
                }
                // An empty `Data` step is a zero-length read.
                Ok(take)
            }
        }
    }
}

impl Write for FaultyStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let take = match self.writes.pop_front() {
            None => bytes.len(),
            Some(WriteStep::Accept(n)) => n.min(bytes.len()),
            Some(WriteStep::Error(kind)) => return Err(kind.into()),
        };
        self.written.extend_from_slice(&bytes[..take]);
        self.deliver_frames();
        Ok(take)
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.flush_error.take() {
            Some(kind) => Err(kind.into()),
            None => Ok(()),
        }
    }
}

/// A replayable random source. Print the seed in every assertion message and a
/// failing case can be run again exactly.
#[derive(Debug, Clone)]
pub struct SeededRng(SplitMix64);

impl SeededRng {
    pub fn new(seed: u64) -> Self {
        Self(SplitMix64::new(seed))
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0.next_u64()
    }

    /// A number in `0..bound`; a bound of zero is treated as one.
    pub fn below(&mut self, bound: usize) -> usize {
        self.0.bounded(bound.max(1) as u64) as usize
    }

    pub fn byte(&mut self) -> u8 {
        self.0.next_u64() as u8
    }

    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.byte()).collect()
    }

    /// Random bytes containing no zero, so they cannot end a COBS frame.
    pub fn nonzero_bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| 1 + self.below(255) as u8).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_one(stream: &mut FaultyStream) -> io::Result<Option<u8>> {
        let mut byte = [0];
        stream.read(&mut byte).map(|n| (n == 1).then_some(byte[0]))
    }

    #[test]
    fn script_plays_in_order_and_then_times_out() {
        let mut stream = FaultyStream::new();
        stream.push(Step::Data(vec![1]));
        stream.push(Step::Eof);
        stream.push(Step::Error(ErrorKind::WouldBlock));
        stream.push(Step::Data(Vec::new()));
        assert_eq!(read_one(&mut stream).unwrap(), Some(1));
        assert_eq!(read_one(&mut stream).unwrap(), None);
        assert_eq!(
            read_one(&mut stream).unwrap_err().kind(),
            ErrorKind::WouldBlock
        );
        assert_eq!(read_one(&mut stream).unwrap(), None);
        assert_eq!(
            read_one(&mut stream).unwrap_err().kind(),
            ErrorKind::TimedOut
        );
        assert_eq!(stream.read_calls(), 5);
        assert_eq!(stream.read(&mut []).unwrap(), 0);
    }

    #[test]
    fn short_reads_and_stuck_lines() {
        let mut stream = FaultyStream::with_read(&[1, 2, 3]).max_read(1);
        let mut out = [0; 8];
        assert_eq!(stream.pending_bytes(), 3);
        assert_eq!(stream.pending_steps(), 1);
        assert_eq!(stream.read(&mut out).unwrap(), 1);
        assert_eq!(stream.pending_bytes(), 2);
        let mut stuck = FaultyStream::default();
        stuck.push(Step::Stuck(7));
        for _ in 0..1000 {
            assert_eq!(read_one(&mut stuck).unwrap(), Some(7));
        }
    }

    #[test]
    fn writes_follow_their_script_and_the_peer_sees_whole_frames() {
        let mut stream = FaultyStream::new()
            .with_peer(|frame| vec![Step::Data(vec![frame.len() as u8])]);
        stream.push_write(WriteStep::Accept(1));
        stream.push_write(WriteStep::Error(ErrorKind::BrokenPipe));
        stream.push_write(WriteStep::Accept(0));
        assert_eq!(stream.write(&[9, 8, 0]).unwrap(), 1);
        assert_eq!(
            stream.write(&[8, 0]).unwrap_err().kind(),
            ErrorKind::BrokenPipe
        );
        assert_eq!(stream.write(&[8, 0]).unwrap(), 0);
        assert_eq!(stream.pending_bytes(), 0);
        assert_eq!(stream.write(&[8, 0, 5, 0]).unwrap(), 4);
        assert_eq!(stream.written(), &[9, 8, 0, 5, 0]);
        // Two frames completed: [9 8 0] and [5 0].
        assert_eq!(read_one(&mut stream).unwrap(), Some(3));
        assert_eq!(read_one(&mut stream).unwrap(), Some(2));
    }

    #[test]
    fn flush_fails_once() {
        let mut stream = FaultyStream::new();
        stream.fail_next_flush(ErrorKind::BrokenPipe);
        assert!(stream.flush().is_err());
        assert!(stream.flush().is_ok());
    }

    #[test]
    fn the_generator_replays_from_its_seed() {
        let mut a = SeededRng::new(7);
        let mut b = SeededRng::new(7);
        assert_eq!(a.bytes(64), b.bytes(64));
        assert!(a.nonzero_bytes(4096).iter().all(|byte| *byte != 0));
        assert_eq!(a.below(0), 0);
        assert!(a.below(3) < 3);
        assert_ne!(a.next_u64(), SeededRng::new(8).next_u64());
    }
}
