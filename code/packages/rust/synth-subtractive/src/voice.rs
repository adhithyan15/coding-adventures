//! Deterministic polyphonic voice allocator (`VoiceAllocator`, `StealPolicy`)
//! supporting up to [`crate::MAX_VOICES`] (`64`) voices with MPE per-channel
//! expression metadata.

use crate::error::{
    flush_coeff, validate_midi_channel, validate_midi_note, validate_range, validate_unit,
    validate_voices, SynthError, MAX_PITCH_BEND_SEMITONES,
};

/// Voice stealing policy applied when all polyphonic voice slots are active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StealPolicy {
    /// Steal the earliest triggered active voice (smallest monotonic `age`).
    Oldest,
    /// Steal the voice with the lowest instantaneous amplitude envelope level
    /// (tie-broken by oldest `age`, then lowest slot index).
    Quietest,
    /// Steal the voice playing the lowest MIDI note number
    /// (tie-broken by oldest `age`, then lowest slot index).
    Lowest,
    /// Steal the voice playing the highest MIDI note number
    /// (tie-broken by oldest `age`, then lowest slot index).
    Highest,
}

/// Publicly observable state of an allocated polyphonic voice slot.
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceSlot {
    /// True while the voice is sounding (held or in envelope release).
    pub active: bool,
    /// True while the MIDI key is held (`note_on` without matching `note_off`).
    pub held: bool,
    /// MIDI channel (`0..=15`) for MPE per-channel expression routing.
    pub channel: u8,
    /// MIDI note number (`0..=127`).
    pub note: u8,
    /// Normalized note-on velocity (`0.0..=1.0`).
    pub velocity: f64,
    /// Normalized channel/polyphonic aftertouch (`0.0..=1.0`).
    pub aftertouch: f64,
    /// Normalized MPE CC#74 brightness / slide (`0.0..=1.0`).
    pub cc74: f64,
    /// MPE per-channel pitch bend in semitones (`-96.0..=96.0`).
    pub pitch_bend_semitones: f64,
    /// Current amplitude envelope level (`0.0..=1.0`), updated by the synth engine.
    pub amp_level: f64,
    /// Monotonic trigger sequence number used for deterministic tie-breaking.
    pub age: u64,
}

impl Default for VoiceSlot {
    fn default() -> Self {
        Self {
            active: false,
            held: false,
            channel: 0,
            note: 60,
            velocity: 0.0,
            aftertouch: 0.0,
            cc74: 0.0,
            pitch_bend_semitones: 0.0,
            amp_level: 0.0,
            age: 0,
        }
    }
}

/// Deterministic fixed-capacity polyphonic voice allocator (`1..=MAX_VOICES`).
#[derive(Debug, Clone)]
pub struct VoiceAllocator {
    max_voices: usize,
    steal_policy: StealPolicy,
    slots: Vec<VoiceSlot>,
    next_age: u64,
    channel_bend: [f64; 16],
    channel_aftertouch: [f64; 16],
    channel_cc74: [f64; 16],
}

impl VoiceAllocator {
    /// Creates a new [`VoiceAllocator`] bounded to `max_voices in 1..=MAX_VOICES`.
    pub fn new(max_voices: usize, steal_policy: StealPolicy) -> Result<Self, SynthError> {
        let count = validate_voices(max_voices)?;
        Ok(Self {
            max_voices: count,
            steal_policy,
            slots: vec![VoiceSlot::default(); count],
            next_age: 1,
            channel_bend: [0.0; 16],
            channel_aftertouch: [0.0; 16],
            channel_cc74: [0.0; 16],
        })
    }

    /// Returns the configured maximum voice polyphony.
    #[must_use]
    pub const fn max_voices(&self) -> usize {
        self.max_voices
    }

    /// Returns the active voice-stealing policy.
    #[must_use]
    pub const fn steal_policy(&self) -> StealPolicy {
        self.steal_policy
    }

