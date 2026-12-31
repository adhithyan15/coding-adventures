//! # emu-host-tape: the host side of the VOS paper tape (VOS-006b)
//!
//! Byte interfaces plus a by-value pump for the EDSAC tape pair: the
//! pump moves host frames into the reader and punched frames out to
//! the host. It never touches a real terminal; real streams adapt where
//! the host binary lives (follow-up). Tests script [`ScriptSource`] and
//! read [`CaptureSink`], the same fakes as the console pump.
//!
//! ## Refusals
//!
//! A bad frame (`> 31`) is dropped and latched in
//! [`TapePumpReport::feed_refused`]; the host sees the code and the fed
//! count to locate it. An end-of-tape feed (sealed window) latches
//! [`TAPE_END_OF_DATA`](emu_dev_tape::TAPE_END_OF_DATA) the same way:
//! both are normal host-visible conditions, not errors. A full window
//! stops the feed before taking, so untaken bytes ride back out in the
//! returned source.
//!
//! Class **C** (like `emu-core`, EMU00 3.3): no `unsafe`, no loops except
//! `for i in 0..K`, no division or remainder, no panic path, shifts by
//! literal amounts only, no heap types, no floats.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use emu_dev_tape::{TapePunch, TapePunchState, TapeReader, TapeReaderState, TAPE_FRAME_BYTES};
use emu_host_console::{ByteSink, ByteSource};

/// The two tape ends as one by-value bundle: the reader the host feeds
/// and the punch the host drains. Fields are private: only [`tape_pump`]
/// threads it through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TapePair {
    reader: TapeReaderState,
    punch: TapePunchState,
}

impl TapePair {
    /// Bundle a reader state with a punch state.
    pub const fn new(reader: TapeReaderState, punch: TapePunchState) -> TapePair {
        TapePair { reader, punch }
    }

    /// The reader half.
    pub const fn reader(self) -> TapeReaderState {
        self.reader
    }

    /// The punch half.
    pub const fn punch(self) -> TapePunchState {
        self.punch
    }
}

/// What one tape pump did. Fields are private with getters (VOS02 rule
/// 2, like every other value here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TapePumpReport {
    /// Frames moved from the source into the reader.
    fed: u16,
    /// Frames moved from the punch into the sink.
    drained: u16,
    /// A feed refusal code, if a feed was refused (`TAPE_BAD_FRAME` for
    /// a wide frame, `TAPE_END_OF_DATA` past the seal). `None` means
    /// every taken frame was admitted.
    feed_refused: Option<u8>,
}

impl TapePumpReport {
    /// The report of one pump.
    pub const fn new(fed: u16, drained: u16, feed_refused: Option<u8>) -> TapePumpReport {
        TapePumpReport {
            fed,
            drained,
            feed_refused,
        }
    }

    /// Frames moved from the source into the reader.
    pub const fn fed(self) -> u16 {
        self.fed
    }

    /// Frames moved from the punch into the sink.
    pub const fn drained(self) -> u16 {
        self.drained
    }

    /// A feed refusal code, if a feed was refused.
    pub const fn feed_refused(self) -> Option<u8> {
        self.feed_refused
    }
}

/// Pump tape frames: feed the reader while it has room, then drain the
/// punch. Feeding takes from the source only while the window has room,
/// so a full window keeps untaken bytes in the returned source. A
/// refused feed (wide frame, sealed tape) latches its code and stops
/// the feed; the taken byte is dropped and the host locates it from the
/// fed count. Draining an empty punch simply moves nothing.
pub fn tape_pump<Src: ByteSource, Snk: ByteSink>(
    mut pair: TapePair,
    mut src: Src,
    mut snk: Snk,
) -> (TapePair, Src, Snk, TapePumpReport) {
    let mut fed: u16 = 0;
    let mut feed_refused: Option<u8> = None;
    // At most one full window per pump; the room check keeps every feed
    // admissible for capacity, leaving only range and seal refusals.
    for _ in 0..TAPE_FRAME_BYTES {
        if TapeReader::window_len(pair.reader) >= TAPE_FRAME_BYTES as u16 {
            break;
        }
        let (next, next_src) = src.next_byte();
        src = next_src;
        match next {
            None => break,
            Some(frame) => {
                let (next_reader, refused) = TapeReader::feed(pair.reader, frame);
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
        }
    }
    let mut drained: u16 = 0;
    for _ in 0..TAPE_FRAME_BYTES {
        let (next, next_punch) = TapePunch::drain(pair.punch);
        pair.punch = next_punch;
        match next {
            None => break,
            Some(frame) => {
                snk = snk.push_byte(frame);
                drained = drained.saturating_add(1);
            }
        }
    }
    (
        pair,
        src,
        snk,
        TapePumpReport::new(fed, drained, feed_refused),
    )
}
