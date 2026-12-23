//! Headless piano-roll note representation and `midi-core` SMF / MPE bridge (`AUD09`).

use midi_core::{
    bpm_to_us_per_quarter, mpe_pitch_bend_cents_x1000, semitones_to_pitch_bend_14,
    ChannelMessage, MetaEvent, MidiEvent, MidiEventKind, MidiFile, MidiTrack, MpeConfiguration,
    SmfFormat, TimeDivision, DEFAULT_MPE_BEND_RANGE_SEMITONES, PITCH_BEND_CENTER,
};

use crate::budget::WorkBudget;
use crate::error::{
    validate_bpm, validate_channel, validate_data7, validate_finite_range, validate_ppqn,
    validate_tick, MidiEditError, MAX_EVENTS, MAX_MPE_BEND_RANGE_SEMITONES, MAX_PITCH_BEND_CENTS,
    MAX_TICK,
};
use crate::warrant_ops::{validate_event_budget_nat, validate_midi_note_nat};

/// A single headless piano-roll note with optional per-note MPE expression.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PianoRollNote {
    /// Start position in MIDI ticks (`0..=MAX_TICK`).
    pub start_tick: u64,
    /// Note duration in MIDI ticks (`1..=MAX_TICK`, `start_tick + duration_ticks <= MAX_TICK`).
    pub duration_ticks: u64,
    /// 0-based MIDI channel (`0..=15`).
    pub channel: u8,
    /// MIDI note number (`0..=127`).
    pub note: u8,
    /// MIDI velocity (`0..=127`).
    pub velocity: u8,
    /// Per-note MPE microtonal pitch-bend offset in cents (`[-9600.0, +9600.0]`, FTZ canonicalized).
    pub pitch_bend_cents: f64,
    /// MPE Slide / Timbre (`CC74`) value (`0..=127`, default `64`).
    pub timbre_cc74: u8,
    /// MPE Channel Pressure / Aftertouch value (`0..=127`, default `0`).
    pub pressure: u8,
}

impl PianoRollNote {
    /// Construct and validate a standard 12-TET [`PianoRollNote`] (`pitch_bend_cents = 0.0`,
    /// `timbre_cc74 = 64`, `pressure = 0`).
    pub fn new(
        start_tick: u64,
        duration_ticks: u64,
        channel: u8,
        note: u8,
        velocity: u8,
    ) -> Result<Self, MidiEditError> {
        Self::with_mpe(start_tick, duration_ticks, channel, note, velocity, 0.0, 64, 0)
    }

