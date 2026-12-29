//! `link`: the frame-in, frame-out path the Ruby and Python SDKs use.
//!
//! Each fault is injected, handled, and followed by a good exchange; the
//! same fake without the fault is the control.

mod common;

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::rc::Rc;
#[cfg(unix)]
use std::sync::{
    atomic::{AtomicBool, Ordering::SeqCst},
    Arc,
};
use std::time::Duration;

use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_protocol::{decode_wire_frame, encode_wire_frame};
#[cfg(unix)]
use board_vm_protocol::{encode_frame, Frame, MessageType, FLAG_RESPONSE_REQUIRED};
use board_vm_session::assembly::{assemble, assemble_declaring};
use board_vm_session::link::{
    LinkError, LinkTransport, SerialLink, SerialOptions, WireLink, TIMED_OUT,
};
use board_vm_session::sync::{Micros, TimedPort, Timing};
use board_vm_session::transport::{Connector, SimBoard};

/// What the fake does with one exchange.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    None,
    /// A write or read fails at once.
    Io,
    /// Nothing comes back until the timeout has passed.
    Silent,
    /// The previous answer arrives again.
    Stale,
    Corrupt,
    TooLarge,
    Overlong,
    /// The request is echoed back instead of answered.
    Echo,
    /// The board could not read the request.
    Unreadable,
}

#[derive(Default)]
struct Shared {
    now: Cell<u64>,
    script: RefCell<VecDeque<Fault>>,
    opens: Cell<u32>,
    closes: Cell<u32>,
    timeouts: RefCell<Vec<Duration>>,
    refuse_open: Cell<bool>,
    refuse_timeout: Cell<bool>,
    skipped: Cell<Option<(usize, u16)>>,
}

struct Fake {
    board: SimBoard,
    previous: Vec<u8>,
    shared: Rc<Shared>,
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.shared.closes.set(self.shared.closes.get() + 1);
    }
}

/// The ERROR a board sends for a chunk it cannot decode (captured).
const INVALID_FRAME: &[u8] = b"\x04\x01\x06\x13\x01\x03\x18\x01\x01\x01\x17\xff\xff\xff\xff\xff\xff\x0dinvalid frame\x98\x0c\x00";

impl RawFrameTransport for Fake {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let fault = self
            .shared
            .script
            .borrow_mut()
            .pop_front()
            .unwrap_or(Fault::None);
        match fault {
            Fault::Io => return Err(TransportError::Io),
            Fault::Silent => {
                let waited = self.shared.timeouts.borrow().last().copied();
                let waited = waited.unwrap_or(Duration::from_millis(100));
                let now = self.shared.now.get();
                self.shared.now.set(now + waited.as_micros() as u64);
                return Err(TransportError::Io);
            }
            Fault::Stale => {
                out[..self.previous.len()].copy_from_slice(&self.previous);
                return Ok(self.previous.len());
            }
            Fault::TooLarge => return Err(TransportError::ResponseTooLarge),
            Fault::Overlong => return Ok(out.len() + 1),
            Fault::Echo => {
                out[..request.len()].copy_from_slice(request);
                return Ok(request.len());
            }
            Fault::Unreadable => {
                return Ok(decode_wire_frame(INVALID_FRAME, out).expect("a captured frame"))
            }
            Fault::None | Fault::Corrupt => {}
        }
        let length = self.board.exchange_raw_frame(request, out)?;
        self.previous = out[..length].to_vec();
        if fault == Fault::Corrupt {
            out[length / 2] ^= 0x5A;
        }
        Ok(length)
    }
}

impl LinkTransport for Fake {
    fn skipped_stale_replies(&self) -> Option<(usize, u16)> {
        self.shared.skipped.get()
    }

    fn set_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        if self.shared.refuse_timeout.get() {
            return Err(io::Error::other("no"));
        }
        self.shared.timeouts.borrow_mut().push(timeout);
        Ok(())
    }
}

