//! MIDI Polyphonic Expression (MPE) configuration, per-note state, and microtonal glide helpers (DAW03).
//!
//! MPE splits the 16 MIDI channels into a **Lower Zone** (master channel `0` / MIDI 1,
//! member channels `1..=member_count`) and/or an **Upper Zone** (master channel `15` / MIDI 16,
//! member channels `(15 - member_count)..=14`). Each active note is assigned its own
//! member channel so per-note 14-bit pitch-bend, CC74 slide/timbre, and channel pressure
//! can evolve independently — essential for MPE controllers and Indian *meend* / *gamaka*
//! microtonal pitch trajectories.

use crate::error::{
    MidiError, DEFAULT_MPE_BEND_RANGE_SEMITONES, MAX_EVENTS, MAX_MPE_BEND_RANGE_SEMITONES,
    MAX_VLQ_VALUE, PITCH_BEND_CENTER, PITCH_BEND_MAX,
};
use crate::midi::{validate_channel, ChannelMessage, MidiEvent, MidiEventKind};

/// MPE zone side (Lower starts at MIDI channel 1 / index 0; Upper at MIDI channel 16 / index 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MpeZoneKind {
    /// Lower Zone: Master channel 0, member channels `1..=member_channels`.
    Lower,
    /// Upper Zone: Master channel 15, member channels `(15 - member_channels)..=14`.
    Upper,
}

/// Configuration for one MPE Zone (Lower or Upper).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MpeZoneConfig {
    /// Which side of the MIDI channel space this zone occupies.
    pub kind: MpeZoneKind,
    /// Number of member channels allocated to this zone (`0..=15`; `0` disables the zone).
    pub member_channels: u8,
    /// Per-note member channel pitch-bend range in semitones (`0..=96`, default `48`).
    pub member_pitch_bend_range_semitones: u8,
    /// Zone master channel pitch-bend range in semitones (`0..=96`, default `2`).
    pub master_pitch_bend_range_semitones: u8,
}

impl MpeZoneConfig {
    /// Construct a zone with default MPE pitch-bend ranges (`±48` member, `±2` master).
    pub fn new(kind: MpeZoneKind, member_channels: u8) -> Result<Self, MidiError> {
        if member_channels > 15 {
            return Err(MidiError::InvalidParameter {
                field: "member_channels",
                reason: format!("MPE zone member_channels {member_channels} out of 0..=15"),
            });
        }
        Ok(Self {
            kind,
            member_channels,
            member_pitch_bend_range_semitones: DEFAULT_MPE_BEND_RANGE_SEMITONES,
            master_pitch_bend_range_semitones: 2,
        })
    }

    /// Set custom member and master pitch-bend ranges in semitones (`0..=96`).
    pub fn with_bend_ranges(
        mut self,
        member_semitones: u8,
        master_semitones: u8,
    ) -> Result<Self, MidiError> {
        validate_bend_range(member_semitones)?;
        validate_bend_range(master_semitones)?;
        self.member_pitch_bend_range_semitones = member_semitones;
        self.master_pitch_bend_range_semitones = master_semitones;
        Ok(self)
    }

    /// Return the 0-based master channel (`0` for Lower, `15` for Upper).
    pub const fn master_channel(&self) -> u8 {
        match self.kind {
            MpeZoneKind::Lower => 0,
            MpeZoneKind::Upper => 15,
        }
    }

    /// Return `true` if 0-based `channel` is an active member channel of this zone.
    pub const fn contains_member(&self, channel: u8) -> bool {
        if self.member_channels == 0 || channel > 15 {
            return false;
        }
        match self.kind {
            MpeZoneKind::Lower => channel >= 1 && channel <= self.member_channels,
            MpeZoneKind::Upper => {
                let low = 15 - self.member_channels;
                channel >= low && channel <= 14
            }
        }
    }
}

/// Dual-zone MPE configuration ensuring Lower and Upper zones never overlap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MpeConfiguration {
    /// Optional Lower Zone (master channel 0).
    pub lower: Option<MpeZoneConfig>,
    /// Optional Upper Zone (master channel 15).
    pub upper: Option<MpeZoneConfig>,
}

