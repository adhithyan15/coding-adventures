//! A scripted serial line with a board on it, and every fault start-up has to
//! survive. Shared by `board-vm-serial`'s synchronisation tests and by
//! `board-vm-session`'s tests of a session over the same line.
//!
//! The byte strings were captured from an ESP32 DevKit V1 running the BVM20
//! bench's live firmware, on the day the fault was found.

// Each test binary uses its own subset.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::rc::Rc;
use std::time::Duration;

use board_vm_loopback::LoopbackBoard;
use board_vm_protocol::{decode_wire_frame, encode_wire_frame};
use board_vm_serial::sync::{Micros, TimedPort, Timing};

/// A HELLO_ACK to an earlier session: request id 1, the fixed nonce.
pub const OLD_ACK: &[u8] =
    b"\x05\x01\x02\x02\x01)*\x01\x0fesp32-devkit-v1\x0eboard-vm-esp32\x01\xd0\xa2\xb0\x97\x1b\x83\x01\x04\x01\\M\x00";
/// The answer to an earlier session's PING.
pub const OLD_PONG: &[u8] = b"\x05\x01\x02\x15\x02\x01\x03\xb1\xc6\x00";
/// What the board answers to a chunk that is not a frame.
pub const INVALID_FRAME: &[u8] =
    b"\x04\x01\x06\x13\x01\x03\x18\x01\x01\x01\x17\xff\xff\xff\xff\xff\xff\x0dinvalid frame\x98\x0c\x00";
/// The end of a `#BVMTRACE` chunk whose start an earlier reader consumed.
pub const TRACE_TAIL: &[u8] = b"511927\n#SUM 125247427\n\x00";

pub const MS: u64 = 1_000;

/// The line, the board on it, and the faults.
pub struct State {
    pub now: u64,
    pub read_timeout: u64,
    /// Bytes on their way to the host: (when they arrive, the byte).
    pub inbox: VecDeque<(u64, u8)>,
    pub board: LoopbackBoard<512, 8, 8>,
    /// The board's frame decoder; a test may leave half a frame in it.
    pub decoder: Vec<u8>,
    /// The board answers nothing before this time (it is running a program).
    pub busy_until: u64,
    /// The board never answers.
    pub mute: bool,
    /// The host driver replays old input until this many real bursts have
    /// been read (`u32::MAX`: for ever).
    pub replay_until_arrivals: u32,
    /// Bytes with no terminator stuck to the front of the next answer.
    pub glue: Vec<u8>,
    /// The line prints console text for ever, this many bytes a millisecond
    /// (0: it does not).
    pub chatter_per_ms: u64,
    /// The chatter is `#BVM` console chunks of 60,000 bytes, each ended by
    /// `00`, instead of text that never ends. This many bytes sent so far.
    pub chatter_chunks: Option<u64>,
    /// One byte arrives every this many microseconds (0: no dribble).
    pub dribble_every_us: u64,
    pub read_error: Option<io::ErrorKind>,
    pub write_error: Option<io::ErrorKind>,
    pub written: Vec<u8>,
    pub timeouts_set: Vec<u64>,
    /// Set when the port is dropped: bytes that were still to arrive.
    pub unread_at_close: Option<usize>,
}

#[derive(Clone)]
pub struct Line(pub Rc<RefCell<State>>);

impl Line {
    pub fn new() -> Self {
        Self(Rc::new(RefCell::new(State {
            now: 0,
            read_timeout: 1_000 * MS,
            inbox: VecDeque::new(),
            board: LoopbackBoard::new(),
            decoder: Vec::new(),
            busy_until: 0,
            mute: false,
            replay_until_arrivals: 0,
            glue: Vec::new(),
            chatter_per_ms: 0,
            chatter_chunks: None,
            dribble_every_us: 0,
            read_error: None,
            write_error: None,
            written: Vec::new(),
            timeouts_set: Vec::new(),
            unread_at_close: None,
        })))
    }

    pub fn with(setup: impl FnOnce(&mut State)) -> Self {
        let line = Self::new();
        setup(&mut line.0.borrow_mut());
        line
    }

    pub fn clock(&self) -> Micros {
        let state = self.0.clone();
        Rc::new(move || state.borrow().now)
    }

    pub fn port(&self) -> Port {
        Port(self.0.clone())
    }

    pub fn now_ms(&self) -> u64 {
        self.0.borrow().now / MS
    }
}

impl State {
    /// Bytes that arrive `after_us` from now, in order.
    pub fn arrive(&mut self, after_us: u64, bytes: &[u8]) {
        let last = self.inbox.back().map_or(0, |(at, _)| *at);
        let at = last.max(self.now + after_us);
        self.inbox.extend(bytes.iter().map(|&byte| (at, byte)));
    }