fn link(script: &[Fault]) -> (WireLink<Fake>, Rc<Shared>) {
    let shared = Rc::new(Shared::default());
    shared.script.borrow_mut().extend(script.iter().copied());
    let state = shared.clone();
    let connect: Connector<Fake> = Box::new(move || {
        if state.refuse_open.get() {
            return Err("no such port".to_owned());
        }
        state.opens.set(state.opens.get() + 1);
        Ok((
            "fake".to_owned(),
            Fake {
                board: SimBoard::default(),
                previous: Vec::new(),
                shared: state.clone(),
            },
        ))
    });
    let clock_state = shared.clone();
    let clock: Micros = Rc::new(move || clock_state.now.get());
    (
        WireLink::new(connect, Duration::from_millis(100), clock),
        shared,
    )
}

/// A HELLO with request id `id`, as an SDK would put it on the wire.
fn hello(id: u16) -> Vec<u8> {
    let mut session = board_vm_language_core_free::HostSession::new_at(id);
    session.hello()
}

/// Frame building without the SDKs' language core.
mod board_vm_language_core_free {
    use board_vm_protocol::*;

    pub struct HostSession(u16);

    impl HostSession {
        pub fn new_at(id: u16) -> Self {
            Self(id)
        }

        pub fn hello(&mut self) -> Vec<u8> {
            let mut payload = [0_u8; 64];
            let length = encode_hello(
                &Hello {
                    min_version: 1,
                    max_version: 1,
                    host_name: "link-test",
                    host_nonce: 7,
                },
                &mut payload,
            )
            .unwrap();
            let mut raw = [0_u8; 96];
            let length = encode_frame(
                &Frame {
                    flags: FLAG_RESPONSE_REQUIRED,
                    message_type: MessageType::HELLO,
                    request_id: self.0,
                    payload: &payload[..length],
                },
                &mut raw,
            )
            .unwrap();
            let mut wire = [0_u8; 128];
            let length = encode_wire_frame(&raw[..length], &mut wire).unwrap();
            wire[..length].to_vec()
        }
    }
}

fn answered_id(wire: &[u8]) -> u16 {
    let mut raw = [0_u8; 1024];
    let length = decode_wire_frame(wire, &mut raw).unwrap();
    board_vm_protocol::decode_frame(&raw[..length])
        .unwrap()
        .request_id
}

#[test]
fn a_good_exchange_returns_the_answer_on_one_connection() {
    let (mut link, shared) = link(&[]);
    assert!(!link.is_open());
    assert_eq!(answered_id(&link.exchange(&hello(1), None).unwrap()), 1);
    assert_eq!(
        answered_id(
            &link
                .exchange(&hello(2), Some(Duration::from_millis(9)))
                .unwrap()
        ),
        2
    );
    link.ping(None).unwrap();
    assert_eq!((shared.opens.get(), shared.closes.get()), (1, 0));
    assert_eq!(
        *shared.timeouts.borrow(),
        [100, 9, 100].map(Duration::from_millis)
    );
    link.close();
    link.close();
    assert_eq!(shared.closes.get(), 1);
}

#[test]
fn every_fault_closes_the_port_and_the_next_exchange_is_clean() {
    let cases = [
        (Fault::Io, LinkError::Broken("read or write failed")),
        (Fault::Silent, LinkError::TimedOut),
        (
            Fault::Stale,
            LinkError::OutOfStep {
                expected: 2,
                got: 1,
            },
        ),
        (
            Fault::Corrupt,
            LinkError::Broken("the response is not an intact frame"),
        ),
        (
            Fault::TooLarge,
            LinkError::Broken("the response is too large"),
        ),
        (
            Fault::Overlong,
            LinkError::Broken("the response is too large"),
        ),
        (
            Fault::Echo,
            LinkError::Broken("the frame is not a response"),
        ),
    ];
    for (fault, expected) in cases {
        let (mut link, shared) = link(&[Fault::None, fault]);
        link.exchange(&hello(1), None).unwrap();
        assert_eq!(link.exchange(&hello(2), None), Err(expected), "{fault:?}");
        assert!(!link.is_open(), "{fault:?}");
        assert_eq!(shared.closes.get(), 1, "{fault:?}");
        assert_eq!(answered_id(&link.exchange(&hello(3), None).unwrap()), 3);
        assert_eq!(shared.opens.get(), 2, "{fault:?}");
    }
}

#[test]
fn the_boards_unreadable_request_answer_is_passed_on() {
    let (mut link, _) = link(&[Fault::Unreadable]);
    let answer = link.exchange(&hello(4), None).unwrap();
    assert_eq!(answered_id(&answer), 0);
}