    /// Construct and validate an expressive MPE [`PianoRollNote`].
    #[allow(clippy::too_many_arguments)]
    pub fn with_mpe(
        start_tick: u64,
        duration_ticks: u64,
        channel: u8,
        note: u8,
        velocity: u8,
        pitch_bend_cents: f64,
        timbre_cc74: u8,
        pressure: u8,
    ) -> Result<Self, MidiEditError> {
        let start_tick = validate_tick("start_tick", start_tick)?;
        if duration_ticks == 0 {
            return Err(MidiEditError::InvalidParameter {
                field: "duration_ticks",
                reason: "note duration_ticks must be >= 1".to_string(),
            });
        }
        let duration_ticks = validate_tick("duration_ticks", duration_ticks)?;
        let end = start_tick
            .checked_add(duration_ticks)
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "note end_tick",
            })?;
        if end > MAX_TICK {
            return Err(MidiEditError::LimitExceeded {
                limit: "MAX_TICK",
                actual: end,
                max: MAX_TICK,
            });
        }
        let _ = validate_midi_note_nat(
            u128::from(note),
            u128::from(velocity),
            u128::from(channel),
        )?;
        let pitch_bend_cents = validate_finite_range(
            "pitch_bend_cents",
            pitch_bend_cents,
            -MAX_PITCH_BEND_CENTS,
            MAX_PITCH_BEND_CENTS,
        )?;
        validate_data7("timbre_cc74", timbre_cc74)?;
        validate_data7("pressure", pressure)?;

        Ok(Self {
            start_tick,
            duration_ticks,
            channel,
            note,
            velocity,
            pitch_bend_cents,
            timbre_cc74,
            pressure,
        })
    }

    /// Validate all fields and end-tick bound of `self`.
    pub fn validate(&self) -> Result<Self, MidiEditError> {
        Self::with_mpe(
            self.start_tick,
            self.duration_ticks,
            self.channel,
            self.note,
            self.velocity,
            self.pitch_bend_cents,
            self.timbre_cc74,
            self.pressure,
        )
    }

    /// Checked note-off tick (`start_tick + duration_ticks`).
    #[inline]
    pub fn end_tick(&self) -> Result<u64, MidiEditError> {
        let end = self
            .start_tick
            .checked_add(self.duration_ticks)
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "PianoRollNote::end_tick",
            })?;
        validate_tick("end_tick", end)
    }

    /// Convert `pitch_bend_cents` to a 14-bit MIDI pitch-bend value (`0..=16_383`)
    /// for `bend_range_semitones` (`1..=96`), delegating to [`midi_core::semitones_to_pitch_bend_14`].
    pub fn pitch_bend_14(&self, bend_range_semitones: u8) -> Result<u16, MidiEditError> {
        let valid = self.validate()?;
        if bend_range_semitones == 0 || bend_range_semitones > MAX_MPE_BEND_RANGE_SEMITONES {
            return Err(MidiEditError::InvalidParameter {
                field: "bend_range_semitones",
                reason: format!(
                    "bend_range_semitones {bend_range_semitones} out of 1..={MAX_MPE_BEND_RANGE_SEMITONES}"
                ),
            });
        }
        let max_cents = f64::from(bend_range_semitones) * 100.0;
        if valid.pitch_bend_cents.abs() > max_cents {
            return Err(MidiEditError::OutOfBounds {
                context: "pitch_bend_cents exceeds MPE bend_range_semitones",
            });
        }
        Ok(semitones_to_pitch_bend_14(
            valid.pitch_bend_cents / 100.0,
            bend_range_semitones,
        )?)
    }
}

