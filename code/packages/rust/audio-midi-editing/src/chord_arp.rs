//! Chord generator and deterministic arpeggiator capped at `MAX_EVENTS` (`AUD09`).

use crate::budget::WorkBudget;
use crate::error::{
    validate_channel, validate_data7, validate_positive_finite, validate_tick, MidiEditError,
    MAX_CHORD_VOICES, MAX_EVENTS, MAX_HUMANIZE_DURATION_TICKS, MAX_TICK,
};
use crate::note::{validate_note_slice, PianoRollNote};
use crate::rng::SplitMix64;
use crate::warrant_ops::validate_event_budget_nat;

/// Standard harmonic chord qualities plus bounded custom semitone voicings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChordQuality {
    Major,
    Minor,
    Diminished,
    Augmented,
    Sus2,
    Sus4,
    Dominant7,
    Major7,
    Minor7,
    Minor7Flat5,
    Diminished7,
    Add9,
    Power5,
    /// Custom relative semitone offsets (`1..=MAX_CHORD_VOICES`, each in `-48..=48`).
    Custom(Vec<i8>),
}

impl ChordQuality {
    /// Return validated semitone offsets relative to the root note.
    pub fn intervals(&self) -> Result<Vec<i8>, MidiEditError> {
        let slice: &[i8] = match self {
            Self::Major => &[0, 4, 7],
            Self::Minor => &[0, 3, 7],
            Self::Diminished => &[0, 3, 6],
            Self::Augmented => &[0, 4, 8],
            Self::Sus2 => &[0, 2, 7],
            Self::Sus4 => &[0, 5, 7],
            Self::Dominant7 => &[0, 4, 7, 10],
            Self::Major7 => &[0, 4, 7, 11],
            Self::Minor7 => &[0, 3, 7, 10],
            Self::Minor7Flat5 => &[0, 3, 6, 10],
            Self::Diminished7 => &[0, 3, 6, 9],
            Self::Add9 => &[0, 4, 7, 14],
            Self::Power5 => &[0, 7],
            Self::Custom(v) => {
                if v.is_empty() {
                    return Err(MidiEditError::InvalidParameter {
                        field: "chord_intervals",
                        reason: "custom chord must have at least 1 interval".to_string(),
                    });
                }
                if v.len() > MAX_CHORD_VOICES {
                    return Err(MidiEditError::LimitExceeded {
                        limit: "MAX_CHORD_VOICES",
                        actual: v.len() as u64,
                        max: MAX_CHORD_VOICES as u64,
                    });
                }
                for &semi in v {
                    if !(-48..=48).contains(&semi) {
                        return Err(MidiEditError::InvalidParameter {
                            field: "chord_intervals",
                            reason: format!("interval {semi} out of -48..=48 semitones"),
                        });
                    }
                }
                return Ok(v.clone());
            }
        };
        Ok(slice.to_vec())
    }
}

/// Generate a voiced chord with optional inversion and strum offset.
#[allow(clippy::too_many_arguments)]
pub fn generate_chord(
    root_note: u8,
    quality: &ChordQuality,
    inversion: u8,
    start_tick: u64,
    duration_ticks: u64,
    channel: u8,
    velocity: u8,
    strum_ticks: u64,
    budget: &mut WorkBudget,
) -> Result<Vec<PianoRollNote>, MidiEditError> {
    validate_data7("root_note", root_note)?;
    validate_channel(channel)?;
    validate_data7("velocity", velocity)?;
    let start_tick = validate_tick("start_tick", start_tick)?;
    if duration_ticks == 0 {
        return Err(MidiEditError::InvalidParameter {
            field: "duration_ticks",
            reason: "duration_ticks must be >= 1".to_string(),
        });
    }
    let duration_ticks = validate_tick("duration_ticks", duration_ticks)?;
    if strum_ticks > MAX_HUMANIZE_DURATION_TICKS {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_HUMANIZE_DURATION_TICKS",
            actual: strum_ticks,
            max: MAX_HUMANIZE_DURATION_TICKS,
        });
    }

    let mut intervals = quality.intervals()?;
    let n_voices = intervals.len();
    if usize::from(inversion) >= n_voices {
        return Err(MidiEditError::InvalidParameter {
            field: "inversion",
            reason: format!("inversion {inversion} >= voice count {n_voices}"),
        });
    }

    for slot in intervals.iter_mut().take(usize::from(inversion)) {
        *slot = slot.checked_add(12).ok_or(MidiEditError::ArithmeticOverflow {
            context: "chord inversion octave shift",
        })?;
    }
    intervals.sort();

    let mut out = budget.alloc_vec::<PianoRollNote>(n_voices, n_voices as u64)?;
    for (idx, semi) in intervals.into_iter().enumerate() {
        let midi_i16 = i16::from(root_note) + i16::from(semi);
        if !(0..=127).contains(&midi_i16) {
            return Err(MidiEditError::OutOfBounds {
                context: "chord voice MIDI note out of 0..=127",
            });
        }
        let voice_offset = (idx as u64)
            .checked_mul(strum_ticks)
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "chord strum offset",
            })?;
        let voice_start = start_tick
            .checked_add(voice_offset)
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "chord voice start_tick",
            })?;
        let voice_end = voice_start
            .checked_add(duration_ticks)
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "chord voice end_tick",
            })?;
        if voice_end > MAX_TICK {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_TICK",
                actual: voice_end,
                max: MAX_TICK,
            });
        }
        out.push(PianoRollNote::new(
            voice_start,
            duration_ticks,
            channel,
            midi_i16 as u8,
            velocity,
        )?);
    }

    Ok(out)
}

