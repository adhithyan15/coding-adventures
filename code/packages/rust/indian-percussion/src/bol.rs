//! Deterministic zero-regex *Bol* notation parser and tempo-locked *Tala* renderer (`IND04`).
//!
//! - Zero regular expressions (**CWE-1333**)
//! - Zero recursion (**CWE-674**)
//! - Bounded input length (`MAX_BOL_BYTES = 16_384`), token count (`MAX_BOL_TOKENS = 2_048`),
//!   subdivision density (`MAX_SUBDIV = 16`), and bracket depth (`MAX_GROUP_DEPTH = 4`) (**CWE-400**)
//! - Zero heap allocation during `process_sample` and `render_block`

use crate::drums::{
    Dholak, DholakConfig, DholakStroke, Ghatam, GhatamConfig, GhatamStroke, Kanjira,
    KanjiraConfig, KanjiraStroke, Mridangam, MridangamConfig, MridangamStroke, Pakhawaj,
    PakhawajConfig, PakhawajStroke,
};
use crate::error::{
    validate_block_len, validate_sample_rate, validate_tempo_bpm, MAX_BOL_BYTES, MAX_BOL_TOKENS,
    MAX_GROUP_DEPTH, MAX_SUBDIV, PercussionError,
};
use crate::tabla::{BayanStroke, DayanStroke, Tabla, TablaConfig, TablaStroke};

/// Canonical *Bol* syllable tokens across Tabla, Pakhawaj, Mridangam, Ghatam, Kanjira, and Dholak.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bol {
    Rest,
    Dha,
    Dhin,
    Tin,
    Ta,
    Na,
    Tun,
    Te,
    Ti,
    Re,
    Ge,
    Ghe,
    Ke,
    Ka,
    Kat,
    Tit,
    Tirakit,
    Tha,
    Thom,
    Nam,
    Chapu,
    Gumki,
    Ki,
    Ra,
}

impl Bol {
    /// Parse a single ASCII *bol* syllable case-insensitively without regexes.
    pub fn parse_token(token: &str, byte_pos: usize) -> Result<Self, PercussionError> {
        if token == "-" || token == "." {
            return Ok(Self::Rest);
        }
        if !token.is_ascii() {
            return Err(PercussionError::SyntaxError {
                position: byte_pos,
                detail: "non-ASCII character in bol token".to_string(),
            });
        }
        if token.eq_ignore_ascii_case("dha") {
            Ok(Self::Dha)
        } else if token.eq_ignore_ascii_case("dhin") {
            Ok(Self::Dhin)
        } else if token.eq_ignore_ascii_case("tin") {
            Ok(Self::Tin)
        } else if token.eq_ignore_ascii_case("ta") {
            Ok(Self::Ta)
        } else if token.eq_ignore_ascii_case("na") {
            Ok(Self::Na)
        } else if token.eq_ignore_ascii_case("tun") {
            Ok(Self::Tun)
        } else if token.eq_ignore_ascii_case("te") {
            Ok(Self::Te)
        } else if token.eq_ignore_ascii_case("ti") {
            Ok(Self::Ti)
        } else if token.eq_ignore_ascii_case("re") {
            Ok(Self::Re)
        } else if token.eq_ignore_ascii_case("ge") {
            Ok(Self::Ge)
        } else if token.eq_ignore_ascii_case("ghe") {
            Ok(Self::Ghe)
        } else if token.eq_ignore_ascii_case("ke") {
            Ok(Self::Ke)
        } else if token.eq_ignore_ascii_case("ka") {
            Ok(Self::Ka)
        } else if token.eq_ignore_ascii_case("kat") {
            Ok(Self::Kat)
        } else if token.eq_ignore_ascii_case("tit") {
            Ok(Self::Tit)
        } else if token.eq_ignore_ascii_case("tirakit") {
            Ok(Self::Tirakit)
        } else if token.eq_ignore_ascii_case("tha") {
            Ok(Self::Tha)
        } else if token.eq_ignore_ascii_case("thom") {
            Ok(Self::Thom)
        } else if token.eq_ignore_ascii_case("nam") {
            Ok(Self::Nam)
        } else if token.eq_ignore_ascii_case("chapu") {
            Ok(Self::Chapu)
        } else if token.eq_ignore_ascii_case("gumki") {
            Ok(Self::Gumki)
        } else if token.eq_ignore_ascii_case("ki") {
            Ok(Self::Ki)
        } else if token.eq_ignore_ascii_case("ra") {
            Ok(Self::Ra)
        } else {
            Err(PercussionError::SyntaxError {
                position: byte_pos,
                detail: format!("unknown bol token '{token}'"),
            })
        }
    }
}

