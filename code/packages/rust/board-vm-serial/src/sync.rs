//! # Getting in step with a serial line before trusting it
//!
//! A freshly opened serial port is not a clean slate. Three things can be
//! waiting on it, none of them an answer to anything this session asked:
//!
//! ```text
//!  where it comes from            what the reader sees first
//!  -----------------------------  ------------------------------------------
//!  an earlier session, aborted    answers to its requests; half a frame in
//!                                 the board's decoder; a long run still going
//!  the board's console            the tail of a text chunk, cut mid-chunk
//!  the host's serial driver       bytes the board never sent (see below)
//! ```
//!
//! The third is the surprising one, and it was measured, not guessed. On
//! macOS, closing a CP210x USB serial adapter (the bridge on an ESP32 DevKit)
//! *while bytes are still arriving* leaves its driver broken for the next
//! open: every read then returns old input again, zeros and copies of the
//! last bytes received, at four times the speed the line can carry, with no
//! end. `tcflush` does not clear it and neither does reopening. It stops
//! when new bytes really arrive from the board, and sometimes only at the
//! second arrival.
//!
//! A session used to close its port the moment `quit` was read, while the
//! board was still sending the trace of the last run. The next session then
//! read a lone `00` as the answer to HELLO, failed at once, and closed the
//! port while the real answer was arriving, which broke the next one too.
//!
//! Two rules fix this, and they do not depend on which of the three it was:
//!
//! 1. **Close only a quiet line** ([`QuietClose`]). Before the port is
//!    closed, read and discard until nothing has arrived for
//!    [`QUIET_MS`].
//! 2. **Prove the line is in step before using it** ([`synchronise`]). Send
//!    HELLO with a nonce nobody has used before, discard everything that is
//!    not the answer to it, then wait for quiet:
//!
//! ```text
//!  host   00 HELLO(n1) ..........250 ms.......... 00 HELLO(n2) ...
//!  line   <noise> <old answers> <junk+ACK(n1) glued>      ACK(n2) <quiet>
//!                                 ^ undecodable: dropped  ^ in step
//! ```
//!
//!    The leading `00` ends whatever half frame the board's decoder holds.
//!    Asking again costs 30 bytes and is what ends the driver's replay. An
//!    answer to *any* HELLO of this start-up counts, so a board that was
//!    busy and answers them all late is still accepted; the quiet wait then
//!    swallows the answers to the others.
//!
//! When it cannot get in step it says what it saw ([`SyncError`]), instead
//! of reporting the first stray byte as a malformed HELLO answer.
//!
//! Everything the code needs from the outside is passed in: the port (any
//! [`TimedPort`]), the clock and the nonce source. Tests replace all three.

use std::fmt;
use std::io::{self, Read, Write};
use std::time::Duration;

use board_vm_protocol::{
    decode_frame, decode_hello_ack, decode_wire_frame, encode_frame, encode_hello,
    encode_wire_frame, Frame, Hello, MessageType, FLAG_IS_ERROR_RESPONSE, FLAG_IS_RESPONSE,
    FLAG_RESPONSE_REQUIRED,
};
use board_vm_stream::StreamTransport;

pub use crate::console::Micros;
use crate::console::{ConsoleFilter, MAX_CHUNK_BYTES};

/// The host name in every start-up HELLO. `board-vm-cli` re-exports it as
/// its default, so it is written once.
pub const HOST_NAME: &str = "board-vm-cli";
/// A line with nothing on it for this long is quiet. The longest pause seen
/// inside one burst from a board was 16 ms (the USB bridge's latency timer).
pub const QUIET_MS: u64 = 50;
/// Longest wait for quiet before closing: longer than the longest thing a
/// board sends in one go (a full bench trace is 170 ms at 921600 baud).
pub const QUIET_LIMIT_MS: u64 = 1_000;
/// Longest wait for quiet after an answered HELLO. Old answers still on
/// their way are a few frames; a line noisy for longer is asked again.
pub const SYNC_QUIET_LIMIT_MS: u64 = 200;
/// How long one read waits, so every deadline is looked at this often.
pub const POLL_MS: u64 = 10;
/// Wait after the first HELLO. Until a HELLO is answered each later wait is
/// twice the one before; after that the board is known to be there and
/// every wait is this long.
pub const FIRST_ROUND_MS: u64 = 250;
/// Most HELLOs one start-up sends (240 bytes: any board's input buffer
/// holds them while it finishes an old run).
pub const MAX_ROUNDS: usize = 8;
/// A chunk longer than any frame is noise; no more than this is kept of it.
const MAX_SYNC_CHUNK: usize = 1024;
/// Request ids of the start-up HELLOs. The client counts up from 1, so an
/// answer to one of these can never be taken for an answer to the client.
const SYNC_REQUEST_ID: u16 = 0xB000;

