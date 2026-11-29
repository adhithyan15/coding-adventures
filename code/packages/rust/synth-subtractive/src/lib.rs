//! # `synth-subtractive` (`SYN01`)
//!
//! Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency polyphonic
//! subtractive synthesizer in IEEE-754 `f64`:
//!
//! - **PolyBLEP / PolyBLAMP Oscillators & Unison** ([`PolyBlepOscillator`], [`OscWaveform`]):
//!   `Saw`, `Square` (PWM `0.05..=0.95`), `Triangle`, `Sine`, `SubOsc`, and
//!   deterministic `SplitMix64` `Noise`, with up to [`MAX_UNISON`] (`8`) stereo
//!   unison voices.
//! - **Resonant ZDF SVF & 24 dB/oct Ladder Filters** ([`ZdfSvfFilter`],
//!   [`LadderFilter`], [`FilterMode`]): `Lowpass`, `Highpass`, `Bandpass`,
//!   `Notch`, bounded cutoff (`20.0..=0.45 * sr`), `tanh` saturation, proved
//!   stability on all finite inputs, and FTZ (`1e-30`) denormal flushing.
//! - **Polyphonic Voice Allocator & Synth Engine** ([`VoiceAllocator`],
//!   [`StealPolicy`], [`SubtractiveSynth`]): up to [`MAX_VOICES`] (`64`)
//!   voices, per-voice ADSR (amp + filter), LFO, velocity, aftertouch, MPE
//!   CC#74, `±96` semitone MPE pitch bend, and strictly transactional stereo
//!   `render_block`.

#![forbid(unsafe_code)]

pub mod envelope;
pub mod error;
pub mod filter;
pub mod oscillator;
pub mod synth;
pub mod voice;

