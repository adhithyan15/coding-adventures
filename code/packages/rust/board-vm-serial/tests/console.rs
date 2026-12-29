//! The console filter against scripted streams.

use std::cell::Cell;
use std::io::{self, Read, Write};
use std::rc::Rc;

use board_vm_serial::console::{ConsoleFilter, Micros, MAX_CHUNK_BYTES, MAX_SKIPPED_CHUNKS};

/// Hands out `data` one byte at a time, then end of input. `fail_at` makes
/// that one read time out.
struct Script {
    data: Vec<u8>,
    at: usize,
    fail_at: Option<usize>,
    written: Vec<u8>,
}

impl Script {
    fn new(data: &[u8]) -> Self {
        Self {
            data: data.to_vec(),
            at: 0,
            fail_at: None,
            written: Vec::new(),
        }
    }
}

impl Read for Script {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.fail_at == Some(self.at) {
            self.fail_at = None;
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        match self.data.get(self.at) {
            Some(&byte) => {
                out[0] = byte;
                self.at += 1;
                Ok(1)
            }
            None => Ok(0),
        }
    }
}

impl Write for Script {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn passed(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    ConsoleFilter::new(Script::new(data), "#BVM")
        .read_to_end(&mut out)
        .unwrap();
    out
}

#[test]
fn console_chunks_are_dropped_and_frames_pass_untouched() {
    let data =
        b"\x01\x02\x00#BVMTRACE n=2\n1 2\n#SUM 5\n\x00\x03\x04\x00rom noise#BVMRESET\n\x00#B\x00";
    assert_eq!(passed(data), b"\x01\x02\x00\x03\x04\x00#B\x00");
}

/// A lone `00` is not a frame. A driver replaying old input delivers runs
/// of them, and the first used to be reported as `Protocol(InputTooShort)`.
#[test]
fn empty_chunks_are_dropped_and_an_endless_run_of_them_is_an_error() {
    assert_eq!(passed(b"\x00\x00\x01\x02\x00\x00"), b"\x01\x02\x00");
    // Mixed with console text they share one bound.
    let mut data = b"\x00#BVM\x00".repeat(MAX_SKIPPED_CHUNKS / 2);
    data.extend_from_slice(b"ok\x00");
    assert_eq!(passed(&data), b"ok\x00");
    let zeros = vec![0; MAX_SKIPPED_CHUNKS + 1];
    let mut filter = ConsoleFilter::new(Script::new(&zeros), "#BVM");
    let mut out = [0; 8];
    let error = filter.read(&mut out).unwrap_err();
    assert!(error.to_string().contains("empty chunks"), "{error}");
    // Recovery: the bound starts again, and a frame after it still passes.
    let mut data = vec![0; MAX_SKIPPED_CHUNKS + 1];
    data.extend_from_slice(b"\x00ok\x00");
    let mut filter = ConsoleFilter::new(Script::new(&data), "#BVM");
    assert!(filter.read(&mut out).is_err());
    assert_eq!(filter.read(&mut out).unwrap(), 3);
    assert_eq!(&out[..3], b"ok\x00");
}

#[test]
fn a_read_that_times_out_loses_nothing() {
    let mut script = Script::new(b"ab\x00");
    script.fail_at = Some(1);
    let mut filter = ConsoleFilter::new(script, "#BVM");
    let mut out = [0; 8];
    assert_eq!(
        filter.read(&mut out).unwrap_err().kind(),
        io::ErrorKind::TimedOut
    );
    assert_eq!(filter.read(&mut out).unwrap(), 3);
    assert_eq!(&out[..3], b"ab\x00");
    assert_eq!(filter.read(&mut []).unwrap(), 0);
    filter.write_all(b"request").unwrap();
    filter.flush().unwrap();
}

#[test]
fn an_endless_console_and_an_endless_chunk_are_errors() {
    let chatter = b"#BVM\x00".repeat(MAX_SKIPPED_CHUNKS + 1);
    let mut out = [0; 8];
    assert!(ConsoleFilter::new(Script::new(&chatter), "#BVM")
        .read(&mut out)
        .is_err());
    let endless = vec![1; MAX_CHUNK_BYTES + 1];
    assert!(ConsoleFilter::new(Script::new(&endless), "#BVM")
        .read(&mut out)
        .is_err());
    // Exactly the allowed number of console chunks is still fine.
    let mut data = b"#BVM\x00".repeat(MAX_SKIPPED_CHUNKS);
    data.extend_from_slice(b"ok\x00");
    assert_eq!(passed(&data), b"ok\x00");
}

/// A clock the test moves by hand.
fn hand_clock() -> (Rc<Cell<u64>>, Micros) {
    let now = Rc::new(Cell::new(0));
    let shared = now.clone();
    (now, Rc::new(move || shared.get()))
}

fn timed_out(result: io::Result<usize>) {
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
}

/// Reading before anything was sent (a board that speaks first) is bounded
/// too: the time starts at the first read, and what was half collected when
/// it ran out is not glued onto the next exchange's answer.
#[test]
fn a_read_with_no_request_before_it_is_bounded_from_its_first_byte() {
    let (now, clock) = hand_clock();
    let mut script = Script::new(b"ab\x00half");
    script.fail_at = Some(6);
    let mut filter = ConsoleFilter::new(script, "#BVM").with_exchange_limit(clock, 100);
    let mut out = [0; 8];
    now.set(1_000);
    assert_eq!(filter.read(&mut out).unwrap(), 3);
    timed_out(filter.read(&mut out)); // the stream's own timeout, "hal" held
    now.set(1_100);
    timed_out(filter.read(&mut out)); // the exchange's deadline
                                      // The next request starts a fresh exchange, without the old "hal".
    filter.write_all(b"again").unwrap();
    filter.stream_mut().data.extend_from_slice(b"\x00");
    assert_eq!(filter.read(&mut out).unwrap(), 2);
    assert_eq!(&out[..2], b"f\x00");
}

/// A request sent with a single `write` starts the time just as `write_all`
/// does.
#[test]
fn a_single_write_starts_the_exchange() {
    let (now, clock) = hand_clock();
    let mut filter =
        ConsoleFilter::new(Script::new(b"ab\x00cd\x00"), "#BVM").with_exchange_limit(clock, 100);
    let mut out = [0; 8];
    assert_eq!(filter.write(b"one").unwrap(), 3);
    now.set(99);
    // Control: in time.
    assert_eq!(filter.read(&mut out).unwrap(), 3);
    assert_eq!(filter.write(b"two").unwrap(), 3);
    now.set(199);
    timed_out(filter.read(&mut out));
    assert_eq!(filter.stream_mut().written, b"onetwo");
}

/// Changing the limit of a filter that has none does not invent one.
#[test]
fn a_filter_without_a_time_bound_stays_without_one() {
    let mut filter = ConsoleFilter::new(Script::new(b"ab\x00"), "#BVM");
    filter.set_exchange_limit_us(0);
    filter.write_all(b"x").unwrap();
    let mut out = [0; 8];
    assert_eq!(filter.read(&mut out).unwrap(), 3);
}

/// The limit of a bounded filter can be changed for later exchanges.
#[test]
fn a_new_limit_applies_to_the_next_exchange() {
    let (now, clock) = hand_clock();
    let mut filter =
        ConsoleFilter::new(Script::new(b"ab\x00"), "#BVM").with_exchange_limit(clock, 100);
    filter.set_exchange_limit_us(500);
    filter.write_all(b"x").unwrap();
    now.set(400);
    let mut out = [0; 8];
    assert_eq!(filter.read(&mut out).unwrap(), 3);
}
