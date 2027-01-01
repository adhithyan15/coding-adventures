//! Start-up synchronisation and quiet closing, against a scripted serial
//! line. Every fault is injected, handled, and followed by real work on the
//! same line; each has a control showing the fault breaks a start without
//! the fix.

#[path = "common/fake_line.rs"]
mod fake_line;

use std::cell::RefCell;
use std::io::{self, Read, Write};
use std::rc::Rc;
use std::time::Duration;

use board_vm_client::BoardVmClient;
use board_vm_protocol::{encode_frame, encode_wire_frame, Frame, MessageType, FLAG_IS_RESPONSE};
use board_vm_serial::console::ConsoleFilter;
use board_vm_serial::sync::{
    bounded_frames, open_in_step, synchronise, wait_quiet, Discarded, Micros, QuietClose,
    SyncError, TimedPort, Timing, FIRST_ROUND_MS, MAX_ROUNDS, QUIET_LIMIT_MS, QUIET_MS,
    SYNC_QUIET_LIMIT_MS,
};
use board_vm_stream::StreamTransport;
use fake_line::{nonces, timing, Line, State, INVALID_FRAME, MS, OLD_ACK, OLD_PONG, TRACE_TAIL};

/// 1000 ms at 115200 baud: the limit is 1000 + 5689 ms.
fn slow_line() -> Timing {
    Timing {
        timeout: Duration::from_millis(1_000),
        baud_rate: 115_200,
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

/// A port that says nothing about send timeouts or queued output.
struct Bare;

impl Read for Bare {
    fn read(&mut self, _out: &mut [u8]) -> io::Result<usize> {
        Ok(0)
    }
}

impl Write for Bare {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl TimedPort for Bare {
    fn set_read_timeout(&mut self, _timeout: Duration) -> io::Result<()> {
        Ok(())
    }
}

/// Through the quiet-closing wrapper, sends and their settings still reach
/// the port, including a port that relies on the trait's defaults.
#[test]
fn the_quiet_closer_forwards_every_send_setting() {
    let line = Line::new();
    let mut quiet = QuietClose::new(Bare, line.clock());
    assert_eq!(quiet.write(b"abc").unwrap(), 3);
    quiet.flush().unwrap();
    quiet.set_send_timeout(Duration::from_millis(5)).unwrap();
    quiet.set_read_timeout(Duration::from_millis(5)).unwrap();
    quiet.discard_output().unwrap();
    quiet.abandon();

    let port = Noisy::default();
    let mut quiet = QuietClose::new(port.clone(), noisy_clock(&port));
    quiet.discard_output().unwrap();
    assert_eq!(quiet.write(b"abc").unwrap(), 1);
    quiet.abandon();
    drop(quiet);
    // The explicit discard, then the abandoned close's own.
    assert_eq!(port.0.borrow().discards, 2);
    assert_eq!(port.0.borrow().writes, 1);
}

#[test]
fn a_stream_with_only_the_time_bound_gives_up_on_a_dribbling_peer() {
    let line = Line::new();
    let timing = timing(1_000);
    let mut client =
        BoardVmClient::<_, 512, 768, 768>::new(bounded_frames(line.port(), &timing, line.clock()));
    client.hello(0xB0A2_D001).expect("HELLO");

    line.0.borrow_mut().dribble_every_us = 900 * MS;
    let before = line.now_ms();
    assert!(client.ping().is_err());
    let took = line.now_ms() - before;
    assert!(took <= timing.exchange_limit_us() / MS + 1_000, "{took} ms");

    // Recovery: the peer behaves again and the next request is answered.
    line.0.borrow_mut().dribble_every_us = 0;
    line.0.borrow_mut().inbox.clear();
    client.ping().expect("PING after the fault");
}

/// The whole start-up in one call: a dirty line comes out as a transport in
/// step, and closing it leaves nothing unread.
#[test]
fn open_in_step_returns_a_working_transport() {
    let line = Line::with(|state| {
        state.decoder.extend_from_slice(&OLD_PONG[..4]);
        state.arrive(0, OLD_ACK);
    });
    let transport = open_in_step(
        line.port(),
        "#BVM",
        &timing(1_000),
        line.clock(),
        &mut nonces(),
    )
    .expect("in step");
    let mut client = BoardVmClient::<_, 512, 768, 768>::new(transport);
    client.hello(0xB0A2_D001).expect("HELLO");
    client.ping().expect("PING");
    drop(client);
    assert_eq!(line.0.borrow().unread_at_close, Some(0));
}

/// A HELLO_ACK whose payload does not decode is a stale frame like any other:
/// it is discarded, and the real answer is still found.
#[test]
fn a_damaged_hello_ack_is_discarded() {
    let mut raw = [0_u8; 32];
    let length = encode_frame(
        &Frame {
            flags: FLAG_IS_RESPONSE,
            message_type: MessageType::HELLO_ACK,
            request_id: 1,
            payload: &[],
        },
        &mut raw,
    )
    .unwrap();
    let mut wire = [0_u8; 48];
    let wire_length = encode_wire_frame(&raw[..length], &mut wire).unwrap();
    let line = Line::with(|state| state.arrive(0, &wire[..wire_length]));
    let seen = sync(&line, 1_000).expect("in step");
    assert!(seen.frames >= 1, "{seen:?}");
    works(&line);
}
