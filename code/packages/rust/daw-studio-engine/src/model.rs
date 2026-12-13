//! Studio project domain model and strict validation invariants (`DAW07`).
//!
//! ## Data Hierarchy
//!
//! ```text
//! StudioProject (id, name, sample_rate_hz, tempo_bpm, ppqn, time_sig)
//!  └─ tracks: Vec<TrackSpec> (<= MAX_TRACKS = 64)
//!       ├─ instrument: InstrumentKind (18 Western + Indian instruments)
//!       ├─ mix: midi_channel, gain_db, pan, mute, solo
//!       ├─ fx: TrackFxConfig (3-band EQ, compressor, tape delay, FDN reverb)
//!       └─ clips: Vec<StudioClip> (total across project <= MAX_CLIPS = 4096)
//!            ├─ notes: Vec<StudioNote> (<= MAX_NOTES_PER_CLIP = 4096)
//!            └─ bols: Option<String> (<= MAX_BOLS_LEN = 1024, Indian percussion)
//! ```

use std::collections::HashSet;

use crate::error::{
    validate_clip_count_u64, validate_finite_range, validate_midi_note_u8,
    validate_track_count_u64, StudioError, MAX_BOLS_LEN, MAX_ID_LEN, MAX_NOTES_PER_CLIP, MAX_PPQN,
    MAX_SAMPLE_RATE_HZ, MAX_TEMPO_BPM, MIN_PPQN, MIN_SAMPLE_RATE_HZ, MIN_TEMPO_BPM,
};

/// Returns `true` if `key` is a JavaScript/JSON prototype-pollution identifier.
#[inline]
pub fn is_prototype_key(key: &str) -> bool {
    matches!(key, "__proto__" | "constructor" | "prototype")
}

/// Validate a studio identifier (`id`) against length, path traversal, control bytes,
/// and prototype-pollution keys (**CWE-20 / CWE-22 / CWE-1321**).
pub fn validate_identifier(field: &str, id: &str) -> Result<(), StudioError> {
    if id.is_empty() {
        return Err(StudioError::InvalidParameter(format!(
            "{field} must not be empty"
        )));
    }
    if id.len() > MAX_ID_LEN {
        return Err(StudioError::LimitExceeded(format!(
            "{field} length {} exceeds MAX_ID_LEN ({MAX_ID_LEN})",
            id.len()
        )));
    }
    if is_prototype_key(id) {
        return Err(StudioError::JsonPrototypeKey(format!(
            "{field} uses forbidden prototype key '{id}'"
        )));
    }
    if id.contains("..") || id.contains('/') || id.contains('\\') {
        return Err(StudioError::InvalidParameter(format!(
            "{field} contains forbidden path-traversal sequence"
        )));
    }
    if id.chars().any(char::is_control) {
        return Err(StudioError::InvalidParameter(format!(
            "{field} contains forbidden control character"
        )));
    }
    Ok(())
}

