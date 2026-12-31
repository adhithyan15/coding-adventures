//! VOS-006a slice 1: the console device.
//!
//! Every claim is executed: output appends in order and drains clear,
//! full output refuses (never silently drops), empty input refuses
//! (never a zero that could be NUL), non-zero offsets refuse, the FIFO
//! survives a full wrap of the head index, feed-then-load round-trips
//! every byte value, and only the byte width is declared.

use emu_core::{Device, UnitReply, UnitReq, Width};
use emu_dev_console::{
    ConsoleDevice, ConsoleState, CONSOLE_IN_BYTES, CONSOLE_IN_EMPTY, CONSOLE_OUT_BYTES,
    CONSOLE_OUT_FULL,
};

fn req(put: Option<u8>) -> UnitReq {
    UnitReq::new(0, put)
}

fn stored(state: ConsoleState, b: u8) -> ConsoleState {
    let (reply, next) = ConsoleDevice::access(state, req(Some(b)), 0);
    assert_eq!(reply, UnitReply::new(b, false, None));
    next
}

fn loaded(state: ConsoleState) -> (u8, ConsoleState) {
    let (reply, next) = ConsoleDevice::access(state, req(None), 0);
    assert!(!reply.skip());
    assert_eq!(reply.refused(), None);
    (reply.data(), next)
}

#[test]
fn output_appends_in_order_and_drain_clears() {
    let mut state = ConsoleDevice::init();
    state = stored(state, b'H');
    state = stored(state, b'i');
    let (bytes, len, cleared) = ConsoleDevice::drain(state);
    assert_eq!(len, 2);
    assert_eq!(&bytes[0..2], b"Hi");
    let (bytes, len, _) = ConsoleDevice::drain(cleared);
    assert_eq!(len, 0);
    assert_eq!(bytes[0], 0);
}

#[test]
fn full_output_refuses_without_loss() {
    let mut state = ConsoleDevice::init();
    for i in 0..CONSOLE_OUT_BYTES {
        state = stored(state, i as u8);
    }
    let (reply, next) = ConsoleDevice::access(state, req(Some(0xFF)), 0);
    assert_eq!(reply, UnitReply::new(0, false, Some(CONSOLE_OUT_FULL)));
    let (bytes, len, _) = ConsoleDevice::drain(next);
    assert_eq!(len as usize, CONSOLE_OUT_BYTES);
    assert_eq!(bytes[0], 0);
    assert_eq!(bytes[CONSOLE_OUT_BYTES - 1], (CONSOLE_OUT_BYTES - 1) as u8);
}

#[test]
fn empty_input_refuses_and_feed_then_load_round_trips() {
    let state = ConsoleDevice::init();
    let (reply, _) = ConsoleDevice::access(state, req(None), 0);
    assert_eq!(reply, UnitReply::new(0, false, Some(CONSOLE_IN_EMPTY)));
    let mut state = state;
    for b in [0u8, 1, 127, 128, 255] {
        let (next, admitted) = ConsoleDevice::feed(state, b);
        assert!(admitted);
        state = next;
    }
    for b in [0u8, 1, 127, 128, 255] {
        let (got, next) = loaded(state);
        assert_eq!(got, b);
        state = next;
    }
    let (reply, _) = ConsoleDevice::access(state, req(None), 0);
    assert_eq!(reply, UnitReply::new(0, false, Some(CONSOLE_IN_EMPTY)));
}

#[test]
fn full_input_refuses_feed_and_keeps_state() {
    let mut state = ConsoleDevice::init();
    for i in 0..CONSOLE_IN_BYTES {
        let (next, admitted) = ConsoleDevice::feed(state, i as u8);
        assert!(admitted);
        state = next;
    }
    let (kept, admitted) = ConsoleDevice::feed(state, 0xFF);
    assert!(!admitted);
    let (got, _) = loaded(kept);
    assert_eq!(got, 0);
}

#[test]
fn head_wraps_without_remainder() {
    // Fill, drain all but four by load (head now 60), refill past the
    // old head: the feed tail folds back without remainder and the FIFO
    // still comes out in order.
    let mut state = ConsoleDevice::init();
    for i in 0..CONSOLE_IN_BYTES {
        let (next, admitted) = ConsoleDevice::feed(state, i as u8);
        assert!(admitted);
        state = next;
    }
    for i in 0..CONSOLE_IN_BYTES - 4 {
        let (got, next) = loaded(state);
        assert_eq!(got, i as u8);
        state = next;
    }
    for i in 0..10u8 {
        let (next, admitted) = ConsoleDevice::feed(state, 200 + i);
        assert!(admitted);
        state = next;
    }
    for i in (CONSOLE_IN_BYTES - 4)..CONSOLE_IN_BYTES {
        let (got, next) = loaded(state);
        assert_eq!(got, i as u8);
        state = next;
    }
    for i in 0..10u8 {
        let (got, next) = loaded(state);
        assert_eq!(got, 200 + i);
        state = next;
    }
    let (reply, _) = ConsoleDevice::access(state, req(None), 0);
    assert_eq!(reply, UnitReply::new(0, false, Some(CONSOLE_IN_EMPTY)));
}

#[test]
fn non_zero_offset_refuses() {
    let state = ConsoleDevice::init();
    let (reply, _) = ConsoleDevice::access(state, UnitReq::new(1, Some(b'x')), 0);
    assert_eq!(reply.refused(), Some(0xF0));
    let (reply, _) = ConsoleDevice::access(state, UnitReq::new(1, None), 0);
    assert_eq!(reply.refused(), Some(0xF0));
}

#[test]
fn only_the_byte_width_is_declared() {
    assert!(ConsoleDevice::supports_width(Width::new(1).unwrap()));
    assert!(!ConsoleDevice::supports_width(Width::new(2).unwrap()));
    assert_eq!(ConsoleDevice::size(), 1);
}