pub use envelope::{AdsrConfig, AdsrEnvelope, AdsrStage, Lfo, LfoConfig, LfoWaveform};
pub use error::{
    flush_denormal, validate_block_frames, validate_filter_cutoff, validate_finite,
    validate_midi_channel, validate_midi_note, validate_osc_frequency, validate_range,
    validate_sample_rate, validate_unison, validate_unit, validate_voices, SplitMix64, SynthError,
    FILTER_NYQUIST_RATIO, MAX_ADSR_SECONDS, MAX_BLOCK_FRAMES, MAX_DETUNE_CENTS, MAX_DUTY_CYCLE,
    MAX_ENV_DEPTH_OCTAVES, MAX_FILTER_DRIVE, MAX_LADDER_RESONANCE, MAX_LFO_RATE_HZ,
    MAX_MASTER_GAIN, MAX_MIDI_CHANNEL, MAX_MIDI_NOTE, MAX_OSC_DETUNE_SEMITONES,
    MAX_PITCH_BEND_SEMITONES, MAX_SAMPLE_RATE_HZ, MAX_SVF_RESONANCE, MAX_UNISON, MAX_VOICES,
    MIN_CUTOFF_HZ, MIN_DUTY_CYCLE, MIN_FILTER_DRIVE, MIN_OSC_FREQ_HZ, MIN_SAMPLE_RATE_HZ,
    OSC_NYQUIST_RATIO, SUBNORMAL_THRESHOLD,
};
pub use filter::{FilterMode, LadderFilter, LadderFilterConfig, ZdfSvfConfig, ZdfSvfFilter};
pub use oscillator::{OscWaveform, PolyBlepOscConfig, PolyBlepOscillator};
pub use synth::{FilterKind, SubtractiveSynth, SubtractiveSynthConfig};
pub use voice::{StealPolicy, VoiceAllocator, VoiceSlot};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polyblep_waveforms_are_bounded_and_pwm_changes_duty() {
        let sr = 48_000.0;
        for wf in [
            OscWaveform::Saw,
            OscWaveform::Square,
            OscWaveform::Triangle,
            OscWaveform::Sine,
            OscWaveform::SubOsc,
            OscWaveform::Noise,
        ] {
            let mut osc = PolyBlepOscillator::new(
                sr,
                PolyBlepOscConfig {
                    waveform: wf,
                    freq_hz: 440.0,
                    ..PolyBlepOscConfig::default()
                },
            )
            .unwrap();
            let mut buf = vec![0.0; 1024];
            osc.process_block(&mut buf).unwrap();
            assert!(buf.iter().all(|&s| s.is_finite() && s.abs() <= 1.25));
            assert!(buf.iter().any(|&s| s.abs() > 0.1));
        }

        // PWM duty 0.2 vs 0.8 produces opposite DC mean on Square wave.
        let mut sq_low = PolyBlepOscillator::new(
            sr,
            PolyBlepOscConfig {
                waveform: OscWaveform::Square,
                freq_hz: 200.0,
                duty_cycle: 0.2,
                ..PolyBlepOscConfig::default()
            },
        )
        .unwrap();
        let mut sq_high = PolyBlepOscillator::new(
            sr,
            PolyBlepOscConfig {
                waveform: OscWaveform::Square,
                freq_hz: 200.0,
                duty_cycle: 0.8,
                ..PolyBlepOscConfig::default()
            },
        )
        .unwrap();
        let mut b_low = vec![0.0; 2400];
        let mut b_high = vec![0.0; 2400];
        sq_low.process_block(&mut b_low).unwrap();
        sq_high.process_block(&mut b_high).unwrap();
        let mean_low: f64 = b_low.iter().sum::<f64>() / 2400.0;
        let mean_high: f64 = b_high.iter().sum::<f64>() / 2400.0;
        assert!(mean_low < -0.4 && mean_high > 0.4);
    }

    #[test]
    fn unison_stereo_spread_widens_field() {
        let mut osc = PolyBlepOscillator::new(
            48_000.0,
            PolyBlepOscConfig {
                waveform: OscWaveform::Saw,
                freq_hz: 220.0,
                unison_voices: 8,
                detune_cents: 35.0,
                stereo_spread: 1.0,
                ..PolyBlepOscConfig::default()
            },
        )
        .unwrap();
        let (mut l, mut r) = (vec![0.0; 512], vec![0.0; 512]);
        osc.render_stereo_block(&mut l, &mut r).unwrap();
        let diff_energy: f64 = l.iter().zip(&r).map(|(a, b)| (a - b) * (a - b)).sum();
        assert!(diff_energy > 0.1);
    }

    #[test]
    fn svf_and_ladder_modes_and_passive_decay() {
        let sr = 48_000.0;
        for mode in [
            FilterMode::Lowpass,
            FilterMode::Highpass,
            FilterMode::Bandpass,
            FilterMode::Notch,
        ] {
            let mut svf = ZdfSvfFilter::new(
                sr,
                ZdfSvfConfig {
                    mode,
                    cutoff_hz: 1200.0,
                    resonance: 0.9,
                    drive: 2.0,
                },
            )
            .unwrap();
            let mut ladder = LadderFilter::new(
                sr,
                LadderFilterConfig {
                    mode,
                    cutoff_hz: 1200.0,
                    resonance: 0.9,
                    drive: 2.0,
                },
            )
            .unwrap();
            assert!(svf.g_coeff() >= SUBNORMAL_THRESHOLD);
            assert!(ladder.g_coeff() >= SUBNORMAL_THRESHOLD);

            let mut exc = vec![0.0; 256];
            exc[0] = 1.0;
            let mut out_svf = vec![0.0; 256];
            let mut out_lad = vec![0.0; 256];
            svf.process_block(&exc, &mut out_svf).unwrap();
            ladder.process_block(&exc, &mut out_lad).unwrap();
            assert!(out_svf.iter().all(|s| s.is_finite()));
            assert!(out_lad.iter().all(|s| s.is_finite()));

            // Verify monotonic Lyapunov energy decay of SVF on zero input.
            let mut prev_e = svf.total_energy_sq();
            for _ in 0..128 {
                let _ = svf.process_sample(0.0).unwrap();
                let e = svf.total_energy_sq();
                assert!(e <= prev_e + 1.0e-15);
                prev_e = e;
            }
        }
    }

    #[test]
    fn voice_allocator_steal_policies_deterministic() {
        // Oldest
        let mut alloc = VoiceAllocator::new(2, StealPolicy::Oldest).unwrap();
        assert_eq!(alloc.allocate(0, 60, 0.8).unwrap(), (0, false));
        assert_eq!(alloc.allocate(0, 64, 0.8).unwrap(), (1, false));
        assert_eq!(alloc.allocate(0, 67, 0.8).unwrap(), (0, true));

        // Quietest
        let mut q_alloc = VoiceAllocator::new(2, StealPolicy::Quietest).unwrap();
        q_alloc.allocate(0, 60, 0.8).unwrap();
        q_alloc.allocate(0, 64, 0.8).unwrap();
        q_alloc.set_amp_level(0, 0.9).unwrap();
        q_alloc.set_amp_level(1, 0.1).unwrap();
        assert_eq!(q_alloc.allocate(0, 67, 0.8).unwrap(), (1, true));

        // Lowest
        let mut l_alloc = VoiceAllocator::new(2, StealPolicy::Lowest).unwrap();
        l_alloc.allocate(0, 72, 0.8).unwrap();
        l_alloc.allocate(0, 55, 0.8).unwrap();
        assert_eq!(l_alloc.allocate(0, 60, 0.8).unwrap(), (1, true));

        // Highest
        let mut h_alloc = VoiceAllocator::new(2, StealPolicy::Highest).unwrap();
        h_alloc.allocate(0, 72, 0.8).unwrap();
        h_alloc.allocate(0, 55, 0.8).unwrap();
        assert_eq!(h_alloc.allocate(0, 60, 0.8).unwrap(), (0, true));
    }

    #[test]
    fn subtractive_synth_mpe_and_release_to_idle() {
        let mut synth = SubtractiveSynth::new(
            48_000.0,
            SubtractiveSynthConfig {
                max_voices: 4,
                amp_adsr: AdsrConfig {
                    attack_seconds: 0.0,
                    decay_seconds: 0.01,
                    sustain_level: 0.8,
                    release_seconds: 0.005,
                },
                ..SubtractiveSynthConfig::default()
            },
        )
        .unwrap();

        synth.note_on(0, 60, 0.9).unwrap();
        synth.set_pitch_bend(0, 12.0).unwrap();
        synth.set_cc74(0, 0.75).unwrap();
        synth.set_aftertouch(0, 0.5).unwrap();
        assert_eq!(synth.active_voices(), 1);

        let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
        synth.render_block(&mut l, &mut r).unwrap();
        assert!(l.iter().any(|&x| x.abs() > 1.0e-3));
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));

        synth.note_off(0, 60).unwrap();
        for _ in 0..20 {
            synth.render_block(&mut l, &mut r).unwrap();
        }
        assert_eq!(synth.active_voices(), 0);
    }
}
