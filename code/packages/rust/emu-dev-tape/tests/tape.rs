//! VOS-006b slice 1: the tape pair moves frames and faults.
//!
//! Every claim is executed: the reader returns fed frames oldest first;
//! an empty unsealed window refuses EMPTY and still accepts a refill;
//! seal-then-drain refuses END_OF_DATA forever without advancing; a feed
//! after the seal refuses END; a wide feed refuses BAD_FRAME with the
//! state unchanged; a feed to a full window refuses READER_FULL; a guest
//! store refuses READ_ONLY; the punch lands guest writes oldest first
//! for the host drain; a write past capacity refuses PUNCH_FULL with
//! the state unchanged; a wide write refuses BAD_FRAME; a guest load
//! refuses WRITE_ONLY; both devices refuse a nonzero offset with 0xF0;
//! and traffic past the window fold stays in order.

use emu_core::{Device, UnitReq, Width};
use emu_dev_tape::{
    TapePunch, TapePunchState, TapeReader, TapeReaderState, TAPE_BAD_FRAME, TAPE_END_OF_DATA,
    TAPE_FRAME_BYTES, TAPE_PUNCH_FULL, TAPE_READER_EMPTY, TAPE_READER_FULL, TAPE_READ_ONLY,
    TAPE_ROW_MAX, TAPE_WRITE_ONLY,
};

fn reader_load(state: TapeReaderState) -> (u8, Option<u8>, TapeReaderState) {
    let (reply, next) = TapeReader::access(state, UnitReq::new(0, None), 0);
    assert!(!reply.skip());
    (reply.data(), reply.refused(), next)
}

fn punch_store(state: TapePunchState, frame: u8) -> (u8, Option<u8>, TapePunchState) {
    let (reply, next) = TapePunch::access(state, UnitReq::new(0, Some(frame)), 0);
    assert!(!reply.skip());
    (reply.data(), reply.refused(), next)
}

#[test]
fn reader_returns_frames_oldest_first() {
    let mut state = TapeReader::init();
    for f in [3u8, 1, 31, 0] {
        let (next, refused) = TapeReader::feed(state, f);
        assert_eq!(refused, None);
        state = next;
    }
    assert_eq!(TapeReader::window_len(state), 4);
    for want in [3u8, 1, 31, 0] {
        let (got, refused, next) = reader_load(state);
        assert_eq!((got, refused), (want, None));
        state = next;
    }
    assert_eq!(TapeReader::window_len(state), 0);
}

#[test]
fn empty_unsealed_reader_refuses_empty_then_refills() {
    let state = TapeReader::init();
    let (got, refused, next) = reader_load(state);
    assert_eq!((got, refused), (0, Some(TAPE_READER_EMPTY)));
    // Nothing advanced: a feed still lands at the head.
    let (state, refused) = TapeReader::feed(next, 17);
    assert_eq!(refused, None);
    let (got, refused, _) = reader_load(state);
    assert_eq!((got, refused), (17, None));
}

#[test]
fn sealed_and_drained_reader_ends_forever() {
    let (fed, refused) = TapeReader::feed(TapeReader::init(), 5);
    assert_eq!(refused, None);
    let state = TapeReader::seal(fed);
    assert!(TapeReader::is_sealed(state));
    let (got, refused, next) = reader_load(state);
    assert_eq!((got, refused), (5, None));
    // Drained and sealed: end-of-data, and it sticks without advancing.
    let (got, refused, next2) = reader_load(next);
    assert_eq!((got, refused), (0, Some(TAPE_END_OF_DATA)));
    assert_eq!(next2, next);
    let (got, refused, _) = reader_load(next2);
    assert_eq!((got, refused), (0, Some(TAPE_END_OF_DATA)));
    // Feeding after the seal refuses with the same code.
    let (_, refused) = TapeReader::feed(next, 6);
    assert_eq!(refused, Some(TAPE_END_OF_DATA));
}

#[test]
fn wide_feed_refuses_bad_frame_unchanged() {
    let state = TapeReader::init();
    let (next, refused) = TapeReader::feed(state, TAPE_ROW_MAX.saturating_add(1));
    assert_eq!(refused, Some(TAPE_BAD_FRAME));
    assert_eq!(next, state);
    assert_eq!(TapeReader::window_len(next), 0);
}

#[test]
fn feed_to_full_reader_refuses_full() {
    let mut state = TapeReader::init();
    let mut row: u8 = 0;
    for _ in 0..TAPE_FRAME_BYTES {
        let (next, refused) = TapeReader::feed(state, row);
        assert_eq!(refused, None);
        state = next;
        row = if row == TAPE_ROW_MAX {
            0
        } else {
            row.saturating_add(1)
        };
    }
    let (next, refused) = TapeReader::feed(state, 0);
    assert_eq!(refused, Some(TAPE_READER_FULL));
    assert_eq!(next, state);
}

#[test]
fn guest_store_to_reader_refuses_read_only() {
    let state = TapeReader::init();
    let (reply, next) = TapeReader::access(state, UnitReq::new(0, Some(7)), 0);
    assert_eq!(reply.refused(), Some(TAPE_READ_ONLY));
    assert_eq!(next, state);
}

