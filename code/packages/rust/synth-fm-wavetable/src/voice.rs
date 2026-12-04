//! Deterministic polyphonic voice allocator with MPE channel isolation.
//!
//! Enforces `1 <= max_voices <= MAX_VOICES (64)` and tracks per-channel MPE
//! defaults (`channel_bend`, `channel_aftertouch`, `channel_cc74`) inside the
//! allocator so slot reuse never leaks stale MPE state across channels and
//! polyphonic key aftertouch on held notes is never clobbered by new `note_on`
//! events on the same channel.

use crate::error::{
    flush_coeff, flush_denormal, validate_range, validate_unit, SynthError,
    MAX_PITCH_BEND_SEMITONES, MAX_VOICES,
};

/// Voice stealing policy when all voice slots are active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StealPolicy {
    Oldest,
    Quietest,
    Lowest,
    Highest,
}

/// Lifecycle state of an individual voice slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceState {
    Idle,
    Active,
    Releasing,
}

/// Allocation metadata for a single polyphonic voice slot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VoiceSlot {
    pub state: VoiceState,
    pub channel: u8,
    pub note: u8,
    pub velocity: f64,
    pub age: u64,
    pub amp_level: f64,
    pub pitch_bend_semitones: f64,
    pub aftertouch: f64,
    pub cc74: f64,
}

impl Default for VoiceSlot {
    fn default() -> Self {
        Self {
            state: VoiceState::Idle,
            channel: 0,
            note: 0,
            velocity: 0.0,
            age: 0,
            amp_level: 0.0,
            pitch_bend_semitones: 0.0,
            aftertouch: 0.0,
            cc74: 0.5,
        }
    }
}

/// Allocation result returned by [`VoiceAllocator::allocate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllocationOutcome {
    pub slot: usize,
    pub stolen: bool,
}

/// Deterministic polyphonic voice allocator (`1..=64` voices).
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceAllocator {
    max_voices: usize,
    policy: StealPolicy,
    slots: Vec<VoiceSlot>,
    next_age: u64,
    channel_bend: [f64; 16],
    channel_aftertouch: [f64; 16],
    channel_cc74: [f64; 16],
}

impl VoiceAllocator {
    /// Construct a new voice allocator (`1 <= max_voices <= MAX_VOICES`).
    pub fn new(max_voices: usize, policy: StealPolicy) -> Result<Self, SynthError> {
        if max_voices == 0 || max_voices > MAX_VOICES {
            return Err(SynthError::InvalidVoiceCount);
        }
        Ok(Self {
            max_voices,
            policy,
            slots: vec![VoiceSlot::default(); max_voices],
            next_age: 1,
            channel_bend: [0.0; 16],
            channel_aftertouch: [0.0; 16],
            channel_cc74: [0.5; 16],
        })
    }

    /// Copy state from `other` into `self` without reallocating when capacities match.
    pub fn copy_from_existing(&mut self, other: &Self) {
        self.max_voices = other.max_voices;
        self.policy = other.policy;
        self.next_age = other.next_age;
        self.channel_bend = other.channel_bend;
        self.channel_aftertouch = other.channel_aftertouch;
        self.channel_cc74 = other.channel_cc74;
        if self.slots.len() == other.slots.len() {
            self.slots.copy_from_slice(&other.slots);
        } else {
            self.slots.clone_from(&other.slots);
        }
    }

    /// Configured voice capacity (`1..=64`).
    #[must_use]
    pub const fn max_voices(&self) -> usize {
        self.max_voices
    }

    /// Active steal policy.
    #[must_use]
    pub const fn policy(&self) -> StealPolicy {
        self.policy
    }

    /// Update steal policy.
    pub fn set_policy(&mut self, policy: StealPolicy) {
        self.policy = policy;
    }

    /// Read-only slice of all voice slots.
    #[must_use]
    pub fn slots(&self) -> &[VoiceSlot] {
        &self.slots
    }

