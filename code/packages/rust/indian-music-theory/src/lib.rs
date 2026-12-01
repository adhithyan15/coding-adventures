//! # `indian-music-theory` (`IND01`)
//!
//! Self-contained, zero-dependency, `#![forbid(unsafe_code)]` Rust library for
//! Indian classical music theory and microtonal synthesis control:
//!
//! - [`shruti`]: Exact-rational (`p/q`) 22-Shruti tuning & checked `u64`/`u128` arithmetic
//! - [`scl`]: Bounded, regex-free Scala (`.scl`) tuning parser & exporter
//! - [`raga`]: All 10 Hindustani *Thaats*, algorithmic 72 Carnatic *Melakartas*, and 17+ canonical *Ragas*
//! - [`tala`]: 12 canonical *Talas* (*Vibhag*/*Anga*, *Sam*/*Tali*/*Khali*, *Laya*/*Layakari*) & deterministic *Tihai* solver
//! - [`ornament`]: Continuous *Meend*, *Gamaka*, *Andolan*, and *Kan-Swar* pitch/expression curves
//! - [`mpe`]: Self-contained MIDI 1.0 / MPE byte stream exporter (`±48` semitone pitch bend, CC74, pressure)
//!
//! ## Security & Safety Guarantees (`VER01` / `VER04h` / `VER15`)
//!
//! - `#![forbid(unsafe_code)]`
//! - Zero external runtime crate dependencies (`std` only)
//! - `required_capabilities.json` = `[]` (pure computation)
//! - Zero regexes (`CWE-1333`), strictly iterative algorithms (`CWE-674`),
//!   checked integer arithmetic (`CWE-190`), and strict pre-flight resource caps (`CWE-400`).

#![forbid(unsafe_code)]

pub mod capabilities;
pub mod error;
pub mod mpe;
pub mod ornament;
pub mod raga;
pub mod scl;
pub mod shruti;
pub mod tala;

pub use error::{MusicTheoryError, MAX_ERROR_MESSAGE_BYTES};
pub use mpe::{
    configure_lower_zone, encode_midi_messages, export_ornament_note, mpe_pitch_bend_14bit,
    mpe_pitch_bend_14bit_f64, mpe_pitch_bend_14bit_record, MpeEvent, PitchBend14,
    DEFAULT_MPE_BEND_RANGE_SEMITONES, MAX_MPE_BEND_RANGE_SEMITONES, MAX_MPE_BYTES,
    MAX_MPE_EVENTS, MIDI_PITCH_BEND_CENTER, MIDI_PITCH_BEND_MAX,
};
pub use ornament::{
    generate_andolan_curve, generate_gamaka_curve, generate_kan_swar_curve, generate_meend_curve,
    CurvePoint, MeendKind, MAX_CURVE_POINTS,
};
pub use raga::{
    find_raga_by_name, get_raga, melakarta_info, melakarta_swaras, thaat_info, MelakartaInfo,
    MelakartaSwaras, Raga, RagaId, Swara, SwaraStep, Thaat, ThaatInfo, Tradition,
    CANONICAL_RAGAS, CHAKRA_NAMES, MELAKARTA_COUNT, MELAKARTA_NAMES, THAAT_COUNT, THAAT_TABLE,
};
pub use scl::{
    export_22_shruti_scl, parse_scl, ScalaScale, SclPitch, MAX_SCL_BYTES, MAX_SCL_CENTS,
    MAX_SCL_DEGREES,
};
pub use shruti::{
    gcd_u128, gcd_u64, shruti_frequency_hz, shruti_info, shruti_ratio, validate_sa_hz,
    RationalRatio, ShrutiInfo, DEFAULT_SA_HZ, MAX_SA_HZ, MIN_SA_HZ, SHRUTI_COUNT, SHRUTI_TABLE,
};
pub use tala::{
    find_tihai_candidates, get_tala, tihai_solve, AngaKind, BeatMarker, Laya, Layakari, Tala,
    TalaDivision, TalaId, TihaiPlan, CANONICAL_TALAS, MAX_TALA_BEATS, MAX_TIHAI_BEATS,
    MAX_TIHAI_RESULTS,
};
