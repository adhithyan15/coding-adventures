//! Security bounds and fail-closed error definitions for `midi-core` (DAW03).

use std::error::Error;
use std::fmt;

/// Maximum Standard MIDI File byte size accepted or emitted (16 MiB, CWE-400).
pub const MAX_MIDI_BYTES: usize = 16 * 1024 * 1024;

/// Maximum number of `MTrk` tracks in an SMF container (CWE-400).
pub const MAX_TRACKS: usize = 128;

/// Maximum total MIDI/SysEx/Meta events parsed or encoded across all tracks (CWE-400 / CWE-835).
pub const MAX_EVENTS: usize = 500_000;

/// Maximum payload byte length of a single SysEx event (64 KiB, CWE-400).
pub const MAX_SYSEX_BYTES: usize = 65_536;

/// Maximum payload byte length of a single Meta event (64 KiB, CWE-400).
pub const MAX_META_BYTES: usize = 65_536;

/// Maximum `SetTempo` changes tracked in a [`crate::TempoMap`] (CWE-400).
pub const MAX_TEMPO_CHANGES: usize = 65_536;

/// Maximum byte length of a MIDI Variable-Length Quantity (4 bytes, CWE-835).
pub const MAX_VLQ_BYTES: usize = 4;

/// Maximum 28-bit unsigned value representable as a 4-byte MIDI VLQ (`0x0FFF_FFFF`).
pub const MAX_VLQ_VALUE: u32 = 0x0FFF_FFFF;

/// Minimum positive PPQN (ticks per quarter note) timing resolution (CWE-369).
pub const MIN_PPQN: u16 = 1;

/// Maximum positive PPQN timing resolution (15-bit SMF division field).
pub const MAX_PPQN: u16 = 32_767;

/// Minimum positive tempo in microseconds per quarter note (CWE-369).
pub const MIN_TEMPO_US_PER_QUARTER: u32 = 1;

/// Maximum 24-bit `SetTempo` value in microseconds per quarter note.
pub const MAX_TEMPO_US_PER_QUARTER: u32 = 16_777_215;

/// Default SMF tempo: 500,000 us/quarter note (120 BPM).
pub const DEFAULT_TEMPO_US_PER_QUARTER: u32 = 500_000;

/// Minimum positive audio sample rate in Hertz (CWE-369).
pub const MIN_SAMPLE_RATE_HZ: u32 = 1;

/// Maximum supported audio sample rate in Hertz (384 kHz, CWE-400).
pub const MAX_SAMPLE_RATE_HZ: u32 = 384_000;

/// 14-bit MIDI pitch bend center value (`0x2000 = 8192`).
pub const PITCH_BEND_CENTER: u16 = 8_192;

/// Maximum 14-bit MIDI pitch bend value (`0x3FFF = 16383`).
pub const PITCH_BEND_MAX: u16 = 16_383;

/// Default MPE member channel pitch bend range in semitones (`±48`).
pub const DEFAULT_MPE_BEND_RANGE_SEMITONES: u8 = 48;

/// Maximum supported MPE pitch bend range in semitones (`±96`).
pub const MAX_MPE_BEND_RANGE_SEMITONES: u8 = 96;

/// Fail-closed error type for VLQ, MIDI/MPE, SMF, and tempo-map operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidiError {
    /// Malformed or unsupported `MThd` header chunk (CWE-20).
    InvalidHeader { reason: String },
    /// Malformed or unexpected `MTrk` chunk header or trailing container data (CWE-20).
    InvalidTrackHeader { track_index: usize, reason: String },
    /// Truncated byte stream encountered before completing a structure (CWE-125).
    UnexpectedEof { context: &'static str },
    /// MIDI VLQ exceeded [`MAX_VLQ_BYTES`] (4 bytes) (CWE-835).
    VlqTooLong,
    /// Value exceeded [`MAX_VLQ_VALUE`] (`0x0FFF_FFFF`) during VLQ encoding (CWE-190).
    VlqOverflow { value: u32 },
    /// Data byte (`< 0x80`) encountered with no active running status (CWE-20).
    MissingStatusByte { track_index: usize, offset: usize },
    /// Invalid or disallowed status byte in SMF track stream (CWE-20).
    InvalidStatusByte { status: u8, offset: usize },
    /// Expected a 7-bit data byte (`0x00..=0x7F`), but found a status byte (`>= 0x80`) (CWE-20).
    InvalidDataByte { byte: u8, offset: usize },
    /// Resource or structural cap exceeded (CWE-400).
    LimitExceeded {
        limit: &'static str,
        actual: usize,
        max: usize,
    },
    /// Invalid parameter or out-of-range domain value (CWE-20 / CWE-369).
    InvalidParameter {
        field: &'static str,
        reason: String,
    },
    /// Checked integer arithmetic overflowed (CWE-190).
    ArithmeticOverflow { context: &'static str },
    /// `MTrk` chunk length, event boundary, or `EndOfTrack` invariant violated (CWE-20 / CWE-125).
    TrackLengthMismatch { track_index: usize, reason: String },
}

impl fmt::Display for MidiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader { reason } => write!(f, "invalid SMF header: {reason}"),
            Self::InvalidTrackHeader {
                track_index,
                reason,
            } => write!(f, "invalid SMF track {track_index} header: {reason}"),
            Self::UnexpectedEof { context } => {
                write!(f, "unexpected end of MIDI input while reading {context}")
            }
            Self::VlqTooLong => write!(f, "VLQ exceeded maximum of {MAX_VLQ_BYTES} bytes"),
            Self::VlqOverflow { value } => {
                write!(f, "VLQ value {value} exceeds 28-bit maximum {MAX_VLQ_VALUE}")
            }
            Self::MissingStatusByte {
                track_index,
                offset,
            } => write!(
                f,
                "track {track_index} offset {offset}: data byte without active running status"
            ),
            Self::InvalidStatusByte { status, offset } => {
                write!(f, "offset {offset}: invalid SMF status byte 0x{status:02X}")
            }
            Self::InvalidDataByte { byte, offset } => {
                write!(
                    f,
                    "offset {offset}: expected 7-bit MIDI data byte (< 0x80), got 0x{byte:02X}"
                )
            }
            Self::LimitExceeded { limit, actual, max } => {
                write!(f, "{limit} exceeded: {actual} > {max}")
            }
            Self::InvalidParameter { field, reason } => {
                write!(f, "invalid parameter '{field}': {reason}")
            }
            Self::ArithmeticOverflow { context } => {
                write!(f, "integer overflow during {context}")
            }
            Self::TrackLengthMismatch {
                track_index,
                reason,
            } => write!(f, "track {track_index} length mismatch: {reason}"),
        }
    }
}

impl Error for MidiError {}