/// Flattened *Bol* event with deterministic beat offset and velocity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BolEvent {
    pub bol: Bol,
    pub beat_offset: f64,
    pub beat_duration: f64,
    pub velocity: f64,
    pub vibhag_start: bool,
}

/// Parsed *Bol* sequence with total length in beats.
#[derive(Debug, Clone, PartialEq)]
pub struct BolSequence {
    pub events: Vec<BolEvent>,
    pub total_beats: f64,
}

#[derive(Debug, Clone)]
enum GroupItem {
    Leaf { bol: Bol, vibhag_start: bool },
    Group(Vec<GroupItem>),
}

/// Parse *Bol* notation iteratively with zero regexes and zero recursion.
///
/// Supports spaces, newlines, commas `,`, vibhag bars `|`, rests `-`, and
/// `[...]` rhythmic subdivisions (up to `MAX_GROUP_DEPTH = 4` levels and
/// `MAX_SUBDIV = 16` items per group).
pub fn parse_bols(input: &str) -> Result<BolSequence, PercussionError> {
    if input.len() > MAX_BOL_BYTES {
        return Err(PercussionError::LimitExceeded {
            limit: "MAX_BOL_BYTES",
            actual: input.len(),
            max: MAX_BOL_BYTES,
        });
    }

    let bytes = input.as_bytes();
    let mut stack: Vec<Vec<GroupItem>> = Vec::with_capacity(MAX_GROUP_DEPTH + 1);
    stack.push(Vec::new());

    let mut token_count: usize = 0;
    let mut next_vibhag = false;
    let mut i: usize = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() || b == b',' {
            i += 1;
            continue;
        }
        if b == b'|' {
            next_vibhag = true;
            i += 1;
            continue;
        }
        if b == b'[' {
            if stack.len() > MAX_GROUP_DEPTH {
                return Err(PercussionError::LimitExceeded {
                    limit: "MAX_GROUP_DEPTH",
                    actual: stack.len(),
                    max: MAX_GROUP_DEPTH,
                });
            }
            stack.push(Vec::new());
            i += 1;
            continue;
        }
        if b == b']' {
            if stack.len() <= 1 {
                return Err(PercussionError::SyntaxError {
                    position: i,
                    detail: "unexpected closing ']'".to_string(),
                });
            }
            let group = stack.pop().ok_or_else(|| PercussionError::SyntaxError {
                position: i,
                detail: "internal stack underflow".to_string(),
            })?;
            if group.is_empty() {
                return Err(PercussionError::SyntaxError {
                    position: i,
                    detail: "empty rhythmic subdivision '[]'".to_string(),
                });
            }
            if group.len() > MAX_SUBDIV {
                return Err(PercussionError::LimitExceeded {
                    limit: "MAX_SUBDIV",
                    actual: group.len(),
                    max: MAX_SUBDIV,
                });
            }
            if let Some(parent) = stack.last_mut() {
                parent.push(GroupItem::Group(group));
            }
            i += 1;
            continue;
        }

        // Read word token up to delimiter
        let start = i;
        while i < bytes.len() {
            let c = bytes[i];
            if c.is_ascii_whitespace() || matches!(c, b',' | b'|' | b'[' | b']') {
                break;
            }
            if !c.is_ascii() || c.is_ascii_control() {
                return Err(PercussionError::SyntaxError {
                    position: i,
                    detail: "invalid non-ASCII or control byte in bol sequence".to_string(),
                });
            }
            i += 1;
        }

        token_count += 1;
        if token_count > MAX_BOL_TOKENS {
            return Err(PercussionError::LimitExceeded {
                limit: "MAX_BOL_TOKENS",
                actual: token_count,
                max: MAX_BOL_TOKENS,
            });
        }

        let word = &input[start..i];
        let bol = Bol::parse_token(word, start)?;
        if let Some(parent) = stack.last_mut() {
            parent.push(GroupItem::Leaf {
                bol,
                vibhag_start: next_vibhag,
            });
        }
        next_vibhag = false;
    }

    if stack.len() != 1 {
        return Err(PercussionError::SyntaxError {
            position: bytes.len(),
            detail: "unclosed '[' group".to_string(),
        });
    }

    let top = stack.pop().unwrap_or_default();
    let total_beats = top.len() as f64;
    let mut events = Vec::with_capacity(token_count);

    // Iterative DFS flattening using explicit work stack in reverse push order.
    let mut work: Vec<(GroupItem, f64, f64)> = Vec::with_capacity(top.len() + MAX_SUBDIV);
    for (idx, item) in top.into_iter().enumerate().rev() {
        work.push((item, idx as f64, 1.0));
    }

    while let Some((item, beat_offset, beat_duration)) = work.pop() {
        match item {
            GroupItem::Leaf { bol, vibhag_start } => {
                let velocity = match bol {
                    Bol::Rest => 0.0,
                    _ if vibhag_start || beat_offset == 0.0 => 0.94,
                    _ => 0.80,
                };
                events.push(BolEvent {
                    bol,
                    beat_offset,
                    beat_duration,
                    velocity,
                    vibhag_start,
                });
            }
            GroupItem::Group(children) => {
                let count = children.len();
                let sub_dur = beat_duration / (count as f64);
                for (sub_idx, child) in children.into_iter().enumerate().rev() {
                    let sub_start = beat_offset + (sub_idx as f64) * sub_dur;
                    work.push((child, sub_start, sub_dur));
                }
            }
        }
    }

    Ok(BolSequence { events, total_beats })
}