    /// Updates the voice-stealing policy.
    pub fn set_steal_policy(&mut self, policy: StealPolicy) {
        self.steal_policy = policy;
    }

    /// Returns the number of currently active voices.
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.slots.iter().filter(|s| s.active).count()
    }

    /// Returns an immutable slice of all voice slots.
    #[must_use]
    pub fn slots(&self) -> &[VoiceSlot] {
        &self.slots
    }

    /// Resets all voice slots and per-channel MPE state to defaults.
    pub fn reset(&mut self) {
        for slot in &mut self.slots {
            *slot = VoiceSlot::default();
        }
        self.next_age = 1;
        self.channel_bend = [0.0; 16];
        self.channel_aftertouch = [0.0; 16];
        self.channel_cc74 = [0.0; 16];
    }

    /// Allocates a voice slot for `(channel, note, velocity)`.
    ///
    /// Returns `Ok((slot_index, was_stolen))`:
    /// 1. If an active held voice already owns `(channel, note)`, reuses it (`was_stolen = false`).
    /// 2. Otherwise, claims the lowest-index inactive slot (`was_stolen = false`).
    /// 3. Otherwise, steals a victim strictly according to [`StealPolicy`] (`was_stolen = true`).
    pub fn allocate(
        &mut self,
        channel: u8,
        note: u8,
        velocity: f64,
    ) -> Result<(usize, bool), SynthError> {
        validate_midi_channel(channel)?;
        validate_midi_note(note)?;
        validate_unit("velocity", velocity)?;
        if velocity == 0.0 {
            return Err(SynthError::OutOfRange {
                field: "velocity",
                detail: "allocate requires velocity > 0.0; use release() for note-off".to_string(),
            });
        }

        let age = self.next_age;
        self.next_age = self.next_age.wrapping_add(1);

        if let Some(idx) = self
            .slots
            .iter()
            .position(|s| s.active && s.held && s.channel == channel && s.note == note)
        {
            self.assign_slot(idx, channel, note, velocity, age);
            return Ok((idx, false));
        }

        if let Some(idx) = self.slots.iter().position(|s| !s.active) {
            self.assign_slot(idx, channel, note, velocity, age);
            return Ok((idx, false));
        }

        let victim = self.select_victim();
        self.assign_slot(victim, channel, note, velocity, age);
        Ok((victim, true))
    }

    fn assign_slot(&mut self, idx: usize, channel: u8, note: u8, velocity: f64, age: u64) {
        let ch = channel as usize;
        let slot = &mut self.slots[idx];
        slot.active = true;
        slot.held = true;
        slot.channel = channel;
        slot.note = note;
        slot.velocity = flush_coeff(velocity);
        slot.aftertouch = self.channel_aftertouch[ch];
        slot.cc74 = self.channel_cc74[ch];
        slot.pitch_bend_semitones = self.channel_bend[ch];
        slot.age = age;
    }

    fn select_victim(&self) -> usize {
        let mut best_idx = 0usize;
        for (idx, cand) in self.slots.iter().enumerate().skip(1) {
            let best = &self.slots[best_idx];
            let better = match self.steal_policy {
                StealPolicy::Oldest => cand.age < best.age,
                StealPolicy::Quietest => {
                    if cand.amp_level != best.amp_level {
                        cand.amp_level < best.amp_level
                    } else {
                        cand.age < best.age
                    }
                }
                StealPolicy::Lowest => {
                    if cand.note != best.note {
                        cand.note < best.note
                    } else {
                        cand.age < best.age
                    }
                }
                StealPolicy::Highest => {
                    if cand.note != best.note {
                        cand.note > best.note
                    } else {
                        cand.age < best.age
                    }
                }
            };
            if better {
                best_idx = idx;
            }
        }
        best_idx
    }

    /// Marks any active held voices matching `(channel, note)` as released (`held = false`),
    /// returning the slot indices transitioned to release.
    pub fn release(&mut self, channel: u8, note: u8) -> Result<Vec<usize>, SynthError> {
        validate_midi_channel(channel)?;
        validate_midi_note(note)?;
        let mut released = Vec::new();
        for (idx, slot) in self.slots.iter_mut().enumerate() {
            if slot.active && slot.held && slot.channel == channel && slot.note == note {
                slot.held = false;
                released.push(idx);
            }
        }
        Ok(released)
    }

    /// Marks all currently held voices as released (`held = false`), returning their indices.
    pub fn release_all(&mut self) -> Vec<usize> {
        let mut released = Vec::new();
        for (idx, slot) in self.slots.iter_mut().enumerate() {
            if slot.active && slot.held {
                slot.held = false;
                released.push(idx);
            }
        }
        released
    }

    /// Updates a slot's cached amplitude envelope level (used by [`StealPolicy::Quietest`]).
    #[inline]
    pub fn set_amp_level(&mut self, slot: usize, level: f64) -> Result<(), SynthError> {
        if slot >= self.max_voices {
            return Err(SynthError::OutOfRange {
                field: "slot",
                detail: format!("{slot} >= max_voices {}", self.max_voices),
            });
        }
        let valid = flush_coeff(validate_unit("amp_level", level)?);
        self.slots[slot].amp_level = valid;
        Ok(())
    }

    /// Marks a slot idle once its amplitude envelope finishes releasing.
    #[inline]
    pub fn mark_idle(&mut self, slot: usize) {
        if let Some(s) = self.slots.get_mut(slot) {
            s.active = false;
            s.held = false;
            s.amp_level = 0.0;
        }
    }

    /// Applies MPE per-channel pitch bend (`-96.0..=96.0` semitones) to `channel`
    /// and updates all active voices on `channel`.
    pub fn set_channel_pitch_bend(
        &mut self,
        channel: u8,
        semitones: f64,
    ) -> Result<(), SynthError> {
        validate_midi_channel(channel)?;
        let bend = flush_coeff(validate_range(
            "pitch_bend_semitones",
            semitones,
            -MAX_PITCH_BEND_SEMITONES,
            MAX_PITCH_BEND_SEMITONES,
        )?);
        self.channel_bend[channel as usize] = bend;
        for slot in &mut self.slots {
            if slot.active && slot.channel == channel {
                slot.pitch_bend_semitones = bend;
            }
        }
        Ok(())
    }

    /// Applies per-channel aftertouch (`0.0..=1.0`) to `channel`
    /// and updates all active voices on `channel`.
    pub fn set_channel_aftertouch(&mut self, channel: u8, value: f64) -> Result<(), SynthError> {
        validate_midi_channel(channel)?;
        let at = flush_coeff(validate_unit("aftertouch", value)?);
        self.channel_aftertouch[channel as usize] = at;
        for slot in &mut self.slots {
            if slot.active && slot.channel == channel {
                slot.aftertouch = at;
            }
        }
        Ok(())
    }

    /// Applies polyphonic key aftertouch (`0.0..=1.0`) to active voices matching `(channel, note)`.
    pub fn set_note_aftertouch(
        &mut self,
        channel: u8,
        note: u8,
        value: f64,
    ) -> Result<(), SynthError> {
        validate_midi_channel(channel)?;
        validate_midi_note(note)?;
        let at = flush_coeff(validate_unit("aftertouch", value)?);
        for slot in &mut self.slots {
            if slot.active && slot.channel == channel && slot.note == note {
                slot.aftertouch = at;
            }
        }
        Ok(())
    }

    /// Applies MPE CC#74 timbre/slide (`0.0..=1.0`) to `channel`
    /// and updates all active voices on `channel`.
    pub fn set_channel_cc74(&mut self, channel: u8, value: f64) -> Result<(), SynthError> {
        validate_midi_channel(channel)?;
        let cc = flush_coeff(validate_unit("cc74", value)?);
        self.channel_cc74[channel as usize] = cc;
        for slot in &mut self.slots {
            if slot.active && slot.channel == channel {
                slot.cc74 = cc;
            }
        }
        Ok(())
    }
}
