//! Polyphonic subtractive synthesizer (`SubtractiveSynth`) combining dual
//! PolyBLEP oscillators with unison, per-voice stereo ZDF SVF or 24 dB/oct
//! ladder filters, amp + filter ADSR envelopes, LFO modulation, and MPE
//! expression (`velocity`, `aftertouch`, `CC74`, `±96` semitone pitch bend).

use crate::envelope::{AdsrConfig, AdsrEnvelope, Lfo, LfoConfig};
use crate::error::{
    flush_denormal, midi_note_to_hz, validate_block_frames, validate_filter_cutoff,
    validate_midi_channel, validate_midi_note, validate_range, validate_sample_rate,
    validate_unison, validate_unit, validate_voices, SynthError, FILTER_NYQUIST_RATIO,
    MAX_DETUNE_CENTS, MAX_DUTY_CYCLE, MAX_ENV_DEPTH_OCTAVES, MAX_FILTER_DRIVE,
    MAX_LADDER_RESONANCE, MAX_MASTER_GAIN, MAX_OSC_DETUNE_SEMITONES, MAX_SVF_RESONANCE,
    MIN_CUTOFF_HZ, MIN_DUTY_CYCLE, MIN_FILTER_DRIVE,
};
use crate::filter::{FilterMode, LadderFilter, LadderFilterConfig, ZdfSvfConfig, ZdfSvfFilter};
use crate::oscillator::{OscWaveform, PolyBlepOscConfig, PolyBlepOscillator};
use crate::voice::{StealPolicy, VoiceAllocator, VoiceSlot};

/// Selects which resonant filter topology processes each voice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    /// 12 dB/oct Zero-Delay-Feedback State Variable Filter ([`ZdfSvfFilter`]).
    ZdfSvf,
    /// 24 dB/oct 4-pole ZDF Nonlinear Ladder Filter ([`LadderFilter`]).
    Ladder,
}

/// Complete patch and engine configuration for [`SubtractiveSynth`].
#[derive(Debug, Clone, PartialEq)]
pub struct SubtractiveSynthConfig {
    /// Polyphony limit (`1..=MAX_VOICES`).
    pub max_voices: usize,
    /// Voice-stealing policy when polyphony is exhausted.
    pub steal_policy: StealPolicy,
    /// Primary oscillator waveform.
    pub osc1_waveform: OscWaveform,
    /// Primary oscillator PWM duty cycle (`0.05..=0.95`).
    pub osc1_duty_cycle: f64,
    /// Primary oscillator mix level (`0.0..=1.0`).
    pub osc1_level: f64,
    /// Secondary oscillator waveform.
    pub osc2_waveform: OscWaveform,
    /// Secondary oscillator PWM duty cycle (`0.05..=0.95`).
    pub osc2_duty_cycle: f64,
    /// Secondary oscillator coarse/fine detune in semitones (`-24.0..=24.0`).
    pub osc2_detune_semitones: f64,
    /// Secondary oscillator mix level (`0.0..=1.0`).
    pub osc2_level: f64,
    /// Unison voice stack count per oscillator (`1..=MAX_UNISON`).
    pub unison_voices: usize,
    /// Unison detune spread in cents (`0.0..=1200.0`).
    pub unison_detune_cents: f64,
    /// Unison stereo panning width (`0.0..=1.0`).
    pub unison_stereo_spread: f64,
    /// Per-voice filter topology.
    pub filter_kind: FilterKind,
    /// Per-voice filter response mode.
    pub filter_mode: FilterMode,
    /// Base filter cutoff frequency in Hertz (`20.0..=0.45 * sr`).
    pub filter_cutoff_hz: f64,
    /// Filter resonance (`0.0..=0.99` for Ladder, `0.0..=0.995` for ZdfSvf).
    pub filter_resonance: f64,
    /// Filter saturation drive (`0.1..=10.0`).
    pub filter_drive: f64,
    /// Filter envelope modulation depth in octaves (`-8.0..=8.0`).
    pub filter_env_depth_octaves: f64,
    /// Keyboard cutoff tracking amount (`0.0..=1.0`).
    pub filter_key_track: f64,
    /// Per-voice amplitude ADSR envelope.
    pub amp_adsr: AdsrConfig,
    /// Per-voice filter cutoff ADSR envelope.
    pub filter_adsr: AdsrConfig,
    /// Per-voice LFO configuration.
    pub lfo_config: LfoConfig,
    /// LFO pitch modulation depth in semitones (`-24.0..=24.0`).
    pub lfo_pitch_depth_semitones: f64,
    /// LFO filter cutoff modulation depth in octaves (`-8.0..=8.0`).
    pub lfo_cutoff_depth_octaves: f64,
    /// LFO PWM duty-cycle modulation depth (`0.0..=0.45`).
    pub lfo_pwm_depth: f64,
    /// MPE CC#74 brightness cutoff depth in octaves (`-8.0..=8.0`).
    pub cc74_cutoff_octaves: f64,
    /// Aftertouch filter cutoff depth in octaves (`-8.0..=8.0`).
    pub aftertouch_cutoff_octaves: f64,
    /// Aftertouch scaling added to LFO pitch/cutoff modulation (`0.0..=1.0`).
    pub aftertouch_lfo_depth: f64,
    /// Master stereo output gain (`0.0..=2.0`).
    pub master_gain: f64,
    /// Base deterministic seed for noise and LFO S&H across voices.
    pub seed: u64,
}

