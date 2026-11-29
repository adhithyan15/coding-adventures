//! # MIDI 1.0, MPE, Standard MIDI File (SMF), and Exact Tempo-Map Core (DAW03)
//!
//! `midi-core` provides pure, deterministic, zero-unsafe, zero-dependency
//! primitives for parsing, validating, transforming, and encoding Standard MIDI
//! Files (SMF Type 0 / 1 / 2), MIDI 1.0 Channel Voice / SysEx / Meta messages,
//! MPE (MIDI Polyphonic Expression) zones and per-note continuous trajectories
//! (such as Indian *meend* and *gamaka*), and exact `u64`/`u128` tempo-map
//! timing conversions.
//!
//! ## Security & Assurance Guarantees (DAW03 / Zero-CVE)
//!
//! - **Memory Safety**: `#![forbid(unsafe_code)]`, pure safe Rust, zero external crates.
//! - **CWE-400 (Allocation Bombs)**: Upfront caps on total SMF size
//!   ([`MAX_MIDI_BYTES`] = 16 MiB), track count ([`MAX_TRACKS`] = 128), total
//!   events ([`MAX_EVENTS`] = 500,000), SysEx payload ([`MAX_SYSEX_BYTES`] = 64 KiB),
//!   Meta payload ([`MAX_META_BYTES`] = 64 KiB), and tempo entries
//!   ([`MAX_TEMPO_CHANGES`] = 65,536). Chunk sizes are validated against
//!   remaining slice length before allocating.
//! - **CWE-835 / CWE-674 (Infinite Loops / Unbounded Recursion)**: Iterative-only
//!   parsing with strict monotonic cursor advancement, bounded 4-byte VLQ decoding
//!   ([`MAX_VLQ_BYTES`] = 4), and zero recursion or regular expressions.
//! - **CWE-190 / CWE-369 (Overflow / Divide-by-Zero)**: Exact `u64`/`u128`
//!   checked integer arithmetic across VLQ, tick accumulation, and tempo-map
//!   tick <-> microsecond <-> sample conversions.
//! - **CWE-20 / CWE-125 (Input Validation / OOB Read)**: Strict running-status
//!   clearing on SysEx and Meta events, explicit rejection of missing initial
//!   status bytes, malformed `MThd`/`MTrk` chunks, truncated messages, and
//!   non-finite floats.

#![forbid(unsafe_code)]

pub mod capabilities;
pub mod error;
pub mod midi;
pub mod mpe;
pub mod smf;
pub mod tempo;
pub mod vlq;

pub use error::{
    MidiError, DEFAULT_MPE_BEND_RANGE_SEMITONES, DEFAULT_TEMPO_US_PER_QUARTER, MAX_EVENTS,
    MAX_META_BYTES, MAX_MIDI_BYTES, MAX_MPE_BEND_RANGE_SEMITONES, MAX_PPQN, MAX_SAMPLE_RATE_HZ,
    MAX_SYSEX_BYTES, MAX_TEMPO_CHANGES, MAX_TEMPO_US_PER_QUARTER, MAX_TRACKS, MAX_VLQ_BYTES,
    MAX_VLQ_VALUE, MIN_PPQN, MIN_SAMPLE_RATE_HZ, MIN_TEMPO_US_PER_QUARTER, PITCH_BEND_CENTER,
    PITCH_BEND_MAX,
};
pub use midi::{
    validate_channel, validate_data7, validate_pitch_bend_14, ChannelMessage, MetaEvent, MidiEvent,
    MidiEventKind, SysExKind,
};
pub use mpe::{
    encode_meend_glide, mpe_note_frequency_hz, mpe_pitch_bend_cents_x1000,
    mpe_pitch_bend_millicents, mpe_pitch_bend_semitones, semitones_to_pitch_bend_14,
    validate_bend_range, Millicents, MpeConfiguration, MpeMemberState, MpeProcessor, MpeZoneConfig,
    MpeZoneKind,
};
pub use smf::{
    encode_smf, parse_smf, MidiFile, MidiTrack, SmfFormat, SmpteFps, TimeDivision,
};
pub use tempo::{
    bpm_to_us_per_quarter, micros_to_ticks_checked, samples_to_ticks_checked,
    ticks_to_micros_checked, ticks_to_micros_count, ticks_to_sample_count,
    ticks_to_samples_checked, validate_ppqn, validate_sample_rate, validate_tempo_us, MicrosCount,
    SampleCount, TempoChange, TempoMap,
};
pub use vlq::{decode_vlq, decode_vlq_checked, encode_vlq, encode_vlq_into, VlqDecoded};