/// Validate a human-readable display label (`name`) against emptiness, length,
/// control characters, and prototype-pollution keys.
pub fn validate_display_name(field: &str, name: &str) -> Result<(), StudioError> {
    if name.is_empty() {
        return Err(StudioError::InvalidParameter(format!(
            "{field} must not be empty"
        )));
    }
    if name.len() > MAX_ID_LEN {
        return Err(StudioError::LimitExceeded(format!(
            "{field} length {} exceeds MAX_ID_LEN ({MAX_ID_LEN})",
            name.len()
        )));
    }
    if is_prototype_key(name) {
        return Err(StudioError::JsonPrototypeKey(format!(
            "{field} uses forbidden prototype key '{name}'"
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(StudioError::InvalidParameter(format!(
            "{field} contains forbidden control character"
        )));
    }
    Ok(())
}

/// All 18 studio instruments spanning Western synths and Indian classical models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InstrumentKind {
    /// Polyphonic subtractive synth (`synth-subtractive`).
    Subtractive,
    /// 6-op DX7 FM + mip-mapped wavetable synth (`synth-fm-wavetable`).
    FmWavetable,
    /// Hybrid Karplus-Strong, modal resonator, and granular cloud (`synth-physical-granular`).
    PhysicalGranular,
    /// Continuous curved-jawari Tanpura drone (`indian-plucked-drone`).
    Tanpura,
    /// Sitar with continuous meend, chikari, and taraf sympathetic strings (`indian-plucked-drone`).
    Sitar,
    /// Fretless Sarod with java transient and chamra resonance (`indian-plucked-drone`).
    Sarod,
    /// Rudra/Saraswati Veena with gamaka modulation (`indian-plucked-drone`).
    Veena,
    /// Multi-course hammered Santoor (`indian-plucked-drone`).
    Santoor,
    /// Bamboo side-blown Bansuri flute (`indian-wind-bowed-reed`).
    Bansuri,
    /// Quadruple-reed conical Shehnai oboe (`indian-wind-bowed-reed`).
    Shehnai,
    /// Hand-pumped bellows Harmonium (`indian-wind-bowed-reed`).
    Harmonium,
    /// Bowed fretless Sarangi with 11-36 sympathetic strings (`indian-wind-bowed-reed`).
    Sarangi,
    /// Paired Dayan + Bayan Tabla (`indian-percussion`).
    Tabla,
    /// South Indian double-headed Mridangam (`indian-percussion`).
    Mridangam,
    /// North Indian barrel Pakhawaj (`indian-percussion`).
    Pakhawaj,
    /// Ceramic clay pot Ghatam (`indian-percussion`).
    Ghatam,
    /// Frame drum with ghungroo jingles Kanjira (`indian-percussion`).
    Kanjira,
    /// Folk barrel drum Dholak (`indian-percussion`).
    Dholak,
}

impl InstrumentKind {
    /// Canonical list of all 18 supported [`InstrumentKind`] variants.
    pub const ALL: [Self; 18] = [
        Self::Subtractive,
        Self::FmWavetable,
        Self::PhysicalGranular,
        Self::Tanpura,
        Self::Sitar,
        Self::Sarod,
        Self::Veena,
        Self::Santoor,
        Self::Bansuri,
        Self::Shehnai,
        Self::Harmonium,
        Self::Sarangi,
        Self::Tabla,
        Self::Mridangam,
        Self::Pakhawaj,
        Self::Ghatam,
        Self::Kanjira,
        Self::Dholak,
    ];

    /// Canonical string representation used in JSON serialization.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Subtractive => "Subtractive",
            Self::FmWavetable => "FmWavetable",
            Self::PhysicalGranular => "PhysicalGranular",
            Self::Tanpura => "Tanpura",
            Self::Sitar => "Sitar",
            Self::Sarod => "Sarod",
            Self::Veena => "Veena",
            Self::Santoor => "Santoor",
            Self::Bansuri => "Bansuri",
            Self::Shehnai => "Shehnai",
            Self::Harmonium => "Harmonium",
            Self::Sarangi => "Sarangi",
            Self::Tabla => "Tabla",
            Self::Mridangam => "Mridangam",
            Self::Pakhawaj => "Pakhawaj",
            Self::Ghatam => "Ghatam",
            Self::Kanjira => "Kanjira",
            Self::Dholak => "Dholak",
        }
    }

    /// Parse an instrument kind name from JSON or configuration text.
    pub fn from_str_name(name: &str) -> Result<Self, StudioError> {
        match name {
            "Subtractive" | "subtractive" => Ok(Self::Subtractive),
            "FmWavetable" | "fm_wavetable" | "fmwavetable" => Ok(Self::FmWavetable),
            "PhysicalGranular" | "physical_granular" | "physicalgranular" => {
                Ok(Self::PhysicalGranular)
            }
            "Tanpura" | "tanpura" => Ok(Self::Tanpura),
            "Sitar" | "sitar" => Ok(Self::Sitar),
            "Sarod" | "sarod" => Ok(Self::Sarod),
            "Veena" | "veena" => Ok(Self::Veena),
            "Santoor" | "santoor" => Ok(Self::Santoor),
            "Bansuri" | "bansuri" => Ok(Self::Bansuri),
            "Shehnai" | "shehnai" => Ok(Self::Shehnai),
            "Harmonium" | "harmonium" => Ok(Self::Harmonium),
            "Sarangi" | "sarangi" => Ok(Self::Sarangi),
            "Tabla" | "tabla" => Ok(Self::Tabla),
            "Mridangam" | "mridangam" => Ok(Self::Mridangam),
            "Pakhawaj" | "pakhawaj" => Ok(Self::Pakhawaj),
            "Ghatam" | "ghatam" => Ok(Self::Ghatam),
            "Kanjira" | "kanjira" => Ok(Self::Kanjira),
            "Dholak" | "dholak" => Ok(Self::Dholak),
            _ => Err(StudioError::InvalidParameter(format!(
                "unknown instrument kind '{name}'"
            ))),
        }
    }

    /// Returns `true` if this instrument belongs to the `indian-percussion` family.
    #[must_use]
    pub const fn is_percussion(self) -> bool {
        matches!(
            self,
            Self::Tabla
                | Self::Mridangam
                | Self::Pakhawaj
                | Self::Ghatam
                | Self::Kanjira
                | Self::Dholak
        )
    }

    /// Returns `true` if this instrument belongs to any Indian classical family.
    #[must_use]
    pub const fn is_indian_classical(self) -> bool {
        !matches!(
            self,
            Self::Subtractive | Self::FmWavetable | Self::PhysicalGranular
        )
    }
}