/// Instrument selector for [`TalaRenderer`].
#[derive(Debug, Clone, PartialEq)]
pub enum PercussionInstrument {
    Tabla(Tabla),
    Mridangam(Mridangam),
    Pakhawaj(Pakhawaj),
    Ghatam(Ghatam),
    Kanjira(Kanjira),
    Dholak(Dholak),
}

impl PercussionInstrument {
    /// Construct a default instrument of the chosen family at `sample_rate_hz`.
    pub fn tabla_default(sample_rate_hz: f64) -> Result<Self, PercussionError> {
        Ok(Self::Tabla(Tabla::new(sample_rate_hz, TablaConfig::default())?))
    }

    pub fn mridangam_default(sample_rate_hz: f64) -> Result<Self, PercussionError> {
        Ok(Self::Mridangam(Mridangam::new(
            sample_rate_hz,
            MridangamConfig::default(),
        )?))
    }

    pub fn pakhawaj_default(sample_rate_hz: f64) -> Result<Self, PercussionError> {
        Ok(Self::Pakhawaj(Pakhawaj::new(
            sample_rate_hz,
            PakhawajConfig::default(),
        )?))
    }

    pub fn ghatam_default(sample_rate_hz: f64) -> Result<Self, PercussionError> {
        Ok(Self::Ghatam(Ghatam::new(
            sample_rate_hz,
            GhatamConfig::default(),
        )?))
    }

    pub fn kanjira_default(sample_rate_hz: f64) -> Result<Self, PercussionError> {
        Ok(Self::Kanjira(Kanjira::new(
            sample_rate_hz,
            KanjiraConfig::default(),
        )?))
    }

