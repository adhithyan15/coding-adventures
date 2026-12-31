//! VOS-006a slice 3: the stdio adapters move bytes and faults.
//!
//! Every claim is executed on the generic seam ([`FdSource`] over a
//! cursor or a failing reader, [`FdSink`] over a vector or a failing
//! writer), plus the production adapters where they can run without a
//! terminal: construction, the stdout write path (one newline, which the
//! harness captures), and a full pump session feeding a script while the
//! guest prints to the real stdout. [`StdinSource::next_byte`] needs a
//! terminal or redirected stdin, so only its construction is covered
//! here; its logic is the same match proven against injected readers.

use emu_core::{Device, UnitReq};
use emu_dev_console::{ConsoleDevice, ConsoleState};
use emu_host_console::{pump, ByteSink, PumpReport, ScriptSource, SCRIPT_BYTES};
use emu_host_stdio::{stdin_source, stdout_sink, FdSink, FdSource, StdinSource, StdoutSink};
use std::io::{Cursor, Read, Write};

struct FailReader;

impl Read for FailReader {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("injected"))
    }
}

/// Writes fine, then refuses to flush: the partial failure between the
/// two halves of one push.
struct FlushFailWriter;

impl Write for FlushFailWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("injected"))
    }
}

struct FailWriter;

impl Write for FailWriter {
    fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("injected"))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("injected"))
    }
}

fn guest_store(state: ConsoleState, b: u8) -> ConsoleState {
    let (reply, next) = ConsoleDevice::access(state, UnitReq::new(0, Some(b)), 0);
    assert!(reply.refused().is_none());
    next
}

#[test]
fn cursor_source_reads_in_order_then_ends() {
    let mut src = FdSource::new(Cursor::new(vec![10u8, 20, 30]));
    for want in [10u8, 20, 30] {
        let (got, next) = src.next_byte();
        assert_eq!(got, Some(want));
        src = next;
    }
    // End-of-input is sticky: it stays `None`.
    let (got, next) = src.next_byte();
    assert_eq!(got, None);
    let (got, _) = next.next_byte();
    assert_eq!(got, None);
}

#[test]
fn empty_cursor_ends_immediately() {
    let (got, _) = FdSource::new(Cursor::new(Vec::new())).next_byte();
    assert_eq!(got, None);
}

#[test]
fn failing_reader_ends_without_panicking() {
    let (got, _) = FdSource::new(FailReader).next_byte();
    assert_eq!(got, None);
}

#[test]
fn vec_sink_collects_in_order() {
    let mut snk = FdSink::new(Vec::new());
    for b in [1u8, 2, 3, 4] {
        snk = snk.push_byte(b);
    }
    assert!(!snk.failed());
    assert_eq!(snk.into_writer(), vec![1u8, 2, 3, 4]);
}

#[test]
fn failing_writer_latches_and_skips() {
    let snk = FdSink::new(FailWriter).push_byte(b'x');
    assert!(snk.failed());
    // Later pushes are skipped, not retried — and never panic.
    let snk = snk.push_byte(b'y').push_byte(b'z');
    assert!(snk.failed());
}

#[test]
fn failed_flush_latches_like_failed_write() {
    let snk = FdSink::new(FlushFailWriter).push_byte(b'x');
    assert!(snk.failed());
}

#[test]
fn production_adapters_construct_and_write() {
    // Constructing the real adapters performs no I/O; the sink starts
    // unlatched. One newline exercises the real write-and-flush path
    // (the harness captures it).
    let src: StdinSource = stdin_source();
    let snk: StdoutSink = stdout_sink();
    assert!(!snk.failed());
    let snk = snk.push_byte(b'\n');
    assert!(!snk.failed());
    let _ = src;
}

#[test]
fn session_over_real_stdout() {
    // The guest prints two bytes (into the real stdout, captured by the
    // harness) while the host script feeds two bytes. The pump moves
    // both through the production sink and a scripted source.
    let mut state = ConsoleDevice::init();
    state = guest_store(state, b'A');
    state = guest_store(state, b'B');
    let mut buf = [0u8; SCRIPT_BYTES];
    buf[0] = b'h';
    buf[1] = b'i';
    let (src, dropped) = ScriptSource::new().script(buf, 2);
    assert_eq!(dropped, 0);
    let (mut state, _, snk, report) = pump(state, src, stdout_sink());
    assert_eq!(
        (report.fed(), report.drained(), report.input_refused()),
        (2, 2, false)
    );
    assert_eq!(report, PumpReport::new(2, 2, false));
    assert!(!snk.failed());
    // The scripted bytes sit in the device input, oldest first.
    for b in *b"hi" {
        let (reply, next) = ConsoleDevice::access(state, UnitReq::new(0, None), 0);
        assert!(reply.refused().is_none());
        assert_eq!(reply.data(), b);
        state = next;
    }
}