#[test]
fn a_ping_answered_by_something_else_closes_the_port() {
    // An ERROR with id 0 passes the id check but is no PONG.
    let (mut link, shared) = link(&[Fault::Unreadable]);
    assert_eq!(
        link.ping(None),
        Err(LinkError::Broken("PING was not answered by PONG"))
    );
    assert_eq!(shared.closes.get(), 1);
    link.ping(None).unwrap();
    let (mut link, _) = self::link(&[Fault::Io]);
    assert_eq!(
        link.ping(None),
        Err(LinkError::Broken("read or write failed"))
    );
}

#[test]
fn bad_requests_send_nothing() {
    let (mut link, shared) = link(&[]);
    let too_long = vec![1_u8; 1025];
    for request in [&b"\x09\x01\x00"[..], b"\x02\x01\x00", &too_long] {
        assert!(matches!(
            link.exchange(request, None),
            Err(LinkError::BadRequest(_))
        ));
    }
    for timeout in [Duration::ZERO, Duration::from_millis(600_001)] {
        assert!(matches!(
            link.exchange(&hello(1), Some(timeout)),
            Err(LinkError::BadRequest(_))
        ));
    }
    assert_eq!(shared.opens.get(), 0);
}

#[test]
fn a_port_that_cannot_open_or_be_set_is_reported() {
    let (mut link, shared) = link(&[]);
    shared.refuse_open.set(true);
    let error = link.open().unwrap_err();
    assert_eq!(error, LinkError::Open("no such port".to_owned()));
    assert_eq!(
        error.to_string(),
        "cannot open the board's port: no such port"
    );
    shared.refuse_open.set(false);
    shared.refuse_timeout.set(true);
    assert_eq!(
        link.exchange(&hello(1), None),
        Err(LinkError::Broken("cannot set the port's timeout"))
    );
    shared.refuse_timeout.set(false);
    link.exchange(&hello(2), None).unwrap();
}

#[test]
fn every_error_says_what_happened() {
    assert_eq!(LinkError::TimedOut.to_string(), TIMED_OUT);
    let step = LinkError::OutOfStep {
        expected: 2,
        got: 1,
    };
    assert!(step.to_string().contains("request 1, not 2"));
    assert!(LinkError::BadRequest("x").to_string().ends_with(": x"));
    assert!(LinkError::Broken("y").to_string().ends_with(": y"));
}

#[test]
fn serial_options_default_to_a_real_port_and_refuse_a_silly_timeout() {
    let options = SerialOptions::new("/dev/x");
    assert!(!options.pseudo_terminal);
    assert_eq!(options.settle, Duration::from_secs(2));
    assert_eq!(options.label(), "serial /dev/x baud=115200");
    let mut bad = options.clone();
    bad.timeout = Duration::ZERO;
    assert!(WireLink::serial(bad).is_err());
    let mut missing = SerialOptions::new("/nonexistent/port");
    missing.settle = Duration::ZERO;
    let mut link = WireLink::serial(missing).unwrap();
    assert!(
        matches!(link.open(), Err(LinkError::Open(message)) if message.contains("nonexistent"))
    );
}

/// A serial port with the simulator on it, and no faults: enough to show
/// that `SerialLink` starts in step and can change its timeout.
struct Port {
    board: SimBoard,
    pending: Vec<u8>,
    inbox: VecDeque<u8>,
    now: Rc<Cell<u64>>,
    timeout: Rc<Cell<u64>>,
}

impl Read for Port {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        match self.inbox.pop_front() {
            Some(byte) => {
                out[0] = byte;
                Ok(1)
            }
            None => {
                self.now.set(self.now.get() + self.timeout.get());
                Err(io::ErrorKind::TimedOut.into())
            }
        }
    }
}

