//! Non-destructive clip sources, piano-roll MIDI/MPE note events, and clip
//! placement operations (`DAW04`).
//!
//! ## Non-Destructive Editing Architecture
//!
//! Source buffers ([`ClipSource`]: [`MidiClip`], [`AudioClip`],
//! [`AutomationClip`]) are immutable once registered in a timeline. Track
//! arrangements hold [`ClipInstance`] descriptors that reference a `source_id`
//! together with timeline placement (`timeline_start_tick`,
//! `timeline_duration_ticks`), source start offset (`source_offset_ticks`), and
//! optional clip-level loop window (`loop_enabled`, `loop_start_tick`,
//! `loop_length_ticks`):
//!
//! ```text
//! Source Buffer (immutable, length = L):
//!   [0 ............................................................ L)
//!    |<--- loop_start --->|<------ loop_length ------>|
//!
//! ClipInstance (timeline_start, timeline_duration, source_offset):
//!   split / trim / slip only update ClipInstance metadata;
//!   the underlying ClipSource buffer is NEVER mutated.
//! ```

use crate::error::{
    validate_finite_range, validate_sample_rate, TimelineError, MAX_CLIP_GAIN, MAX_EVENTS_PER_CLIP,
    MAX_PITCH_BEND_CENTS,
};

/// Piano-roll MIDI / MPE note event with per-note continuous expression.
///
/// Enforces:
/// - `duration_ticks >= 1` (zero-duration guard),
/// - `start_tick + duration_ticks` does not overflow `u64`,
/// - `channel in 0..=15`, `note in 0..=127`, `velocity in 0..=127`,
/// - `pitch_bend_cents in [-9600.0, 9600.0]`, `timbre in [0.0, 1.0]`,
///   `pressure in [0.0, 1.0]`, all canonicalized (`-0.0`/subnormals -> `+0.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoteEvent {
    /// Start offset relative to the clip's origin in ticks.
    pub start_tick: u64,
    /// Note duration in ticks (`>= 1`).
    pub duration_ticks: u64,
    /// MIDI channel (`0..=15`).
    pub channel: u8,
    /// MIDI note number (`0..=127`).
    pub note: u8,
    /// MIDI velocity (`0..=127`).
    pub velocity: u8,
    /// Per-note MPE pitch-bend in cents (`-9600.0..=9600.0`).
    pub pitch_bend_cents: f64,
    /// Per-note MPE timbre / CC74 slide (`0.0..=1.0`).
    pub timbre: f64,
    /// Per-note MPE pressure / poly-aftertouch (`0.0..=1.0`).
    pub pressure: f64,
}

impl NoteEvent {
    /// Construct and validate a piano-roll MIDI/MPE note event.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        start_tick: u64,
        duration_ticks: u64,
        channel: u8,
        note: u8,
        velocity: u8,
        pitch_bend_cents: f64,
        timbre: f64,
        pressure: f64,
    ) -> Result<Self, TimelineError> {
        if duration_ticks == 0 {
            return Err(TimelineError::InvalidParameter {
                field: "duration_ticks",
                reason: "note duration_ticks must be >= 1".to_string(),
            });
        }
        start_tick
            .checked_add(duration_ticks)
            .ok_or(TimelineError::ArithmeticOverflow {
                context: "NoteEvent::end_tick",
            })?;
        if channel > 15 {
            return Err(TimelineError::InvalidParameter {
                field: "channel",
                reason: format!("MIDI channel {channel} out of range 0..=15"),
            });
        }
        if note > 127 {
            return Err(TimelineError::InvalidParameter {
                field: "note",
                reason: format!("MIDI note {note} out of range 0..=127"),
            });
        }
        if velocity > 127 {
            return Err(TimelineError::InvalidParameter {
                field: "velocity",
                reason: format!("MIDI velocity {velocity} out of range 0..=127"),
            });
        }
        let pitch_bend_cents = validate_finite_range(
            "pitch_bend_cents",
            pitch_bend_cents,
            -MAX_PITCH_BEND_CENTS,
            MAX_PITCH_BEND_CENTS,
        )?;
        let timbre = validate_finite_range("timbre", timbre, 0.0, 1.0)?;
        let pressure = validate_finite_range("pressure", pressure, 0.0, 1.0)?;
        Ok(Self {
            start_tick,
            duration_ticks,
            channel,
            note,
            velocity,
            pitch_bend_cents,
            timbre,
            pressure,
        })
    }

    /// Exclusive end tick (`start_tick + duration_ticks`), checked against overflow.
    #[inline]
    pub fn end_tick(&self) -> Result<u64, TimelineError> {
        self.start_tick
            .checked_add(self.duration_ticks)
            .ok_or(TimelineError::ArithmeticOverflow {
                context: "NoteEvent::end_tick",
            })
    }
}