/// Per-track insert FX chain parameters (3-band EQ, VCA compressor, tape delay, FDN reverb).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackFxConfig {
    /// Low-shelf EQ gain at 120 Hz in dB (`[-24.0, 24.0]`).
    pub eq_low_gain_db: f64,
    /// Mid-band peaking EQ gain at 1000 Hz in dB (`[-24.0, 24.0]`).
    pub eq_mid_gain_db: f64,
    /// High-shelf EQ gain in dB (`[-24.0, 24.0]`).
    pub eq_high_gain_db: f64,
    /// Compressor threshold in dBFS (`[-60.0, 0.0]`).
    pub comp_threshold_db: f64,
    /// Compressor ratio (`[1.0, 20.0]`, `1.0` = unity bypass).
    pub comp_ratio: f64,
    /// Tape delay wet/dry mix (`[0.0, 1.0]`).
    pub delay_mix: f64,
    /// Tape delay time in seconds (`[0.001, 2.0]`).
    pub delay_seconds: f64,
    /// Tape delay feedback (`[0.0, 0.95]`).
    pub delay_feedback: f64,
    /// FDN reverb wet/dry mix (`[0.0, 1.0]`).
    pub reverb_mix: f64,
    /// FDN reverb RT60 decay time in seconds (`[0.1, 10.0]`).
    pub reverb_rt60: f64,
}

impl Default for TrackFxConfig {
    fn default() -> Self {
        Self {
            eq_low_gain_db: 0.0,
            eq_mid_gain_db: 0.0,
            eq_high_gain_db: 0.0,
            comp_threshold_db: -12.0,
            comp_ratio: 1.0,
            delay_mix: 0.0,
            delay_seconds: 0.25,
            delay_feedback: 0.3,
            reverb_mix: 0.0,
            reverb_rt60: 1.4,
        }
    }
}