    pub fn dholak_default(sample_rate_hz: f64) -> Result<Self, PercussionError> {
        Ok(Self::Dholak(Dholak::new(
            sample_rate_hz,
            DholakConfig::default(),
        )?))
    }

    /// Trigger a parsed [`Bol`] on the underlying instrument.
    pub fn trigger_bol(&mut self, bol: Bol, velocity: f64) -> Result<(), PercussionError> {
        if matches!(bol, Bol::Rest) {
            return Ok(());
        }
        match self {
            Self::Tabla(t) => t.trigger(map_bol_tabla(bol), velocity),
            Self::Mridangam(m) => m.trigger(map_bol_mridangam(bol), velocity),
            Self::Pakhawaj(p) => p.trigger(map_bol_pakhawaj(bol), velocity),
            Self::Ghatam(g) => g.trigger(map_bol_ghatam(bol), velocity),
            Self::Kanjira(k) => k.trigger(map_bol_kanjira(bol), velocity),
            Self::Dholak(d) => d.trigger(map_bol_dholak(bol), velocity),
        }
    }

    /// Advance the underlying instrument by one sample (zero heap allocations).
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, PercussionError> {
        match self {
            Self::Tabla(t) => t.process_sample(),
            Self::Mridangam(m) => m.process_sample(),
            Self::Pakhawaj(p) => p.process_sample(),
            Self::Ghatam(g) => g.process_sample(),
            Self::Kanjira(k) => k.process_sample(),
            Self::Dholak(d) => d.process_sample(),
        }
    }

    /// Reset resonator state to silence.
    pub fn reset(&mut self) {
        match self {
            Self::Tabla(t) => t.reset(),
            Self::Mridangam(m) => m.reset(),
            Self::Pakhawaj(p) => p.reset(),
            Self::Ghatam(g) => g.reset(),
            Self::Kanjira(k) => k.reset(),
            Self::Dholak(d) => d.reset(),
        }
    }

    /// Configured sample rate in Hertz of the underlying instrument.
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        match self {
            Self::Tabla(t) => t.sample_rate_hz(),
            Self::Mridangam(m) => m.sample_rate_hz(),
            Self::Pakhawaj(p) => p.sample_rate_hz(),
            Self::Ghatam(g) => g.sample_rate_hz(),
            Self::Kanjira(k) => k.sample_rate_hz(),
            Self::Dholak(d) => d.sample_rate_hz(),
        }
    }

    /// Maximum modal pole radius across the instrument (`< 1.0`).
    pub fn max_pole_radius(&self) -> f64 {
        match self {
            Self::Tabla(t) => t.max_pole_radius(),
            Self::Mridangam(m) => m.max_pole_radius(),
            Self::Pakhawaj(p) => p.max_pole_radius(),
            Self::Ghatam(g) => g.max_pole_radius(),
            Self::Kanjira(k) => k.max_pole_radius(),
            Self::Dholak(d) => d.max_pole_radius(),
        }
    }
}

#[inline]
fn map_bol_tabla(bol: Bol) -> TablaStroke {
    match bol {
        Bol::Dha => TablaStroke::Dha,
        Bol::Dhin => TablaStroke::Dhin,
        Bol::Tin => TablaStroke::Dayan(DayanStroke::Tin),
        Bol::Ta => TablaStroke::Dayan(DayanStroke::Ta),
        Bol::Na | Bol::Nam | Bol::Chapu => TablaStroke::Dayan(DayanStroke::Na),
        Bol::Tun => TablaStroke::Dayan(DayanStroke::Tun),
        Bol::Te => TablaStroke::Dayan(DayanStroke::Te),
        Bol::Ti => TablaStroke::Dayan(DayanStroke::Ti),
        Bol::Re | Bol::Ra => TablaStroke::Dayan(DayanStroke::Re),
        Bol::Ge | Bol::Gumki => TablaStroke::Bayan(BayanStroke::Ge),
        Bol::Ghe | Bol::Thom => TablaStroke::Bayan(BayanStroke::Ghe),
        Bol::Ke | Bol::Ki | Bol::Tha => TablaStroke::Bayan(BayanStroke::Ke),
        Bol::Ka => TablaStroke::Bayan(BayanStroke::Ka),
        Bol::Kat => TablaStroke::Bayan(BayanStroke::Kat),
        Bol::Tit => TablaStroke::Tit,
        Bol::Tirakit => TablaStroke::Tirakit,
        Bol::Rest => TablaStroke::Dayan(DayanStroke::Re),
    }
}

