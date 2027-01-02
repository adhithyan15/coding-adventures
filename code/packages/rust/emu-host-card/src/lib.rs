//! # emu-host-card: the host side of the VOS punched card (VOS-008)
//!
//! Column interfaces plus a by-value pump for the 704 card pair: the
//! pump moves host byte-pairs into the reader as validated 12-bit
//! columns and punched bytes out to the host. It never touches a real
//! deck file; real streams adapt where the host binary lives.
//!
//! The reader validates whole `u16` columns at `feed` time (EMU00 4.7.1
//! `card_bad_column`); the punch is byte-dumb by bus necessity, so
//! punch-side reassembly and range validation live with the 704 adapter
//! (a later slice), not here: the drain below is byte-transparent.
//!
//! ## Refusals
//!
//! A bad column (`> 0xFFF`) is dropped and latched in
//! [`CardPumpReport::feed_refused`]; an end-of-deck feed (sealed window)
//! latches `CARD_END_OF_DATA` the same way. An incomplete trailing pair
//! (a low byte with no high byte) is dropped and latched as
//! `CARD_BAD_COLUMN`: the column never formed, so it is refused as a
//! column. All three are normal host-visible conditions, not errors. A
//! full window stops the feed before taking, so untaken bytes ride back
//! out in the returned source.
//!
//! Class **C** (like `emu-core`, EMU00 3.3): no `unsafe`, no loops except
//! `for i in 0..K`, no division or remainder, no panic path, shifts by
//! literal amounts only, no heap types, no floats.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use emu_dev_card::{
    CardPunch, CardPunchState, CardReader, CardReaderState, CARD_BAD_COLUMN, CARD_WINDOW_BYTES,
};
use emu_host_console::{ByteSink, ByteSource};

/// Columns per pump pass: the reader window holds two cards of 80
/// columns, so one pass can always feed a full window. A shift, not a
/// division: two bytes per column, always (Class C SH7).
const PUMP_COLUMNS: usize = CARD_WINDOW_BYTES >> 1;

/// The two card ends as one by-value bundle: the reader the host feeds
/// and the punch the host drains. Fields are private: only [`card_pump`]
/// threads it through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardPair {
    reader: CardReaderState,
    punch: CardPunchState,
}

impl CardPair {
    /// Bundle a reader state with a punch state.
    pub const fn new(reader: CardReaderState, punch: CardPunchState) -> CardPair {
        CardPair { reader, punch }
    }

    /// The reader half.
    pub const fn reader(self) -> CardReaderState {
        self.reader
    }

    /// The punch half.
    pub const fn punch(self) -> CardPunchState {
        self.punch
    }
}

/// What one card pump did. Fields are private with getters (VOS02 rule
/// 2, like every other value here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardPumpReport {
    /// Columns moved from the source into the reader.
    fed: u16,
    /// Bytes moved from the punch into the sink.
    drained: u16,
    /// A feed refusal code, if a feed was refused (`CARD_BAD_COLUMN`
    /// for a wide or incomplete column, `CARD_END_OF_DATA` past the
    /// seal). `None` means every taken pair was admitted.
    feed_refused: Option<u8>,
}

impl CardPumpReport {
    /// The report of one pump.
    pub const fn new(fed: u16, drained: u16, feed_refused: Option<u8>) -> CardPumpReport {
        CardPumpReport {
            fed,
            drained,
            feed_refused,
        }
    }

    /// Columns moved from the source into the reader.
    pub const fn fed(self) -> u16 {
        self.fed
    }

    /// Bytes moved from the punch into the sink.
    pub const fn drained(self) -> u16 {
        self.drained
    }

    /// A feed refusal code, if a feed was refused.
    pub const fn feed_refused(self) -> Option<u8> {
        self.feed_refused
    }
}

/// Pump card columns: feed the reader while it has room for a pair,
/// then drain the punch byte-transparent. Feeding takes from the source
/// only while the window fits two more bytes, so a full window keeps
/// untaken bytes in the returned source. A refused feed (wide column,
/// incomplete trailing pair, sealed deck) latches its code and stops
/// the feed; the taken bytes are dropped and the host locates them
/// from the fed count. Draining an empty punch simply moves nothing.
pub fn card_pump<Src: ByteSource, Snk: ByteSink>(
    mut pair: CardPair,
    mut src: Src,
    mut snk: Snk,
) -> (CardPair, Src, Snk, CardPumpReport) {
    let mut fed: u16 = 0;
    let mut feed_refused: Option<u8> = None;
    // At most one full window per pump; the room check keeps every feed
    // admissible for capacity, leaving only range, shape and seal
    // refusals.
    for _ in 0..PUMP_COLUMNS {
        // Room for a whole pair: stop when one more byte would fill the
        // window. Saturating, never raw arithmetic (Class C).
        if CardReader::window_len(pair.reader).saturating_add(1) >= CARD_WINDOW_BYTES as u16 {
            break;
        }
        let (low, next_src) = src.next_byte();
        src = next_src;
        let low = match low {
            None => break,
            Some(b) => b,
        };
        let (high, next_src) = src.next_byte();
        src = next_src;
        let high = match high {
            None => {
                feed_refused = Some(CARD_BAD_COLUMN);
                break;
            }
            Some(b) => b,
        };
        let col = (low as u16) | ((high as u16) << 8);
        let (next_reader, refused) = CardReader::feed(pair.reader, col);
        pair.reader = next_reader;
        match refused {
            None => {
                fed = fed.saturating_add(1);
            }
            Some(code) => {
                feed_refused = Some(code);
                break;
            }
        }
    }
    let mut drained: u16 = 0;
    for _ in 0..CARD_WINDOW_BYTES {
        let (next, next_punch) = CardPunch::drain(pair.punch);
        pair.punch = next_punch;
        match next {
            None => break,
            Some(byte) => {
                snk = snk.push_byte(byte);
                drained = drained.saturating_add(1);
            }
        }
    }
    (
        pair,
        src,
        snk,
        CardPumpReport::new(fed, drained, feed_refused),
    )
}