/// What start-up needs from a port beyond reading and writing.
pub trait TimedPort: Read + Write {
    /// Bound every later `read`. A read that gets nothing in that time must
    /// fail with `TimedOut` (or `WouldBlock`), or return `Ok(0)`.
    fn set_read_timeout(&mut self, timeout: Duration) -> io::Result<()>;

    /// Bound each later send (`write_all` plus `flush`), for a port where
    /// that is separate from the read timeout. Start-up shortens the read
    /// timeout to poll; a send must not be cut short by that.
    fn set_send_timeout(&mut self, _timeout: Duration) -> io::Result<()> {
        Ok(())
    }

    /// Throw away output the far end has not taken.
    fn discard_output(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The settings of one start-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// How long to try; also the read timeout the port is left with.
    pub timeout: Duration,
    /// Only used to recognise bytes arriving faster than the line can carry.
    pub baud_rate: u32,
}

impl Timing {
    /// The longest one exchange may take, in microseconds: the timeout (a
    /// foreground run may stay silent that long before its report) plus the
    /// time the line needs to carry one console chunk of the largest size,
    /// so a full trace in front of an answer still fits.
    ///
    /// ```text
    ///  1000 ms at 921600 baud:  1000 + 65536 x 10 / 921600 s = 1711 ms
    ///  1000 ms at 115200 baud:  1000 + 65536 x 10 / 115200 s = 6689 ms
    /// ```
    pub fn exchange_limit_us(&self) -> u64 {
        let timeout_us = u64::try_from(self.timeout.as_micros()).unwrap_or(u64::MAX);
        let chunk_us = (MAX_CHUNK_BYTES as u64 * 10_000_000)
            .checked_div(u64::from(self.baud_rate))
            .unwrap_or(0);
        timeout_us.saturating_add(chunk_us)
    }
}

/// What was thrown away on the way to being in step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Discarded {
    /// Every byte received that was not the accepted answer.
    pub bytes: u64,
    /// Intact frames among them: answers to somebody else's requests.
    pub frames: u32,
    /// HELLOs sent.
    pub hellos: u32,
}

/// Why the line could not be brought into step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncError {
    /// The port itself failed.
    Io(io::ErrorKind),
    /// Nothing at all came back.
    Silent { waited_ms: u64, hellos: u32 },
    /// Bytes came back, but never an answer to one of our HELLOs.
    Unanswered {
        waited_ms: u64,
        seen: Discarded,
        faster_than_line: bool,
    },
    /// HELLO was answered, but the line never stopped delivering bytes.
    NeverQuiet {
        waited_ms: u64,
        seen: Discarded,
        faster_than_line: bool,
    },
}

/// The hint for input that no board on this line could have sent.
const REPLAY_HINT: &str = "; they arrived faster than the line can carry, so the host's serial \
driver is replaying old input (starting again may clear it; unplugging the adapter does)";

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hint = |fast: &bool| if *fast { REPLAY_HINT } else { "" };
        match self {
            Self::Io(kind) => write!(f, "the port failed while starting: {kind}"),
            Self::Silent { waited_ms, hellos } => write!(
                f,
                "no answer to {hellos} HELLO in {waited_ms} ms: the board sent nothing"
            ),
            Self::Unanswered {
                waited_ms,
                seen,
                faster_than_line,
            } => write!(
                f,
                "no answer to {} HELLO in {waited_ms} ms: discarded {} bytes, {} of them whole \
                 frames answering earlier requests{}",
                seen.hellos,
                seen.bytes,
                seen.frames,
                hint(faster_than_line)
            ),
            Self::NeverQuiet {
                waited_ms,
                seen,
                faster_than_line,
            } => write!(
                f,
                "HELLO was answered but the line never went quiet: {} bytes in {waited_ms} ms{}",
                seen.bytes,
                hint(faster_than_line)
            ),
        }
    }
}