#[inline]
fn map_bol_mridangam(bol: Bol) -> MridangamStroke {
    match bol {
        Bol::Tha | Bol::Ke | Bol::Ka | Bol::Kat => MridangamStroke::Tha,
        Bol::Thom | Bol::Ge | Bol::Ghe => MridangamStroke::Thom,
        Bol::Nam | Bol::Na | Bol::Tun => MridangamStroke::Nam,
        Bol::Dhin | Bol::Dha => MridangamStroke::Dhin,
        Bol::Chapu | Bol::Tin => MridangamStroke::Chapu,
        Bol::Gumki => MridangamStroke::Gumki,
        Bol::Ki | Bol::Ti | Bol::Te => MridangamStroke::Ki,
        Bol::Ta | Bol::Re | Bol::Ra | Bol::Tit | Bol::Tirakit | Bol::Rest => MridangamStroke::Ta,
    }
}

#[inline]
fn map_bol_pakhawaj(bol: Bol) -> PakhawajStroke {
    match bol {
        Bol::Ta | Bol::Tin | Bol::Tun => PakhawajStroke::Ta,
        Bol::Na | Bol::Nam | Bol::Chapu => PakhawajStroke::Na,
        Bol::Dhin => PakhawajStroke::Dhin,
        Bol::Dha => PakhawajStroke::Dha,
        Bol::Kat | Bol::Ke | Bol::Ka | Bol::Tha => PakhawajStroke::Kat,
        Bol::Thom | Bol::Gumki => PakhawajStroke::Thom,
        Bol::Ge | Bol::Ghe => PakhawajStroke::Ge,
        Bol::Ti | Bol::Te | Bol::Tit | Bol::Tirakit => PakhawajStroke::Ti,
        Bol::Ra | Bol::Re => PakhawajStroke::Ra,
        Bol::Ki | Bol::Rest => PakhawajStroke::Ki,
    }
}

#[inline]
fn map_bol_ghatam(bol: Bol) -> GhatamStroke {
    match bol {
        Bol::Tha | Bol::Ge | Bol::Ghe | Bol::Thom | Bol::Dha => GhatamStroke::Tha,
        Bol::Ki | Bol::Ke | Bol::Ka | Bol::Ti | Bol::Te | Bol::Re | Bol::Ra | Bol::Kat => {
            GhatamStroke::Ki
        }
        Bol::Ta | Bol::Na | Bol::Tit | Bol::Tirakit => GhatamStroke::Ta,
        Bol::Nam | Bol::Tin | Bol::Tun | Bol::Chapu => GhatamStroke::Nam,
        Bol::Gumki | Bol::Dhin | Bol::Rest => GhatamStroke::Gumki,
    }
}

#[inline]
fn map_bol_kanjira(bol: Bol) -> KanjiraStroke {
    match bol {
        Bol::Ta | Bol::Na | Bol::Tit | Bol::Tirakit => KanjiraStroke::Ta,
        Bol::Tha | Bol::Ge | Bol::Ghe | Bol::Thom | Bol::Dha | Bol::Dhin => KanjiraStroke::Tha,
        Bol::Ki | Bol::Ke | Bol::Ka | Bol::Ti | Bol::Te | Bol::Re | Bol::Ra | Bol::Kat => {
            KanjiraStroke::Ki
        }
        Bol::Nam | Bol::Tin | Bol::Tun | Bol::Chapu => KanjiraStroke::Nam,
        Bol::Gumki | Bol::Rest => KanjiraStroke::Gumki,
    }
}