/// Validated, sorted, overlap-free piano-roll MIDI/MPE clip.
///
/// Rejects:
/// - `length_ticks == 0`,
/// - `events.len() > MAX_EVENTS_PER_CLIP`,
/// - any note extending past `length_ticks`,
/// - any overlapping notes on the same `(channel, note)` pair.
#[derive(Debug, Clone, PartialEq)]
pub struct MidiClip {
    length_ticks: u64,
    events: Vec<NoteEvent>,
}

impl MidiClip {
    /// Validate and construct a new [`MidiClip`].
    pub fn new(length_ticks: u64, events: Vec<NoteEvent>) -> Result<Self, TimelineError> {
        if length_ticks == 0 {
            return Err(TimelineError::InvalidParameter {
                field: "length_ticks",
                reason: "clip length_ticks must be >= 1".to_string(),
            });
        }
        if events.len() > MAX_EVENTS_PER_CLIP {
            return Err(TimelineError::LimitExceeded {
                limit: "MAX_EVENTS_PER_CLIP",
                actual: events.len(),
                max: MAX_EVENTS_PER_CLIP,
            });
        }

        let mut validated = Vec::with_capacity(events.len());
        for ev in events {
            let clean = NoteEvent::new(
                ev.start_tick,
                ev.duration_ticks,
                ev.channel,
                ev.note,
                ev.velocity,
                ev.pitch_bend_cents,
                ev.timbre,
                ev.pressure,
            )?;
            let end = clean.end_tick()?;
            if end > length_ticks {
                return Err(TimelineError::InvalidParameter {
                    field: "events",
                    reason: format!("note ends at tick {end} past clip length {length_ticks}"),
                });
            }
            validated.push(clean);
        }

        validated.sort_by_key(|ev| (ev.start_tick, ev.channel, ev.note));

        // O(N) same-(channel, note) overlap detection using a flat 16 * 128 table.
        let mut active_end: [Option<u64>; 16 * 128] = [None; 16 * 128];
        for ev in &validated {
            let slot = usize::from(ev.channel) * 128 + usize::from(ev.note);
            if let Some(prev_end) = active_end[slot] {
                if ev.start_tick < prev_end {
                    return Err(TimelineError::Overlap {
                        context: "MidiClip same-(channel, note) notes",
                    });
                }
            }
            active_end[slot] = Some(ev.end_tick()?);
        }

        Ok(Self {
            length_ticks,
            events: validated,
        })
    }

    /// Clip length in ticks (`>= 1`).
    #[inline]
    pub fn length_ticks(&self) -> u64 {
        self.length_ticks
    }

    /// Sorted, non-overlapping piano-roll events.
    #[inline]
    pub fn events(&self) -> &[NoteEvent] {
        &self.events
    }

    /// Transactionally add a note to the clip, checking capacity, bounds, and overlap before mutating.
    pub fn add_note(&mut self, event: NoteEvent) -> Result<(), TimelineError> {
        if self.events.len() >= MAX_EVENTS_PER_CLIP {
            return Err(TimelineError::LimitExceeded {
                limit: "MAX_EVENTS_PER_CLIP",
                actual: self.events.len() + 1,
                max: MAX_EVENTS_PER_CLIP,
            });
        }
        let clean = NoteEvent::new(
            event.start_tick,
            event.duration_ticks,
            event.channel,
            event.note,
            event.velocity,
            event.pitch_bend_cents,
            event.timbre,
            event.pressure,
        )?;
        let new_end = clean.end_tick()?;
        if new_end > self.length_ticks {
            return Err(TimelineError::InvalidParameter {
                field: "event",
                reason: format!(
                    "note ends at tick {new_end} past clip length {}",
                    self.length_ticks
                ),
            });
        }
        for existing in &self.events {
            if existing.channel == clean.channel && existing.note == clean.note {
                let existing_end = existing.end_tick()?;
                if clean.start_tick < existing_end && existing.start_tick < new_end {
                    return Err(TimelineError::Overlap {
                        context: "MidiClip::add_note same-(channel, note)",
                    });
                }
            }
        }
        let pos = self.events.partition_point(|e| {
            (e.start_tick, e.channel, e.note) <= (clean.start_tick, clean.channel, clean.note)
        });
        self.events.insert(pos, clean);
        Ok(())
    }
}

/// Immutable audio source clip metadata referenced by non-destructive placements.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioClip {
    length_ticks: u64,
    source_frames: u64,
    sample_rate_hz: f64,
    channels: u8,
}

