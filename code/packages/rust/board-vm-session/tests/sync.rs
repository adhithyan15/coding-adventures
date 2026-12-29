//! Start-up synchronisation and quiet closing, against a scripted serial
//! line. Every fault is injected, handled, and followed by real work on the
//! same line; each has a control showing the fault breaks a start without
//! the fix.
//!
//! The byte strings below were captured from an ESP32 DevKit V1 running the
//! BVM20 bench's live firmware, on the day the fault was found.

mod common;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::rc::Rc;
use std::time::Duration;

use board_vm_client::{BoardVmClient, RawFrameTransport};
use board_vm_protocol::{decode_wire_frame, encode_wire_frame};
use board_vm_session::console::ConsoleFilter;
use board_vm_session::sync::{
    open_in_step, synchronise, wait_quiet, Discarded, Micros, QuietClose, SyncError, TimedPort,
    Timing, FIRST_ROUND_MS, MAX_ROUNDS, QUIET_LIMIT_MS, QUIET_MS, SYNC_QUIET_LIMIT_MS,
};
use board_vm_session::transport::{Hardware, SimBoard};
use board_vm_stream::StreamTransport;

/// A HELLO_ACK to an earlier session: request id 1, the fixed nonce.
const OLD_ACK: &[u8] =
    b"\x05\x01\x02\x02\x01)*\x01\x0fesp32-devkit-v1\x0eboard-vm-esp32\x01\xd0\xa2\xb0\x97\x1b\x83\x01\x04\x01\\M\x00";
/// The answer to an earlier session's PING.
const OLD_PONG: &[u8] = b"\x05\x01\x02\x15\x02\x01\x03\xb1\xc6\x00";
/// What the board answers to a chunk that is not a frame.
const INVALID_FRAME: &[u8] =
    b"\x04\x01\x06\x13\x01\x03\x18\x01\x01\x01\x17\xff\xff\xff\xff\xff\xff\x0dinvalid frame\x98\x0c\x00";
/// The end of a `#BVMTRACE` chunk whose start an earlier reader consumed.
const TRACE_TAIL: &[u8] = b"511927\n#SUM 125247427\n\x00";

const MS: u64 = 1_000;

/// The line, the board on it, and the faults.
struct State {
    now: u64,
    read_timeout: u64,
    /// Bytes on their way to the host: (when they arrive, the byte).
    inbox: VecDeque<(u64, u8)>,
    board: SimBoard,
    /// The board's frame decoder; a test may leave half a frame in it.
    decoder: Vec<u8>,
    /// The board answers nothing before this time (it is running a program).
    busy_until: u64,
    /// The board never answers.
    mute: bool,
    /// The host driver replays old input until this many real bursts have
    /// been read (`u32::MAX`: for ever).
    replay_until_arrivals: u32,
    /// Bytes with no terminator stuck to the front of the next answer.
    glue: Vec<u8>,
    /// The line prints console text for ever, this many bytes a millisecond
    /// (0: it does not).
    chatter_per_ms: u64,
    /// The chatter is `#BVM` console chunks of 60,000 bytes, each ended by
    /// `00`, instead of text that never ends. This many bytes sent so far.
    chatter_chunks: Option<u64>,
    /// One byte arrives every this many microseconds (0: no dribble).
    dribble_every_us: u64,
    read_error: Option<io::ErrorKind>,
    write_error: Option<io::ErrorKind>,
    written: Vec<u8>,
    timeouts_set: Vec<u64>,
    /// Set when the port is dropped: bytes that were still to arrive.
    unread_at_close: Option<usize>,
}

#[derive(Clone)]
struct Line(Rc<RefCell<State>>);