/// Validate a slice of notes up front, charging [`WorkBudget`] per note.
pub(crate) fn validate_note_slice(
    notes: &[PianoRollNote],
    budget: &mut WorkBudget,
) -> Result<(), MidiEditError> {
    if notes.len() > MAX_EVENTS {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_EVENTS",
            actual: notes.len() as u64,
            max: MAX_EVENTS as u64,
        });
    }
    budget.check_available(notes.len() as u64)?;
    for note in notes {
        budget.charge(1)?;
        let _ = note.validate()?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TimedChannelMsg {
    abs_tick: u64,
    priority: u8,
    seq: usize,
    msg: ChannelMessage,
}

/// Convert [`PianoRollNote`] slice into a validated [`midi_core::MidiFile`] (SMF Type 0)
/// with `SetTempo` metadata and optional MPE zone initialization.
pub fn notes_to_midi_file(
    notes: &[PianoRollNote],
    ppqn: u16,
    bpm: f64,
    mpe_bend_range_semitones: Option<u8>,
    budget: &mut WorkBudget,
) -> Result<MidiFile, MidiEditError> {
    let ppqn = validate_ppqn(ppqn)?;
    let bpm = validate_bpm(bpm)?;
    let us_per_quarter = bpm_to_us_per_quarter(bpm)?;
    validate_note_slice(notes, budget)?;

    let bend_range = mpe_bend_range_semitones.unwrap_or(DEFAULT_MPE_BEND_RANGE_SEMITONES);
    if bend_range == 0 || bend_range > MAX_MPE_BEND_RANGE_SEMITONES {
        return Err(MidiEditError::InvalidParameter {
            field: "mpe_bend_range_semitones",
            reason: format!("bend range {bend_range} out of 1..={MAX_MPE_BEND_RANGE_SEMITONES}"),
        });
    }

    // Worst case per note: PitchBend + CC74 + ChannelPressure + NoteOn + NoteOff = 5 events.
    // MPE setup: 3 MCM CCs on master ch 0 + 5 RPN 0x0000/null CCs on member ch 1 = 8 events.
    let setup_count = if mpe_bend_range_semitones.is_some() { 8 } else { 0 };
    let max_msg_count = notes
        .len()
        .checked_mul(5)
        .and_then(|v| v.checked_add(setup_count + 2))
        .ok_or(MidiEditError::ArithmeticOverflow {
            context: "notes_to_midi_file event count",
        })?;
    let _ = validate_event_budget_nat(0, max_msg_count as u128)?;

    let mut sorted_notes = budget.alloc_vec::<PianoRollNote>(notes.len(), notes.len() as u64)?;
    for n in notes {
        sorted_notes.push(n.validate()?);
    }
    sorted_notes.sort_by_key(|n| (n.start_tick, n.channel, n.note));

    let mut timed: Vec<TimedChannelMsg> = budget.alloc_vec(max_msg_count, max_msg_count as u64)?;
    let mut seq = 0usize;

    if mpe_bend_range_semitones.is_some() {
        let mpe_cfg = MpeConfiguration::default_lower_15();
        if let Some(lower) = mpe_cfg.lower {
            for msg in MpeConfiguration::encode_mcm_messages(&lower)? {
                timed.push(TimedChannelMsg {
                    abs_tick: 0,
                    priority: 0,
                    seq,
                    msg,
                });
                seq += 1;
            }
        }
        // Emit RPN 0x0000 Pitch Bend Sensitivity on Lower Zone member channel 1
        // followed by RPN null (127, 127) so MpeProcessor matches `bend_range`.
        for (controller, value) in [
            (101_u8, 0_u8),
            (100_u8, 0_u8),
            (6_u8, bend_range),
            (101_u8, 127_u8),
            (100_u8, 127_u8),
        ] {
            timed.push(TimedChannelMsg {
                abs_tick: 0,
                priority: 0,
                seq,
                msg: ChannelMessage::ControlChange {
                    channel: 1,
                    controller,
                    value,
                },
            });
            seq += 1;
        }
    }

    let mut last_bend = [PITCH_BEND_CENTER; 16];
    let mut last_cc74 = [64_u8; 16];
    let mut last_press = [0_u8; 16];

    for v in sorted_notes {
        let end_tick = v.end_tick()?;
        let ch = usize::from(v.channel);
        let bend_14 = v.pitch_bend_14(bend_range)?;
        if mpe_bend_range_semitones.is_some() || bend_14 != last_bend[ch] {
            timed.push(TimedChannelMsg {
                abs_tick: v.start_tick,
                priority: 1,
                seq,
                msg: ChannelMessage::PitchBend {
                    channel: v.channel,
                    value: bend_14,
                },
            });
            last_bend[ch] = bend_14;
            seq += 1;
        }
        if mpe_bend_range_semitones.is_some() || v.timbre_cc74 != last_cc74[ch] {
            timed.push(TimedChannelMsg {
                abs_tick: v.start_tick,
                priority: 2,
                seq,
                msg: ChannelMessage::ControlChange {
                    channel: v.channel,
                    controller: 74,
                    value: v.timbre_cc74,
                },
            });
            last_cc74[ch] = v.timbre_cc74;
            seq += 1;
        }
        if mpe_bend_range_semitones.is_some() || v.pressure != last_press[ch] {
            timed.push(TimedChannelMsg {
                abs_tick: v.start_tick,
                priority: 3,
                seq,
                msg: ChannelMessage::ChannelPressure {
                    channel: v.channel,
                    pressure: v.pressure,
                },
            });
            last_press[ch] = v.pressure;
            seq += 1;
        }
        timed.push(TimedChannelMsg {
            abs_tick: v.start_tick,
            priority: 4,
            seq,
            msg: ChannelMessage::NoteOn {
                channel: v.channel,
                note: v.note,
                velocity: v.velocity,
            },
        });
        seq += 1;
        timed.push(TimedChannelMsg {
            abs_tick: end_tick,
            priority: 0,
            seq,
            msg: ChannelMessage::NoteOff {
                channel: v.channel,
                note: v.note,
                velocity: 0,
            },
        });
        seq += 1;
    }

    if timed.len().saturating_add(2) > MAX_EVENTS {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_EVENTS",
            actual: (timed.len() + 2) as u64,
            max: MAX_EVENTS as u64,
        });
    }

    timed.sort_by_key(|e| (e.abs_tick, e.priority, e.seq));

    let mut events: Vec<MidiEvent> = budget.alloc_vec(timed.len() + 2, timed.len() as u64)?;
    let (tempo_meta_type, tempo_meta_data) = MetaEvent::SetTempo {
        microseconds_per_quarter: us_per_quarter,
    }
    .to_raw()?;
    events.push(MidiEvent::new(
        0,
        MidiEventKind::Meta {
            meta_type: tempo_meta_type,
            data: tempo_meta_data,
        },
    )?);

    let mut prev_tick = 0u64;
    for item in timed {
        let delta_u64 = item.abs_tick - prev_tick;
        let delta = u32::try_from(delta_u64).map_err(|_| MidiEditError::ArithmeticOverflow {
            context: "SMF VLQ delta_ticks exceeds u32",
        })?;
        if delta > midi_core::MAX_VLQ_VALUE {
            return Err(MidiEditError::ArithmeticOverflow {
                context: "SMF VLQ delta_ticks exceeds 28-bit VLQ max",
            });
        }
        events.push(MidiEvent::new(delta, MidiEventKind::Channel(item.msg))?);
        prev_tick = item.abs_tick;
    }
    let (eot_meta_type, eot_meta_data) = MetaEvent::EndOfTrack.to_raw()?;
    events.push(MidiEvent::new(
        0,
        MidiEventKind::Meta {
            meta_type: eot_meta_type,
            data: eot_meta_data,
        },
    )?);

    let track = MidiTrack { events };
    let smf = MidiFile::new(
        SmfFormat::SingleTrack,
        TimeDivision::TicksPerQuarter(ppqn),
        vec![track],
    )?;
    Ok(smf)
}