impl AudioClip {
    /// Construct and validate audio source clip metadata.
    pub fn new(
        length_ticks: u64,
        source_frames: u64,
        sample_rate_hz: f64,
        channels: u8,
    ) -> Result<Self, TimelineError> {
        if length_ticks == 0 {
            return Err(TimelineError::InvalidParameter {
                field: "length_ticks",
                reason: "audio clip length_ticks must be >= 1".to_string(),
            });
        }
        if source_frames == 0 {
            return Err(TimelineError::InvalidParameter {
                field: "source_frames",
                reason: "audio clip source_frames must be >= 1".to_string(),
            });
        }
        let sample_rate_hz = validate_sample_rate(sample_rate_hz)?;
        if !(1..=8).contains(&channels) {
            return Err(TimelineError::InvalidParameter {
                field: "channels",
                reason: format!("channel count {channels} out of range 1..=8"),
            });
        }
        Ok(Self {
            length_ticks,
            source_frames,
            sample_rate_hz,
            channels,
        })
    }

    /// Musical duration of the audio source in ticks (`>= 1`).
    #[inline]
    pub fn length_ticks(&self) -> u64 {
        self.length_ticks
    }

    /// Total frames in the underlying immutable audio buffer (`>= 1`).
    #[inline]
    pub fn source_frames(&self) -> u64 {
        self.source_frames
    }

    /// Source sample rate in Hertz (`[8000.0, 384000.0]`).
    #[inline]
    pub fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Source channel count (`1..=8`).
    #[inline]
    pub fn channels(&self) -> u8 {
        self.channels
    }
}

/// Normalized automation breakpoint (`value in [0.0, 1.0]`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutomationPoint {
    /// Tick offset within the automation clip.
    pub tick: u64,
    /// Normalized parameter value (`0.0..=1.0`, canonicalized).
    pub value: f64,
}

impl AutomationPoint {
    /// Validate and construct an automation breakpoint.
    pub fn new(tick: u64, value: f64) -> Result<Self, TimelineError> {
        let value = validate_finite_range("value", value, 0.0, 1.0)?;
        Ok(Self { tick, value })
    }
}

/// Validated, strictly monotonic automation clip.
#[derive(Debug, Clone, PartialEq)]
pub struct AutomationClip {
    length_ticks: u64,
    points: Vec<AutomationPoint>,
}

impl AutomationClip {
    /// Construct and validate an automation clip with strictly increasing ticks.
    pub fn new(length_ticks: u64, points: Vec<AutomationPoint>) -> Result<Self, TimelineError> {
        if length_ticks == 0 {
            return Err(TimelineError::InvalidParameter {
                field: "length_ticks",
                reason: "automation clip length_ticks must be >= 1".to_string(),
            });
        }
        if points.len() > MAX_EVENTS_PER_CLIP {
            return Err(TimelineError::LimitExceeded {
                limit: "MAX_EVENTS_PER_CLIP",
                actual: points.len(),
                max: MAX_EVENTS_PER_CLIP,
            });
        }
        let mut clean = Vec::with_capacity(points.len());
        let mut prev_tick: Option<u64> = None;
        for pt in points {
            let p = AutomationPoint::new(pt.tick, pt.value)?;
            if p.tick >= length_ticks {
                return Err(TimelineError::InvalidParameter {
                    field: "points",
                    reason: format!(
                        "automation point tick {} must be < length_ticks {length_ticks}",
                        p.tick
                    ),
                });
            }
            if let Some(prev) = prev_tick {
                if p.tick <= prev {
                    return Err(TimelineError::InvalidParameter {
                        field: "points",
                        reason: format!(
                            "automation ticks must be strictly increasing ({} <= {prev})",
                            p.tick
                        ),
                    });
                }
            }
            prev_tick = Some(p.tick);
            clean.push(p);
        }
        Ok(Self {
            length_ticks,
            points: clean,
        })
    }

    /// Clip length in ticks (`>= 1`).
    #[inline]
    pub fn length_ticks(&self) -> u64 {
        self.length_ticks
    }

    /// Strictly monotonic automation points.
    #[inline]
    pub fn points(&self) -> &[AutomationPoint] {
        &self.points
    }
}

/// Typed immutable source clip payload.
#[derive(Debug, Clone, PartialEq)]
pub enum ClipSourceKind {
    Midi(MidiClip),
    Audio(AudioClip),
    Automation(AutomationClip),
}

impl ClipSourceKind {
    /// Total length of the underlying source buffer in ticks.
    #[inline]
    pub fn length_ticks(&self) -> u64 {
        match self {
            Self::Midi(c) => c.length_ticks(),
            Self::Audio(c) => c.length_ticks(),
            Self::Automation(c) => c.length_ticks(),
        }
    }
}

/// Immutable source clip registered in a [`crate::Timeline`].
#[derive(Debug, Clone, PartialEq)]
pub struct ClipSource {
    pub id: u64,
    pub kind: ClipSourceKind,
}