    /// Number of non-idle voices.
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.slots
            .iter()
            .filter(|s| s.state != VoiceState::Idle)
            .count()
    }

    /// Reset all voice slots and channel MPE defaults.
    pub fn reset(&mut self) {
        for slot in &mut self.slots {
            *slot = VoiceSlot::default();
        }
        self.next_age = 1;
        self.channel_bend = [0.0; 16];
        self.channel_aftertouch = [0.0; 16];
        self.channel_cc74 = [0.5; 16];
    }

    /// Allocate or steal a slot for `(channel, note, velocity)`.
    pub fn allocate(
        &mut self,
        channel: u8,
        note: u8,
        velocity: f64,
    ) -> Result<AllocationOutcome, SynthError> {
        if channel > 15 {
            return Err(SynthError::OutOfRange("midi_channel"));
        }
        if note > 127 {
            return Err(SynthError::OutOfRange("midi_note"));
        }
        let vel = flush_coeff(validate_unit("velocity", velocity)?);

        // Retrigger existing slot for same (channel, note)
        if let Some(idx) = self
            .slots
            .iter()
            .position(|s| s.state != VoiceState::Idle && s.channel == channel && s.note == note)
        {
            self.assign_slot(idx, channel, note, vel);
            return Ok(AllocationOutcome {
                slot: idx,
                stolen: false,
            });
        }

        // First free idle slot
        if let Some(idx) = self
            .slots
            .iter()
            .position(|s| s.state == VoiceState::Idle)
        {
            self.assign_slot(idx, channel, note, vel);
            return Ok(AllocationOutcome {
                slot: idx,
                stolen: false,
            });
        }

        // Prefer stealing a releasing voice before active voices
        let releasing_exists = self
            .slots
            .iter()
            .any(|s| s.state == VoiceState::Releasing);
        let idx = self.pick_steal_candidate(releasing_exists);
        self.assign_slot(idx, channel, note, vel);
        Ok(AllocationOutcome {
            slot: idx,
            stolen: true,
        })
    }

    fn assign_slot(&mut self, idx: usize, channel: u8, note: u8, velocity: f64) {
        let ch = usize::from(channel);
        let age = self.next_age;
        self.next_age = self.next_age.saturating_add(1);

        self.slots[idx] = VoiceSlot {
            state: VoiceState::Active,
            channel,
            note,
            velocity,
            age,
            amp_level: velocity,
            pitch_bend_semitones: self.channel_bend[ch],
            aftertouch: self.channel_aftertouch[ch],
            cc74: self.channel_cc74[ch],
        };
    }

    fn pick_steal_candidate(&self, prefer_releasing: bool) -> usize {
        let mut best_idx = 0_usize;
        let mut found = false;

        for (i, slot) in self.slots.iter().enumerate() {
            if prefer_releasing && slot.state != VoiceState::Releasing {
                continue;
            }
            if !found {
                best_idx = i;
                found = true;
                continue;
            }
            let best = &self.slots[best_idx];
            let better = match self.policy {
                StealPolicy::Oldest => slot.age < best.age,
                StealPolicy::Quietest => {
                    slot.amp_level < best.amp_level
                        || (slot.amp_level == best.amp_level && slot.age < best.age)
                }
                StealPolicy::Lowest => {
                    slot.note < best.note || (slot.note == best.note && slot.age < best.age)
                }
                StealPolicy::Highest => {
                    slot.note > best.note || (slot.note == best.note && slot.age < best.age)
                }
            };
            if better {
                best_idx = i;
            }
        }
        best_idx
    }

    /// Mark active voices matching `(channel, note)` as releasing. Returns matching slot indices.
    pub fn release_note(&mut self, channel: u8, note: u8) -> Result<usize, SynthError> {
        if channel > 15 {
            return Err(SynthError::OutOfRange("midi_channel"));
        }
        if note > 127 {
            return Err(SynthError::OutOfRange("midi_note"));
        }
        let mut count = 0_usize;
        for slot in &mut self.slots {
            if slot.state == VoiceState::Active && slot.channel == channel && slot.note == note {
                slot.state = VoiceState::Releasing;
                count += 1;
            }
        }
        Ok(count)
    }

    /// Update instantaneous envelope level on slot for `StealPolicy::Quietest`.
    pub fn set_amp_level(&mut self, slot: usize, level: f64) -> Result<(), SynthError> {
        if slot >= self.max_voices {
            return Err(SynthError::OutOfRange("voice_slot"));
        }
        let clean = flush_coeff(validate_unit("amp_level", level)?);
        self.slots[slot].amp_level = clean;
        Ok(())
    }

    /// Mark a slot as idle when its envelopes finish releasing.
    pub fn mark_idle(&mut self, slot: usize) -> Result<(), SynthError> {
        if slot >= self.max_voices {
            return Err(SynthError::OutOfRange("voice_slot"));
        }
        self.slots[slot].state = VoiceState::Idle;
        self.slots[slot].amp_level = 0.0;
        Ok(())
    }

    /// Set channel pitch bend in semitones (`-96.0..=96.0`).
    pub fn set_channel_pitch_bend(
        &mut self,
        channel: u8,
        semitones: f64,
    ) -> Result<(), SynthError> {
        if channel > 15 {
            return Err(SynthError::OutOfRange("midi_channel"));
        }
        let bend = flush_denormal(validate_range(
            "pitch_bend_semitones",
            semitones,
            -MAX_PITCH_BEND_SEMITONES,
            MAX_PITCH_BEND_SEMITONES,
        )?);
        self.channel_bend[usize::from(channel)] = bend;
        for slot in &mut self.slots {
            if slot.state != VoiceState::Idle && slot.channel == channel {
                slot.pitch_bend_semitones = bend;
            }
        }
        Ok(())
    }

    /// Set channel-wide aftertouch (`0.0..=1.0`).
    pub fn set_channel_aftertouch(&mut self, channel: u8, value: f64) -> Result<(), SynthError> {
        if channel > 15 {
            return Err(SynthError::OutOfRange("midi_channel"));
        }
        let at = flush_coeff(validate_unit("aftertouch", value)?);
        self.channel_aftertouch[usize::from(channel)] = at;
        for slot in &mut self.slots {
            if slot.state != VoiceState::Idle && slot.channel == channel {
                slot.aftertouch = at;
            }
        }
        Ok(())
    }

    /// Set polyphonic key aftertouch for `(channel, note)` without disturbing other notes.
    pub fn set_note_aftertouch(
        &mut self,
        channel: u8,
        note: u8,
        value: f64,
    ) -> Result<(), SynthError> {
        if channel > 15 {
            return Err(SynthError::OutOfRange("midi_channel"));
        }
        if note > 127 {
            return Err(SynthError::OutOfRange("midi_note"));
        }
        let at = flush_coeff(validate_unit("aftertouch", value)?);
        for slot in &mut self.slots {
            if slot.state != VoiceState::Idle && slot.channel == channel && slot.note == note {
                slot.aftertouch = at;
            }
        }
        Ok(())
    }

    /// Set channel CC74 brightness / morph controller (`0.0..=1.0`).
    pub fn set_channel_cc74(&mut self, channel: u8, value: f64) -> Result<(), SynthError> {
        if channel > 15 {
            return Err(SynthError::OutOfRange("midi_channel"));
        }
        let cc = flush_coeff(validate_unit("cc74", value)?);
        self.channel_cc74[usize::from(channel)] = cc;
        for slot in &mut self.slots {
            if slot.state != VoiceState::Idle && slot.channel == channel {
                slot.cc74 = cc;
            }
        }
        Ok(())
    }
}
