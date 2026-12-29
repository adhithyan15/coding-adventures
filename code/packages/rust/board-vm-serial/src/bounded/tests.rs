//! Fault injection for the deadline loops with a scripted port, so that driver
//! behaviour a pty cannot produce (Windows-style `Ok(0)`, a one-byte trickle,
//! a queue that never drains, a vanished device) is covered on every platform.

use super::*;
use crate::tests::fake_port::FakeSerial;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};

/// One scripted answer to a `read` or `write` call.
#[derive(Clone, Copy)]
enum Step {
    Accept(usize),
    Fail(io::ErrorKind),
}

/// Replays `script`, then repeats `after` for ever.
struct FakePort {
    script: VecDeque<Step>,
    after: Step,
    delay: Duration,
    queued: u32,
    taken: usize,
    /// How many more looks at the queue before it is seen to be empty.
    drains_after: Option<std::cell::Cell<u32>>,
    /// Shared so that it can still be read after the port is dropped.
    discards: Arc<AtomicUsize>,
    breaks: Arc<AtomicUsize>,
    /// Looking at the queue after this instant panics: a watchdog for a loop
    /// that should have given up, with no thread needed (a thread here would
    /// be a capability the crate does not otherwise have).
    give_up_at: Option<Instant>,
}

impl FakePort {
    fn new(script: &[Step], after: Step) -> Self {
        Self {
            script: script.iter().copied().collect(),
            after,
            delay: Duration::ZERO,
            queued: 0,
            taken: 0,
            drains_after: None,
            discards: Arc::default(),
            breaks: Arc::default(),
            give_up_at: None,
        }
    }

    fn step(&mut self, len: usize) -> io::Result<usize> {
        std::thread::sleep(self.delay);
        match self.script.pop_front().unwrap_or(self.after) {
            Step::Accept(n) => {
                let n = n.min(len);
                self.taken += n;
                Ok(n)
            }
            Step::Fail(kind) => Err(kind.into()),
        }
    }
}

impl Read for FakePort {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let len = buf.len();
        self.step(len)
    }
}

impl Write for FakePort {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.step(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        unreachable!("the unbounded driver flush must never be called")
    }
}

impl TimedIo for FakePort {
    fn set_wait(&mut self, _wait: Duration) -> io::Result<()> {
        Ok(())
    }

    fn queued(&self) -> io::Result<u32> {
        if let Some(limit) = self.give_up_at {
            assert!(Instant::now() < limit, "the wait was never abandoned");
        }
        if let Some(looks) = &self.drains_after {
            if looks.get() == 0 {
                return Ok(0);
            }
            looks.set(looks.get() - 1);
        }
        Ok(self.queued)
    }