/// Arpeggiator traversal order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ArpDirection {
    /// Ascending pitch order.
    Up,
    /// Descending pitch order.
    Down,
    /// Ascending then descending (without repeating turnaround endpoints).
    UpDown,
    /// Descending then ascending (without repeating turnaround endpoints).
    DownUp,
    /// Preserve input note sequence order per octave.
    AsPlayed,
    /// Deterministic SplitMix64 random draw from the expanded pool.
    Random(u64),
}

/// Configuration for [`arpeggiate`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArpConfig {
    /// Traversal pattern.
    pub direction: ArpDirection,
    /// Number of octaves to expand the input chord (`1..=8`).
    pub octave_range: u8,
    /// Step interval in MIDI ticks (`1..=MAX_TICK`).
    pub rate_ticks: u64,
    /// Note gate ratio relative to `rate_ticks` (`(0.0, 2.0]`).
    pub gate: f64,
    /// Total arpeggiated steps to emit (`1..=MAX_EVENTS`).
    pub total_steps: usize,
    /// Initial start tick (`0..=MAX_TICK`).
    pub start_tick: u64,
    /// Optional uniform velocity override (`0..=127`).
    pub velocity_override: Option<u8>,
}

impl ArpConfig {
    /// Construct and validate an [`ArpConfig`].
    pub fn new(
        direction: ArpDirection,
        octave_range: u8,
        rate_ticks: u64,
        gate: f64,
        total_steps: usize,
        start_tick: u64,
        velocity_override: Option<u8>,
    ) -> Result<Self, MidiEditError> {
        if octave_range == 0 || octave_range > 8 {
            return Err(MidiEditError::InvalidParameter {
                field: "octave_range",
                reason: format!("octave_range {octave_range} out of 1..=8"),
            });
        }
        if rate_ticks == 0 {
            return Err(MidiEditError::ZeroDivision {
                field: "rate_ticks",
            });
        }
        let rate_ticks = validate_tick("rate_ticks", rate_ticks)?;
        let gate = validate_positive_finite("gate", gate, 2.0)?;
        if total_steps == 0 {
            return Err(MidiEditError::InvalidParameter {
                field: "total_steps",
                reason: "total_steps must be >= 1".to_string(),
            });
        }
        let _ = validate_event_budget_nat(0, total_steps as u128)?;
        let start_tick = validate_tick("start_tick", start_tick)?;
        if let Some(vel) = velocity_override {
            validate_data7("velocity_override", vel)?;
        }
        Ok(Self {
            direction,
            octave_range,
            rate_ticks,
            gate,
            total_steps,
            start_tick,
            velocity_override,
        })
    }

    /// Validate all fields on `self`.
    pub fn validate(&self) -> Result<Self, MidiEditError> {
        Self::new(
            self.direction,
            self.octave_range,
            self.rate_ticks,
            self.gate,
            self.total_steps,
            self.start_tick,
            self.velocity_override,
        )
    }
}