impl TrackFxConfig {
    /// Validate and FTZ-canonicalize all FX parameters.
    pub fn validate(&self) -> Result<Self, StudioError> {
        Ok(Self {
            eq_low_gain_db: validate_finite_range(
                "fx.eq_low_gain_db",
                self.eq_low_gain_db,
                -24.0,
                24.0,
            )?,
            eq_mid_gain_db: validate_finite_range(
                "fx.eq_mid_gain_db",
                self.eq_mid_gain_db,
                -24.0,
                24.0,
            )?,
            eq_high_gain_db: validate_finite_range(
                "fx.eq_high_gain_db",
                self.eq_high_gain_db,
                -24.0,
                24.0,
            )?,
            comp_threshold_db: validate_finite_range(
                "fx.comp_threshold_db",
                self.comp_threshold_db,
                -60.0,
                0.0,
            )?,
            comp_ratio: validate_finite_range("fx.comp_ratio", self.comp_ratio, 1.0, 20.0)?,
            delay_mix: validate_finite_range("fx.delay_mix", self.delay_mix, 0.0, 1.0)?,
            delay_seconds: validate_finite_range(
                "fx.delay_seconds",
                self.delay_seconds,
                0.001,
                2.0,
            )?,
            delay_feedback: validate_finite_range(
                "fx.delay_feedback",
                self.delay_feedback,
                0.0,
                0.95,
            )?,
            reverb_mix: validate_finite_range("fx.reverb_mix", self.reverb_mix, 0.0, 1.0)?,
            reverb_rt60: validate_finite_range("fx.reverb_rt60", self.reverb_rt60, 0.1, 10.0)?,
        })
    }
}

/// A single note event relative to its enclosing [`StudioClip`] start tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StudioNote {
    /// Note-on offset in ticks relative to the clip's `start_tick`.
    pub start_tick: u64,
    /// Duration in ticks (`>= 1`).
    pub duration_ticks: u64,
    /// MIDI note number (`0..=127`).
    pub note: u8,
    /// MIDI velocity (`1..=127`).
    pub velocity: u8,
    /// Microtonal / MPE pitch bend offset in cents (`[-4800.0, 4800.0]`).
    pub pitch_bend_cents: f64,
}

impl StudioNote {
    /// Validate note bounds and FTZ-canonicalize `pitch_bend_cents`.
    pub fn validate(&self) -> Result<Self, StudioError> {
        if self.duration_ticks == 0 {
            return Err(StudioError::InvalidParameter(
                "note.duration_ticks must be >= 1".to_string(),
            ));
        }
        let _ = validate_midi_note_u8(self.note)?;
        if self.velocity == 0 || self.velocity > 127 {
            return Err(StudioError::InvalidParameter(format!(
                "note.velocity {} must be in 1..=127",
                self.velocity
            )));
        }
        let pitch_bend_cents = validate_finite_range(
            "note.pitch_bend_cents",
            self.pitch_bend_cents,
            -4_800.0,
            4_800.0,
        )?;
        Ok(Self {
            start_tick: self.start_tick,
            duration_ticks: self.duration_ticks,
            note: self.note,
            velocity: self.velocity,
            pitch_bend_cents,
        })
    }
}

/// A timeline clip containing MIDI/MPE notes and/or Indian percussion *bol* notation.
#[derive(Debug, Clone, PartialEq)]
pub struct StudioClip {
    /// Validated clip identifier.
    pub id: String,
    /// Clip placement on the project timeline in ticks.
    pub start_tick: u64,
    /// Clip duration in ticks (`>= 1`).
    pub duration_ticks: u64,
    /// Note events (`<= MAX_NOTES_PER_CLIP = 4096`).
    pub notes: Vec<StudioNote>,
    /// Optional *bol* notation string (`<= MAX_BOLS_LEN = 1024`) for percussion tracks.
    pub bols: Option<String>,
}