impl From<io::Error> for SyncError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.kind())
    }
}

/// True for the errors that only mean "nothing arrived in time".
fn is_no_data(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

/// Read and discard until nothing has arrived for `quiet_us`. Returns
/// whether the line went quiet within `limit_us`, and the bytes discarded.
///
/// ```text
///  bytes   xxxx x  xx............
///  quiet        ^--^ too short    ^ quiet_us with nothing: done
/// ```
pub fn wait_quiet<P: TimedPort>(
    port: &mut P,
    clock: &Micros,
    quiet_us: u64,
    limit_us: u64,
) -> io::Result<(bool, u64)> {
    let start = clock();
    let mut last_byte = start;
    let mut bytes = 0_u64;
    let mut buffer = [0_u8; 256];
    loop {
        let got = match port.read(&mut buffer) {
            Ok(length) => length,
            Err(error) if is_no_data(&error) => 0,
            Err(error) => return Err(error),
        };
        let now = clock();
        if got > 0 {
            bytes += got as u64;
            last_byte = now;
        } else if now.saturating_sub(last_byte) >= quiet_us {
            return Ok((true, bytes));
        }
        if now.saturating_sub(start) >= limit_us {
            return Ok((false, bytes));
        }
    }
}

/// `00`, then a HELLO frame carrying `nonce`.
fn hello_bytes(nonce: u32, request_id: u16) -> Vec<u8> {
    let mut payload = [0_u8; 64];
    let mut raw = [0_u8; 96];
    let mut wire = [0_u8; 128];
    let hello = Hello {
        min_version: 1,
        max_version: 1,
        host_name: HOST_NAME,
        host_nonce: nonce,
    };
    // The buffers are sized for this fixed message, so encoding cannot fail;
    // an empty result would only make the round go unanswered.
    let length = encode_hello(&hello, &mut payload)
        .and_then(|payload_len| {
            let frame = Frame {
                flags: FLAG_RESPONSE_REQUIRED,
                message_type: MessageType::HELLO,
                request_id,
                payload: &payload[..payload_len],
            };
            encode_frame(&frame, &mut raw)
        })
        .and_then(|raw_len| encode_wire_frame(&raw[..raw_len], &mut wire))
        .unwrap_or(0);
    let mut bytes = vec![0_u8];
    bytes.extend_from_slice(&wire[..length]);
    bytes
}

/// What one `00`-terminated chunk turned out to be.
#[derive(Debug, PartialEq, Eq)]
enum Chunk {
    /// The answer to one of this start-up's HELLOs.
    Ours,
    /// An intact frame that answers something else.
    StaleFrame,
    /// Not a frame: console text, an empty chunk, a cut or glued frame.
    Noise,
}

fn classify(wire: &[u8], sent: &[u32]) -> Chunk {
    let mut raw = [0_u8; MAX_SYNC_CHUNK];
    let Ok(raw_len) = decode_wire_frame(wire, &mut raw) else {
        return Chunk::Noise;
    };
    // `decode_frame` checks the CRC, so text that happens to be valid COBS
    // does not get this far.
    let Ok(frame) = decode_frame(&raw[..raw_len]) else {
        return Chunk::Noise;
    };
    let plain_response =
        frame.flags & FLAG_IS_RESPONSE != 0 && frame.flags & FLAG_IS_ERROR_RESPONSE == 0;
    if plain_response && frame.message_type == MessageType::HELLO_ACK {
        if let Ok(ack) = decode_hello_ack(frame.payload) {
            if sent.contains(&ack.host_nonce) {
                return Chunk::Ours;
            }
        }
    }
    Chunk::StaleFrame
}

/// Read until `until_us`, or until a chunk is the answer to one of `sent`.
fn await_answer<P: TimedPort>(
    port: &mut P,
    clock: &Micros,
    until_us: u64,
    sent: &[u32],
    chunk: &mut Vec<u8>,
    seen: &mut Discarded,
) -> Result<bool, SyncError> {
    let mut buffer = [0_u8; 256];
    loop {
        let got = match port.read(&mut buffer) {
            Ok(length) => length,
            Err(error) if is_no_data(&error) => 0,
            Err(error) => return Err(error.into()),
        };
        seen.bytes += got as u64;
        for &byte in &buffer[..got] {
            // Past the size of any frame the rest is dropped, but the `00`
            // that ends the chunk is still looked for.
            if chunk.len() < MAX_SYNC_CHUNK || byte == 0 {
                chunk.push(byte);
            }
            if byte != 0 {
                continue;
            }
            let kind = classify(chunk, sent);
            let length = chunk.len() as u64;
            chunk.clear();
            match kind {
                Chunk::Ours => {
                    // The accepted answer is not "discarded". What follows
                    // it in this read is left for the quiet wait to judge.
                    seen.bytes = seen.bytes.saturating_sub(length);
                    return Ok(true);
                }
                Chunk::StaleFrame => seen.frames = seen.frames.saturating_add(1),
                Chunk::Noise => {}
            }
        }
        if clock() >= until_us {
            return Ok(false);
        }
    }
}

/// More bytes than `baud_rate` can carry in `elapsed_us` (10 bits a byte).
fn faster_than_line(bytes: u64, elapsed_us: u64, baud_rate: u32) -> bool {
    let carried = u128::from(baud_rate) * u128::from(elapsed_us) / 10_000_000;
    u128::from(bytes) > carried
}

/// Bring `port` into step with the board (rule 2 in the module text).
///
/// On success the port's read timeout is `timing.timeout` and the line has
/// been quiet for [`QUIET_MS`]: the next byte read answers the next request.
pub fn synchronise<P: TimedPort>(
    port: &mut P,
    timing: &Timing,
    clock: &Micros,
    nonces: &mut dyn FnMut() -> u32,
) -> Result<Discarded, SyncError> {
    let start = clock();
    let timeout_us = u64::try_from(timing.timeout.as_micros()).unwrap_or(u64::MAX);
    let deadline = start.saturating_add(timeout_us);
    port.set_read_timeout(Duration::from_millis(POLL_MS))?;

    let mut seen = Discarded::default();
    let mut sent: Vec<u32> = Vec::with_capacity(MAX_ROUNDS);
    let mut chunk: Vec<u8> = Vec::new();
    let mut round_us = FIRST_ROUND_MS * 1_000;
    let mut answered = false;

    // The timeout bounds the wait for a first answer. Once a board has
    // answered, a noisy line gets every remaining round: that is at most
    // MAX_ROUNDS x (FIRST_ROUND_MS + SYNC_QUIET_LIMIT_MS) more.
    while sent.len() < MAX_ROUNDS && (answered || clock() < deadline) {
        let nonce = nonces();
        let request_id = SYNC_REQUEST_ID + sent.len() as u16;
        port.write_all(&hello_bytes(nonce, request_id))?;
        port.flush()?;
        sent.push(nonce);
        seen.hellos += 1;

        let round_end = if answered {
            // The board is there and the line is noisy: ask at a steady
            // pace, whatever is left of the timeout.
            clock().saturating_add(FIRST_ROUND_MS * 1_000)
        } else if sent.len() == MAX_ROUNDS {
            // The last HELLO gets all the time that is left.
            deadline
        } else {
            deadline.min(clock().saturating_add(round_us))
        };
        round_us = round_us.saturating_mul(2);
        if !await_answer(port, clock, round_end, &sent, &mut chunk, &mut seen)? {
            continue;
        }
        answered = true;
        chunk.clear();
        let (quiet, extra) =
            wait_quiet(port, clock, QUIET_MS * 1_000, SYNC_QUIET_LIMIT_MS * 1_000)?;
        seen.bytes += extra;
        if quiet {
            port.set_read_timeout(timing.timeout)?;
            return Ok(seen);
        }
        // Still noisy: ask again. A real arrival is what ends a replay.
    }

    let waited_us = clock().saturating_sub(start);
    let waited_ms = waited_us / 1_000;
    let fast = faster_than_line(seen.bytes, waited_us, timing.baud_rate);
    Err(if answered {
        SyncError::NeverQuiet {
            waited_ms,
            seen,
            faster_than_line: fast,
        }
    } else if seen.bytes == 0 {
        SyncError::Silent {
            waited_ms,
            hellos: seen.hellos,
        }
    } else {
        SyncError::Unanswered {
            waited_ms,
            seen,
            faster_than_line: fast,
        }
    })
}

/// A port that waits for the line to go quiet before it is closed (rule 1).
///
/// Dropping is the only way a port closes here, and it happens on every way
/// out: `quit`, end of input, a failed start, a dropped connection. The wait
/// is best effort and bounded by [`QUIET_LIMIT_MS`]; a process that is
/// killed skips it, which is what [`synchronise`] is for.
pub struct QuietClose<P: TimedPort> {
    port: P,
    clock: Micros,
    /// Set by [`QuietClose::abandon`]: close at once.
    abandoned: bool,
}

impl<P: TimedPort> QuietClose<P> {
    pub fn new(port: P, clock: Micros) -> Self {
        Self {
            port,
            clock,
            abandoned: false,
        }
    }

    /// Give up on the quiet wait, for an owner that must not block (a
    /// garbage collector). Queued output is thrown away so that closing does
    /// not wait for it either. The next opener's synchronisation (rule 2) is
    /// what copes with whatever the board was still sending.
    pub fn abandon(&mut self) {
        self.abandoned = true;
        // Best effort: the port is going away.
        let _ = self.port.discard_output();
    }
}

impl<P: TimedPort> Drop for QuietClose<P> {
    fn drop(&mut self) {
        if self.abandoned {
            return;
        }
        // Nothing can be done about a failure here, and nobody is left to
        // tell: the port is closed next whatever happens.
        let _ = self
            .port
            .set_read_timeout(Duration::from_millis(POLL_MS))
            .and_then(|()| {
                wait_quiet(
                    &mut self.port,
                    &self.clock,
                    QUIET_MS * 1_000,
                    QUIET_LIMIT_MS * 1_000,
                )
            });
    }
}

impl<P: TimedPort> Read for QuietClose<P> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.port.read(out)
    }
}