impl MpeConfiguration {
    /// Construct and validate a non-overlapping [`MpeConfiguration`].
    pub fn new(
        lower: Option<MpeZoneConfig>,
        upper: Option<MpeZoneConfig>,
    ) -> Result<Self, MidiError> {
        if let Some(l) = lower {
            if l.kind != MpeZoneKind::Lower {
                return Err(MidiError::InvalidParameter {
                    field: "lower",
                    reason: "lower zone must have MpeZoneKind::Lower".to_string(),
                });
            }
            validate_bend_range(l.member_pitch_bend_range_semitones)?;
            validate_bend_range(l.master_pitch_bend_range_semitones)?;
            if l.member_channels > 15 {
                return Err(MidiError::InvalidParameter {
                    field: "member_channels",
                    reason: format!("lower member_channels {} > 15", l.member_channels),
                });
            }
        }
        if let Some(u) = upper {
            if u.kind != MpeZoneKind::Upper {
                return Err(MidiError::InvalidParameter {
                    field: "upper",
                    reason: "upper zone must have MpeZoneKind::Upper".to_string(),
                });
            }
            validate_bend_range(u.member_pitch_bend_range_semitones)?;
            validate_bend_range(u.master_pitch_bend_range_semitones)?;
            if u.member_channels > 15 {
                return Err(MidiError::InvalidParameter {
                    field: "member_channels",
                    reason: format!("upper member_channels {} > 15", u.member_channels),
                });
            }
        }
        let l_count = lower.map_or(0, |z| z.member_channels);
        let u_count = upper.map_or(0, |z| z.member_channels);
        if l_count > 0 && u_count > 0 && u16::from(l_count) + u16::from(u_count) > 14 {
            return Err(MidiError::InvalidParameter {
                field: "mpe_zones",
                reason: format!(
                    "overlapping MPE zones: lower ({l_count}) + upper ({u_count}) exceeds 14 shared channels"
                ),
            });
        }
        Ok(Self {
            lower: lower.filter(|z| z.member_channels > 0),
            upper: upper.filter(|z| z.member_channels > 0),
        })
    }

    /// Standard single-zone MPE Lower configuration with 15 member channels (`ch 1..=15`).
    pub fn default_lower_15() -> Self {
        Self {
            lower: Some(MpeZoneConfig {
                kind: MpeZoneKind::Lower,
                member_channels: 15,
                member_pitch_bend_range_semitones: DEFAULT_MPE_BEND_RANGE_SEMITONES,
                master_pitch_bend_range_semitones: 2,
            }),
            upper: None,
        }
    }

    /// Look up the effective pitch-bend range (in semitones) for 0-based `channel`.
    pub fn bend_range_for_channel(&self, channel: u8) -> Result<u8, MidiError> {
        validate_channel(channel)?;
        if let Some(l) = self.lower {
            if channel == 0 {
                return Ok(l.master_pitch_bend_range_semitones);
            }
            if l.contains_member(channel) {
                return Ok(l.member_pitch_bend_range_semitones);
            }
        }
        if let Some(u) = self.upper {
            if channel == 15 {
                return Ok(u.master_pitch_bend_range_semitones);
            }
            if u.contains_member(channel) {
                return Ok(u.member_pitch_bend_range_semitones);
            }
        }
        Ok(2)
    }

    /// Encode an MPE Configuration Message (`RPN 0x0006`) sequence for a zone.
    pub fn encode_mcm_messages(zone: &MpeZoneConfig) -> Result<Vec<ChannelMessage>, MidiError> {
        if zone.member_channels > 15 {
            return Err(MidiError::InvalidParameter {
                field: "member_channels",
                reason: format!("member_channels {} out of 0..=15", zone.member_channels),
            });
        }
        let ch = zone.master_channel();
        Ok(vec![
            ChannelMessage::ControlChange {
                channel: ch,
                controller: 101,
                value: 0,
            },
            ChannelMessage::ControlChange {
                channel: ch,
                controller: 100,
                value: 6,
            },
            ChannelMessage::ControlChange {
                channel: ch,
                controller: 6,
                value: zone.member_channels,
            },
        ])
    }
}

/// Validate an MPE pitch-bend range in semitones (`0..=96`).
pub fn validate_bend_range(semitones: u8) -> Result<u8, MidiError> {
    if semitones > MAX_MPE_BEND_RANGE_SEMITONES {
        return Err(MidiError::InvalidParameter {
            field: "bend_range_semitones",
            reason: format!(
                "pitch bend range {semitones} exceeds maximum {MAX_MPE_BEND_RANGE_SEMITONES} semitones"
            ),
        });
    }
    Ok(semitones)
}

/// Validated MPE pitch-bend offset in millicents (`1/1000` cent).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Millicents {
    /// Signed offset in millicents (`100_000` per semitone).
    pub cents_x1000: i64,
}