impl Line {
    fn new() -> Self {
        Self(Rc::new(RefCell::new(State {
            now: 0,
            read_timeout: 1_000 * MS,
            inbox: VecDeque::new(),
            board: SimBoard::default(),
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

    fn with(setup: impl FnOnce(&mut State)) -> Self {
        let line = Self::new();
        setup(&mut line.0.borrow_mut());
        line
    }

    fn clock(&self) -> Micros {
        let state = self.0.clone();
        Rc::new(move || state.borrow().now)
    }

    fn port(&self) -> Port {
        Port(self.0.clone())
    }

    fn now_ms(&self) -> u64 {
        self.0.borrow().now / MS
    }
}

impl State {
    /// Bytes that arrive `after_us` from now, in order.
    fn arrive(&mut self, after_us: u64, bytes: &[u8]) {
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
        let reply: Vec<u8> = decode_wire_frame(wire, &mut raw)
            .ok()
            .and_then(|length| {
                self.board
                    .exchange_raw_frame(&raw[..length], &mut answer)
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

struct Port(Rc<RefCell<State>>);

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

fn timing(timeout_ms: u64) -> Timing {
    Timing {
        timeout: Duration::from_millis(timeout_ms),
        baud_rate: 921_600,
    }
}

/// Nonces 0x1000_0001, 0x1000_0002, ...: never the old fixed one.
fn nonces() -> impl FnMut() -> u32 {
    let mut next = 0x1000_0000_u32;
    move || {
        next += 1;
        next
    }
}

fn sync(line: &Line, timeout_ms: u64) -> Result<Discarded, SyncError> {
    synchronise(
        &mut line.port(),
        &timing(timeout_ms),
        &line.clock(),
        &mut nonces(),
    )
}

type Client<S> = BoardVmClient<StreamTransport<ConsoleFilter<S>, 1024>, 512, 768, 768>;

fn client<S: Read + Write>(port: S) -> Client<S> {
    BoardVmClient::new(StreamTransport::new(ConsoleFilter::new(port, "#BVM")))
}

/// The recovery half of every test: HELLO, then real requests, in step.
fn works(line: &Line) {
    let mut client = client(line.port());
    let hello = client.hello(0xB0A2_D001).expect("HELLO after start-up");
    assert_eq!(hello.board_name, "loopback-uno-r4");
    client.ping().expect("first PING");
    client.ping().expect("second PING");
    assert!(line.0.borrow().inbox.is_empty(), "nothing left over");
}

/// The control: what a start without synchronisation makes of the line.
/// `Ok` means HELLO *and* two PINGs worked.
fn unsynchronised(line: &Line) -> Result<(), String> {
    line.0.borrow_mut().read_timeout = 1_000 * MS;
    let mut client = client(line.port());
    client.hello(0xB0A2_D001).map_err(|e| format!("{e:?}"))?;
    client.ping().map_err(|e| format!("{e:?}"))?;
    client.ping().map_err(|e| format!("{e:?}")).map(|_| ())
}

#[test]
fn a_clean_line_is_in_step_after_one_hello() {
    let line = Line::new();
    let seen = sync(&line, 1_000).unwrap();
    assert_eq!(
        seen,
        Discarded {
            bytes: INVALID_FRAME.len() as u64,
            frames: 1,
            hellos: 1
        },
        "only the board's complaint about the 00 that went first"
    );
    let state = line.0.borrow();
    assert_eq!(state.written[0], 0, "the resynchronisation byte goes first");
    assert_eq!(
        state.timeouts_set.last(),
        Some(&(1_000 * MS)),
        "the port is left with the session's timeout"
    );
    assert!(state.now >= QUIET_MS * MS, "quiet was waited for");
    drop(state);
    works(&line);
    // Control for the controls: a clean line needs no synchronisation.
    assert_eq!(unsynchronised(&Line::new()), Ok(()));
}

#[test]
fn answers_to_an_aborted_session_are_discarded() {
    let stale = |state: &mut State| {
        state.arrive(0, OLD_ACK);
        state.arrive(0, OLD_PONG);
        state.arrive(0, INVALID_FRAME);
    };
    let line = Line::with(stale);
    let seen = sync(&line, 1_000).unwrap();
    assert_eq!(seen.frames, 4, "three old answers and the 00's complaint");
    assert_eq!(seen.hellos, 1);
    works(&line);

    // Control. The old ACK even carries the id and nonce a client expects,
    // so an unsynchronised start "succeeds" one answer out of step and only
    // fails later, on a request that did nothing wrong.
    let control = unsynchronised(&Line::with(stale)).unwrap_err();
    assert!(
        control.contains("Mismatch") || control.contains("Board"),
        "{control}"
    );
}

#[test]
fn an_old_hello_ack_is_not_taken_for_ours() {
    // Only an old ACK arrives and the board says nothing: accepting it
    // would be starting on a board that is not there.
    let line = Line::with(|state| {
        state.mute = true;
        state.arrive(0, OLD_ACK);
    });
    match sync(&line, 1_000).unwrap_err() {
        SyncError::Unanswered { seen, .. } => assert_eq!(seen.frames, 1),
        other => panic!("{other:?}"),
    }
}

#[test]
fn half_a_frame_in_the_boards_decoder_is_ended_first() {
    let half = |state: &mut State| state.decoder.extend_from_slice(&OLD_PONG[..4]);
    let line = Line::with(half);
    let seen = sync(&line, 1_000).unwrap();
    assert_eq!(seen.frames, 1, "the board's complaint about the half frame");
    assert_eq!(seen.bytes, INVALID_FRAME.len() as u64);
    assert_eq!(seen.hellos, 1, "the first HELLO was not lost to it");
    works(&line);

    // Control: without the leading 00 the HELLO completes the half frame,
    // and the board answers "invalid frame" to a correct request.
    let control = unsynchronised(&Line::with(half)).unwrap_err();
    assert!(
        control.contains("Board") || control.contains("Mismatch"),
        "{control}"
    );
}

#[test]
fn the_tail_of_a_console_chunk_is_discarded() {
    let tail = |state: &mut State| state.arrive(0, TRACE_TAIL);
    let line = Line::with(tail);
    let seen = sync(&line, 1_000).unwrap();
    assert_eq!(seen.bytes, (TRACE_TAIL.len() + INVALID_FRAME.len()) as u64);
    assert_eq!(seen.frames, 1, "text is not a frame; the 00's complaint is");
    works(&line);

    // Control: the tail has no "#BVM" in it, so the console filter passes
    // it on as the answer to HELLO. This was the `Transport(Io)` failure.
    assert_eq!(
        unsynchronised(&Line::with(tail)).unwrap_err(),
        "Transport(Io)"
    );
}

#[test]
fn a_replaying_driver_is_outlasted() {
    // The replay ends when real bytes arrive; the answer that ends it has
    // replayed bytes stuck to its front and cannot be decoded.
    let replay = |state: &mut State| {
        state.replay_until_arrivals = 1;
        state.glue = vec![0xDB; 22];
    };
    let line = Line::with(replay);
    let seen = sync(&line, 1_000).unwrap();
    assert_eq!(
        seen.hellos, 2,
        "the glued answer was dropped, the next taken"
    );
    assert!(seen.bytes > 1_000, "{seen:?}");
    works(&line);

    // Control: the first thing read is a replayed zero. This was the
    // `Protocol(InputTooShort)` failure before empty chunks were dropped.
    assert!(unsynchronised(&Line::with(replay)).is_err());
}

#[test]
fn a_replay_that_outlives_the_first_answer_is_asked_again() {
    // Measured too: sometimes the replay only stops at the second arrival,
    // and the first answer comes through whole in the middle of it.
    let line = Line::with(|state| state.replay_until_arrivals = 2);
    let seen = sync(&line, 1_000).unwrap();
    assert!(seen.hellos >= 2, "{seen:?}");
    works(&line);
}

#[test]
fn a_board_still_running_an_old_program_is_waited_for() {
    // The board answers nothing for 3 s, then everything at once: the old
    // run's report first, then every HELLO sent meanwhile.
    let busy = |state: &mut State| {
        state.busy_until = 3_000 * MS;
        state.arrive(3_000 * MS, OLD_PONG);
    };
    let line = Line::with(busy);
    let seen = sync(&line, 5_000).unwrap();
    assert!(seen.hellos > 1, "it kept asking: {seen:?}");
    assert_eq!(seen.frames, 2, "the old report and the 00's complaint");
    assert!(line.now_ms() < 3_200, "no longer than the board needed");
    works(&line);

    // Control: an unsynchronised start times out on the busy board.
    assert_eq!(
        unsynchronised(&Line::with(busy)).unwrap_err(),
        "Transport(Io)"
    );
}

#[test]
fn a_silent_board_is_reported_as_silent_within_the_timeout() {
    let line = Line::with(|state| state.mute = true);
    let error = sync(&line, 1_000).unwrap_err();
    // HELLOs at 0, 250 and 750 ms.
    assert_eq!(
        error,
        SyncError::Silent {
            waited_ms: 1_000,
            hellos: 3
        }
    );
    assert_eq!(
        error.to_string(),
        "no answer to 3 HELLO in 1000 ms: the board sent nothing"
    );
    assert_eq!(FIRST_ROUND_MS, 250);

    // Recovery: the same line, once the board answers.
    line.0.borrow_mut().mute = false;
    sync(&line, 1_000).unwrap();
    works(&line);
}

#[test]
fn a_long_timeout_sends_a_bounded_number_of_hellos() {
    let line = Line::with(|state| state.mute = true);
    match sync(&line, 600_000).unwrap_err() {
        SyncError::Silent { waited_ms, hellos } => {
            assert_eq!(hellos as usize, MAX_ROUNDS);
            assert_eq!(waited_ms, 600_000, "the last HELLO gets the rest");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_line_that_only_prints_is_reported_with_what_was_seen() {
    let line = Line::with(|state| {
        state.mute = true;
        state.chatter_per_ms = 50;
    });
    let error = sync(&line, 1_000).unwrap_err();
    match &error {
        SyncError::Unanswered {
            seen,
            faster_than_line,
            ..
        } => {
            assert!(seen.bytes > 40_000, "{seen:?}");
            assert_eq!(seen.frames, 0);
            assert!(!faster_than_line, "50 KB/s fits in 921600 baud");
        }
        other => panic!("{other:?}"),
    }
    let text = error.to_string();
    assert!(text.starts_with("no answer to 3 HELLO in 100"), "{text}");
    assert!(!text.contains("replaying"), "{text}");
}

#[test]
fn an_endless_replay_is_named_and_bounded() {
    // Answered, but never quiet.
    let line = Line::with(|state| state.replay_until_arrivals = u32::MAX);
    let error = sync(&line, 1_000).unwrap_err();
    match &error {
        SyncError::NeverQuiet {
            seen,
            faster_than_line,
            ..
        } => {
            assert_eq!(seen.hellos as usize, MAX_ROUNDS);
            assert!(faster_than_line);
        }
        other => panic!("{other:?}"),
    }
    assert!(error.to_string().contains("driver is replaying old input"));
    let bound = MAX_ROUNDS as u64 * (FIRST_ROUND_MS + SYNC_QUIET_LIMIT_MS) + 1_000;
    assert!(line.now_ms() <= bound, "{} ms", line.now_ms());

    // Never answered at all: the same hint, the other error.
    let line = Line::with(|state| {
        state.replay_until_arrivals = u32::MAX;
        state.mute = true;
    });
    match sync(&line, 1_000).unwrap_err() {
        SyncError::Unanswered {
            faster_than_line, ..
        } => assert!(faster_than_line),
        other => panic!("{other:?}"),
    }

    // Recovery: the replay ends (the adapter was plugged in again).
    line.0.borrow_mut().replay_until_arrivals = 0;
    line.0.borrow_mut().mute = false;
    sync(&line, 1_000).unwrap();
    works(&line);
}

#[test]
fn a_port_that_fails_is_reported_as_the_port() {
    let line = Line::with(|state| state.read_error = Some(io::ErrorKind::BrokenPipe));
    let error = sync(&line, 1_000).unwrap_err();
    assert_eq!(error, SyncError::Io(io::ErrorKind::BrokenPipe));
    assert!(error
        .to_string()
        .starts_with("the port failed while starting"));

    let line = Line::with(|state| state.write_error = Some(io::ErrorKind::NotConnected));
    assert_eq!(
        sync(&line, 1_000).unwrap_err(),
        SyncError::Io(io::ErrorKind::NotConnected)
    );

    // Recovery: the port works again.
    line.0.borrow_mut().write_error = None;
    sync(&line, 1_000).unwrap();
    works(&line);
}

#[test]
fn every_round_uses_a_new_nonce() {
    let line = Line::with(|state| state.mute = true);
    sync(&line, 5_000).unwrap_err();
    let written = line.0.borrow().written.clone();
    // 00, then one frame per round; the nonce is the 4 bytes before the CRC.
    let frames: Vec<&[u8]> = written
        .split(|byte| *byte == 0)
        .filter(|frame| !frame.is_empty())
        .collect();
    assert_eq!(frames.len(), 5, "0, 250, 750, 1750 and 3750 ms");
    let mut distinct: Vec<&[u8]> = frames.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), frames.len());
}

#[test]
fn quiet_means_a_full_pause_not_a_gap_in_a_burst() {
    let line = Line::with(|state| {
        state.arrive(0, b"abc");
        state.arrive(30 * MS, b"def");
        state.arrive(60 * MS, b"ghi");
    });
    let mut port = line.port();
    port.set_read_timeout(Duration::from_millis(10)).unwrap();
    let (quiet, bytes) =
        wait_quiet(&mut port, &line.clock(), QUIET_MS * MS, QUIET_LIMIT_MS * MS).unwrap();
    assert!(quiet);
    assert_eq!(bytes, 9, "30 ms gaps are inside the burst");
    assert!(line.now_ms() >= 60 + QUIET_MS);
}

#[test]
fn a_port_is_closed_only_when_the_line_is_quiet() {
    // A run's trace is still arriving when the session is done.
    let trace = |state: &mut State| {
        state.arrive(0, b"#BVMTRACE n=21\n");
        state.arrive(8 * MS, TRACE_TAIL);
    };
    let line = Line::with(trace);
    drop(QuietClose::new(line.port(), line.clock()));
    assert_eq!(line.0.borrow().unread_at_close, Some(0));

    // Control: closing the bare port leaves the board mid-sentence, which
    // is what broke the driver for the next session.
    let line = Line::with(trace);
    drop(line.port());
    assert_eq!(line.0.borrow().unread_at_close, Some(38));
}

#[test]
fn closing_a_line_that_never_goes_quiet_is_bounded() {
    let line = Line::with(|state| state.replay_until_arrivals = u32::MAX);
    drop(QuietClose::new(line.port(), line.clock()));
    assert!(line.0.borrow().unread_at_close.is_some(), "it did close");
    assert!(line.now_ms() <= QUIET_LIMIT_MS + 20, "{} ms", line.now_ms());

    // A port that fails while closing still closes.
    let line = Line::with(|state| state.read_error = Some(io::ErrorKind::BrokenPipe));
    drop(QuietClose::new(line.port(), line.clock()));
    assert!(line.0.borrow().unread_at_close.is_some());
}

#[test]
fn a_failed_start_still_closes_quietly() {
    // The board answers 20 ms after the start gave up. The old session
    // closed at once, mid-answer, and so broke the next start as well.
    let line = Line::with(|state| state.busy_until = 1_020 * MS);
    let error = open_in_step(
        line.port(),
        "#BVM",
        &timing(1_000),
        line.clock(),
        &mut nonces(),
    )
    .err()
    .expect("too late");
    assert!(matches!(error, SyncError::Silent { .. }), "{error:?}");
    assert_eq!(line.0.borrow().unread_at_close, Some(0));

    // Recovery: the next start on that line.
    sync(&line, 1_000).unwrap();
    works(&line);
}

/// A whole session over a line with every start-up fault at once.
#[test]
fn a_session_starts_on_a_dirty_line_and_says_why_when_it_cannot() {
    let dirty = Line::with(|state| {
        state.decoder.extend_from_slice(&OLD_PONG[..4]);
        state.arrive(0, TRACE_TAIL);
        state.arrive(0, OLD_ACK);
        state.replay_until_arrivals = 1;
    });
    let connector = |line: Line, timeout_ms: u64| -> board_vm_session::transport::Connector<_> {
        Box::new(move || {
            open_in_step(
                line.port(),
                "#BVM",
                &timing(timeout_ms),
                line.clock(),
                &mut nonces(),
            )
            .map(|transport| ("fake line".to_owned(), Hardware(transport)))
            .map_err(|error| format!("fake line: {error}"))
        })
    };
    let (status, lines) = common::converse(connector(dirty.clone(), 1_000), b"ping\nping\nquit\n");
    assert_eq!(status, 0, "{lines:?}");
    assert!(lines[0].starts_with("ok session version=1 connection=fake%20line board=loopback"));
    assert_eq!(&lines[1..], ["ok ping", "ok ping", "ok quit"]);
    assert_eq!(dirty.0.borrow().unread_at_close, Some(0));

    let dead = Line::with(|state| state.mute = true);
    let (status, lines) = common::converse(connector(dead, 1_000), b"ping\n");
    assert_eq!(status, 1);
    assert_eq!(
        lines,
        ["err session kind=connect message=fake%20line%3A%20no%20answer%20to%203%20HELLO%20in%201000%20ms%3A%20the%20board%20sent%20nothing"]
    );
}

// ----- One exchange is bounded in time, not only in bytes -------------------

use board_vm_session::session::Session;
use board_vm_session::sync::ConsoleTransport;

/// 1000 ms at 115200 baud: the limit is 1000 + 5689 ms.
fn slow_line() -> Timing {
    Timing {
        timeout: Duration::from_millis(1_000),
        baud_rate: 115_200,
    }
}

/// A session over `line`. `bounded: false` is the control: the same
/// transport as it was before the deadline existed.
fn session(line: &Line, bounded: bool) -> Session<Hardware<ConsoleTransport<Port>>> {
    let line = line.clone();
    Session::new(Box::new(move || {
        let timing = slow_line();
        let transport = if bounded {
            open_in_step(line.port(), "#BVM", &timing, line.clock(), &mut nonces())
                .map_err(|error| error.to_string())?
        } else {
            let mut port = QuietClose::new(line.port(), line.clock());
            synchronise(&mut port, &timing, &line.clock(), &mut nonces())
                .map_err(|error| error.to_string())?;
            StreamTransport::new(ConsoleFilter::new(port, "#BVM"))
        };
        Ok(("fake line".to_owned(), Hardware(transport)))
    }))
}

/// How long one `ping` took on the line's clock, and its response line.
fn timed_ping(
    session: &mut Session<Hardware<ConsoleTransport<Port>>>,
    line: &Line,
) -> (u64, String) {
    let before = line.now_ms();
    let (response, _) = session.respond(b"ping");
    (line.now_ms() - before, response)
}

/// The most one request may take: the exchange limit, one read that was
/// already waiting, and the quiet wait before the dropped port closes.
fn request_bound_ms() -> u64 {
    slow_line().exchange_limit_us() / MS + 1_000 + QUIET_LIMIT_MS + 20
}

#[test]
fn the_exchange_limit_is_the_timeout_plus_one_full_chunk_on_the_line() {
    assert_eq!(slow_line().exchange_limit_us() / MS, 1_000 + 5_688);
    assert_eq!(timing(1_000).exchange_limit_us() / MS, 1_000 + 711);
    let no_baud = Timing {
        timeout: Duration::from_millis(1_000),
        baud_rate: 0,
    };
    assert_eq!(no_baud.exchange_limit_us(), 1_000 * MS);
}

#[test]
fn a_board_that_dribbles_cannot_hold_a_request() {
    let dribble = |line: &Line| line.0.borrow_mut().dribble_every_us = 900 * MS;
    let line = Line::new();
    let mut bounded = session(&line, true);
    bounded.open().unwrap();
    dribble(&line);
    let (took_ms, response) = timed_ping(&mut bounded, &line);
    assert_eq!(
        response,
        "err ping kind=transport message=Transport%28Io%29"
    );
    assert!(took_ms <= request_bound_ms(), "{took_ms} ms");

    // Recovery: the board behaves again; the next request reconnects,
    // says HELLO, and is answered.
    line.0.borrow_mut().dribble_every_us = 0;
    assert_eq!(bounded.respond(b"ping").0, "ok ping");
    assert_eq!(bounded.respond(b"ping").0, "ok ping");

    // Control: without the deadline the same dribble holds the request
    // until the chunk bound, 65,536 bytes at 0.9 s each: over 16 hours.
    let line = Line::new();
    let mut unbounded = session(&line, false);
    unbounded.open().unwrap();
    dribble(&line);
    let (took_ms, response) = timed_ping(&mut unbounded, &line);
    assert!(
        response.starts_with("err ping kind=transport"),
        "{response}"
    );
    assert!(took_ms > 16 * 3_600 * 1_000, "{took_ms} ms");
}

#[test]
fn a_flood_of_console_text_cannot_hold_a_request() {
    // 115200 baud carries 11.52 bytes a millisecond.
    let flood = |line: &Line| {
        let mut state = line.0.borrow_mut();
        state.chatter_per_ms = 11;
        state.chatter_chunks = Some(0);
    };
    let line = Line::new();
    let mut bounded = session(&line, true);
    bounded.open().unwrap();
    flood(&line);
    let (took_ms, response) = timed_ping(&mut bounded, &line);
    assert_eq!(
        response,
        "err ping kind=transport message=Transport%28Io%29"
    );
    assert!(took_ms <= request_bound_ms(), "{took_ms} ms");

    // While it floods, a reconnection fails with what it saw.
    let (took_ms, response) = timed_ping(&mut bounded, &line);
    assert!(
        response.starts_with("err ping kind=connect message=no%20answer%20to"),
        "{response}"
    );
    assert!(took_ms <= request_bound_ms(), "{took_ms} ms");

    // Recovery once the flood stops.
    line.0.borrow_mut().chatter_per_ms = 0;
    assert_eq!(bounded.respond(b"ping").0, "ok ping");

    // Control: without the deadline the request lasts until 16 chunks of
    // 60,000 bytes have been dropped: 87 s on a 1 s timeout.
    let line = Line::new();
    let mut unbounded = session(&line, false);
    unbounded.open().unwrap();
    flood(&line);
    let (took_ms, response) = timed_ping(&mut unbounded, &line);
    assert!(
        response.starts_with("err ping kind=transport"),
        "{response}"
    );
    assert!(took_ms > 80_000, "{took_ms} ms");
}

#[test]
fn a_full_trace_in_front_of_an_answer_still_fits() {
    // The largest console chunk, arriving at line speed, then the answer.
    let line = Line::new();
    let mut session = session(&line, true);
    session.open().unwrap();
    {
        let mut state = line.0.borrow_mut();
        let mut trace = b"#BVMTRACE ".to_vec();
        trace.resize(65_535, b'7');
        trace.push(0);
        for (index, piece) in trace.chunks(64).enumerate() {
            state.arrive(index as u64 * 5_556, piece);
        }
    }
    let (took_ms, response) = timed_ping(&mut session, &line);
    assert_eq!(response, "ok ping");
    assert!(
        took_ms >= 5_600,
        "the trace really took its time: {took_ms} ms"
    );
}

#[test]
fn a_start_up_message_keeps_its_hint_whatever_the_port_is_called() {
    use board_vm_session::response::{Failure, MAX_MESSAGE};
    let worst = SyncError::Unanswered {
        waited_ms: 600_000,
        seen: Discarded {
            bytes: u64::MAX,
            frames: u32::MAX,
            hellos: 8,
        },
        faster_than_line: true,
    };
    let path = "/dev/".to_owned() + &"p".repeat(200);
    let message = format!("{worst} (serial {path})");
    assert!(
        worst.to_string().len() < MAX_MESSAGE,
        "{}",
        worst.to_string().len()
    );
    let line = Failure::new("session", "connect", message).render(&[]);
    assert!(line.contains("unplugging%20the%20adapter%20does"), "{line}");
    assert!(line.contains("no%20answer%20to%208%20HELLO"), "{line}");
    // Control: at the old 160 characters the hint was gone.
    assert!(!worst.to_string()[..160].contains("unplugging"));
}

// ----- The same bound without --console-prefix -------------------------------

use board_vm_session::sync::bounded_frames;
use board_vm_session::transport::EventSource;

/// The three ways a stream without a console prefix can be wrapped.
#[derive(Clone, Copy, Debug)]
enum Plain {
    /// A serial port: in step, quiet close, deadline (prefix "").
    Serial,
    /// A socket: the deadline only.
    Socket,
    /// The control: the frame reader alone, as before the deadline.
    FrameReaderOnly,
}

struct AnyTransport(Box<dyn RawFrameTransport>);

impl RawFrameTransport for AnyTransport {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        out: &mut [u8],
    ) -> Result<usize, board_vm_client::TransportError> {
        self.0.exchange_raw_frame(request, out)
    }
}

impl EventSource for AnyTransport {}

fn plain_session(line: &Line, how: Plain) -> Session<AnyTransport> {
    let line = line.clone();
    Session::new(Box::new(move || {
        let timing = slow_line();
        let transport: Box<dyn RawFrameTransport> = match how {
            Plain::Serial => Box::new(
                open_in_step(line.port(), "", &timing, line.clock(), &mut nonces())
                    .map_err(|error| error.to_string())?,
            ),
            Plain::Socket => {
                // A new connection is a new socket: what the old one still
                // held is gone with it. (A serial line keeps it, which is
                // why that path synchronises.)
                line.0.borrow_mut().inbox.clear();
                Box::new(bounded_frames(line.port(), &timing, line.clock()))
            }
            Plain::FrameReaderOnly => Box::new(StreamTransport::<_, 1024>::new(line.port())),
        };
        Ok(("fake line".to_owned(), AnyTransport(transport)))
    }))
}

#[test]
fn without_a_console_prefix_a_dribbling_board_cannot_hold_a_request_either() {
    let ping = |session: &mut Session<AnyTransport>, line: &Line| {
        let before = line.now_ms();
        let (response, _) = session.respond(b"ping");
        (line.now_ms() - before, response)
    };
    for how in [Plain::Serial, Plain::Socket] {
        let line = Line::new();
        let mut session = plain_session(&line, how);
        session.open().unwrap();
        line.0.borrow_mut().dribble_every_us = 900 * MS;
        let (took_ms, response) = ping(&mut session, &line);
        assert_eq!(
            response, "err ping kind=transport message=Transport%28Io%29",
            "{how:?}"
        );
        assert!(took_ms <= request_bound_ms(), "{how:?}: {took_ms} ms");

        // Recovery: the next request reconnects, says HELLO and is answered.
        line.0.borrow_mut().dribble_every_us = 0;
        assert_eq!(session.respond(b"ping").0, "ok ping", "{how:?}");
        assert_eq!(session.respond(b"ping").0, "ok ping", "{how:?}");
    }

    // Control: the frame reader alone gives up only when its 1024-byte
    // buffer is full, 1024 x 0.9 s later: over 15 minutes for one request.
    let line = Line::new();
    let mut session = plain_session(&line, Plain::FrameReaderOnly);
    session.open().unwrap();
    line.0.borrow_mut().dribble_every_us = 900 * MS;
    let (took_ms, response) = ping(&mut session, &line);
    assert!(
        response.starts_with("err ping kind=transport"),
        "{response}"
    );
    assert!(took_ms > 15 * 60 * 1_000, "{took_ms} ms");
}

#[test]
fn without_a_console_prefix_frames_pass_and_a_dirty_serial_line_still_starts() {
    // Every start-up fault at once, on the path with no prefix.
    let line = Line::with(|state| {
        state.decoder.extend_from_slice(&OLD_PONG[..4]);
        state.arrive(0, OLD_ACK);
        state.replay_until_arrivals = 1;
    });
    let mut session = plain_session(&line, Plain::Serial);
    assert!(session.open().unwrap().starts_with("ok session version=1"));
    assert_eq!(session.respond(b"ping").0, "ok ping");
    drop(session);
    assert_eq!(line.0.borrow().unread_at_close, Some(0), "closed quietly");

    // The socket wrapping changes nothing about a well-behaved peer.
    let line = Line::new();
    let mut session = plain_session(&line, Plain::Socket);
    session.open().unwrap();
    assert_eq!(session.respond(b"ping").0, "ok ping");
    assert_eq!(session.respond(b"caps").0.split(' ').nth(1), Some("caps"));
}

/// A port that always has something to say, and counts what is done to it.
#[derive(Clone, Default)]
struct Noisy(Rc<RefCell<NoisyState>>);

#[derive(Default)]
struct NoisyState {
    now: u64,
    reads: u64,
    writes: u64,
    write_alls: Vec<usize>,
    discards: u64,
}

impl Read for Noisy {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let mut state = self.0.borrow_mut();
        state.now += MS;
        state.reads += 1;
        out[0] = b'x';
        Ok(1)
    }
}

impl Write for Noisy {
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().writes += 1;
        Ok(1)
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.borrow_mut().write_alls.push(bytes.len());
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl TimedPort for Noisy {
    fn set_read_timeout(&mut self, _timeout: Duration) -> io::Result<()> {
        Ok(())
    }

    fn discard_output(&mut self) -> io::Result<()> {
        self.0.borrow_mut().discards += 1;
        Ok(())
    }
}

fn noisy_clock(port: &Noisy) -> Micros {
    let state = port.0.clone();
    Rc::new(move || state.borrow().now)
}

#[test]
fn a_whole_write_reaches_the_port_as_one_write() {
    let port = Noisy::default();
    let quiet = QuietClose::new(port.clone(), noisy_clock(&port));
    let mut filter = ConsoleFilter::new(quiet, "#BVM");
    filter.write_all(b"request").unwrap();
    // One call with the whole buffer, so the port's one deadline covers it.
    // (The default `write_all` would call `write` seven times here.)
    assert_eq!(port.0.borrow().write_alls, [7]);
    assert_eq!(port.0.borrow().writes, 0);
}

#[test]
fn an_abandoned_port_closes_without_waiting_for_quiet() {
    let port = Noisy::default();
    let mut quiet = QuietClose::new(port.clone(), noisy_clock(&port));
    quiet.abandon();
    drop(quiet);
    assert_eq!(port.0.borrow().reads, 0);
    assert_eq!(port.0.borrow().discards, 1);

    // Control: an ordinary close on the same line waits its whole limit.
    let port = Noisy::default();
    drop(QuietClose::new(port.clone(), noisy_clock(&port)));
    assert_eq!(port.0.borrow().reads, QUIET_LIMIT_MS);
}