impl Write for Port {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        for &byte in bytes {
            self.pending.push(byte);
            if byte != 0 {
                continue;
            }
            let chunk = std::mem::take(&mut self.pending);
            // The lone resynchronisation byte asks nothing.
            if chunk.len() == 1 {
                continue;
            }
            let (mut raw, mut answer, mut wire) = ([0; 1024], [0; 1024], [0; 1100]);
            let Ok(length) = decode_wire_frame(&chunk, &mut raw) else {
                continue;
            };
            let length = self
                .board
                .exchange_raw_frame(&raw[..length], &mut answer)
                .map_err(|_| io::Error::other("the simulator refused"))?;
            let length = encode_wire_frame(&answer[..length], &mut wire).unwrap();
            self.inbox.extend(b"#BVM text\x00");
            self.inbox.extend(&wire[..length]);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl TimedPort for Port {
    fn set_read_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        self.timeout.set(timeout.as_micros() as u64);
        Ok(())
    }
}

#[test]
fn a_serial_link_starts_in_step_filters_text_and_takes_a_new_timeout() {
    let now = Rc::new(Cell::new(0));
    let timeout = Rc::new(Cell::new(0));
    let port = Port {
        board: SimBoard::default(),
        pending: Vec::new(),
        inbox: VecDeque::new(),
        now: now.clone(),
        timeout: timeout.clone(),
    };
    let clock: Micros = {
        let now = now.clone();
        Rc::new(move || now.get())
    };
    let timing = Timing {
        timeout: Duration::from_millis(500),
        baud_rate: 115_200,
    };
    let mut nonce = 0;
    let serial = SerialLink::start(port, "#BVM", &timing, clock.clone(), &mut || {
        nonce += 1;
        nonce
    })
    .unwrap();
    assert_eq!(timeout.get(), 500_000);
    let mut serial = Some(serial);
    let connect: Connector<SerialLink<Port>> =
        Box::new(move || Ok(("port".to_owned(), serial.take().ok_or("gone")?)));
    let mut link = WireLink::new(connect, Duration::from_millis(500), clock);
    link.exchange(&hello(1), Some(Duration::from_millis(1_500)))
        .unwrap();
    assert_eq!(timeout.get(), 1_500_000);
    link.ping(None).unwrap();
}

#[test]
fn a_serial_link_that_cannot_get_in_step_says_why() {
    let now = Rc::new(Cell::new(0));
    struct Mute(Rc<Cell<u64>>);
    impl Read for Mute {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            self.0.set(self.0.get() + 10_000);
            Err(io::ErrorKind::TimedOut.into())
        }
    }
    impl Write for Mute {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    impl TimedPort for Mute {
        fn set_read_timeout(&mut self, _: Duration) -> io::Result<()> {
            Ok(())
        }
    }
    let clock: Micros = {
        let now = now.clone();
        Rc::new(move || now.get())
    };
    let timing = Timing {
        timeout: Duration::from_millis(500),
        baud_rate: 115_200,
    };
    let error = SerialLink::start(Mute(now), "", &timing, clock, &mut || 1)
        .err()
        .unwrap();
    assert!(error.contains("the board sent nothing"), "{error}");
}

#[test]
fn a_module_may_declare_more_stack_but_never_less() {
    let words = ["push_u8:1", "push_u8:2", "halt"];
    let natural = assemble(&words).unwrap();
    assert_eq!(assemble_declaring(&words, Some(2)).unwrap(), natural);
    assert_ne!(assemble_declaring(&words, Some(3)).unwrap(), natural);
    assert_eq!(
        assemble_declaring(&words, Some(1)).unwrap_err().kind,
        "invalid_module"
    );
}

#[cfg(unix)]
/// Run a test body that blocks on a port under a watchdog, so that a lost
/// bound fails the test instead of hanging it. A body that never returns is
/// left on its thread; the test process takes it along when it exits.
fn watchdog<T: Send + 'static>(body: impl FnOnce() -> T + Send + 'static) -> T {
    let (done, outcome) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let _ = done.send(body());
    });
    match outcome.recv_timeout(Duration::from_secs(20)) {
        Ok(value) => value,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            panic!("the call never returned: it is not bounded")
        }
        // The body panicked: report that.
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            std::panic::resume_unwind(thread.join().unwrap_err())
        }
    }
}

/// A fake board behind a pseudo-terminal, on its own thread.
#[cfg(unix)]
struct PtyBoard {
    path: String,
    stop: Arc<AtomicBool>,
    /// Read requests but answer none.
    mute: Arc<AtomicBool>,
    /// Stop taking bytes off the line altogether.
    deaf: Arc<AtomicBool>,
    /// Print console text without pause, as a board running a trace does.
    noisy: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(unix)]