/// Exact integer conversion from 14-bit pitch-bend to millicents (`1/1000` cent, i.e., `100_000` per semitone).
///
/// Computes `((bend_14 - 8192) * bend_range_semitones * 100_000) / 8192` in `i64`.
/// Rejects `bend_14 > 16_383` or `bend_range_semitones > 96` (CWE-20).
pub fn mpe_pitch_bend_cents_x1000(
    bend_14: u16,
    bend_range_semitones: u8,
) -> Result<i64, MidiError> {
    if bend_14 > PITCH_BEND_MAX {
        return Err(MidiError::InvalidParameter {
            field: "bend_14",
            reason: format!("14-bit pitch bend {bend_14} out of 0..={PITCH_BEND_MAX}"),
        });
    }
    validate_bend_range(bend_range_semitones)?;
    let centered = i64::from(bend_14) - i64::from(PITCH_BEND_CENTER);
    let scaled = centered * i64::from(bend_range_semitones) * 100_000;
    Ok(scaled / i64::from(PITCH_BEND_CENTER))
}

/// Checked wrapper returning [`Millicents`] for Warrant composite binding.
pub fn mpe_pitch_bend_millicents(
    bend_14: u16,
    bend_range_semitones: u8,
) -> Result<Millicents, MidiError> {
    Ok(Millicents {
        cents_x1000: mpe_pitch_bend_cents_x1000(bend_14, bend_range_semitones)?,
    })
}

/// Convert a 14-bit pitch-bend value and semitone range into a finite `f64` semitone offset.
pub fn mpe_pitch_bend_semitones(
    bend_14: u16,
    bend_range_semitones: u8,
) -> Result<f64, MidiError> {
    let millicents = mpe_pitch_bend_cents_x1000(bend_14, bend_range_semitones)?;
    Ok((millicents as f64) / 100_000.0)
}

/// Convert MIDI note (`0..=127`), 14-bit pitch-bend (`0..=16383`), bend range (`0..=96`),
/// and finite positive `a4_hz` reference tuning into a finite frequency in Hertz.
pub fn mpe_note_frequency_hz(
    note: u8,
    bend_14: u16,
    bend_range_semitones: u8,
    a4_hz: f64,
) -> Result<f64, MidiError> {
    if note > 127 {
        return Err(MidiError::InvalidParameter {
            field: "note",
            reason: format!("MIDI note {note} out of 0..=127"),
        });
    }
    if !a4_hz.is_finite() || a4_hz <= 0.0 || a4_hz > 100_000.0 {
        return Err(MidiError::InvalidParameter {
            field: "a4_hz",
            reason: format!("reference frequency a4_hz must be finite in (0, 100000], got {a4_hz}"),
        });
    }
    let bend_semis = mpe_pitch_bend_semitones(bend_14, bend_range_semitones)?;
    let total_semitones = (f64::from(note) - 69.0) + bend_semis;
    let freq = a4_hz * (2.0_f64).powf(total_semitones / 12.0);
    if !freq.is_finite() || freq <= 0.0 {
        return Err(MidiError::InvalidParameter {
            field: "frequency",
            reason: "computed MPE note frequency was non-finite".to_string(),
        });
    }
    Ok(freq)
}

/// Quantize a finite semitone offset into a clamped 14-bit MIDI pitch-bend value (`0..=16383`).
pub fn semitones_to_pitch_bend_14(
    semitones_offset: f64,
    bend_range_semitones: u8,
) -> Result<u16, MidiError> {
    if !semitones_offset.is_finite() {
        return Err(MidiError::InvalidParameter {
            field: "semitones_offset",
            reason: "pitch bend semitones offset must be finite".to_string(),
        });
    }
    if bend_range_semitones == 0 || bend_range_semitones > MAX_MPE_BEND_RANGE_SEMITONES {
        return Err(MidiError::InvalidParameter {
            field: "bend_range_semitones",
            reason: format!(
                "bend_range_semitones {bend_range_semitones} must be in 1..={MAX_MPE_BEND_RANGE_SEMITONES}"
            ),
        });
    }
    let norm = (semitones_offset / f64::from(bend_range_semitones)).clamp(-1.0, 1.0);
    let raw = (f64::from(PITCH_BEND_CENTER) + norm * f64::from(PITCH_BEND_CENTER)).round();
    if raw <= 0.0 {
        Ok(0)
    } else if raw >= f64::from(PITCH_BEND_MAX) {
        Ok(PITCH_BEND_MAX)
    } else {
        Ok(raw as u16)
    }
}