#[test]
fn punch_lands_writes_for_drain_oldest_first() {
    let mut state = TapePunch::init();
    for f in [31u8, 0, 16] {
        let (echo, refused, next) = punch_store(state, f);
        assert_eq!((echo, refused), (f, None));
        state = next;
    }
    assert_eq!(TapePunch::window_len(state), 3);
    for want in [31u8, 0, 16] {
        let (got, next) = TapePunch::drain(state);
        assert_eq!(got, Some(want));
        state = next;
    }
    let (got, _) = TapePunch::drain(state);
    assert_eq!(got, None);
}

#[test]
fn write_past_capacity_refuses_full_unchanged() {
    let mut state = TapePunch::init();
    let mut row: u8 = 0;
    for _ in 0..TAPE_FRAME_BYTES {
        let (_, refused, next) = punch_store(state, row);
        assert_eq!(refused, None);
        state = next;
        row = if row == TAPE_ROW_MAX {
            0
        } else {
            row.saturating_add(1)
        };
    }
    let (_, refused, next) = punch_store(state, 1);
    assert_eq!(refused, Some(TAPE_PUNCH_FULL));
    assert_eq!(next, state);
}

#[test]
fn wide_punch_write_refuses_bad_frame() {
    let state = TapePunch::init();
    let (_, refused, next) = punch_store(state, TAPE_ROW_MAX.saturating_add(1));
    assert_eq!(refused, Some(TAPE_BAD_FRAME));
    assert_eq!(next, state);
}

#[test]
fn guest_load_from_punch_refuses_write_only() {
    let state = TapePunch::init();
    let (reply, next) = TapePunch::access(state, UnitReq::new(0, None), 0);
    assert_eq!(reply.refused(), Some(TAPE_WRITE_ONLY));
    assert_eq!(next, state);
}

#[test]
fn trait_boilerplate_reports_single_byte_ports() {
    assert_eq!(TapeReader::size(), 1);
    assert_eq!(TapePunch::size(), 1);
    assert_eq!(Width::new(1).map(TapeReader::supports_width), Some(true));
    assert_eq!(Width::new(1).map(TapePunch::supports_width), Some(true));
    assert_eq!(Width::new(2).map(TapeReader::supports_width), Some(false));
    assert_eq!(Width::new(2).map(TapePunch::supports_width), Some(false));
}

#[test]
fn nonzero_offset_refuses_like_ram() {
    let (reply, _) = TapeReader::access(TapeReader::init(), UnitReq::new(1, None), 0);
    assert_eq!(reply.refused(), Some(0xF0));
    let (reply, _) = TapePunch::access(TapePunch::init(), UnitReq::new(1, Some(0)), 0);
    assert_eq!(reply.refused(), Some(0xF0));
}

#[test]
fn traffic_past_the_fold_stays_in_order() {
    // Fill with two 0..31 runs, read the first run, feed a third run:
    // the fold moves but the surviving order never changes.
    let mut state = TapeReader::init();
    let mut row: u8 = 0;
    for _ in 0..TAPE_FRAME_BYTES {
        let (next, refused) = TapeReader::feed(state, row);
        assert_eq!(refused, None);
        state = next;
        row = if row == TAPE_ROW_MAX {
            0
        } else {
            row.saturating_add(1)
        };
    }
    for want in 0..32u8 {
        let (got, refused, next) = reader_load(state);
        assert_eq!((got, refused), (want, None));
        state = next;
    }
    for want in 10..20u8 {
        let (next, refused) = TapeReader::feed(state, want);
        assert_eq!(refused, None);
        state = next;
    }
    for want in 0..32u8 {
        let (got, refused, next) = reader_load(state);
        assert_eq!((got, refused), (want, None));
        state = next;
    }
    for want in 10..20u8 {
        let (got, refused, next) = reader_load(state);
        assert_eq!((got, refused), (want, None));
        state = next;
    }
    assert_eq!(TapeReader::window_len(state), 0);
}

#[test]
fn punch_traffic_past_the_fold_stays_in_order() {
    // Fill, drain half, store a third run (the tail folds), then drain
    // everything (the head folds on the way): every run reads back the
    // rows it stored.
    let mut state = TapePunch::init();
    let mut row: u8 = 0;
    for _ in 0..TAPE_FRAME_BYTES {
        let (_, refused, next) = punch_store(state, row);
        assert_eq!(refused, None);
        state = next;
        row = if row == TAPE_ROW_MAX {
            0
        } else {
            row.saturating_add(1)
        };
    }
    for want in 0..32u8 {
        let (got, next) = TapePunch::drain(state);
        assert_eq!(got, Some(want));
        state = next;
    }
    for want in 0..32u8 {
        let (_, refused, next) = punch_store(state, want);
        assert_eq!(refused, None);
        state = next;
    }
    for want in 0..32u8 {
        let (got, next) = TapePunch::drain(state);
        assert_eq!(got, Some(want));
        state = next;
    }
    for want in 0..32u8 {
        let (got, next) = TapePunch::drain(state);
        assert_eq!(got, Some(want));
        state = next;
    }
    assert_eq!(TapePunch::window_len(state), 0);
}