impl StudioClip {
    /// Validate clip identifier, duration, note array bounds, and optional *bol* syntax.
    pub fn validate(&self) -> Result<Self, StudioError> {
        validate_identifier("clip.id", &self.id)?;
        if self.duration_ticks == 0 {
            return Err(StudioError::InvalidParameter(
                "clip.duration_ticks must be >= 1".to_string(),
            ));
        }
        if self.notes.len() > MAX_NOTES_PER_CLIP {
            return Err(StudioError::LimitExceeded(format!(
                "clip '{}' notes count {} exceeds MAX_NOTES_PER_CLIP ({MAX_NOTES_PER_CLIP})",
                self.id,
                self.notes.len()
            )));
        }
        let mut notes = Vec::with_capacity(self.notes.len());
        for note in &self.notes {
            notes.push(note.validate()?);
        }
        let bols = match &self.bols {
            Some(raw) => {
                if raw.len() > MAX_BOLS_LEN {
                    return Err(StudioError::LimitExceeded(format!(
                        "clip '{}' bols length {} exceeds MAX_BOLS_LEN ({MAX_BOLS_LEN})",
                        self.id,
                        raw.len()
                    )));
                }
                if raw.chars().any(char::is_control) {
                    return Err(StudioError::InvalidParameter(
                        "clip.bols contains forbidden control character".to_string(),
                    ));
                }
                if !raw.trim().is_empty() {
                    indian_percussion::parse_bols(raw)
                        .map_err(|e| StudioError::InvalidParameter(format!("invalid bols: {e}")))?;
                }
                Some(raw.clone())
            }
            None => None,
        };
        Ok(Self {
            id: self.id.clone(),
            start_tick: self.start_tick,
            duration_ticks: self.duration_ticks,
            notes,
            bols,
        })
    }
}

/// Complete specification of a single instrument track and its mixer/FX strip.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackSpec {
    /// Validated track identifier.
    pub id: String,
    /// Human-readable display name (`1..=128` bytes, no control chars).
    pub name: String,
    /// Selected instrument engine (`18` choices).
    pub instrument: InstrumentKind,
    /// MIDI channel (`0..=15`).
    pub midi_channel: u8,
    /// Channel strip gain in dB (`[-60.0, 12.0]`).
    pub gain_db: f64,
    /// Constant-power stereo pan (`[-1.0, 1.0]`).
    pub pan: f64,
    /// Whether the track is muted.
    pub mute: bool,
    /// Whether the track is soloed.
    pub solo: bool,
    /// Per-track EQ, compressor, delay, and reverb settings.
    pub fx: TrackFxConfig,
    /// Clips placed on this track.
    pub clips: Vec<StudioClip>,
}

impl TrackSpec {
    /// Validate all track fields, FX parameters, and nested clips.
    pub fn validate(&self) -> Result<Self, StudioError> {
        validate_identifier("track.id", &self.id)?;
        validate_display_name("track.name", &self.name)?;
        if self.midi_channel > 15 {
            return Err(StudioError::InvalidParameter(format!(
                "track '{}' midi_channel {} out of 0..=15",
                self.id, self.midi_channel
            )));
        }
        let gain_db = validate_finite_range("track.gain_db", self.gain_db, -60.0, 12.0)?;
        let pan = validate_finite_range("track.pan", self.pan, -1.0, 1.0)?;
        let fx = self.fx.validate()?;

        let mut clip_ids = HashSet::with_capacity(self.clips.len());
        let mut clips = Vec::with_capacity(self.clips.len());
        for clip in &self.clips {
            let valid_clip = clip.validate()?;
            if !clip_ids.insert(valid_clip.id.clone()) {
                return Err(StudioError::InvalidParameter(format!(
                    "duplicate clip id '{}' on track '{}'",
                    valid_clip.id, self.id
                )));
            }
            clips.push(valid_clip);
        }

        Ok(Self {
            id: self.id.clone(),
            name: self.name.clone(),
            instrument: self.instrument,
            midi_channel: self.midi_channel,
            gain_db,
            pan,
            mute: self.mute,
            solo: self.solo,
            fx,
            clips,
        })
    }
}

/// Top-level serializable multi-track studio project document.
#[derive(Debug, Clone, PartialEq)]
pub struct StudioProject {
    /// Validated project identifier.
    pub id: String,
    /// Display title.
    pub name: String,
    /// Session sample rate in Hertz (`[8000.0, 384000.0]`).
    pub sample_rate_hz: f64,
    /// Project tempo in BPM (`[20.0, 400.0]`).
    pub tempo_bpm: f64,
    /// Pulses per quarter note (`[MIN_PPQN, MAX_PPQN]`).
    pub ppqn: u16,
    /// Time signature numerator (`1..=64`).
    pub time_sig_num: u8,
    /// Time signature denominator (`1 | 2 | 4 | 8 | 16 | 32`).
    pub time_sig_den: u8,
    /// Ordered list of tracks (`<= MAX_TRACKS = 64`).
    pub tracks: Vec<TrackSpec>,
}