/// Extract [`PianoRollNote`]s from a [`midi_core::MidiTrack`], pairing NoteOn/NoteOff
/// events per `(channel, note)` and reading MPE pitch-bend, CC74 timbre, and channel pressure.
pub fn midi_track_to_notes(
    track: &MidiTrack,
    bend_range_semitones: u8,
    budget: &mut WorkBudget,
) -> Result<Vec<PianoRollNote>, MidiEditError> {
    if bend_range_semitones == 0 || bend_range_semitones > MAX_MPE_BEND_RANGE_SEMITONES {
        return Err(MidiEditError::InvalidParameter {
            field: "bend_range_semitones",
            reason: format!(
                "bend_range_semitones {bend_range_semitones} out of 1..={MAX_MPE_BEND_RANGE_SEMITONES}"
            ),
        });
    }
    let events = &track.events;
    if events.len() > MAX_EVENTS {
        return Err(MidiEditError::LimitExceeded {
            limit: "MAX_EVENTS",
            actual: events.len() as u64,
            max: MAX_EVENTS as u64,
        });
    }
    budget.check_available(events.len() as u64)?;

    let mut ch_bend = [PITCH_BEND_CENTER; 16];
    let mut ch_cc74 = [64u8; 16];
    let mut ch_press = [0u8; 16];
    // Intrusive O(1) per-(channel, note) LIFO stacks (16 * 128 = 2048 slots)
    // avoiding O(N^2) linear scans on adversarial NoteOn/NoteOff streams.
    let mut slot_head: [Option<usize>; 2048] = [None; 2048];
    let mut ch_active_head: [Option<usize>; 16] = [None; 16];
    let mut active: Vec<(u64, u8, f64, u8, u8)> =
        budget.alloc_vec(events.len(), events.len() as u64)?;
    let mut prev_in_slot: Vec<Option<usize>> = budget.alloc_vec(events.len(), 0)?;
    let mut ch_prev: Vec<Option<usize>> = budget.alloc_vec(events.len(), 0)?;
    let mut ch_next: Vec<Option<usize>> = budget.alloc_vec(events.len(), 0)?;
    let mut notes = budget.alloc_vec::<PianoRollNote>(events.len() / 2 + 1, 0)?;

    let mut abs_tick = 0u64;
    for ev in events {
        abs_tick = abs_tick
            .checked_add(u64::from(ev.delta_ticks))
            .ok_or(MidiEditError::ArithmeticOverflow {
                context: "midi_track_to_notes abs_tick",
            })?;
        validate_tick("abs_tick", abs_tick)?;

        if let MidiEventKind::Channel(ref msg) = ev.kind {
            let msg = *msg;
            match msg {
                ChannelMessage::PitchBend { channel, value } => {
                    validate_channel(channel)?;
                    ch_bend[channel as usize] = value;
                }
                ChannelMessage::ControlChange {
                    channel,
                    controller,
                    value,
                } => {
                    validate_channel(channel)?;
                    validate_data7("value", value)?;
                    if controller == 74 {
                        ch_cc74[channel as usize] = value;
                    }
                }
                ChannelMessage::ChannelPressure { channel, pressure } => {
                    validate_channel(channel)?;
                    validate_data7("pressure", pressure)?;
                    ch_press[channel as usize] = pressure;
                    let mut cur = ch_active_head[channel as usize];
                    while let Some(idx) = cur {
                        budget.charge(1)?;
                        active[idx].4 = pressure;
                        cur = ch_next[idx];
                    }
                }
                ChannelMessage::NoteOn {
                    channel,
                    note,
                    velocity,
                } if velocity > 0 => {
                    validate_channel(channel)?;
                    validate_data7("note", note)?;
                    validate_data7("velocity", velocity)?;
                    let millicents =
                        mpe_pitch_bend_cents_x1000(ch_bend[channel as usize], bend_range_semitones)?;
                    let cents = (millicents as f64) / 1000.0;
                    let slot = usize::from(channel) * 128 + usize::from(note);
                    let idx = active.len();
                    active.push((
                        abs_tick,
                        velocity,
                        cents,
                        ch_cc74[channel as usize],
                        ch_press[channel as usize],
                    ));
                    prev_in_slot.push(slot_head[slot]);
                    slot_head[slot] = Some(idx);

                    let old_head = ch_active_head[channel as usize];
                    ch_prev.push(None);
                    ch_next.push(old_head);
                    if let Some(h) = old_head {
                        ch_prev[h] = Some(idx);
                    }
                    ch_active_head[channel as usize] = Some(idx);
                }
                ChannelMessage::NoteOff { channel, note, .. }
                | ChannelMessage::NoteOn {
                    channel,
                    note,
                    velocity: 0,
                } => {
                    validate_channel(channel)?;
                    validate_data7("note", note)?;
                    let slot = usize::from(channel) * 128 + usize::from(note);
                    if let Some(idx) = slot_head[slot] {
                        slot_head[slot] = prev_in_slot[idx];
                        let p = ch_prev[idx];
                        let n = ch_next[idx];
                        if let Some(pi) = p {
                            ch_next[pi] = n;
                        } else {
                            ch_active_head[channel as usize] = n;
                        }
                        if let Some(ni) = n {
                            ch_prev[ni] = p;
                        }
                        let (start_tick, velocity, cents, cc74, pressure) = active[idx];
                        let dur = abs_tick.saturating_sub(start_tick).max(1);
                        notes.push(PianoRollNote::with_mpe(
                            start_tick, dur, channel, note, velocity, cents, cc74, pressure,
                        )?);
                    }
                }
                _ => {}
            }
        }
    }

    notes.sort_by_key(|n| (n.start_tick, n.channel, n.note));
    Ok(notes)
}
