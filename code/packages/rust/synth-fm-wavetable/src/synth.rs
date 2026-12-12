//! Hybrid 6-Operator FM & Mip-Mapped Wavetable Polyphonic Synthesizer.
//!
//! Combines [`FmVoice`] and [`WavetableVoiceState`] inside each polyphonic voice
//! slot with per-voice LFO, master/modulation envelopes, MPE expression routing,
//! and strictly transactional, zero-allocation [`FmWavetableSynth::render_block`].

use crate::envelope::{Lfo, LfoConfig, OperatorEnvelope, OperatorEnvelopeConfig};
use crate::error::{
    flush_denormal, midi_note_to_hz, safe_tanh, validate_bipolar, validate_block_buffers,
    validate_range, validate_sample_rate, validate_unit, SynthError, DEFAULT_FRAME_LEN,
    MAX_BLOCK_SAMPLES, MAX_MASTER_GAIN, MAX_VOICES,
};
use crate::fm::{FmPatchConfig, FmVoice};
use crate::voice::{StealPolicy, VoiceAllocator, VoiceSlot, VoiceState};
use crate::wavetable::{WavetableBank, WavetableConfig, WavetableVoiceState};

/// Top-level synthesizer configuration (`SYN02`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SynthConfig {
    /// Maximum polyphony (`1..=64`).
    pub max_voices: usize,
    /// Voice stealing policy.
    pub steal_policy: StealPolicy,
    /// Mix gain of the 6-operator FM engine (`0.0..=1.0`).
    pub fm_mix: f64,
    /// Mix gain of the mip-mapped wavetable engine (`0.0..=1.0`).
    pub wt_mix: f64,
    /// Master output gain (`0.0..=2.0`).
    pub master_gain: f64,
    /// Apply soft `tanh` limiting on master stereo outputs.
    pub soft_clip: bool,
    /// 6-operator FM patch configuration.
    pub fm_patch: FmPatchConfig,
    /// Wavetable oscillator and shaper configuration.
    pub wavetable: WavetableConfig,
    /// Voice master amplitude envelope (used for wavetable & overall voice gating).
    pub amp_envelope: OperatorEnvelopeConfig,
    /// Voice modulation envelope (routes to wavetable position & FM index).
    pub mod_envelope: OperatorEnvelopeConfig,
    /// Per-voice LFO configuration.
    pub lfo: LfoConfig,
    /// LFO depth to pitch in semitones (`0.0..=24.0`).
    pub lfo_to_pitch_semitones: f64,
    /// LFO depth to wavetable frame position (`-1.0..=1.0`).
    pub lfo_to_wt_pos: f64,
    /// LFO depth to FM modulation index scale (`0.0..=2.0`).
    pub lfo_to_fm_index: f64,
    /// Mod-envelope depth to wavetable frame position (`-1.0..=1.0`).
    pub mod_env_to_wt_pos: f64,
    /// Mod-envelope depth to FM modulation index scale (`0.0..=2.0`).
    pub mod_env_to_fm_index: f64,
    /// MPE CC74 (`0..1`, centered at `0.5`) depth to wavetable frame position (`-1.0..=1.0`).
    pub cc74_to_wt_pos: f64,
    /// Aftertouch (`0..1`) depth to FM modulation index scale (`0.0..=2.0`).
    pub aftertouch_to_fm_index: f64,
}

impl Default for SynthConfig {
    fn default() -> Self {
        Self {
            max_voices: 16,
            steal_policy: StealPolicy::Oldest,
            fm_mix: 0.7,
            wt_mix: 0.5,
            master_gain: 0.8,
            soft_clip: true,
            fm_patch: FmPatchConfig::default(),
            wavetable: WavetableConfig::default(),
            amp_envelope: OperatorEnvelopeConfig::adsr(0.005, 0.2, 0.8, 0.25),
            mod_envelope: OperatorEnvelopeConfig::adsr(0.01, 0.4, 0.2, 0.3),
            lfo: LfoConfig::default(),
            lfo_to_pitch_semitones: 0.0,
            lfo_to_wt_pos: 0.0,
            lfo_to_fm_index: 0.0,
            mod_env_to_wt_pos: 0.25,
            mod_env_to_fm_index: 0.0,
            cc74_to_wt_pos: 0.5,
            aftertouch_to_fm_index: 0.5,
        }
    }
}