impl Default for StudioProject {
    fn default() -> Self {
        Self {
            id: "studio-project".to_string(),
            name: "Untitled Session".to_string(),
            sample_rate_hz: 48_000.0,
            tempo_bpm: 120.0,
            ppqn: 480,
            time_sig_num: 4,
            time_sig_den: 4,
            tracks: Vec::new(),
        }
    }
}

impl StudioProject {
    /// Construct and validate a new empty [`StudioProject`].
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        sample_rate_hz: f64,
        tempo_bpm: f64,
        ppqn: u16,
    ) -> Result<Self, StudioError> {
        let project = Self {
            id: id.into(),
            name: name.into(),
            sample_rate_hz,
            tempo_bpm,
            ppqn,
            time_sig_num: 4,
            time_sig_den: 4,
            tracks: Vec::new(),
        };
        project.validate()
    }

    /// Validate all project bounds, timeline math, identifiers, tracks, and clips.
    pub fn validate(&self) -> Result<Self, StudioError> {
        validate_identifier("project.id", &self.id)?;
        validate_display_name("project.name", &self.name)?;
        let sample_rate_hz = validate_finite_range(
            "project.sample_rate_hz",
            self.sample_rate_hz,
            MIN_SAMPLE_RATE_HZ,
            MAX_SAMPLE_RATE_HZ,
        )?;
        let tempo_bpm =
            validate_finite_range("project.tempo_bpm", self.tempo_bpm, MIN_TEMPO_BPM, MAX_TEMPO_BPM)?;
        if self.ppqn < MIN_PPQN || self.ppqn > MAX_PPQN {
            return Err(StudioError::InvalidParameter(format!(
                "project.ppqn {} outside [{MIN_PPQN}, {MAX_PPQN}]",
                self.ppqn
            )));
        }

        let sig = daw_timeline::TimeSignature::new(self.time_sig_num, self.time_sig_den)
            .map_err(|e| StudioError::InvalidParameter(format!("invalid time signature: {e}")))?;
        let _ = sig
            .ticks_per_bar(self.ppqn)
            .map_err(|e| StudioError::InvalidParameter(format!("invalid ticks_per_bar: {e}")))?;

        let _ = validate_track_count_u64(self.tracks.len() as u64)?;

        let mut total_clips: u64 = 0;
        let mut track_ids = HashSet::with_capacity(self.tracks.len());
        let mut all_clip_ids = HashSet::new();
        let mut tracks = Vec::with_capacity(self.tracks.len());
        for track in &self.tracks {
            let valid_track = track.validate()?;
            if !track_ids.insert(valid_track.id.clone()) {
                return Err(StudioError::InvalidParameter(format!(
                    "duplicate track id '{}'",
                    valid_track.id
                )));
            }
            for clip in &valid_track.clips {
                if !all_clip_ids.insert(clip.id.clone()) {
                    return Err(StudioError::InvalidParameter(format!(
                        "duplicate clip id '{}'",
                        clip.id
                    )));
                }
            }
            total_clips = total_clips
                .checked_add(valid_track.clips.len() as u64)
                .ok_or_else(|| StudioError::ArithmeticOverflow("total clip count".to_string()))?;
            let _ = validate_clip_count_u64(total_clips)?;
            tracks.push(valid_track);
        }

        Ok(Self {
            id: self.id.clone(),
            name: self.name.clone(),
            sample_rate_hz,
            tempo_bpm,
            ppqn: self.ppqn,
            time_sig_num: self.time_sig_num,
            time_sig_den: self.time_sig_den,
            tracks,
        })
    }
}