impl Default for SubtractiveSynthConfig {
    fn default() -> Self {
        Self {
            max_voices: 16,
            steal_policy: StealPolicy::Oldest,
            osc1_waveform: OscWaveform::Saw,
            osc1_duty_cycle: 0.5,
            osc1_level: 0.8,
            osc2_waveform: OscWaveform::Square,
            osc2_duty_cycle: 0.5,
            osc2_detune_semitones: 0.0,
            osc2_level: 0.4,
            unison_voices: 1,
            unison_detune_cents: 10.0,
            unison_stereo_spread: 0.5,
            filter_kind: FilterKind::Ladder,
            filter_mode: FilterMode::Lowpass,
            filter_cutoff_hz: 2000.0,
            filter_resonance: 0.25,
            filter_drive: 1.0,
            filter_env_depth_octaves: 2.0,
            filter_key_track: 0.0,
            amp_adsr: AdsrConfig::default(),
            filter_adsr: AdsrConfig::default(),
            lfo_config: LfoConfig::default(),
            lfo_pitch_depth_semitones: 0.0,
            lfo_cutoff_depth_octaves: 0.0,
            lfo_pwm_depth: 0.0,
            cc74_cutoff_octaves: 2.0,
            aftertouch_cutoff_octaves: 1.5,
            aftertouch_lfo_depth: 0.0,
            master_gain: 0.5,
            seed: 0x5359_4E30_3100_0001,
        }
    }
}

#[derive(Debug, Clone)]
struct SynthVoice {
    osc1: PolyBlepOscillator,
    osc2: PolyBlepOscillator,
    svf_l: ZdfSvfFilter,
    svf_r: ZdfSvfFilter,
    ladder_l: LadderFilter,
    ladder_r: LadderFilter,
    amp_env: AdsrEnvelope,
    filter_env: AdsrEnvelope,
    lfo: Lfo,
}