/// Generate a discrete MPE pitch-bend trajectory between two semitone offsets for Indian *meend* / *gamaka* slides.
pub fn encode_meend_glide(
    channel: u8,
    start_semitones: f64,
    end_semitones: f64,
    bend_range_semitones: u8,
    steps: usize,
    step_delta_ticks: u32,
) -> Result<Vec<MidiEvent>, MidiError> {
    validate_channel(channel)?;
    if !start_semitones.is_finite() || !end_semitones.is_finite() {
        return Err(MidiError::InvalidParameter {
            field: "semitones",
            reason: "meend endpoints must be finite".to_string(),
        });
    }
    if steps == 0 {
        return Err(MidiError::InvalidParameter {
            field: "steps",
            reason: "steps must be >= 1".to_string(),
        });
    }
    if steps > MAX_EVENTS {
        return Err(MidiError::LimitExceeded {
            limit: "MAX_EVENTS",
            actual: steps,
            max: MAX_EVENTS,
        });
    }
    if step_delta_ticks > MAX_VLQ_VALUE {
        return Err(MidiError::VlqOverflow {
            value: step_delta_ticks,
        });
    }
    // Validate bend_range_semitones upfront.
    let _ = semitones_to_pitch_bend_14(start_semitones, bend_range_semitones)?;

    let mut events = Vec::with_capacity(steps);
    let denom = if steps <= 1 { 1.0 } else { (steps - 1) as f64 };
    for i in 0..steps {
        let offset = if steps == 1 || i + 1 == steps {
            end_semitones
        } else if i == 0 {
            start_semitones
        } else {
            let t = (i as f64) / denom;
            let span = end_semitones - start_semitones;
            if span.is_finite() {
                start_semitones + span * t
            } else {
                (1.0 - t) * start_semitones + t * end_semitones
            }
        };
        let bend_14 = semitones_to_pitch_bend_14(offset, bend_range_semitones)?;
        let delta = if i == 0 { 0 } else { step_delta_ticks };
        events.push(MidiEvent::new(
            delta,
            MidiEventKind::Channel(ChannelMessage::PitchBend {
                channel,
                value: bend_14,
            }),
        )?);
    }
    Ok(events)
}

/// Per-channel expressive state tracked by [`MpeProcessor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MpeMemberState {
    /// 0-based MIDI channel (`0..=15`).
    pub channel: u8,
    /// Whether a note is currently sounding on this channel.
    pub active: bool,
    /// Active (or most recent) MIDI note number (`0..=127`).
    pub note: u8,
    /// Active NoteOn velocity (`0..=127`).
    pub velocity: u8,
    /// Current 14-bit pitch bend (`0..=16383`, default `8192`).
    pub pitch_bend_14: u16,
    /// Current CC74 slide / timbre value (`0..=127`, default `64`).
    pub slide_cc74: u8,
    /// Current channel pressure / aftertouch (`0..=127`, default `0`).
    pub pressure: u8,
}

impl MpeMemberState {
    const fn default_for(channel: u8) -> Self {
        Self {
            channel,
            active: false,
            note: 0,
            velocity: 0,
            pitch_bend_14: PITCH_BEND_CENTER,
            slide_cc74: 64,
            pressure: 0,
        }
    }
}

/// Stateful MIDI 1.0 + MPE expression processor tracking zone configuration,
/// per-channel RPN state, and per-note pitch-bend, CC74 slide, and pressure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MpeProcessor {
    config: MpeConfiguration,
    channels: [MpeMemberState; 16],
    rpn_msb: [u8; 16],
    rpn_lsb: [u8; 16],
}

impl MpeProcessor {
    /// Create a new [`MpeProcessor`] with the given validated zone configuration.
    pub fn new(config: MpeConfiguration) -> Self {
        let mut channels = [MpeMemberState::default_for(0); 16];
        for (idx, slot) in channels.iter_mut().enumerate() {
            slot.channel = idx as u8;
        }
        Self {
            config,
            channels,
            rpn_msb: [127; 16],
            rpn_lsb: [127; 16],
        }
    }

    /// Return the current [`MpeConfiguration`].
    pub const fn config(&self) -> &MpeConfiguration {
        &self.config
    }

    /// Return the expressive state for 0-based `channel` (`0..=15`).
    pub fn channel_state(&self, channel: u8) -> Result<&MpeMemberState, MidiError> {
        validate_channel(channel)?;
        Ok(&self.channels[usize::from(channel)])
    }

    /// Return a slice of all active MPE channel states.
    pub fn active_channels(&self) -> Vec<&MpeMemberState> {
        self.channels.iter().filter(|st| st.active).collect()
    }

