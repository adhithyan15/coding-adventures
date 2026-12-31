//! VOS-008 slice 1: the card reader moves columns and faults.
//!
//! Every claim is executed: the reader returns fed columns oldest first
//! as low-first byte pairs; an empty unsealed window refuses EMPTY and
//! still accepts a refill; seal-then-drain refuses END_OF_DATA forever
//! without advancing; a feed after the seal refuses END; a wide feed
//! refuses BAD_COLUMN with the state unchanged; a feed that does not
//! fit refuses READER_FULL; a guest store refuses READ_ONLY; the device
//! refuses a nonzero offset with 0xF0; and traffic past the window fold
//! stays in order.

use emu_core::{Device, UnitReq, Width};
use emu_dev_card::{
    CardReader, CardReaderState, CARD_BAD_COLUMN, CARD_COLS_PER_CARD, CARD_COL_MAX,
    CARD_END_OF_DATA, CARD_READER_EMPTY, CARD_READER_FULL, CARD_READ_ONLY, CARD_WINDOW_BYTES,
};

fn reader_load(state: CardReaderState) -> (u8, Option<u8>, CardReaderState) {
    let (reply, next) = CardReader::access(state, UnitReq::new(0, None), 0);
    assert!(!reply.skip());
    (reply.data(), reply.refused(), next)
}

fn reader_column(state: CardReaderState) -> (u16, Option<u8>, CardReaderState) {
    let (low, refused, next) = reader_load(state);
    if refused.is_some() {
        return (0, refused, next);
    }
    let (high, refused, next) = reader_load(next);
    ((low as u16) | ((high as u16) << 8), refused, next)
}

#[test]
fn reader_returns_columns_oldest_first_low_first() {
    let mut state = CardReader::init();
    for c in [0xABC, 0x001, 0xFFF, 0x000] {
        let (next, refused) = CardReader::feed(state, c);
        assert_eq!(refused, None);
        state = next;
    }
    assert_eq!(CardReader::columns_waiting(state), 4);
    assert_eq!(CardReader::window_len(state), 8);
    for want in [0xABCu16, 0x001, 0xFFF, 0x000] {
        let (got, refused, next) = reader_column(state);
        assert_eq!((got, refused), (want, None));
        state = next;
    }
    assert_eq!(CardReader::columns_waiting(state), 0);
}

#[test]
fn empty_unsealed_reader_refuses_empty_then_refills() {
    let state = CardReader::init();
    let (got, refused, next) = reader_load(state);
    assert_eq!((got, refused), (0, Some(CARD_READER_EMPTY)));
    // Nothing advanced: a feed still lands at the head.
    let (state, refused) = CardReader::feed(next, 0x123);
    assert_eq!(refused, None);
    let (got, refused, _) = reader_column(state);
    assert_eq!((got, refused), (0x123, None));
}

#[test]
fn sealed_and_drained_reader_ends_forever() {
    let mut state = CardReader::init();
    let (next, refused) = CardReader::feed(state, 0x7FF);
    assert_eq!(refused, None);
    state = CardReader::seal(next);
    assert!(CardReader::is_sealed(state));
    let (got, refused, next) = reader_column(state);
    assert_eq!((got, refused), (0x7FF, None));
    for _ in 0..3 {
        let (got, refused, next2) = reader_load(next);
        assert_eq!((got, refused), (0, Some(CARD_END_OF_DATA)));
        assert_eq!(CardReader::window_len(next2), 0);
    }
    // A feed after the seal refuses END with the state unchanged.
    let (same, refused) = CardReader::feed(next, 0x100);
    assert_eq!(refused, Some(CARD_END_OF_DATA));
    assert_eq!(same, next);
}

#[test]
fn wide_feed_refuses_bad_column_unchanged() {
    let state = CardReader::init();
    let (same, refused) = CardReader::feed(state, CARD_COL_MAX.saturating_add(1));
    assert_eq!(refused, Some(CARD_BAD_COLUMN));
    assert_eq!(same, state);
    assert_eq!(CardReader::columns_waiting(state), 0);
}

#[test]
fn feed_past_capacity_refuses_full() {
    // One full card plus one column: the last feed still fits.
    let mut state = CardReader::init();
    for _ in 0..CARD_COLS_PER_CARD {
        let (next, refused) = CardReader::feed(state, 0x555);
        assert_eq!(refused, None);
        state = next;
    }
    assert_eq!(
        CardReader::columns_waiting(state),
        CARD_COLS_PER_CARD as u16
    );
    // Fill to the window, then one more column refuses FULL.
    for _ in 0..CARD_COLS_PER_CARD {
        let (next, refused) = CardReader::feed(state, 0x555);
        assert_eq!(refused, None);
        state = next;
    }
    let (same, refused) = CardReader::feed(state, 0x555);
    assert_eq!(refused, Some(CARD_READER_FULL));
    assert_eq!(same, state);
}

#[test]
fn guest_store_to_reader_refuses_read_only() {
    let (reply, _) = CardReader::access(CardReader::init(), UnitReq::new(0, Some(0xAB)), 0);
    assert_eq!(reply.refused(), Some(CARD_READ_ONLY));
}

#[test]
fn trait_boilerplate_reports_single_byte_port() {
    assert_eq!(CardReader::size(), 1);
    assert_eq!(Width::new(1).map(CardReader::supports_width), Some(true));
    assert_eq!(Width::new(2).map(CardReader::supports_width), Some(false));
}

#[test]
fn nonzero_offset_refuses_like_ram() {
    let (reply, _) = CardReader::access(CardReader::init(), UnitReq::new(1, None), 0);
    assert_eq!(reply.refused(), Some(0xF0));
}

#[test]
fn traffic_past_the_fold_stays_in_order() {
    // Fill the window with two cards of a 0..4095 run, read one card,
    // feed a third card: the fold moves but the surviving order never
    // changes (columns reassembled from low-first pairs).
    let mut state = CardReader::init();
    let mut col: u16 = 0;
    for _ in 0..(CARD_COLS_PER_CARD * 2) {
        let (next, refused) = CardReader::feed(state, col);
        assert_eq!(refused, None);
        state = next;
        col = col.saturating_add(1);
    }
    for want in 0..CARD_COLS_PER_CARD as u16 {
        let (got, refused, next) = reader_column(state);
        assert_eq!((got, refused), (want, None));
        state = next;
    }
    for want in 500..580u16 {
        let (next, refused) = CardReader::feed(state, want);
        assert_eq!(refused, None);
        state = next;
    }
    for want in 80..160u16 {
        let (got, refused, next) = reader_column(state);
        assert_eq!((got, refused), (want, None));
        state = next;
    }
    for want in 500..580u16 {
        let (got, refused, next) = reader_column(state);
        assert_eq!((got, refused), (want, None));
        state = next;
    }
    assert_eq!(CardReader::columns_waiting(state), 0);
    // The window holds exactly two full cards of low-first pairs.
    assert_eq!(CARD_WINDOW_BYTES, 2 * CARD_COLS_PER_CARD * 2);
}