impl SynthVoice {
    fn new(sr: f64, cfg: &SubtractiveSynthConfig, slot_idx: usize) -> Result<Self, SynthError> {
        let voice_seed = cfg
            .seed
            .wrapping_add((slot_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let osc1 = PolyBlepOscillator::new(
            sr,
            PolyBlepOscConfig {
                waveform: cfg.osc1_waveform,
                freq_hz: 440.0_f64.min(0.45 * sr),
                duty_cycle: cfg.osc1_duty_cycle,
                unison_voices: cfg.unison_voices,
                detune_cents: cfg.unison_detune_cents,
                stereo_spread: cfg.unison_stereo_spread,
                seed: voice_seed,
            },
        )?;
        let osc2 = PolyBlepOscillator::new(
            sr,
            PolyBlepOscConfig {
                waveform: cfg.osc2_waveform,
                freq_hz: 440.0_f64.min(0.45 * sr),
                duty_cycle: cfg.osc2_duty_cycle,
                unison_voices: cfg.unison_voices,
                detune_cents: cfg.unison_detune_cents,
                stereo_spread: cfg.unison_stereo_spread,
                seed: voice_seed ^ 0xA5A5_5A5A_1234_5678,
            },
        )?;
        let svf_res = cfg.filter_resonance.min(MAX_SVF_RESONANCE);
        let ladder_res = cfg.filter_resonance.min(MAX_LADDER_RESONANCE);
        let svf_cfg = ZdfSvfConfig {
            mode: cfg.filter_mode,
            cutoff_hz: cfg.filter_cutoff_hz,
            resonance: svf_res,
            drive: cfg.filter_drive,
        };
        let ladder_cfg = LadderFilterConfig {
            mode: cfg.filter_mode,
            cutoff_hz: cfg.filter_cutoff_hz,
            resonance: ladder_res,
            drive: cfg.filter_drive,
        };
        let svf_l = ZdfSvfFilter::new(sr, svf_cfg.clone())?;
        let svf_r = ZdfSvfFilter::new(sr, svf_cfg)?;
        let ladder_l = LadderFilter::new(sr, ladder_cfg.clone())?;
        let ladder_r = LadderFilter::new(sr, ladder_cfg)?;
        let amp_env = AdsrEnvelope::new(sr, cfg.amp_adsr.clone())?;
        let filter_env = AdsrEnvelope::new(sr, cfg.filter_adsr.clone())?;
        let mut lfo_cfg = cfg.lfo_config.clone();
        lfo_cfg.seed = voice_seed ^ 0x4C46_4F00_0000_0001;
        let lfo = Lfo::new(sr, lfo_cfg)?;
        Ok(Self {
            osc1,
            osc2,
            svf_l,
            svf_r,
            ladder_l,
            ladder_r,
            amp_env,
            filter_env,
            lfo,
        })
    }

    fn trigger(&mut self, was_stolen: bool) {
        if !was_stolen {
            self.osc1.reset();
            self.osc2.reset();
            self.svf_l.reset();
            self.svf_r.reset();
            self.ladder_l.reset();
            self.ladder_r.reset();
            self.lfo.reset();
        }
        self.amp_env.trigger(!was_stolen);
        self.filter_env.trigger(!was_stolen);
    }

    fn release(&mut self) {
        self.amp_env.release();
        self.filter_env.release();
    }

    fn reset(&mut self) {
        self.osc1.reset();
        self.osc2.reset();
        self.svf_l.reset();
        self.svf_r.reset();
        self.ladder_l.reset();
        self.ladder_r.reset();
        self.amp_env.reset();
        self.filter_env.reset();
        self.lfo.reset();
    }
}

/// Deterministic polyphonic subtractive synthesizer (`SYN01`).
#[derive(Debug, Clone)]
pub struct SubtractiveSynth {
    sample_rate_hz: f64,
    config: SubtractiveSynthConfig,
    allocator: VoiceAllocator,
    voices: Vec<SynthVoice>,
}

impl SubtractiveSynth {
    /// Creates a validated [`SubtractiveSynth`] with pre-allocated polyphonic voices.
    pub fn new(sample_rate_hz: f64, config: SubtractiveSynthConfig) -> Result<Self, SynthError> {
        let sr = validate_sample_rate(sample_rate_hz)?;
        validate_config(&config, sr)?;

        let allocator = VoiceAllocator::new(config.max_voices, config.steal_policy)?;
        let mut voices = Vec::with_capacity(config.max_voices);
        for idx in 0..config.max_voices {
            voices.push(SynthVoice::new(sr, &config, idx)?);
        }

        Ok(Self {
            sample_rate_hz: sr,
            config,
            allocator,
            voices,
        })
    }

    /// Returns the configured sample rate in Hertz.
    #[must_use]
    pub const fn sample_rate_hz(&self) -> f64 {
        self.sample_rate_hz
    }

    /// Returns the active synth configuration.
    #[must_use]
    pub const fn config(&self) -> &SubtractiveSynthConfig {
        &self.config
    }

    /// Returns the current number of active sounding voices.
    #[must_use]
    pub fn active_voices(&self) -> usize {
        self.allocator.active_count()
    }

    /// Returns an immutable view of all voice allocation slots.
    #[must_use]
    pub fn voice_slots(&self) -> &[VoiceSlot] {
        self.allocator.slots()
    }

    /// Resets all voices, filters, envelopes, and MPE per-channel expression state.
    pub fn reset(&mut self) {
        self.allocator.reset();
        for v in &mut self.voices {
            v.reset();
        }
    }

    /// Triggers a polyphonic note (`channel in 0..=15`, `note in 0..=127`, `velocity in 0.0..=1.0`).
    ///
    /// A `velocity == 0.0` acts as `note_off(channel, note)` per MIDI convention.
    pub fn note_on(&mut self, channel: u8, note: u8, velocity: f64) -> Result<(), SynthError> {
        validate_midi_channel(channel)?;
        validate_midi_note(note)?;
        validate_unit("velocity", velocity)?;
        if velocity == 0.0 {
            return self.note_off(channel, note);
        }

        let (slot_idx, was_stolen) = self.allocator.allocate(channel, note, velocity)?;
        self.voices[slot_idx].trigger(was_stolen);
        self.allocator
            .set_amp_level(slot_idx, self.voices[slot_idx].amp_env.level())?;
        Ok(())
    }

    /// Releases any held voices matching `(channel, note)`.
    pub fn note_off(&mut self, channel: u8, note: u8) -> Result<(), SynthError> {
        let released = self.allocator.release(channel, note)?;
        for idx in released {
            self.voices[idx].release();
        }
        Ok(())
    }

    /// Releases all held voices into their envelope release stage.
    pub fn all_notes_off(&mut self) {
        for idx in self.allocator.release_all() {
            self.voices[idx].release();
        }
    }

    /// Sets MPE per-channel pitch bend (`-96.0..=96.0` semitones) (**CWE-20**).
    pub fn set_pitch_bend(&mut self, channel: u8, semitones: f64) -> Result<(), SynthError> {
        self.allocator.set_channel_pitch_bend(channel, semitones)
    }

    /// Sets per-channel aftertouch (`0.0..=1.0`) (**CWE-20**).
    pub fn set_aftertouch(&mut self, channel: u8, value: f64) -> Result<(), SynthError> {
        self.allocator.set_channel_aftertouch(channel, value)
    }

    /// Sets polyphonic key aftertouch (`0.0..=1.0`) for `(channel, note)` (**CWE-20**).
    pub fn set_note_aftertouch(
        &mut self,
        channel: u8,
        note: u8,
        value: f64,
    ) -> Result<(), SynthError> {
        self.allocator.set_note_aftertouch(channel, note, value)
    }

    /// Sets MPE CC#74 timbre/slide (`0.0..=1.0`) for `channel` (**CWE-20**).
    pub fn set_cc74(&mut self, channel: u8, value: f64) -> Result<(), SynthError> {
        self.allocator.set_channel_cc74(channel, value)
    }

    /// Renders `left.len()` stereo frames transactionally.
    ///
    /// Never mutates `left`, `right`, or `self` if validation or processing returns an error.
    pub fn render_block(&mut self, left: &mut [f64], right: &mut [f64]) -> Result<(), SynthError> {
        if left.len() != right.len() {
            return Err(SynthError::ShapeMismatch {
                detail: format!("left len {} != right len {}", left.len(), right.len()),
            });
        }
        let frames = validate_block_frames(left.len())?;
        if frames == 0 {
            return Ok(());
        }

        let mut staged = self.clone();
        let mut out_l = Vec::with_capacity(frames);
        let mut out_r = Vec::with_capacity(frames);

        let max_cutoff = (FILTER_NYQUIST_RATIO * staged.sample_rate_hz).max(MIN_CUTOFF_HZ);
        let cfg = &staged.config;
        let max_voices = cfg.max_voices;

        for _ in 0..frames {
            let mut mix_l = 0.0_f64;
            let mut mix_r = 0.0_f64;

            for slot_idx in 0..max_voices {
                let slot = staged.allocator.slots()[slot_idx].clone();
                if !slot.active {
                    continue;
                }

                let voice = &mut staged.voices[slot_idx];
                let amp_val = voice.amp_env.next_sample();
                if voice.amp_env.is_idle() {
                    staged.allocator.mark_idle(slot_idx);
                    continue;
                }
                staged.allocator.set_amp_level(slot_idx, amp_val)?;

                let filt_env_val = voice.filter_env.next_sample();
                let lfo_val = voice.lfo.next_sample();
                let lfo_depth_scale = 1.0 + slot.aftertouch * cfg.aftertouch_lfo_depth;

                let pitch_mod_semi = slot.pitch_bend_semitones
                    + lfo_val * cfg.lfo_pitch_depth_semitones * lfo_depth_scale;
                let f1 = midi_note_to_hz(slot.note, pitch_mod_semi, staged.sample_rate_hz);
                let f2 = midi_note_to_hz(
                    slot.note,
                    pitch_mod_semi + cfg.osc2_detune_semitones,
                    staged.sample_rate_hz,
                );

                let duty1 = (cfg.osc1_duty_cycle + lfo_val * cfg.lfo_pwm_depth)
                    .clamp(MIN_DUTY_CYCLE, MAX_DUTY_CYCLE);
                let duty2 = (cfg.osc2_duty_cycle + lfo_val * cfg.lfo_pwm_depth)
                    .clamp(MIN_DUTY_CYCLE, MAX_DUTY_CYCLE);

                let (o1_l, o1_r) = voice.osc1.render_frame_modulated(f1, duty1);
                let (o2_l, o2_r) = voice.osc2.render_frame_modulated(f2, duty2);

                let osc_l = cfg.osc1_level * o1_l + cfg.osc2_level * o2_l;
                let osc_r = cfg.osc1_level * o1_r + cfg.osc2_level * o2_r;

                let octaves = filt_env_val * cfg.filter_env_depth_octaves
                    + slot.cc74 * cfg.cc74_cutoff_octaves
                    + slot.aftertouch * cfg.aftertouch_cutoff_octaves
                    + lfo_val * cfg.lfo_cutoff_depth_octaves * lfo_depth_scale
                    + cfg.filter_key_track * ((slot.note as f64 - 60.0) / 12.0);
                let eff_cutoff = if octaves.is_finite() {
                    let pow = 2.0_f64.powf(octaves.clamp(-16.0, 16.0));
                    (cfg.filter_cutoff_hz * pow).clamp(MIN_CUTOFF_HZ, max_cutoff)
                } else {
                    cfg.filter_cutoff_hz
                };

                let (flt_l, flt_r) = match cfg.filter_kind {
                    FilterKind::ZdfSvf => {
                        voice.svf_l.set_cutoff_clamped(eff_cutoff);
                        voice.svf_r.set_cutoff_clamped(eff_cutoff);
                        (
                            voice.svf_l.process_sample(osc_l)?,
                            voice.svf_r.process_sample(osc_r)?,
                        )
                    }
                    FilterKind::Ladder => {
                        voice.ladder_l.set_cutoff_clamped(eff_cutoff);
                        voice.ladder_r.set_cutoff_clamped(eff_cutoff);
                        (
                            voice.ladder_l.process_sample(osc_l)?,
                            voice.ladder_r.process_sample(osc_r)?,
                        )
                    }
                };

                let voice_gain = amp_val * slot.velocity;
                mix_l += flt_l * voice_gain;
                mix_r += flt_r * voice_gain;
            }

            out_l.push(flush_denormal(mix_l * cfg.master_gain)?);
            out_r.push(flush_denormal(mix_r * cfg.master_gain)?);
        }

        *self = staged;
        left.copy_from_slice(&out_l);
        right.copy_from_slice(&out_r);
        Ok(())
    }
}

fn validate_config(cfg: &SubtractiveSynthConfig, sr: f64) -> Result<(), SynthError> {
    validate_voices(cfg.max_voices)?;
    validate_range("osc1_duty_cycle", cfg.osc1_duty_cycle, MIN_DUTY_CYCLE, MAX_DUTY_CYCLE)?;
    validate_unit("osc1_level", cfg.osc1_level)?;
    validate_range("osc2_duty_cycle", cfg.osc2_duty_cycle, MIN_DUTY_CYCLE, MAX_DUTY_CYCLE)?;
    validate_range(
        "osc2_detune_semitones",
        cfg.osc2_detune_semitones,
        -MAX_OSC_DETUNE_SEMITONES,
        MAX_OSC_DETUNE_SEMITONES,
    )?;
    validate_unit("osc2_level", cfg.osc2_level)?;
    validate_unison(cfg.unison_voices)?;
    validate_range("unison_detune_cents", cfg.unison_detune_cents, 0.0, MAX_DETUNE_CENTS)?;
    validate_unit("unison_stereo_spread", cfg.unison_stereo_spread)?;
    validate_filter_cutoff(cfg.filter_cutoff_hz, sr)?;
    let max_res = match cfg.filter_kind {
        FilterKind::ZdfSvf => MAX_SVF_RESONANCE,
        FilterKind::Ladder => MAX_LADDER_RESONANCE,
    };
    validate_range("filter_resonance", cfg.filter_resonance, 0.0, max_res)?;
    validate_range("filter_drive", cfg.filter_drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE)?;
    validate_range(
        "filter_env_depth_octaves",
        cfg.filter_env_depth_octaves,
        -MAX_ENV_DEPTH_OCTAVES,
        MAX_ENV_DEPTH_OCTAVES,
    )?;
    validate_unit("filter_key_track", cfg.filter_key_track)?;
    validate_range(
        "lfo_pitch_depth_semitones",
        cfg.lfo_pitch_depth_semitones,
        -MAX_OSC_DETUNE_SEMITONES,
        MAX_OSC_DETUNE_SEMITONES,
    )?;
    validate_range(
        "lfo_cutoff_depth_octaves",
        cfg.lfo_cutoff_depth_octaves,
        -MAX_ENV_DEPTH_OCTAVES,
        MAX_ENV_DEPTH_OCTAVES,
    )?;
    validate_range("lfo_pwm_depth", cfg.lfo_pwm_depth, 0.0, 0.45)?;
    validate_range(
        "cc74_cutoff_octaves",
        cfg.cc74_cutoff_octaves,
        -MAX_ENV_DEPTH_OCTAVES,
        MAX_ENV_DEPTH_OCTAVES,
    )?;
    validate_range(
        "aftertouch_cutoff_octaves",
        cfg.aftertouch_cutoff_octaves,
        -MAX_ENV_DEPTH_OCTAVES,
        MAX_ENV_DEPTH_OCTAVES,
    )?;
    validate_unit("aftertouch_lfo_depth", cfg.aftertouch_lfo_depth)?;
    validate_range("master_gain", cfg.master_gain, 0.0, MAX_MASTER_GAIN)?;
    Ok(())
}