    /// Process a validated [`ChannelMessage`], updating MPE zones and per-channel expression.
    pub fn process_message(&mut self, msg: ChannelMessage) -> Result<(), MidiError> {
        msg.validate()?;
        let ch = usize::from(msg.channel());
        match msg {
            ChannelMessage::NoteOn { note, velocity, .. } => {
                if velocity == 0 {
                    self.channels[ch].active = false;
                    self.channels[ch].velocity = 0;
                } else {
                    self.channels[ch].active = true;
                    self.channels[ch].note = note;
                    self.channels[ch].velocity = velocity;
                }
            }
            ChannelMessage::NoteOff { .. } => {
                self.channels[ch].active = false;
                self.channels[ch].velocity = 0;
            }
            ChannelMessage::PitchBend { value, .. } => {
                self.channels[ch].pitch_bend_14 = value;
            }
            ChannelMessage::ChannelPressure { pressure, .. } => {
                self.channels[ch].pressure = pressure;
            }
            ChannelMessage::ControlChange {
                controller, value, ..
            } => {
                match controller {
                    74 => {
                        self.channels[ch].slide_cc74 = value;
                    }
                    98 | 99 => {
                        // NRPN selection clears active RPN so subsequent Data Entry (CC 6)
                        // cannot mutate MPE configuration or pitch-bend sensitivity.
                        self.rpn_msb[ch] = 127;
                        self.rpn_lsb[ch] = 127;
                    }
                    101 => {
                        self.rpn_msb[ch] = value;
                    }
                    100 => {
                        self.rpn_lsb[ch] = value;
                    }
                    6 => {
                        self.apply_rpn_data_msb(ch as u8, value)?;
                    }
                    123 => {
                        // All Notes Off
                        self.channels[ch].active = false;
                    }
                    _ => {}
                }
            }
            ChannelMessage::PolyAftertouch { .. } | ChannelMessage::ProgramChange { .. } => {}
        }
        Ok(())
    }

    fn apply_rpn_data_msb(&mut self, channel: u8, value: u8) -> Result<(), MidiError> {
        let idx = usize::from(channel);
        match (self.rpn_msb[idx], self.rpn_lsb[idx]) {
            // RPN 0x0006: MPE Configuration Message on master channel 0 or 15
            (0, 6) => {
                if channel == 0 {
                    let next_lower = if value == 0 {
                        None
                    } else {
                        Some(MpeZoneConfig::new(MpeZoneKind::Lower, value.min(15))?)
                    };
                    let mut next_upper = self.config.upper;
                    if let (Some(l), Some(u)) = (next_lower, next_upper) {
                        if u16::from(l.member_channels) + u16::from(u.member_channels) > 14 {
                            let avail = 14u8.saturating_sub(l.member_channels);
                            next_upper = if avail == 0 {
                                None
                            } else {
                                Some(MpeZoneConfig {
                                    member_channels: avail,
                                    ..u
                                })
                            };
                        }
                    }
                    self.config = MpeConfiguration::new(next_lower, next_upper)?;
                } else if channel == 15 {
                    let next_upper = if value == 0 {
                        None
                    } else {
                        Some(MpeZoneConfig::new(MpeZoneKind::Upper, value.min(15))?)
                    };
                    let mut next_lower = self.config.lower;
                    if let (Some(l), Some(u)) = (next_lower, next_upper) {
                        if u16::from(l.member_channels) + u16::from(u.member_channels) > 14 {
                            let avail = 14u8.saturating_sub(u.member_channels);
                            next_lower = if avail == 0 {
                                None
                            } else {
                                Some(MpeZoneConfig {
                                    member_channels: avail,
                                    ..l
                                })
                            };
                        }
                    }
                    self.config = MpeConfiguration::new(next_lower, next_upper)?;
                }
            }
            // RPN 0x0000: Pitch Bend Sensitivity (semitones)
            (0, 0) => {
                let clamped = value.min(MAX_MPE_BEND_RANGE_SEMITONES);
                if let Some(ref mut l) = self.config.lower {
                    if channel == 0 {
                        l.master_pitch_bend_range_semitones = clamped;
                    } else if l.contains_member(channel) {
                        l.member_pitch_bend_range_semitones = clamped;
                    }
                }
                if let Some(ref mut u) = self.config.upper {
                    if channel == 15 {
                        u.master_pitch_bend_range_semitones = clamped;
                    } else if u.contains_member(channel) {
                        u.member_pitch_bend_range_semitones = clamped;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}