impl<P: TimedPort> Write for QuietClose<P> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.port.write(bytes)
    }

    /// Forwarded whole, so the port's one deadline covers the whole buffer.
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.port.write_all(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.port.flush()
    }
}

impl<P: TimedPort> TimedPort for QuietClose<P> {
    fn set_read_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        self.port.set_read_timeout(timeout)
    }

    fn set_send_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        self.port.set_send_timeout(timeout)
    }

    fn discard_output(&mut self) -> io::Result<()> {
        self.port.discard_output()
    }
}

/// The frame transport over a console-printing board's port.
pub type ConsoleTransport<P> = StreamTransport<ConsoleFilter<QuietClose<P>>, 1024>;

/// The frame transport over a stream that gets the time bound only.
pub type BoundedTransport<S> = StreamTransport<ConsoleFilter<S>, 1024>;

/// Frames over `stream` with every exchange bounded by
/// [`Timing::exchange_limit_us`], and nothing else: no start-up HELLO, no
/// quiet close, no console prefix. For streams that are not a serial line
/// (a socket), where the two rules above have nothing to fix but a peer can
/// still send one byte inside every read timeout.
///
/// ```text
///  plain frame reader, 1024-byte frames, 1 s timeout:  1024 x 1 s = 17 min
///  with the bound, 115200 baud:                          6.7 s
/// ```
pub fn bounded_frames<S: Read + Write>(
    stream: S,
    timing: &Timing,
    clock: Micros,
) -> BoundedTransport<S> {
    // An empty prefix matches nothing, so only empty chunks are dropped.
    let filter =
        ConsoleFilter::new(stream, "").with_exchange_limit(clock, timing.exchange_limit_us());
    StreamTransport::new(filter)
}

/// Both rules and the console filter around one open port: the transport a
/// session uses for every serial port. `prefix` names the text chunks of a
/// board that prints on the protocol's wire; an empty one drops none.
///
/// A port that cannot be brought into step is still closed quietly, so one
/// failed start does not cause the next. Every exchange on the transport is
/// bounded by [`Timing::exchange_limit_us`].
pub fn open_in_step<P: TimedPort>(
    port: P,
    prefix: &str,
    timing: &Timing,
    clock: Micros,
    nonces: &mut dyn FnMut() -> u32,
) -> Result<ConsoleTransport<P>, SyncError> {
    let mut port = QuietClose::new(port, clock.clone());
    synchronise(&mut port, timing, &clock, nonces)?;
    let filter =
        ConsoleFilter::new(port, prefix).with_exchange_limit(clock, timing.exchange_limit_us());
    Ok(StreamTransport::new(filter))
}