impl PtyBoard {
    fn new() -> Self {
        use board_vm_serial::SerialPort;

        let (mut board_side, host_side) = serialport::TTYPort::pair().unwrap();
        let path = host_side.name().unwrap();
        // The link takes its own lock on the port.
        drop(host_side);
        board_side.set_timeout(Duration::from_millis(20)).unwrap();
        let [stop, mute, deaf, noisy] = std::array::from_fn(|_| Arc::new(AtomicBool::new(false)));
        let flags = (stop.clone(), mute.clone(), deaf.clone(), noisy.clone());
        let thread = std::thread::spawn(move || {
            let (stop, mute, deaf, noisy) = flags;
            let mut board = SimBoard::default();
            let mut chunk = Vec::new();
            let mut byte = [0_u8; 1];
            while !stop.load(SeqCst) {
                if noisy.load(SeqCst) {
                    // Fails once the host has stopped reading; that is fine.
                    let _ = board_side.write(b"#BVMTRACE x\0");
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                if deaf.load(SeqCst) {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                if board_side.read(&mut byte).unwrap_or(0) == 0 {
                    continue;
                }
                chunk.push(byte[0]);
                if byte[0] != 0 {
                    continue;
                }
                let wire = std::mem::take(&mut chunk);
                if wire.len() == 1 || mute.load(SeqCst) {
                    continue;
                }
                let (mut raw, mut answer, mut out) = ([0; 1024], [0; 1024], [0; 1100]);
                let Ok(length) = decode_wire_frame(&wire, &mut raw) else {
                    continue;
                };
                let length = board
                    .exchange_raw_frame(&raw[..length], &mut answer)
                    .unwrap();
                let length = encode_wire_frame(&answer[..length], &mut out).unwrap();
                board_side.write_all(&out[..length]).unwrap();
            }
        });
        Self {
            path,
            stop,
            mute,
            deaf,
            noisy,
            thread: Some(thread),
        }
    }

    fn options(&self, timeout: Duration) -> SerialOptions {
        let mut options = SerialOptions::new(self.path.clone());
        options.pseudo_terminal = true;
        options.settle = Duration::ZERO;
        options.timeout = timeout;
        options
    }
}

#[cfg(unix)]
impl Drop for PtyBoard {
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The operating system's side, with a fake board behind a pseudo-terminal.
#[cfg(unix)]
#[test]
fn the_operating_systems_port_opens_exchanges_and_times_out() {
    watchdog(|| {
        let board = PtyBoard::new();
        let mut link = WireLink::serial(board.options(Duration::from_millis(500))).unwrap();
        link.exchange(&hello(1), None).unwrap();
        link.ping(None).unwrap();
        board.mute.store(true, SeqCst);
        assert_eq!(
            link.exchange(&hello(2), Some(Duration::from_millis(100))),
            Err(LinkError::TimedOut)
        );
        // The failure closed the port already; closing again is harmless.
        link.close_now();
        assert!(!link.is_open());
    });
}

/// How long `close` takes on an open link to a board that will not be quiet.
#[cfg(unix)]
fn close_of_a_noisy_link(
    close: fn(&mut WireLink<board_vm_session::link::OsSerialLink>),
) -> Duration {
    let board = PtyBoard::new();
    let mut link = WireLink::serial(board.options(Duration::from_millis(500))).unwrap();
    link.open().unwrap();
    board.noisy.store(true, SeqCst);
    std::thread::sleep(Duration::from_millis(100));
    let started = std::time::Instant::now();
    close(&mut link);
    let took = started.elapsed();
    assert!(!link.is_open());
    took
}

#[cfg(unix)]
#[test]
fn close_now_does_not_wait_for_a_noisy_line() {
    watchdog(|| {
        let took = close_of_a_noisy_link(WireLink::close_now);
        assert!(took < Duration::from_millis(500), "{took:?}");
        // Control: the quiet close waits out its whole limit on the same line.
        let took = close_of_a_noisy_link(WireLink::close);
        assert!(took >= Duration::from_millis(1_000), "{took:?}");
    });
}

#[cfg(unix)]
#[test]
fn an_open_that_fails_says_where_and_leaves_the_link_closed() {
    watchdog(|| {
        // No such port.
        let mut options = SerialOptions::new("/nonexistent/tty");
        options.timeout = Duration::from_millis(200);
        let mut link = WireLink::serial(options).unwrap();
        let error = link.open().unwrap_err().to_string();
        assert!(error.contains("serial /nonexistent/tty"), "{error}");
        assert!(!link.is_open());

        // A port with a board that never answers: start-up gives up.
        let board = PtyBoard::new();
        board.mute.store(true, SeqCst);
        let mut link = WireLink::serial(board.options(Duration::from_millis(300))).unwrap();
        let error = link.open().unwrap_err().to_string();
        assert!(error.contains("the board sent nothing"), "{error}");
        assert!(error.contains(&board.path), "{error}");
        assert!(!link.is_open());

        // Control: the same board, answering, opens.
        board.mute.store(false, SeqCst);
        link.open().unwrap();
    });
}

/// A request of about a thousand bytes, close to all a pseudo-terminal holds.
#[cfg(unix)]
fn large_request() -> Vec<u8> {
    let payload = [0x55_u8; 1_000];
    let frame = Frame {
        flags: FLAG_RESPONSE_REQUIRED,
        message_type: MessageType::PING,
        request_id: 7,
        payload: &payload,
    };
    let (mut raw, mut wire) = ([0; 1024], [0; 1100]);
    let length = encode_frame(&frame, &mut raw).unwrap();
    let length = encode_wire_frame(&raw[..length], &mut wire).unwrap();
    assert!(length <= 1024, "{length}");
    wire[..length].to_vec()
}

/// Open, optionally stop the far end reading, send the large request, and say
/// what happened and how long it took. On its own thread, under a watchdog:
/// the fault this guards against is a send that never returns.
#[cfg(unix)]
fn send_large(deaf: bool) -> (Result<Vec<u8>, LinkError>, Duration) {
    let board = PtyBoard::new();
    let options = board.options(Duration::from_millis(500));
    let gate = board.deaf.clone();
    watchdog(move || {
        let mut link = WireLink::serial(options).unwrap();
        link.open().unwrap();
        gate.store(deaf, SeqCst);
        // Let a read already in progress finish.
        std::thread::sleep(Duration::from_millis(100));
        let started = std::time::Instant::now();
        let result = link.exchange(&large_request(), None);
        (result, started.elapsed())
    })
}

#[cfg(unix)]
#[test]
fn a_far_end_that_never_reads_cannot_hold_a_request_past_its_deadline() {
    let (result, took) = send_large(true);
    assert_eq!(result, Err(LinkError::TimedOut));
    assert!(took >= Duration::from_millis(500), "{took:?}");
    // The deadline, plus the quiet close of a silent line. The queued bytes
    // are thrown away, so closing does not wait for them.
    assert!(took < Duration::from_millis(1_400), "{took:?}");

    // Control: the same request to a board that reads it is answered.
    let (result, _) = send_large(false);
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn close_now_closes_a_link_with_nothing_to_abandon_and_may_be_repeated() {
    let (mut link, shared) = link(&[]);
    link.close_now();
    assert_eq!(shared.closes.get(), 0);
    link.exchange(&hello(1), None).unwrap();
    link.close_now();
    link.close_now();
    assert!(!link.is_open());
    assert_eq!(shared.closes.get(), 1);
    // The next exchange opens again.
    link.exchange(&hello(2), None).unwrap();
    assert_eq!(shared.opens.get(), 2);
}

/// Control: drop the `Some` arm, or swap the two ids.
#[test]
fn a_timeout_after_skipped_replies_says_what_was_skipped() {
    for (count, words) in [(1, "1 stale reply"), (3, "3 stale replies")] {
        let (mut link, shared) = link(&[Fault::Silent]);
        shared.skipped.set(Some((count, 7)));
        let error = link.exchange(&hello(2), None).unwrap_err();
        assert_eq!(
            error,
            LinkError::TimedOutAfterStale {
                request: 2,
                skipped: count,
                last: 7,
            }
        );
        assert_eq!(
            error.to_string(),
            format!("{TIMED_OUT} (request 2; skipped {words} to request 7)")
        );
    }
}