#[inline]
fn map_bol_dholak(bol: Bol) -> DholakStroke {
    match bol {
        Bol::Na | Bol::Nam | Bol::Chapu => DholakStroke::Na,
        Bol::Ta | Bol::Te | Bol::Ti | Bol::Re | Bol::Ra | Bol::Tit | Bol::Tirakit => {
            DholakStroke::Ta
        }
        Bol::Tin | Bol::Tun => DholakStroke::Tin,
        Bol::Ge | Bol::Ghe | Bol::Thom | Bol::Gumki => DholakStroke::Ge,
        Bol::Dha => DholakStroke::Dha,
        Bol::Dhin => DholakStroke::Dhin,
        Bol::Ke | Bol::Ka | Bol::Kat | Bol::Tha | Bol::Ki | Bol::Rest => DholakStroke::Ke,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ScheduledStroke {
    sample_offset: u64,
    bol: Bol,
    velocity: f64,
}

/// Tempo-locked *Tala* sequence renderer producing clean, phase-coherent, finite audio.
#[derive(Debug, Clone, PartialEq)]
pub struct TalaRenderer {
    sample_rate_hz: f64,
    tempo_bpm: f64,
    looping: bool,
    sequence: BolSequence,
    schedule: Vec<ScheduledStroke>,
    cycle_samples: u64,
    sample_pos: u64,
    event_cursor: usize,
    instrument: PercussionInstrument,
}

impl TalaRenderer {
    /// Construct a new `TalaRenderer` from a *Bol* notation string, tempo BPM (`[20.0, 400.0]`),
    /// sample rate, and percussion instrument.
    pub fn new(
        sample_rate_hz: f64,
        tempo_bpm: f64,
        bol_notation: &str,
        looping: bool,
        instrument: PercussionInstrument,
    ) -> Result<Self, PercussionError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        if (sr - instrument.sample_rate_hz()).abs() > 1.0e-6 {
            return Err(PercussionError::InvalidConfiguration {
                detail: format!(
                    "TalaRenderer sample_rate_hz ({sr}) does not match instrument sample_rate_hz ({})",
                    instrument.sample_rate_hz()
                ),
            });
        }
        let bpm = validate_tempo_bpm(tempo_bpm)?;
        let sequence = parse_bols(bol_notation)?;
        let (schedule, cycle_samples) = Self::compile_schedule(sr, bpm, &sequence)?;
        Ok(Self {
            sample_rate_hz: sr,
            tempo_bpm: bpm,
            looping,
            sequence,
            schedule,
            cycle_samples,
            sample_pos: 0,
            event_cursor: 0,
            instrument,
        })
    }

    fn compile_schedule(
        sr: f64,
        bpm: f64,
        sequence: &BolSequence,
    ) -> Result<(Vec<ScheduledStroke>, u64), PercussionError> {
        let samples_per_beat = (sr * 60.0) / bpm;
        if !samples_per_beat.is_finite() || samples_per_beat <= 0.0 {
            return Err(PercussionError::NonFiniteOutput);
        }
        let cycle_f = (sequence.total_beats * samples_per_beat).round();
        if !cycle_f.is_finite() || cycle_f < 0.0 || cycle_f > (u64::MAX as f64) * 0.5 {
            return Err(PercussionError::OutOfRange {
                field: "tala_cycle_samples",
                detail: "computed tala cycle length exceeds u64 range".to_string(),
            });
        }
        let cycle_samples = cycle_f as u64;
        let mut schedule = Vec::with_capacity(sequence.events.len());
        for ev in &sequence.events {
            if matches!(ev.bol, Bol::Rest) {
                continue;
            }
            let offset_f = (ev.beat_offset * samples_per_beat).round();
            if !offset_f.is_finite() || offset_f < 0.0 || offset_f > (u64::MAX as f64) * 0.5 {
                return Err(PercussionError::NonFiniteOutput);
            }
            let mut sample_offset = offset_f as u64;
            if cycle_samples > 0 && ev.beat_offset < sequence.total_beats {
                sample_offset = sample_offset.min(cycle_samples - 1);
            }
            schedule.push(ScheduledStroke {
                sample_offset,
                bol: ev.bol,
                velocity: ev.velocity,
            });
        }
        Ok((schedule, cycle_samples))
    }

    /// Replace the *Bol* pattern atomically (resetting playback cursor to sample 0).
    pub fn load_bols(&mut self, bol_notation: &str) -> Result<(), PercussionError> {
        let sequence = parse_bols(bol_notation)?;
        let (schedule, cycle_samples) =
            Self::compile_schedule(self.sample_rate_hz, self.tempo_bpm, &sequence)?;
        self.sequence = sequence;
        self.schedule = schedule;
        self.cycle_samples = cycle_samples;
        self.sample_pos = 0;
        self.event_cursor = 0;
        self.instrument.reset();
        Ok(())
    }

    /// Update *Tala* tempo in BPM (`[20.0, 400.0]`) atomically.
    pub fn set_tempo_bpm(&mut self, tempo_bpm: f64) -> Result<(), PercussionError> {
        let bpm = validate_tempo_bpm(tempo_bpm)?;
        let (schedule, cycle_samples) =
            Self::compile_schedule(self.sample_rate_hz, bpm, &self.sequence)?;
        self.tempo_bpm = bpm;
        self.schedule = schedule;
        self.cycle_samples = cycle_samples;
        self.sample_pos = 0;
        self.event_cursor = 0;
        Ok(())
    }

    /// Current validated tempo in BPM.
    #[inline]
    pub fn tempo_bpm(&self) -> f64 {
        self.tempo_bpm
    }

    /// Total duration of one *Tala* cycle in samples.
    #[inline]
    pub fn cycle_samples(&self) -> u64 {
        self.cycle_samples
    }

    /// Read-only view of the parsed *Bol* sequence.
    #[inline]
    pub fn sequence(&self) -> &BolSequence {
        &self.sequence
    }

    /// Maximum modal pole radius of the underlying instrument (`< 1.0`).
    #[inline]
    pub fn max_pole_radius(&self) -> f64 {
        self.instrument.max_pole_radius()
    }

    /// Reset playback position and instrument resonators.
    pub fn reset(&mut self) {
        self.sample_pos = 0;
        self.event_cursor = 0;
        self.instrument.reset();
    }

    /// Advance the *Tala* renderer by one sample (zero heap allocations).
    #[inline]
    pub fn process_sample(&mut self) -> Result<f64, PercussionError> {
        while self.event_cursor < self.schedule.len() {
            let ev = self.schedule[self.event_cursor];
            if ev.sample_offset <= self.sample_pos {
                if ev.sample_offset == self.sample_pos {
                    self.instrument.trigger_bol(ev.bol, ev.velocity)?;
                }
                self.event_cursor += 1;
            } else {
                break;
            }
        }

        let sample = self.instrument.process_sample()?;
        self.sample_pos = self.sample_pos.saturating_add(1);
        if self.looping && self.cycle_samples > 0 && self.sample_pos >= self.cycle_samples {
            self.sample_pos = 0;
            self.event_cursor = 0;
        }
        Ok(sample)
    }

    /// Render a block of audio (`output.len() <= MAX_BLOCK_SAMPLES`, zero allocations).
    pub fn render_block(&mut self, output: &mut [f64]) -> Result<(), PercussionError> {
        validate_block_len(output.len())?;
        for slot in output.iter_mut() {
            *slot = self.process_sample()?;
        }
        Ok(())
    }
}