impl SynthConfig {
    /// Validate every synthesizer parameter and nested engine config.
    pub fn validate(&self) -> Result<(), SynthError> {
        if self.max_voices == 0 || self.max_voices > MAX_VOICES {
            return Err(SynthError::InvalidVoiceCount);
        }
        validate_unit("fm_mix", self.fm_mix)?;
        validate_unit("wt_mix", self.wt_mix)?;
        validate_range("master_gain", self.master_gain, 0.0, MAX_MASTER_GAIN)?;
        self.fm_patch.validate()?;
        self.wavetable.validate()?;
        self.amp_envelope.validate()?;
        self.mod_envelope.validate()?;
        self.lfo.validate()?;
        validate_range(
            "lfo_to_pitch_semitones",
            self.lfo_to_pitch_semitones,
            0.0,
            24.0,
        )?;
        validate_bipolar("lfo_to_wt_pos", self.lfo_to_wt_pos)?;
        validate_range("lfo_to_fm_index", self.lfo_to_fm_index, 0.0, 2.0)?;
        validate_bipolar("mod_env_to_wt_pos", self.mod_env_to_wt_pos)?;
        validate_range("mod_env_to_fm_index", self.mod_env_to_fm_index, 0.0, 2.0)?;
        validate_bipolar("cc74_to_wt_pos", self.cc74_to_wt_pos)?;
        validate_range(
            "aftertouch_to_fm_index",
            self.aftertouch_to_fm_index,
            0.0,
            2.0,
        )?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct SynthVoice {
    fm: FmVoice,
    wt: WavetableVoiceState,
    amp_env: OperatorEnvelope,
    mod_env: OperatorEnvelope,
    lfo: Lfo,
}

impl SynthVoice {
    fn new(sample_rate_hz: f64, cfg: &SynthConfig) -> Result<Self, SynthError> {
        Ok(Self {
            fm: FmVoice::new(sample_rate_hz, &cfg.fm_patch)?,
            wt: WavetableVoiceState::new(sample_rate_hz)?,
            amp_env: OperatorEnvelope::new(sample_rate_hz, cfg.amp_envelope)?,
            mod_env: OperatorEnvelope::new(sample_rate_hz, cfg.mod_envelope)?,
            lfo: Lfo::new(sample_rate_hz, cfg.lfo)?,
        })
    }

    fn apply_config(&mut self, sample_rate_hz: f64, cfg: &SynthConfig) -> Result<(), SynthError> {
        self.fm.apply_patch(sample_rate_hz, &cfg.fm_patch)?;
        self.wt.set_sample_rate(sample_rate_hz)?;
        self.amp_env.set_sample_rate(sample_rate_hz)?;
        self.amp_env.set_config(cfg.amp_envelope)?;
        self.mod_env.set_sample_rate(sample_rate_hz)?;
        self.mod_env.set_config(cfg.mod_envelope)?;
        self.lfo.set_config(cfg.lfo)?;
        Ok(())
    }

    fn note_on(&mut self, note: u8, cfg: &SynthConfig) {
        self.fm.note_on(note, &cfg.fm_patch);
        self.wt.note_on(cfg.wavetable.unison_voices);
        let _ = self.amp_env.set_config(cfg.amp_envelope);
        let _ = self.mod_env.set_config(cfg.mod_envelope);
        self.amp_env.trigger(note, 0.0);
        self.mod_env.trigger(note, 0.0);
        self.lfo.trigger();
    }

    fn note_off(&mut self) {
        self.fm.note_off();
        self.amp_env.release();
        self.mod_env.release();
    }

    fn reset(&mut self) {
        self.fm.reset();
        self.wt.reset();
        self.amp_env.reset();
        self.mod_env.reset();
        self.lfo.trigger();
    }

    fn is_active(&self) -> bool {
        self.amp_env.is_active() || self.fm.is_active()
    }
}

/// Polyphonic 6-Operator FM & Mip-Mapped Wavetable Synthesizer.
#[derive(Debug, Clone)]
pub struct FmWavetableSynth {
    sample_rate_hz: f64,
    config: SynthConfig,
    bank: WavetableBank,
    allocator: VoiceAllocator,
    voices: Vec<SynthVoice>,
    // Pre-allocated staging buffers so `render_block` is strictly allocation-free
    // and failure-atomic (roll back without modifying caller buffers or synth state).
    staging_allocator: VoiceAllocator,
    staging_voices: Vec<SynthVoice>,
    staging_left: Vec<f64>,
    staging_right: Vec<f64>,
}

impl FmWavetableSynth {
    /// Construct a synth with the default 4-frame basic shapes wavetable (`frame_len = 2048`).
    pub fn new(sample_rate_hz: f64, config: SynthConfig) -> Result<Self, SynthError> {
        let bank = WavetableBank::basic_shapes(DEFAULT_FRAME_LEN)?;
        Self::with_wavetable(sample_rate_hz, config, bank)
    }

    /// Construct a synth with a custom validated [`WavetableBank`].
    pub fn with_wavetable(
        sample_rate_hz: f64,
        config: SynthConfig,
        bank: WavetableBank,
    ) -> Result<Self, SynthError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        config.validate()?;

        let allocator = VoiceAllocator::new(config.max_voices, config.steal_policy)?;
        let staging_allocator = VoiceAllocator::new(config.max_voices, config.steal_policy)?;

        let mut voices = Vec::with_capacity(config.max_voices);
        let mut staging_voices = Vec::with_capacity(config.max_voices);
        for _ in 0..config.max_voices {
            let v = SynthVoice::new(sr, &config)?;
            voices.push(v);
            staging_voices.push(v);
        }

        Ok(Self {
            sample_rate_hz: sr,
            config,
            bank,
            allocator,
            voices,
            staging_allocator,
            staging_voices,
            staging_left: vec![0.0_f64; MAX_BLOCK_SAMPLES],
            staging_right: vec![0.0_f64; MAX_BLOCK_SAMPLES],
        })
    }

    /// Configured sample rate in Hz.
    #[must_use]
    pub const fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Read-only access to the active configuration.
    #[must_use]
    pub const fn config(&self) -> &SynthConfig {
        &self.config
    }

    /// Read-only access to the loaded wavetable bank.
    #[must_use]
    pub const fn wavetable_bank(&self) -> &WavetableBank {
        &self.bank
    }

    /// Replace the active wavetable bank.
    pub fn set_wavetable_bank(&mut self, bank: WavetableBank) {
        self.bank = bank;
    }

    /// Update configuration (preserving `max_voices`, validated before applying).
    pub fn set_config(&mut self, mut config: SynthConfig) -> Result<(), SynthError> {
        config.validate()?;
        if config.max_voices != self.config.max_voices {
            return Err(SynthError::InvalidVoiceCount);
        }
        for v in &mut self.voices {
            v.apply_config(self.sample_rate_hz, &config)?;
        }
        self.allocator.set_policy(config.steal_policy);
        config.max_voices = self.config.max_voices;
        self.config = config;
        Ok(())
    }

    /// Read-only view of voice allocator slots.
    #[must_use]
    pub fn voice_slots(&self) -> &[VoiceSlot] {
        self.allocator.slots()
    }

    /// Number of currently non-idle voices.
    #[must_use]
    pub fn active_voice_count(&self) -> usize {
        self.allocator.active_count()
    }

    /// Reset all voices and MPE channel states.
    pub fn reset(&mut self) {
        self.allocator.reset();
        for v in &mut self.voices {
            v.reset();
        }
    }

    /// Trigger a MIDI note-on (`channel in 0..16`, `note in 0..128`, `velocity in [0.0, 1.0]`).
    pub fn note_on(&mut self, channel: u8, note: u8, velocity: f64) -> Result<usize, SynthError> {
        let outcome = self.allocator.allocate(channel, note, velocity)?;
        self.voices[outcome.slot].note_on(note, &self.config);
        Ok(outcome.slot)
    }

    /// Trigger note-off for `(channel, note)`.
    pub fn note_off(&mut self, channel: u8, note: u8) -> Result<usize, SynthError> {
        let released = self.allocator.release_note(channel, note)?;
        if released > 0 {
            for (idx, slot) in self.allocator.slots().iter().enumerate() {
                if slot.state == VoiceState::Releasing
                    && slot.channel == channel
                    && slot.note == note
                {
                    self.voices[idx].note_off();
                }
            }
        }
        Ok(released)
    }

    /// Set channel pitch bend in semitones (`-96.0..=96.0`).
    pub fn set_pitch_bend(&mut self, channel: u8, semitones: f64) -> Result<(), SynthError> {
        self.allocator.set_channel_pitch_bend(channel, semitones)
    }

    /// Set channel aftertouch (`0.0..=1.0`).
    pub fn set_channel_aftertouch(&mut self, channel: u8, value: f64) -> Result<(), SynthError> {
        self.allocator.set_channel_aftertouch(channel, value)
    }

    /// Set polyphonic key aftertouch (`0.0..=1.0`) for `(channel, note)`.
    pub fn set_note_aftertouch(
        &mut self,
        channel: u8,
        note: u8,
        value: f64,
    ) -> Result<(), SynthError> {
        self.allocator.set_note_aftertouch(channel, note, value)
    }

    /// Set channel CC74 brightness / morph (`0.0..=1.0`).
    pub fn set_cc74(&mut self, channel: u8, value: f64) -> Result<(), SynthError> {
        self.allocator.set_channel_cc74(channel, value)
    }

    /// Render a stereo audio block (`1..=MAX_BLOCK_SAMPLES`) transactionally with zero allocations.
    ///
    /// On error, neither `left`/`right` nor internal synth state is modified.
    pub fn render_block(&mut self, left: &mut [f64], right: &mut [f64]) -> Result<(), SynthError> {
        let n = validate_block_buffers(left, right)?;

        // Stage allocator and voice states without heap allocation.
        self.staging_allocator.copy_from_existing(&self.allocator);
        self.staging_voices.copy_from_slice(&self.voices);

        let cfg = &self.config;
        let bank = &self.bank;
        let max_v = self.staging_allocator.max_voices();

        for i in 0..n {
            let mut mix_l = 0.0_f64;
            let mut mix_r = 0.0_f64;

            for slot_idx in 0..max_v {
                let slot = self.staging_allocator.slots()[slot_idx];
                if slot.state == VoiceState::Idle {
                    continue;
                }

                let voice = &mut self.staging_voices[slot_idx];
                let amp_env_val = voice.amp_env.next_sample();
                let mod_env_val = voice.mod_env.next_sample();
                let lfo_val = voice.lfo.next_sample();

                let total_bend = slot.pitch_bend_semitones + lfo_val * cfg.lfo_to_pitch_semitones;
                let note_hz = midi_note_to_hz(slot.note, total_bend);

                let wt_pos_offset = lfo_val * cfg.lfo_to_wt_pos
                    + mod_env_val * cfg.mod_env_to_wt_pos
                    + (slot.cc74 - 0.5) * 2.0 * cfg.cc74_to_wt_pos;

                let fm_mod_scale = (1.0
                    + lfo_val * cfg.lfo_to_fm_index
                    + mod_env_val * cfg.mod_env_to_fm_index
                    + slot.aftertouch * cfg.aftertouch_to_fm_index)
                    .clamp(0.0, 4.0);

                let fm_sample = if cfg.fm_mix > 0.0 {
                    voice
                        .fm
                        .process_sample(note_hz, slot.velocity, fm_mod_scale, &cfg.fm_patch)
                } else {
                    0.0
                };

                let (wt_l, wt_r) = if cfg.wt_mix > 0.0 {
                    voice
                        .wt
                        .process_sample(bank, &cfg.wavetable, note_hz, wt_pos_offset)
                } else {
                    (0.0, 0.0)
                };

                let wt_amp = amp_env_val * slot.velocity;
                let voice_l = cfg.fm_mix * fm_sample + cfg.wt_mix * wt_l * wt_amp;
                let voice_r = cfg.fm_mix * fm_sample + cfg.wt_mix * wt_r * wt_amp;
                if !voice_l.is_finite() || !voice_r.is_finite() {
                    return Err(SynthError::NonFiniteOutput);
                }

                mix_l += voice_l;
                mix_r += voice_r;
                if !mix_l.is_finite() || !mix_r.is_finite() {
                    return Err(SynthError::NonFiniteOutput);
                }

                let fm_env_lvl = if cfg.fm_mix > 0.0 {
                    voice.fm.carrier_envelope_level(&cfg.fm_patch) * slot.velocity
                } else {
                    0.0
                };
                let mix_sum = cfg.fm_mix + cfg.wt_mix;
                let combined_level = if mix_sum > 0.0 {
                    ((cfg.fm_mix * fm_env_lvl + cfg.wt_mix * wt_amp) / mix_sum).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let _ = self.staging_allocator.set_amp_level(slot_idx, combined_level);

                let still_active = (cfg.wt_mix > 0.0 && voice.amp_env.is_active())
                    || (cfg.fm_mix > 0.0 && voice.fm.is_active());
                if (slot.state == VoiceState::Releasing && !still_active) || !voice.is_active() {
                    let _ = self.staging_allocator.mark_idle(slot_idx);
                    voice.reset();
                }
            }

            let pre_master_l = mix_l * cfg.master_gain;
            let pre_master_r = mix_r * cfg.master_gain;
            if !pre_master_l.is_finite() || !pre_master_r.is_finite() {
                return Err(SynthError::NonFiniteOutput);
            }

            let (out_l, out_r) = if cfg.soft_clip {
                (safe_tanh(pre_master_l), safe_tanh(pre_master_r))
            } else {
                (flush_denormal(pre_master_l), flush_denormal(pre_master_r))
            };

            if !out_l.is_finite() || !out_r.is_finite() {
                return Err(SynthError::NonFiniteOutput);
            }

            self.staging_left[i] = out_l;
            self.staging_right[i] = out_r;
        }

        // Commit state and copy validated audio block to caller buffers.
        left.copy_from_slice(&self.staging_left[..n]);
        right.copy_from_slice(&self.staging_right[..n]);
        self.allocator.copy_from_existing(&self.staging_allocator);
        self.voices.copy_from_slice(&self.staging_voices);
        Ok(())
    }
}
