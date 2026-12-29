//! `SerialLine`'s send budget, on a real bounded port whose far end is a
//! pseudo-terminal that this test reads or does not read.
//!
//! A macOS or Linux pseudo-terminal holds a few kilobytes at most, so a far
//! end that stops reading is a board that stops taking bytes.

#![cfg(unix)]

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use board_vm_serial::line::{fresh_nonces, monotonic_micros, SerialLine};
use board_vm_serial::sync::TimedPort;
use board_vm_serial::{BoardSerialTransport, SerialConfig, SerialPort, SerialWriteTimeout};

const TIMEOUT: Duration = Duration::from_millis(300);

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

/// A line to a far end, returned so that it stays open.
fn line() -> (SerialLine, serialport::TTYPort) {
    let (mut far, near) = serialport::TTYPort::pair().unwrap();
    let path = near.name().unwrap();
    drop(near);
    far.set_timeout(TIMEOUT).unwrap();
    let config = SerialConfig::new(path).baud_rate(0).timeout(TIMEOUT);
    let port = BoardSerialTransport::<_, 1024>::open(&config)
        .unwrap()
        .into_inner()
        .into_inner();
    (SerialLine::new(port), far)
}

#[test]
fn a_write_that_runs_out_of_budget_part_way_is_discarded() {
    watchdog(|| {
        let (mut line, _far) = line();
        // Far more than the terminal holds, and nobody reading it.
        let started = Instant::now();
        let error = line.write_all(&[0x55; 1 << 20]).unwrap_err();
        let took = started.elapsed();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        let cut = error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<SerialWriteTimeout>())
            .expect("the port says how far it got");
        assert!(cut.written > 0 && cut.written < cut.total, "{cut:?}");
        assert!(took >= TIMEOUT && took < TIMEOUT * 3, "{took:?}");
        // What was queued is gone, so closing has nothing to wait for, and the
        // read timeout is what it was.
        assert_eq!(line.port().bytes_to_write().unwrap(), 0);
        assert_eq!(line.port().timeout(), TIMEOUT);
    });
}

#[test]
fn a_flush_gets_the_send_limit_not_the_read_poll() {
    watchdog(|| {
        let (mut line, _far) = line();
        // As at start-up: reads poll briefly while sends keep their own limit.
        line.set_send_timeout(TIMEOUT).unwrap();
        line.set_read_timeout(Duration::from_millis(10)).unwrap();
        let started = Instant::now();
        line.write_all(&[0x55; 200]).unwrap();
        let error = line.flush().unwrap_err();
        let took = started.elapsed();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        // One limit for the pair: not 10 ms, and not a limit each.
        assert!(
            took >= TIMEOUT - Duration::from_millis(20) && took < TIMEOUT * 2,
            "{took:?}"
        );
        assert_eq!(line.port().bytes_to_write().unwrap(), 0);
        assert_eq!(line.port().timeout(), Duration::from_millis(10));
    });
}

#[test]
fn a_send_to_a_far_end_that_reads_succeeds_and_keeps_the_timeouts() {
    watchdog(|| {
        let (mut line, mut far) = line();
        let reader = std::thread::spawn(move || {
            let mut got = [0_u8; 200];
            far.read_exact(&mut got).unwrap();
            (got, far)
        });
        line.write_all(&[0x55; 200]).unwrap();
        line.flush().unwrap();
        assert_eq!(reader.join().unwrap().0, [0x55; 200]);
        assert_eq!(line.port().timeout(), TIMEOUT);
    });
}

#[test]
fn single_reads_and_writes_reach_the_port_and_output_can_be_discarded() {
    watchdog(|| {
        let (mut line, mut far) = line();
        assert_eq!(line.write(b"ping").unwrap(), 4);
        let mut got = [0_u8; 4];
        far.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"ping");

        far.write_all(b"pong").unwrap();
        line.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"pong");

        line.discard_output().unwrap();
        assert_eq!(line.port().bytes_to_write().unwrap(), 0);
    });
}

#[test]
fn the_clock_starts_near_zero_and_only_goes_forward() {
    let clock = monotonic_micros();
    let first = clock();
    std::thread::sleep(Duration::from_millis(2));
    let second = clock();
    assert!(first < 1_000_000, "{first}");
    assert!(second >= first + 2_000, "{first} {second}");
}

#[test]
fn nonces_differ_from_each_other() {
    let mut next = fresh_nonces();
    let taken: std::collections::HashSet<u32> = (0..64).map(|_| next()).collect();
    assert_eq!(taken.len(), 64);
    assert!(!taken.contains(&0), "xorshift stuck at zero");
}
