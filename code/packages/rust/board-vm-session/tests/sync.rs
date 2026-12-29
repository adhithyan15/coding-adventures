//! A session over a serial line with faults on it: it starts in step, each
//! request is bounded in time, and it recovers. The line is scripted; the
//! synchronisation itself is tested in `board-vm-serial`.

mod common;
#[path = "../../board-vm-serial/tests/common/fake_line.rs"]
mod fake_line;

use std::time::Duration;

use board_vm_client::RawFrameTransport;
use board_vm_session::console::ConsoleFilter;
use board_vm_session::sync::{
    open_in_step, synchronise, Discarded, QuietClose, SyncError, Timing, QUIET_LIMIT_MS,
};
use board_vm_session::transport::Hardware;
use board_vm_stream::StreamTransport;
use fake_line::{nonces, timing, Line, Port, MS, OLD_ACK, OLD_PONG, TRACE_TAIL};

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