/// Generate a bounded sequence (`<= MAX_EVENTS`) of arpeggiated [`PianoRollNote`]s
/// from `input_notes`.
pub fn arpeggiate(
    input_notes: &[PianoRollNote],
    config: &ArpConfig,
    budget: &mut WorkBudget,
) -> Result<Vec<PianoRollNote>, MidiEditError> {
    let cfg = config.validate()?;
    if input_notes.is_empty() {
        return Err(MidiEditError::InvalidParameter {
            field: "input_notes",
            reason: "arpeggiate requires at least 1 input note".to_string(),
        });
    }
    validate_note_slice(input_notes, budget)?;

    let max_pool = input_notes
        .len()
        .checked_mul(usize::from(cfg.octave_range))
        .ok_or(MidiEditError::ArithmeticOverflow {
            context: "arpeggiate pool capacity",
        })?;
    if max_pool > MAX_EVENTS {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_EVENTS",
            actual: max_pool as u64,
            max: MAX_EVENTS as u64,
        });
    }

    let mut pool = budget.alloc_vec::<PianoRollNote>(max_pool, max_pool as u64)?;
    for oct in 0..cfg.octave_range {
        let shift = i16::from(oct) * 12;
        for n in input_notes {
            let shifted = i16::from(n.note) + shift;
            if (0..=127).contains(&shifted) {
                let mut cloned = *n;
                cloned.note = shifted as u8;
                pool.push(cloned);
            }
        }
    }

    if pool.is_empty() {
        return Err(MidiEditError::OutOfBounds {
            context: "arpeggiate produced empty pitch pool",
        });
    }

    match cfg.direction {
        ArpDirection::Up | ArpDirection::UpDown => {
            pool.sort_by_key(|n| (n.note, n.start_tick, n.channel));
        }
        ArpDirection::Down | ArpDirection::DownUp => {
            pool.sort_by(|a, b| {
                b.note
                    .cmp(&a.note)
                    .then_with(|| a.start_tick.cmp(&b.start_tick))
                    .then_with(|| a.channel.cmp(&b.channel))
            });
        }
        ArpDirection::AsPlayed | ArpDirection::Random(_) => {}
    }

    let dur_f64 = ((cfg.rate_ticks as f64) * cfg.gate).round();
    if !dur_f64.is_finite() || dur_f64 > (MAX_TICK as f64) {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_TICK",
            actual: MAX_TICK + 1,
            max: MAX_TICK,
        });
    }
    let dur_ticks = (dur_f64.max(1.0)) as u64;

    let mut out = budget.alloc_vec::<PianoRollNote>(cfg.total_steps, cfg.total_steps as u64)?;
    let pool_len = pool.len();
    let mut rng = match cfg.direction {
        ArpDirection::Random(seed) => Some(SplitMix64::new(seed)),
        _ => None,
    };

    let bounce_cycle = if pool_len >= 2 {
        (pool_len - 1) * 2
    } else {
        1
    };

    for step in 0..cfg.total_steps {
        let src_idx = match cfg.direction {
            ArpDirection::Up | ArpDirection::Down | ArpDirection::AsPlayed => step % pool_len,
            ArpDirection::UpDown | ArpDirection::DownUp => {
                if pool_len == 1 {
                    0
                } else {
                    let pos = step % bounce_cycle;
                    if pos < pool_len {
                        pos
                    } else {
                        bounce_cycle - pos
                    }
                }
            }
            ArpDirection::Random(_) => {
                let r = rng
                    .as_mut()
                    .map(|g| g.bounded_u64(pool_len as u64) as usize)
                    .unwrap_or(0);
                r
            }
        };

        let base = pool[src_idx];
        let step_offset = (step as u64)
            .checked_mul(cfg.rate_ticks)
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "arpeggiate step offset",
            })?;
        let note_start = cfg
            .start_tick
            .checked_add(step_offset)
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "arpeggiate note start_tick",
            })?;
        let note_end = note_start
            .checked_add(dur_ticks)
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "arpeggiate note end_tick",
            })?;
        if note_end > MAX_TICK {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_TICK",
                actual: note_end,
                max: MAX_TICK,
            });
        }

        let vel = cfg.velocity_override.unwrap_or(base.velocity);
        out.push(PianoRollNote::with_mpe(
            note_start,
            dur_ticks,
            base.channel,
            base.note,
            vel,
            base.pitch_bend_cents,
            base.timbre_cc74,
            base.pressure,
        )?);
    }

    Ok(out)
}