    /// The board reads one `00`-terminated chunk and answers it.
    fn board_reads(&mut self, wire: &[u8]) {
        if self.mute {
            return;
        }
        let mut raw = [0_u8; 1024];
        let mut answer = [0_u8; 1024];
        let mut wire_answer = [0_u8; 1100];
        let mut payload = [0_u8; 512];
        let reply: Vec<u8> = decode_wire_frame(wire, &mut raw)
            .ok()
            .and_then(|length| {
                self.board
                    .handle_raw_frame(&raw[..length], &mut payload, &mut answer)
                    .ok()
            })
            .and_then(|length| encode_wire_frame(&answer[..length], &mut wire_answer).ok())
            .map_or_else(
                || INVALID_FRAME.to_vec(),
                |length| wire_answer[..length].to_vec(),
            );
        // The glue sticks to an answer to a real frame, not to the
        // complaint about the resynchronisation byte.
        let glue = if reply == INVALID_FRAME {
            Vec::new()
        } else {
            std::mem::take(&mut self.glue)
        };
        let wait = self.busy_until.saturating_sub(self.now) + 2 * MS;
        self.arrive(wait, &glue);
        self.arrive(wait, &reply);
    }
}

pub struct Port(pub Rc<RefCell<State>>);

impl Read for Port {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let mut state = self.0.borrow_mut();
        if let Some(kind) = state.read_error {
            return Err(io::Error::from(kind));
        }
        // Console text at a believable rate: time passes as it arrives.
        let length = out.len().min(64);
        if state.dribble_every_us > 0 {
            // One byte, just inside the session's read timeout, for ever.
            // A reader with a shorter timeout than the gap (the quiet wait)
            // sees silence.
            if state.dribble_every_us > state.read_timeout {
                state.now += state.read_timeout;
                return Err(io::Error::from(io::ErrorKind::TimedOut));
            }
            state.now += state.dribble_every_us;
            out[0] = b'x';
            return Ok(1);
        }
        if let Some(took) = (length as u64 * MS).checked_div(state.chatter_per_ms) {
            out[..length].fill(b'x');
            if let Some(sent) = state.chatter_chunks {
                for (index, byte) in out[..length].iter_mut().enumerate() {
                    *byte = match (sent + index as u64) % 60_000 {
                        at @ 0..=3 => b"#BVM"[at as usize],
                        59_999 => 0,
                        _ => b'x',
                    };
                }
                state.chatter_chunks = Some(sent + length as u64);
            }
            state.now += took;
            return Ok(length);
        }
        let until = state.now + state.read_timeout;
        let next_at = state.inbox.front().map(|(at, _)| *at);
        if next_at.is_some_and(|at| at <= state.now)
            || (next_at.is_some_and(|at| at <= until) && state.replay_until_arrivals == 0)
        {
            let at = next_at.unwrap_or(0);
            state.now = state.now.max(at);
            let mut length = 0;
            while length < out.len() {
                match state.inbox.front() {
                    Some(&(ready, byte)) if ready <= state.now => {
                        out[length] = byte;
                        state.inbox.pop_front();
                        length += 1;
                    }
                    _ => break,
                }
            }
            if state.replay_until_arrivals != u32::MAX {
                state.replay_until_arrivals = state.replay_until_arrivals.saturating_sub(1);
            }
            return Ok(length);
        }
        if state.replay_until_arrivals > 0 {
            // 256 bytes every 400 us is 640 KB/s: seven times what 921600
            // baud carries, as measured. Zeros, then old input again.
            for (index, byte) in out.iter_mut().enumerate() {
                *byte = if index < 64 {
                    0
                } else {
                    OLD_ACK[index % OLD_ACK.len()]
                };
            }
            state.now += 400;
            return Ok(out.len());
        }
        state.now = until;
        Err(io::Error::from(io::ErrorKind::TimedOut))
    }
}

impl Write for Port {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut state = self.0.borrow_mut();
        if let Some(kind) = state.write_error {
            return Err(io::Error::from(kind));
        }
        state.written.extend_from_slice(bytes);
        for &byte in bytes {
            state.decoder.push(byte);
            if byte == 0 {
                let chunk = std::mem::take(&mut state.decoder);
                state.board_reads(&chunk);
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl TimedPort for Port {
    fn set_read_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        let mut state = self.0.borrow_mut();
        state.read_timeout = timeout.as_micros() as u64;
        let micros = state.read_timeout;
        state.timeouts_set.push(micros);
        Ok(())
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        let mut state = self.0.borrow_mut();
        state.unread_at_close = Some(state.inbox.len());
    }
}

pub fn timing(timeout_ms: u64) -> Timing {
    Timing {
        timeout: Duration::from_millis(timeout_ms),
        baud_rate: 921_600,
    }
}

/// Nonces 0x1000_0001, 0x1000_0002, ...: never the old fixed one.
pub fn nonces() -> impl FnMut() -> u32 {
    let mut next = 0x1000_0000_u32;
    move || {
        next += 1;
        next
    }
}
