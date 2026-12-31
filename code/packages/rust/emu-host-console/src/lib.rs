//! # emu-host-console: the host side of the VOS console (VOS-006a)
//!
//! Byte interfaces plus a by-value pump plus fixed-capacity fakes. The
//! pump moves host input into the device and device output to the host;
//! it never touches a real terminal itself. Real stdin/stdout adapters
//! implement [`ByteSource`]/[`ByteSink`] where the host binary lives
//! (follow-up); tests script [`ScriptSource`] and read [`CaptureSink`].
//! Warrant claims over this boundary are a follow-up.
//!
//! Class C (like `emu-core`, EMU00 3.3): no `unsafe`, no loops except
//! `for i in 0..K`, no division or remainder, no panic path, shifts by
//! literal amounts only, no heap types, no floats.

#![no_std]
#![forbid(unsafe_code)]
#![deny(clippy::arithmetic_side_effects)]

use emu_dev_console::{ConsoleDevice, ConsoleState, CONSOLE_IN_BYTES, CONSOLE_OUT_BYTES};

/// Host input, one byte at a time. By value like everything else here:
/// the pump threads the source through and returns it. `None` means the
/// source is dry (real adapters: EOF, or no keystroke yet).
pub trait ByteSource: Copy {
    /// The next byte and the advanced source.
    fn next_byte(self) -> (Option<u8>, Self);
}

/// Host output, one byte at a time. Infallible by contract: a console
/// sink that cannot take a byte (a broken pipe) is the host binary's
/// failure to report, not a byte this crate can route anywhere.
pub trait ByteSink: Copy {
    /// The sink holding one more byte.
    fn push_byte(self, b: u8) -> Self;
}

/// What one pump did. Fields are private with getters (VOS02 rule 2,
/// like every other value here). Every count is exact; `input_refused`
/// latches the defensive arm below (unreachable while the room check
/// holds: it guards against a future `feed` change, not a reachable
/// state).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PumpReport {
    /// Bytes moved from the source into the device.
    fed: u16,
    /// Bytes moved from the device into the sink.
    drained: u16,
    /// A feed was refused after room was checked (defensive; see above).
    input_refused: bool,
}

impl PumpReport {
    /// The report of one pump.
    pub const fn new(fed: u16, drained: u16, input_refused: bool) -> PumpReport {
        PumpReport {
            fed,
            drained,
            input_refused,
        }
    }

    /// Bytes moved from the source into the device.
    pub const fn fed(self) -> u16 {
        self.fed
    }

    /// Bytes moved from the device into the sink.
    pub const fn drained(self) -> u16 {
        self.drained
    }

    /// Whether a feed was refused after room was checked.
    pub const fn input_refused(self) -> bool {
        self.input_refused
    }
}

/// Move host input into the device, then device output to the host.
/// Feeding stops at the first dry source, the first full device (the
/// untaken bytes stay in the source: nothing is lost), or the first
/// refused feed; draining always runs — even past a refusal — so no
/// pump ever strands device output while reporting no movement.
pub fn pump<Src: ByteSource, Snk: ByteSink>(
    mut state: ConsoleState,
    mut src: Src,
    mut snk: Snk,
) -> (ConsoleState, Src, Snk, PumpReport) {
    let mut fed: u16 = 0;
    let mut refused = false;
    // At most one full input FIFO per pump; the room check keeps every
    // feed admissible, so the refusal arm below is defensive.
    for _ in 0..CONSOLE_IN_BYTES {
        if ConsoleDevice::input_len(state) >= CONSOLE_IN_BYTES as u16 {
            break;
        }
        let (next, next_src) = src.next_byte();
        src = next_src;
        let Some(b) = next else {
            break;
        };
        let (next_state, admitted) = ConsoleDevice::feed(state, b);
        state = next_state;
        if admitted {
            fed = fed.saturating_add(1);
        } else {
            refused = true;
            break;
        }
    }
    let (cleared, next_snk, drained) = drain_into(state, snk);
    (
        cleared,
        src,
        next_snk,
        PumpReport::new(fed, drained, refused),
    )
}