    fn discard_output(&mut self) -> io::Result<()> {
        self.discards.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn start_break(&self) -> io::Result<()> {
        self.breaks.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

const SHORT: Duration = Duration::from_millis(30);
const LONG: Duration = Duration::from_secs(5);

fn progress(error: &io::Error) -> SerialWriteTimeout {
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    *error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<SerialWriteTimeout>())
        .expect("write_all timeouts carry their progress")
}

#[test]
fn write_all_retries_every_kind_of_nothing_happened() {
    let mut port = FakePort::new(
        &[
            Step::Fail(io::ErrorKind::WouldBlock),
            Step::Accept(3),
            Step::Fail(io::ErrorKind::Interrupted),
            Step::Accept(0),
            Step::Fail(io::ErrorKind::TimedOut),
        ],
        Step::Accept(4),
    );
    write_all_within(&mut port, &[7; 11], LONG).unwrap();
    assert_eq!(port.taken, 11);
}

#[test]
fn write_all_reports_how_far_it_got() {
    let mut port = FakePort::new(&[Step::Accept(5)], Step::Fail(io::ErrorKind::WouldBlock));
    let error = write_all_within(&mut port, &[0; 100], SHORT).unwrap_err();
    assert_eq!(
        progress(&error),
        SerialWriteTimeout {
            written: 5,
            total: 100
        }
    );
    assert_eq!(
        error.to_string(),
        "serial write timed out after 5 of 100 bytes"
    );
}

#[test]
fn a_one_byte_trickle_cannot_extend_the_deadline() {
    let mut port = FakePort::new(&[], Step::Accept(1));
    port.delay = Duration::from_millis(5);
    let started = Instant::now();
    let error = write_all_within(&mut port, &[0; 100_000], SHORT).unwrap_err();
    assert!(progress(&error).written < 100);
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn hard_errors_are_not_retried() {
    let gone = io::ErrorKind::BrokenPipe;
    let mut port = FakePort::new(&[], Step::Fail(gone));
    let mut byte = [0];
    assert_eq!(
        write_all_within(&mut port, b"x", LONG).unwrap_err().kind(),
        gone
    );
    assert_eq!(
        read_some(&mut port, &mut byte, &Deadline::after(LONG))
            .unwrap_err()
            .kind(),
        gone
    );
}

#[test]
fn a_zero_timeout_still_makes_one_attempt() {
    let mut port = FakePort::new(&[], Step::Accept(64));
    write_all_within(&mut port, b"ping", Duration::ZERO).unwrap();
    assert_eq!(port.taken, 4);
}

#[test]
fn read_turns_would_block_into_a_timeout() {
    let mut port = FakePort::new(&[], Step::Fail(io::ErrorKind::WouldBlock));
    let error = read_some(&mut port, &mut [0; 8], &Deadline::after(SHORT)).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
}

#[test]
fn flush_gives_up_on_a_queue_that_never_drains() {
    let mut port = FakePort::new(&[], Step::Accept(0));
    drain_within(&port, SHORT).unwrap();
    port.queued = 1;
    let error = drain_within(&port, SHORT).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
}

/// Two handles on one device whose queue never drains: the shared discard
/// counter and the two ports.
fn stuck_pair(timeout: Duration) -> (Arc<AtomicUsize>, [BoundedPort<FakePort>; 2]) {
    let mut first = FakePort::new(&[], Step::Accept(0));
    first.queued = 600;
    let discards = Arc::clone(&first.discards);
    let mut second = FakePort::new(&[], Step::Accept(0));
    second.queued = 600;
    second.discards = Arc::clone(&discards);
    let first = BoundedPort::new(first, timeout);
    let second = first.sibling(second);
    (discards, [first, second])
}

#[test]
fn only_the_last_handle_discards_whichever_order_they_drop_in() {
    for clone_goes_first in [true, false] {
        let (discards, [primary, clone]) = stuck_pair(Duration::ZERO);
        let (early, late) = if clone_goes_first {
            (clone, primary)
        } else {
            (primary, clone)
        };
        let started = Instant::now();
        drop(early);
        assert_eq!(discards.load(Ordering::SeqCst), 0);
        assert!(started.elapsed() < DROP_DRAIN_FLOOR, "no drain either");
        drop(late);
        assert_eq!(discards.load(Ordering::SeqCst), 1);
        assert!(started.elapsed() >= DROP_DRAIN_FLOOR);
    }
}

#[test]
fn a_zero_timeout_drop_lets_queued_output_leave() {
    let mut fake = FakePort::new(&[], Step::Accept(0));
    fake.queued = 600;
    fake.drains_after = Some(std::cell::Cell::new(20));
    let discards = Arc::clone(&fake.discards);
    drop(BoundedPort::new(fake, Duration::ZERO));
    assert_eq!(discards.load(Ordering::SeqCst), 0);
}

#[test]
fn the_drop_wait_has_a_floor_and_a_cap() {
    assert_eq!(drop_drain_time(Duration::ZERO), DROP_DRAIN_FLOOR);
    assert_eq!(drop_drain_time(SHORT), DROP_DRAIN_FLOOR);
    assert_eq!(
        drop_drain_time(Duration::from_secs(2)),
        Duration::from_secs(2)
    );
    assert_eq!(drop_drain_time(Duration::MAX), DROP_DRAIN_CAP);
}

#[test]
fn an_endless_timeout_does_not_make_drop_wait_for_ever() {
    let (discards, [mut primary, mut clone]) = stuck_pair(Duration::MAX);
    let started = Instant::now();
    // A drop that waited for ever would keep looking at the stuck queue; the
    // fake ends that with a panic well after the cap.
    for port in [&mut primary, &mut clone] {
        port.inner.give_up_at = Some(started + DROP_DRAIN_CAP + Duration::from_secs(5));
    }
    drop(clone);
    drop(primary);
    assert!(started.elapsed() >= DROP_DRAIN_CAP);
    assert_eq!(discards.load(Ordering::SeqCst), 1);
}

#[test]
fn a_break_is_not_started_while_output_is_stuck() {
    let mut fake = FakePort::new(&[], Step::Accept(0));
    let breaks = Arc::clone(&fake.breaks);
    fake.queued = 1;
    let mut port = BoundedPort::new(fake, SHORT);
    let error = port.break_within().unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert_eq!(breaks.load(Ordering::SeqCst), 0);

    port.inner.queued = 0;
    port.break_within().unwrap();
    assert_eq!(breaks.load(Ordering::SeqCst), 1);
}

#[test]
fn read_exact_has_one_deadline_for_the_whole_buffer() {
    let mut port = FakePort::new(&[], Step::Accept(1));
    port.delay = Duration::from_millis(5);
    let error = read_exact_within(&mut port, &mut [0; 1000], SHORT).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(port.taken < 100);

    let mut port = FakePort::new(&[Step::Accept(2), Step::Accept(2)], Step::Accept(0));
    read_exact_within(&mut port, &mut [0; 4], LONG).unwrap();
    let error = read_exact_within(&mut port, &mut [0; 4], LONG).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
}

#[cfg(unix)]
#[test]
fn each_fcntl_failure_is_reported_and_stops_there() {
    // The real call on a descriptor that is not one.
    assert!(set_nonblocking(-1).is_err());

    // Reading the flags fails: nothing is written.
    let mut asked = Vec::new();
    let failed = set_nonblocking_with(|command, _| {
        asked.push(command);
        -1
    });
    assert!(failed.is_err());
    assert_eq!(asked, [libc::F_GETFL]);

    // Writing them fails.
    let failed = set_nonblocking_with(|command, _| if command == libc::F_GETFL { 2 } else { -1 });
    assert!(failed.is_err());

    // Both work: the flags that were there are kept.
    let mut written = None;
    set_nonblocking_with(|command, argument| {
        if command == libc::F_SETFL {
            written = Some(argument);
        }
        2
    })
    .unwrap();
    assert_eq!(written, Some(2 | libc::O_NONBLOCK));
}

#[test]
fn an_empty_write_touches_nothing() {
    // A port that would fail every write is never asked.
    let mut port = FakePort::new(&[], Step::Fail(io::ErrorKind::BrokenPipe));
    let count = write_some(&mut port, &[], &Deadline::after(Duration::ZERO)).unwrap();
    assert_eq!(count, 0);
}

#[test]
fn formatted_writes_are_one_bounded_write() {
    struct Broken;
    impl fmt::Display for Broken {
        fn fmt(&self, _f: &mut fmt::Formatter<'_>) -> fmt::Result {
            Err(fmt::Error)
        }
    }
    let mut port = BoundedPort::new(FakePort::new(&[], Step::Accept(64)), SHORT);
    write!(port, "{}-{}", 12, 345).unwrap();
    assert_eq!(port.inner.taken, 6);

    let error = write!(port, "a{Broken}").unwrap_err();
    assert_eq!(error.to_string(), "formatter error");
    assert_eq!(port.inner.taken, 6, "nothing of the broken text was sent");
}

fn over(fake: &FakeSerial) -> Box<dyn SerialPort> {
    Box::new(BoundedPort::new(fake.boxed(), SHORT))
}

#[test]
fn everything_but_byte_io_passes_through() {
    let fake = FakeSerial::default();
    let mut port = over(&fake);
    assert_eq!(port.name().as_deref(), Some("fake"));
    assert_eq!(port.baud_rate().unwrap(), 9_600);
    assert_eq!(port.data_bits().unwrap(), DataBits::Seven);
    assert_eq!(port.flow_control().unwrap(), FlowControl::Hardware);
    assert_eq!(port.parity().unwrap(), Parity::Odd);
    assert_eq!(port.stop_bits().unwrap(), StopBits::Two);
    port.set_baud_rate(57_600).unwrap();
    port.set_data_bits(DataBits::Eight).unwrap();
    port.set_flow_control(FlowControl::None).unwrap();
    port.set_parity(Parity::Even).unwrap();
    port.set_stop_bits(StopBits::One).unwrap();
    port.write_request_to_send(true).unwrap();
    port.write_data_terminal_ready(false).unwrap();
    assert!(port.read_clear_to_send().unwrap());
    assert!(!port.read_data_set_ready().unwrap());
    assert!(port.read_ring_indicator().unwrap());
    assert!(!port.read_carrier_detect().unwrap());
    assert_eq!(port.bytes_to_read().unwrap(), 5);
    assert_eq!(port.bytes_to_write().unwrap(), 0);
    port.clear(ClearBuffer::Input).unwrap();
    port.set_break().unwrap();
    port.clear_break().unwrap();
    for expected in [
        "set_baud_rate 57600",
        "set_data_bits Eight",
        "set_flow_control None",
        "set_parity Even",
        "set_stop_bits One",
        "rts true",
        "dtr false",
        "clear Input",
        "set_break",
        "clear_break",
    ] {
        assert!(
            fake.log().iter().any(|entry| entry == expected),
            "{expected}"
        );
    }
}

#[test]
fn a_zero_timeout_never_reaches_the_driver_as_zero() {
    let fake = FakeSerial::default();
    let mut port = over(&fake);
    port.set_timeout(Duration::ZERO).unwrap();
    assert_eq!(port.timeout(), Duration::ZERO, "the caller's own value");
    assert_eq!(fake.driver_timeout(), MIN_DRIVER_TIMEOUT);
}

#[test]
fn a_driver_that_refuses_leaves_the_bounded_port_as_it_was() {
    let fake = FakeSerial::failing("set_timeout", 1);
    let mut port = over(&fake);
    assert!(port.set_timeout(LONG).is_err());
    assert_eq!(port.timeout(), SHORT);
    // And it recovers on the next call.
    port.set_timeout(LONG).unwrap();
    assert_eq!(port.timeout(), LONG);

    let fake = FakeSerial::failing("try_clone", 1);
    let port = over(&fake);
    assert!(port.try_clone().is_err());
    let clone = port.try_clone().unwrap();
    assert_eq!(clone.timeout(), SHORT);

    let fake = FakeSerial::failing("set_break", 1);
    assert!(over(&fake).set_break().is_err());
}
