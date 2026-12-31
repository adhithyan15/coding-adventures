//! VOS-006a slice 4: the session loop terminates and resumes.
//!
//! Every claim is executed: an empty session quiets after one pump; a
//! session with input and output moves everything then quiets; a tight
//! budget stops with PumpLimit and resumes where it stopped; a zero
//! budget moves nothing; a script longer than the input FIFO quiets by
//! backpressure with the surplus still in the source.

use emu_core::{Device, UnitReq};
use emu_dev_console::{ConsoleDevice, ConsoleState};
use emu_host::{run_session, SessionReport, StoppedReason};
use emu_host_console::{CaptureSink, ScriptSource, SCRIPT_BYTES};

fn text(bytes: &[u8]) -> ([u8; SCRIPT_BYTES], u16) {
    let mut buf = [0u8; SCRIPT_BYTES];
    // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
    #[allow(clippy::needless_range_loop)]
    for i in 0..SCRIPT_BYTES {
        if i < bytes.len() {
            buf[i] = bytes[i];
        }
    }
    (buf, bytes.len() as u16)
}

fn scripted(bytes: &[u8]) -> ScriptSource {
    let (buf, len) = text(bytes);
    let (src, dropped) = ScriptSource::new().script(buf, len);
    assert_eq!(dropped, 0);
    src
}

fn guest_store(state: ConsoleState, b: u8) -> ConsoleState {
    let (reply, next) = ConsoleDevice::access(state, UnitReq::new(0, Some(b)), 0);
    assert!(reply.refused().is_none());
    next
}

#[test]
fn empty_session_quiets_after_one_pump() {
    let (state, _, snk, report) = run_session(
        ConsoleDevice::init(),
        ScriptSource::new(),
        CaptureSink::new(),
        100,
    );
    assert_eq!(report, SessionReport::new(1, StoppedReason::Quiescent));
    assert_eq!(report.pumps(), 1);
    assert_eq!(report.stopped(), StoppedReason::Quiescent);
    let (_, len) = snk.captured();
    assert_eq!(len, 0);
    assert_eq!(ConsoleDevice::input_len(state), 0);
}

#[test]
fn session_moves_everything_then_quiets() {
    let mut state = ConsoleDevice::init();
    state = guest_store(state, b'A');
    state = guest_store(state, b'B');
    let (state, _, snk, report) = run_session(state, scripted(b"hi"), CaptureSink::new(), 100);
    assert_eq!(report, SessionReport::new(2, StoppedReason::Quiescent));
    let (bytes, len) = snk.captured();
    assert_eq!(len, 2);
    assert_eq!(&bytes[0..2], b"AB");
    // The fed bytes sit in the device input, oldest first.
    let (mut state, _, _, _) = run_session(state, ScriptSource::new(), CaptureSink::new(), 100);
    for b in b"hi" {
        let (reply, next) = ConsoleDevice::access(state, UnitReq::new(0, None), 0);
        assert!(reply.refused().is_none());
        assert_eq!(reply.data(), *b);
        state = next;
    }
}

#[test]
fn tight_budget_stops_and_resumes() {
    let mut state = ConsoleDevice::init();
    state = guest_store(state, b'Z');
    // One pump is not enough: it feeds and drains, but the session only
    // quiets on the following empty pump.
    let (state, src, snk, report) = run_session(state, scripted(b"q"), CaptureSink::new(), 1);
    assert_eq!(report, SessionReport::new(1, StoppedReason::PumpLimit));
    // Resume with a fresh budget: the second pump moves nothing.
    let (_, _, snk, report) = run_session(state, src, snk, 100);
    assert_eq!(report, SessionReport::new(1, StoppedReason::Quiescent));
    assert_eq!(snk.captured().1, 1);
}

#[test]
fn zero_budget_moves_nothing() {
    let (state, _, snk, report) = run_session(
        ConsoleDevice::init(),
        scripted(b"abc"),
        CaptureSink::new(),
        0,
    );
    assert_eq!(report, SessionReport::new(0, StoppedReason::PumpLimit));
    let (_, len) = snk.captured();
    assert_eq!(len, 0);
    assert_eq!(ConsoleDevice::input_len(state), 0);
}

#[test]
fn oversize_script_quiets_by_backpressure() {
    // 100 scripted bytes but room for 64: the first pump fills the
    // window, the second moves nothing, so the session quiets with the
    // surplus still in the source — no guest is reading.
    let mut src = ScriptSource::new();
    for i in 0..100u16 {
        let (next, admitted) = src.push(i as u8);
        assert!(admitted);
        src = next;
    }
    let (state, _, snk, report) = run_session(ConsoleDevice::init(), src, CaptureSink::new(), 100);
    assert_eq!(report, SessionReport::new(2, StoppedReason::Quiescent));
    assert_eq!(ConsoleDevice::input_len(state), 64);
    let (_, len) = snk.captured();
    assert_eq!(len, 0);
}
