//! VOS-006a slice 2: the host console pump.
//!
//! Every claim is executed: a session round-trips guest output to the
//! sink and host input into the guest in order; an empty source feeds
//! nothing; a full device stops the feed with the untaken bytes kept in
//! the source; repeated pumps with guest reads in between move a script
//! longer than the FIFO; the script reports what it drops.

use emu_core::{Device, UnitReq};
use emu_dev_console::{ConsoleDevice, ConsoleState};
use emu_host_console::{
    pump, ByteSink, ByteSource, CaptureSink, PumpReport, ScriptSource, SCRIPT_BYTES,
};

fn pack(bytes: &[u8]) -> ([u8; SCRIPT_BYTES], u16) {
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

fn scripted(text: &[u8]) -> ScriptSource {
    let (buf, len) = pack(text);
    let (src, dropped) = ScriptSource::new().script(buf, len);
    assert_eq!(dropped, 0);
    src
}

fn guest_store(state: ConsoleState, b: u8) -> ConsoleState {
    let (reply, next) = ConsoleDevice::access(state, UnitReq::new(0, Some(b)), 0);
    assert!(reply.refused().is_none());
    next
}

fn guest_load(state: ConsoleState) -> (u8, ConsoleState) {
    let (reply, next) = ConsoleDevice::access(state, UnitReq::new(0, None), 0);
    assert!(reply.refused().is_none());
    (reply.data(), next)
}

#[test]
fn session_round_trips_in_order() {
    let src = scripted(b"hi");
    let mut state = ConsoleDevice::init();
    state = guest_store(state, b'A');
    state = guest_store(state, b'B');
    let (state, _, snk, report) = pump(state, src, CaptureSink::default());
    assert_eq!(
        (report.fed(), report.drained(), report.input_refused()),
        (2, 2, false)
    );
    let (bytes, len) = snk.captured();
    assert_eq!(len, 2);
    assert_eq!(&bytes[0..2], b"AB");
    // The fed bytes sit in the device input, oldest first.
    let (mut state, _, _, _) = pump(state, ScriptSource::default(), CaptureSink::new());
    for b in b"hi" {
        let (got, next) = guest_load(state);
        assert_eq!(got, *b);
        state = next;
    }
}

#[test]
fn empty_source_feeds_nothing_and_still_drains() {
    let mut state = ConsoleDevice::init();
    state = guest_store(state, b'Z');
    let (state, _, snk, report) = pump(state, ScriptSource::new(), CaptureSink::new());
    assert_eq!(
        (report.fed(), report.drained(), report.input_refused()),
        (0, 1, false)
    );
    let (bytes, len) = snk.captured();
    assert_eq!(len, 1);
    assert_eq!(bytes[0], b'Z');
    assert_eq!(ConsoleDevice::input_len(state), 0);
}

#[test]
fn full_device_keeps_untaken_bytes_in_source() {
    let filler = [b'x'; 64];
    let (state, _, _, first) = pump(ConsoleDevice::init(), scripted(&filler), CaptureSink::new());
    assert_eq!(first.fed(), 64);
    // No room: the feed stops before taking, with nothing refused and
    // nothing lost — the bytes ride back out in the returned source.
    let (state, kept, _, second) = pump(state, scripted(b"0123456789"), CaptureSink::new());
    assert_eq!(
        (second.fed(), second.drained(), second.input_refused()),
        (0, 0, false)
    );
    let mut kept = kept;
    for b in b"0123456789" {
        let (got, next) = kept.next_byte();
        assert_eq!(got, Some(*b));
        kept = next;
    }
    assert_eq!(ConsoleDevice::input_len(state), 64);
}

#[test]
fn repeated_pumps_move_more_than_the_fifo() {
    let mut src = ScriptSource::new();
    for i in 0..100u16 {
        let (next, admitted) = src.push(i as u8);
        assert!(admitted);
        src = next;
    }
    // Pump one: the FIFO takes 64; the guest reads them back in order.
    let (mut state, src, _, first) = pump(ConsoleDevice::init(), src, CaptureSink::default());
    assert_eq!(first.fed(), 64);
    for i in 0..100u16 {
        if i < 64 {
            let (got, next) = guest_load(state);
            assert_eq!(got, i as u8);
            state = next;
        }
    }
    // Pump two: the remaining 36 fit now.
    let (mut state, _, _, second) = pump(state, src, CaptureSink::new());
    assert_eq!(
        (second.fed(), second.drained(), second.input_refused()),
        (36, 0, false)
    );
    for i in 64..100u16 {
        let (got, next) = guest_load(state);
        assert_eq!(got, i as u8);
        state = next;
    }
    let _ = state;
}

#[test]
fn full_sink_keeps_what_it_has() {
    let mut snk = CaptureSink::new();
    for i in 0..SCRIPT_BYTES {
        snk = snk.push_byte(i as u8);
    }
    let (bytes, len) = snk.captured();
    assert_eq!(len, SCRIPT_BYTES as u16);
    assert_eq!(bytes[SCRIPT_BYTES - 1], (SCRIPT_BYTES - 1) as u8);
    let kept = snk.push_byte(0xFF);
    assert_eq!(kept.captured().1, SCRIPT_BYTES as u16);
}

#[test]
fn script_reports_dropped_bytes() {
    let (_, dropped) = ScriptSource::new().script([7u8; SCRIPT_BYTES], 300);
    assert_eq!(dropped, 44);
    // A pre-filled script drops what no longer fits.
    let mut buf = [0u8; SCRIPT_BYTES];
    // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
    #[allow(clippy::needless_range_loop)]
    for i in 0..SCRIPT_BYTES {
        if i < 250 {
            buf[i] = i as u8;
        }
    }
    let (src, dropped) = ScriptSource::new().script(buf, 250);
    assert_eq!(dropped, 0);
    let (_, dropped) = src.script([9u8; SCRIPT_BYTES], 10);
    assert_eq!(dropped, 4);
}
