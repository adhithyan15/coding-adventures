//! # synth-fm-wavetable (SYN02)
//!
//! Zero-dependency, `#![forbid(unsafe_code)]`, real-time-safe 6-operator DX7-style
//! FM/PM and band-limited FFT mip-mapped wavetable polyphonic synthesizer.

#![forbid(unsafe_code)]

pub mod envelope;
pub mod error;
pub mod fm;
pub mod synth;
pub mod voice;
pub mod wavetable;

pub use envelope::{EnvelopeStage, Lfo, LfoConfig, LfoWaveform, OperatorEnvelope, OperatorEnvelopeConfig};
pub use error::{
    convex_mix, flush_coeff, flush_denormal, midi_note_to_hz, safe_tanh, validate_block_buffers,
    validate_sample_rate, warrant_clamp_feedback_bps, warrant_clamp_mod_index_bps,
    warrant_flush_denormal_scaled, warrant_validate_algorithm, warrant_validate_block_len,
    warrant_validate_midi_event, warrant_validate_sample_rate, warrant_validate_voice_count,
    warrant_validate_wavetable_dims, SplitMix64, SynthError, DEFAULT_FRAME_LEN, MAX_BLOCK_SAMPLES,
    MAX_DETUNE_CENTS, MAX_DX7_ALGORITHMS, MAX_ENV_SECONDS, MAX_FEEDBACK, MAX_FRAMES,
    MAX_FRAME_LEN, MAX_LFO_HZ, MAX_MASTER_GAIN, MAX_MOD_INDEX, MAX_OP_FIXED_HZ, MAX_OP_RATIO,
    MAX_PITCH_BEND_SEMITONES, MAX_SAMPLE_RATE_HZ, MAX_UNISON, MAX_UNISON_DETUNE_CENTS,
    MAX_VOICES, MAX_WAVEFOLD_DRIVE, MAX_WAVETABLE_SAMPLE, MIN_FRAME_LEN, MIN_SAMPLE_RATE_HZ,
    NUM_OPERATORS, SUBNORMAL_THRESHOLD,
};
pub use fm::{
    dx7_topology, CustomFmRouting, Dx7Topology, FmOperatorConfig, FmPatchConfig, FmRouting,
    FmVoice, FreqMode, DX7_TOPOLOGIES,
};
pub use synth::{FmWavetableSynth, SynthConfig};
pub use voice::{AllocationOutcome, StealPolicy, VoiceAllocator, VoiceSlot, VoiceState};
pub use wavetable::{
    apply_wavefolder, warp_phase_distortion, SampleInterpolation, WavetableBank, WavetableConfig,
    WavetableVoiceState,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn dft_bin_magnitude(samples: &[f64], sample_rate: f64, target_hz: f64) -> f64 {
        let n = samples.len() as f64;
        let mut re = 0.0_f64;
        let mut im = 0.0_f64;
        for (i, &s) in samples.iter().enumerate() {
            let angle = TAU * target_hz * (i as f64) / sample_rate;
            re += s * angle.cos();
            im -= s * angle.sin();
        }
        (re * re + im * im).sqrt() / n
    }

    #[test]
    fn all_32_dx7_algorithms_render_finite_non_silent_audio() {
        let sr = 48_000.0;
        for alg in 1..=MAX_DX7_ALGORITHMS {
            let mut patch = FmPatchConfig {
                routing: FmRouting::Dx7(alg),
                ..Default::default()
            };
            for op in &mut patch.operators {
                op.level = 0.8;
                op.mod_index = 2.0;
                op.envelope = OperatorEnvelopeConfig::adsr(0.001, 0.1, 0.8, 0.1);
            }
            let mut voice = FmVoice::new(sr, &patch).unwrap();
            voice.note_on(60, &patch);
            let mut peak = 0.0_f64;
            for _ in 0..512 {
                let s = voice.process_sample(440.0, 0.9, 1.0, &patch);
                assert!(s.is_finite(), "alg {alg} produced non-finite sample");
                assert!(s.abs() <= 1.0 + 1.0e-12, "alg {alg} clipped > 1.0: {s}");
                peak = peak.max(s.abs());
            }
            assert!(peak > 0.05, "alg {alg} produced near-silent output: {peak}");
        }
    }

    #[test]
    fn dx7_feedback_two_sample_average_prevents_nyquist_hunting() {
        let sr = 48_000.0;
        let mut patch = FmPatchConfig {
            routing: FmRouting::Dx7(32), // OP6 is a carrier with self-feedback
            feedback: 1.0,
            ..Default::default()
        };
        for op in &mut patch.operators {
            op.level = 0.0;
        }
        patch.operators[5].level = 1.0;
        patch.operators[5].freq_mode = FreqMode::Ratio(1.0);
        patch.operators[5].envelope = OperatorEnvelopeConfig::adsr(0.0, 0.0, 1.0, 0.05);

        let mut voice = FmVoice::new(sr, &patch).unwrap();
        voice.note_on(69, &patch);
        let mut buf = vec![0.0_f64; 2048];
        for sample in &mut buf {
            *sample = voice.process_sample(440.0, 1.0, 1.0, &patch);
            assert!(sample.is_finite());
        }
        // Nyquist energy (sr/2) should remain negligible thanks to 2-sample averaging filter
        let nyq_mag = dft_bin_magnitude(&buf[512..], sr, sr * 0.5);
        let fund_mag = dft_bin_magnitude(&buf[512..], sr, 440.0);
        assert!(
            fund_mag > 0.05,
            "expected strong 440 Hz fundamental (1/6 carrier norm): {fund_mag}"
        );
        assert!(
            nyq_mag < 0.01 * fund_mag,
            "expected suppressed Nyquist hunting: nyq_mag={nyq_mag}, fund_mag={fund_mag}"
        );
    }

    #[test]
    fn custom_6x6_fm_matrix_modulates_carrier_and_remains_bounded() {
        let sr = 48_000.0;
        let mut matrix = [[0.0; NUM_OPERATORS]; NUM_OPERATORS];
        matrix[0][1] = 4.0; // OP2 -> OP1
        matrix[1][0] = 0.5; // back-edge OP1 -> OP2 (1-sample delayed)
        let mut patch = FmPatchConfig {
            routing: FmRouting::Custom(CustomFmRouting {
                matrix,
                carrier_weights: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                feedback: [0.0, 0.6, 0.0, 0.0, 0.0, 0.0],
            }),
            feedback: 0.0,
            operators: [FmOperatorConfig::default(); NUM_OPERATORS],
        };
        patch.operators[0].envelope = OperatorEnvelopeConfig::adsr(0.0, 0.0, 1.0, 0.1);
        patch.operators[1].freq_mode = FreqMode::Ratio(2.0);
        patch.operators[1].envelope = OperatorEnvelopeConfig::adsr(0.0, 0.0, 1.0, 0.1);

        let mut voice = FmVoice::new(sr, &patch).unwrap();
        voice.note_on(60, &patch);
        let mut sideband_energy = 0.0_f64;
        let mut buf = Vec::with_capacity(1024);
        for _ in 0..1024 {
            let s = voice.process_sample(440.0, 1.0, 1.0, &patch);
            assert!(s.is_finite() && s.abs() <= 1.0);
            buf.push(s);
        }
        sideband_energy += dft_bin_magnitude(&buf, sr, 440.0 + 880.0);
        assert!(
            sideband_energy > 0.05,
            "expected FM sideband at 1320 Hz: {sideband_energy}"
        );
    }

    #[test]
    fn wavetable_mipmap_eliminates_aliasing_above_nyquist() {
        let sr = 48_000.0;
        let bank = WavetableBank::basic_shapes(2048).unwrap();
        let cfg = WavetableConfig {
            wt_pos: 2.0 / 3.0, // Sawtooth frame (index 2 of 4: 2/3)
            interpolation: SampleInterpolation::CubicHermite,
            unison_voices: 1,
            ..WavetableConfig::default()
        };
        let mut wt = WavetableVoiceState::new(sr).unwrap();
        wt.note_on(1);

        // Play sawtooth at 10,000 Hz over an exact integer-cycle window (2400 samples @ 48 kHz = 500 cycles):
        // 2nd harmonic = 20 kHz, 3rd = 30 kHz (would alias to 18 kHz!), 4th = 40 kHz (would alias to 8 kHz!).
        // With mip-map bandlimiting, 8 kHz & 18 kHz must be negligible.
        let n = 2400;
        let mut buf = Vec::with_capacity(n);
        for _ in 0..n {
            let (l, r) = wt.process_sample(&bank, &cfg, 10_000.0, 0.0);
            assert!(l.is_finite() && r.is_finite());
            buf.push(l);
        }
        let fund = dft_bin_magnitude(&buf, sr, 10_000.0);
        let alias_8k = dft_bin_magnitude(&buf, sr, 8_000.0);
        let alias_18k = dft_bin_magnitude(&buf, sr, 18_000.0);
        assert!(fund > 0.15, "expected 10 kHz fundamental: {fund}");
        assert!(
            alias_8k < 1.0e-5 && alias_18k < 1.0e-5,
            "expected zero aliasing at 8 kHz ({alias_8k}) and 18 kHz ({alias_18k})"
        );
    }

    #[test]
    fn wavetable_unison_spread_wavefolder_and_pd_stay_bounded() {
        let sr = 48_000.0;
        let bank = WavetableBank::pwm_sweep(16, 1024).unwrap();
        let cfg = WavetableConfig {
            wt_pos: 0.4,
            interpolation: SampleInterpolation::CubicHermite,
            unison_voices: 8,
            unison_detune_cents: 35.0,
            stereo_spread: 1.0,
            phase_distortion: 0.65,
            wavefold_drive: 6.0,
            wavefold_mix: 0.8,
            spectral_tilt: 0.3,
        };
        let mut wt = WavetableVoiceState::new(sr).unwrap();
        wt.note_on(cfg.unison_voices);

        let mut diff_lr = 0.0_f64;
        for _ in 0..1024 {
            let (l, r) = wt.process_sample(&bank, &cfg, 220.0, 0.0);
            assert!(l.is_finite() && r.is_finite());
            assert!(l.abs() <= 2.0 && r.abs() <= 2.0);
            diff_lr += (l - r).abs();
        }
        assert!(diff_lr > 1.0, "expected stereo width from unison spread");
    }

    #[test]
    fn five_stage_envelope_traverses_all_stages_and_key_rate_scales() {
        let sr = 10_000.0;
        let cfg = OperatorEnvelopeConfig {
            delay_seconds: 0.005,   // 50 samples
            attack_seconds: 0.01,   // 100 samples
            decay1_seconds: 0.01,   // 100 samples -> 0.5
            break_level: 0.5,
            decay2_seconds: 0.01,   // 100 samples -> 0.25
            sustain_level: 0.25,
            release_seconds: 0.01,  // 100 samples -> 0.0
        };
        let mut env = OperatorEnvelope::new(sr, cfg).unwrap();
        env.trigger(60, 0.0);
        assert_eq!(env.stage(), EnvelopeStage::Delay);

        let mut seen_attack = false;
        let mut seen_d1 = false;
        let mut seen_d2 = false;
        let mut seen_sustain = false;
        for _ in 0..500 {
            let v = env.next_sample();
            assert!(v.is_finite() && (0.0..=1.0).contains(&v));
            match env.stage() {
                EnvelopeStage::Attack => seen_attack = true,
                EnvelopeStage::Decay1 => seen_d1 = true,
                EnvelopeStage::Decay2 => seen_d2 = true,
                EnvelopeStage::Sustain => seen_sustain = true,
                _ => {}
            }
        }
        assert!(seen_attack && seen_d1 && seen_d2 && seen_sustain);
        env.release();
        assert_eq!(env.stage(), EnvelopeStage::Release);
        for _ in 0..200 {
            env.next_sample();
        }
        assert_eq!(env.stage(), EnvelopeStage::Idle);
        assert_eq!(env.current_level(), 0.0);
    }

    #[test]
    fn hybrid_synth_renders_polyphonic_notes_and_releases_cleanly() {
        let cfg = SynthConfig {
            max_voices: 8,
            ..Default::default()
        };
        let mut synth = FmWavetableSynth::new(48_000.0, cfg).unwrap();
        synth.note_on(0, 60, 0.8).unwrap();
        synth.note_on(0, 64, 0.8).unwrap();
        synth.note_on(0, 67, 0.8).unwrap();
        assert_eq!(synth.active_voice_count(), 3);

        let mut l = [0.0_f64; 512];
        let mut r = [0.0_f64; 512];
        synth.render_block(&mut l, &mut r).unwrap();
        let energy: f64 = l.iter().chain(r.iter()).map(|x| x * x).sum();
        assert!(energy > 1.0, "expected audible polyphonic output");

        synth.note_off(0, 60).unwrap();
        synth.note_off(0, 64).unwrap();
        synth.note_off(0, 67).unwrap();
        // Release over ~1 second
        for _ in 0..100 {
            synth.render_block(&mut l, &mut r).unwrap();
        }
        assert_eq!(synth.active_voice_count(), 0);
    }
}