/// Non-destructive placement of a [`ClipSource`] on a track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipInstance {
    pub clip_id: u64,
    pub source_id: u64,
    pub timeline_start_tick: u64,
    pub timeline_duration_ticks: u64,
    pub source_offset_ticks: u64,
    pub loop_enabled: bool,
    pub loop_start_tick: u64,
    pub loop_length_ticks: u64,
    pub gain: f64,
    pub muted: bool,
}

impl ClipInstance {
    /// Exclusive end tick on the timeline (`timeline_start_tick + timeline_duration_ticks`).
    #[inline]
    pub fn timeline_end_tick(&self) -> Result<u64, TimelineError> {
        self.timeline_start_tick
            .checked_add(self.timeline_duration_ticks)
            .ok_or(TimelineError::ArithmeticOverflow {
                context: "ClipInstance::timeline_end_tick",
            })
    }

    /// Validate gain into `[0.0, MAX_CLIP_GAIN]` and canonicalize `-0.0`/subnormals.
    pub fn validate_gain(gain: f64) -> Result<f64, TimelineError> {
        validate_finite_range("gain", gain, 0.0, MAX_CLIP_GAIN)
    }

    /// Map a timeline tick inside `[timeline_start_tick, timeline_end_tick)` to
    /// the corresponding source buffer tick, honoring `source_offset_ticks` and
    /// optional non-destructive clip-level looping.
    pub fn map_timeline_tick_to_source(
        &self,
        timeline_tick: u64,
        source_length_ticks: u64,
    ) -> Result<Option<u64>, TimelineError> {
        let end = self.timeline_end_tick()?;
        if timeline_tick < self.timeline_start_tick || timeline_tick >= end {
            return Ok(None);
        }
        let rel = timeline_tick - self.timeline_start_tick;
        let raw_src = self
            .source_offset_ticks
            .checked_add(rel)
            .ok_or(TimelineError::ArithmeticOverflow {
                context: "ClipInstance::map_timeline_tick_to_source",
            })?;
        if self.loop_enabled {
            if self.loop_length_ticks == 0 {
                return Err(TimelineError::InvalidParameter {
                    field: "loop_length_ticks",
                    reason: "clip loop_length_ticks must be >= 1".to_string(),
                });
            }
            let loop_end = self
                .loop_start_tick
                .checked_add(self.loop_length_ticks)
                .ok_or(TimelineError::ArithmeticOverflow {
                    context: "ClipInstance loop_end",
                })?;
            if loop_end > source_length_ticks {
                return Err(TimelineError::InvalidParameter {
                    field: "loop_length_ticks",
                    reason: "clip loop region exceeds source length".to_string(),
                });
            }
            if raw_src < self.loop_start_tick {
                Ok(Some(raw_src))
            } else {
                let into_loop = (raw_src - self.loop_start_tick) % self.loop_length_ticks;
                Ok(Some(self.loop_start_tick + into_loop))
            }
        } else if raw_src < source_length_ticks {
            Ok(Some(raw_src))
        } else {
            Ok(None)
        }
    }
}

/// Pure Warrant-bound kernel computing non-destructive clip split geometry.
///
/// Given `(clip_start, clip_duration, source_offset, split_tick)`, verifies:
/// - `clip_duration >= 1`,
/// - `clip_start + clip_duration` does not overflow `u64`,
/// - `clip_start < split_tick < clip_start + clip_duration`,
/// - `source_offset + (split_tick - clip_start)` does not overflow `u64`.
///
/// Returns `Ok((left_duration, right_source_offset))` without mutating any source buffer.
pub fn split_clip_bounds(
    clip_start: u64,
    clip_duration: u64,
    source_offset: u64,
    split_tick: u64,
) -> Result<(u64, u64), TimelineError> {
    if clip_duration == 0 {
        return Err(TimelineError::InvalidParameter {
            field: "clip_duration",
            reason: "clip_duration must be >= 1".to_string(),
        });
    }
    let clip_end = clip_start
        .checked_add(clip_duration)
        .ok_or(TimelineError::ArithmeticOverflow {
            context: "split_clip_bounds clip_end",
        })?;
    if split_tick <= clip_start || split_tick >= clip_end {
        return Err(TimelineError::InvalidParameter {
            field: "split_tick",
            reason: format!(
                "split_tick {split_tick} must lie strictly inside ({clip_start}, {clip_end})"
            ),
        });
    }
    let left_duration = split_tick - clip_start;
    let right_source_offset =
        source_offset
            .checked_add(left_duration)
            .ok_or(TimelineError::ArithmeticOverflow {
                context: "split_clip_bounds right_source_offset",
            })?;
    Ok((left_duration, right_source_offset))
}