/// Drain the device output window into the sink: the shared tail of
/// every pump exit, including the defensive refusal arm, so output is
/// never stranded behind a refused feed.
fn drain_into<Snk: ByteSink>(state: ConsoleState, mut snk: Snk) -> (ConsoleState, Snk, u16) {
    let (bytes, len, cleared) = ConsoleDevice::drain(state);
    // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
    #[allow(clippy::needless_range_loop)]
    for i in 0..CONSOLE_OUT_BYTES {
        if (i as u16) < len {
            snk = snk.push_byte(bytes[i]);
        }
    }
    (cleared, snk, len)
}

/// Scripted input for tests: a fixed byte string with a read position.
/// `push` scripts one more byte and reports whether it fit; reading
/// past the end yields dry (`None`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptSource {
    bytes: [u8; SCRIPT_BYTES],
    len: u16,
    pos: u16,
}

/// Script capacity in bytes.
pub const SCRIPT_BYTES: usize = 256;

impl Default for ScriptSource {
    /// The empty script.
    fn default() -> ScriptSource {
        ScriptSource::new()
    }
}

impl ScriptSource {
    /// The empty script.
    pub const fn new() -> ScriptSource {
        ScriptSource {
            bytes: [0; SCRIPT_BYTES],
            len: 0,
            pos: 0,
        }
    }

    /// Script one more byte. Reports whether it fit; beyond capacity
    /// the script keeps what it has (tests control their sizes, so a
    /// `false` is a test bug, loudly reported).
    pub fn push(self, b: u8) -> (ScriptSource, bool) {
        if self.len as usize >= SCRIPT_BYTES {
            return (self, false);
        }
        let mut bytes = self.bytes;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..SCRIPT_BYTES {
            if i as u16 == self.len {
                bytes[i] = b;
            }
        }
        (
            ScriptSource {
                bytes,
                len: self.len.saturating_add(1),
                pos: self.pos,
            },
            true,
        )
    }

    /// Script a whole fixed buffer prefix. The count of dropped bytes
    /// rides along: the declared length past capacity, plus any push
    /// the already-scripted prefix leaves no room for. By value, like
    /// every other state here; the caller owns the packing.
    pub fn script(self, text: [u8; SCRIPT_BYTES], len: u16) -> (ScriptSource, u16) {
        // Take at most the capacity; the rest never enters the scan.
        let take = if len >= SCRIPT_BYTES as u16 {
            SCRIPT_BYTES as u16
        } else {
            len
        };
        let mut dropped = len.saturating_sub(take);
        let mut src = self;
        #[allow(clippy::needless_range_loop)]
        for i in 0..SCRIPT_BYTES {
            if (i as u16) < take {
                let (next, admitted) = src.push(text[i]);
                src = next;
                if !admitted {
                    dropped = dropped.saturating_add(1);
                }
            }
        }
        (src, dropped)
    }
}

impl ByteSource for ScriptSource {
    fn next_byte(self) -> (Option<u8>, Self) {
        if self.pos >= self.len {
            return (None, self);
        }
        let mut byte: u8 = 0;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..SCRIPT_BYTES {
            if i as u16 == self.pos {
                byte = self.bytes[i];
            }
        }
        // Taken only when `pos < len <= capacity`, so the increment is exact.
        (
            Some(byte),
            ScriptSource {
                pos: self.pos.saturating_add(1),
                ..self
            },
        )
    }
}

/// Captured output for tests: every pushed byte in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureSink {
    bytes: [u8; SCRIPT_BYTES],
    len: u16,
}

impl Default for CaptureSink {
    /// The empty capture.
    fn default() -> CaptureSink {
        CaptureSink::new()
    }
}

impl CaptureSink {
    /// The empty capture.
    pub const fn new() -> CaptureSink {
        CaptureSink {
            bytes: [0; SCRIPT_BYTES],
            len: 0,
        }
    }

    /// The captured bytes and their count.
    pub const fn captured(self) -> ([u8; SCRIPT_BYTES], u16) {
        (self.bytes, self.len)
    }
}

impl ByteSink for CaptureSink {
    fn push_byte(self, b: u8) -> Self {
        if self.len as usize >= SCRIPT_BYTES {
            return self;
        }
        let mut bytes = self.bytes;
        // SH6/SH8 require this shape; clippy's iterator suggestion is banned.
        #[allow(clippy::needless_range_loop)]
        for i in 0..SCRIPT_BYTES {
            if i as u16 == self.len {
                bytes[i] = b;
            }
        }
        CaptureSink {
            bytes,
            len: self.len.saturating_add(1),
        }
    }
}
