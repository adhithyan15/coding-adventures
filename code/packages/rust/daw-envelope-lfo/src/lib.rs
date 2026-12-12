//! # `daw-envelope-lfo` — DAW01 Envelope, LFO & Acyclic Modulation Matrix
//!
//! Pure, deterministic, `#![forbid(unsafe_code)]` modulation primitives for
//! synthesizers, samplers, and audio effects:
//!
//! - **DAHDSR Envelope** ([`DahdsrEnvelope`]): 6-stage envelope generator
//!   (`Delay -> Attack -> Hold -> Decay -> Sustain -> Release`) with
//!   [`CurveShape`] shaping (`Linear`, `Exponential`, `Logarithmic`) and
//!   [`TriggerMode`] voice policies (`Retrigger`, `Legato`, `Steal`).
//! - **Multi-Stage Breakpoint Envelope** ([`MsegEnvelope`]): Piecewise envelope
//!   with up to [`MAX_STAGES`] (`32`) monotonic breakpoints, per-segment curve
//!   shaping, optional sustain index, and optional loop range.
//! - **LFO Engine** ([`LfoEngine`]): `Sine`, `Triangle`, `SawUp`, `SawDown`,
//!   `Square`, and deterministic SplitMix64 `SampleAndHold`, supporting free-run
//!   Hz or tempo-synced (`BPM` + [`TempoDivision`]) rates, normalized phase
//!   offset, [`LfoPolarity`] (`Bipolar`/`Unipolar`), and phase reset.
//! - **Zipper-Free Parameter Smoothers** ([`OnePoleSmoother`],
//!   [`LinearRampSmoother`]): Glitch-free parameter interpolation with
//!   Flush-to-Zero (FTZ) subnormal flushing and zero-duration guards.
//! - **Acyclic Modulation Matrix** ([`ModulationMatrix`]): Bounded directed
//!   modulation routing up to [`MAX_MOD_ROUTES`] (`128`) routes with depth and
//!   polarity clamping and iterative Kahn cycle detection.
//!
//! ## Zero-CVE Security Invariants
//!
//! - **CWE-20**: Every floating-point input is checked with `.is_finite()`,
//!   bounds are enforced fail-closed, and subnormals / `-0.0` are flushed to `+0.0`.
//! - **CWE-190 / CWE-369**: Checked integer arithmetic on sample counts and
//!   zero-divisor guards on sample rate, BPM, and zero-duration stages.
//! - **CWE-400 / CWE-674 / CWE-835**: Bounded `MAX_STAGES = 32`,
//!   `MAX_MOD_ROUTES = 128`, `MAX_BLOCK_FRAMES = 65_536`, `MAX_SAMPLE_RATE_HZ = 384_000.0`,
//!   and strictly iterative evaluation and cycle detection.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod curve;
pub mod dahdsr;
pub mod error;
pub mod lfo;
pub mod matrix;
pub mod mseg;
pub mod smoother;

pub use curve::{shape_unit, CurveShape};
pub use dahdsr::{DahdsrConfig, DahdsrEnvelope, DahdsrStage, TriggerMode};
pub use error::{
    checked_sum_samples, duration_to_samples, flush_denormal, validate_block_len, validate_finite,
    validate_sample_rate, validate_stage_duration, validate_unit_interval, EnvelopeLfoError,
    MAX_BLOCK_FRAMES, MAX_BPM, MAX_MOD_NODES, MAX_MOD_ROUTES, MAX_SAMPLE_RATE_HZ, MAX_STAGES,
    MAX_STAGE_SECONDS, MIN_BPM, MIN_SAMPLE_RATE_HZ, SUBNORMAL_THRESHOLD,
};
pub use lfo::{LfoConfig, LfoEngine, LfoPolarity, LfoRate, LfoWaveform, TempoDivision};
pub use matrix::{ModRoute, ModulationMatrix};
pub use mseg::{MsegConfig, MsegEnvelope, MsegPoint};
pub use smoother::{LinearRampSmoother, OnePoleSmoother};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dahdsr_full_stage_progression_sample_accurate() {
        let cfg = DahdsrConfig {
            delay_seconds: 0.2,
            attack_seconds: 0.4,
            hold_seconds: 0.2,
            decay_seconds: 0.4,
            sustain_level: 0.5,
            release_seconds: 0.4,
            attack_curve: CurveShape::Linear,
            decay_curve: CurveShape::Linear,
            release_curve: CurveShape::Linear,
            trigger_mode: TriggerMode::Retrigger,
        };
        // 10 Hz sample rate: 2 delay, 4 attack, 2 hold, 4 decay, 4 release
        let mut env = DahdsrEnvelope::new(10.0, cfg).unwrap();
        assert_eq!(env.stage(), DahdsrStage::Idle);
        assert_eq!(env.next_sample(), 0.0);

        env.note_on();
        assert_eq!(env.stage(), DahdsrStage::Delay);
        assert_eq!(env.next_sample(), 0.0);
        assert_eq!(env.next_sample(), 0.0);
        assert_eq!(env.stage(), DahdsrStage::Attack);

        let a1 = env.next_sample();
        let a2 = env.next_sample();
        let a3 = env.next_sample();
        let a4 = env.next_sample();
        assert!((a1 - 0.25).abs() < 1e-12);
        assert!((a2 - 0.50).abs() < 1e-12);
        assert!((a3 - 0.75).abs() < 1e-12);
        assert!((a4 - 1.00).abs() < 1e-12);
        assert_eq!(env.stage(), DahdsrStage::Hold);

        assert_eq!(env.next_sample(), 1.0);
        assert_eq!(env.next_sample(), 1.0);
        assert_eq!(env.stage(), DahdsrStage::Decay);

        let d1 = env.next_sample();
        let d2 = env.next_sample();
        let d3 = env.next_sample();
        let d4 = env.next_sample();
        assert!((d1 - 0.875).abs() < 1e-12);
        assert!((d2 - 0.750).abs() < 1e-12);
        assert!((d3 - 0.625).abs() < 1e-12);
        assert!((d4 - 0.500).abs() < 1e-12);
        assert_eq!(env.stage(), DahdsrStage::Sustain);
        assert_eq!(env.next_sample(), 0.5);

        env.note_off();
        assert_eq!(env.stage(), DahdsrStage::Release);
        let r1 = env.next_sample();
        let r2 = env.next_sample();
        let r3 = env.next_sample();
        let r4 = env.next_sample();
        assert!((r1 - 0.375).abs() < 1e-12);
        assert!((r2 - 0.250).abs() < 1e-12);
        assert!((r3 - 0.125).abs() < 1e-12);
        assert_eq!(r4, 0.0);
        assert_eq!(env.stage(), DahdsrStage::Idle);
    }

    #[test]
    fn dahdsr_trigger_modes_retrigger_legato_steal() {
        let base = DahdsrConfig {
            delay_seconds: 0.0,
            attack_seconds: 0.4,
            hold_seconds: 0.0,
            decay_seconds: 0.2,
            sustain_level: 0.6,
            release_seconds: 0.4,
            ..DahdsrConfig::default()
        };

        // Retrigger resets to 0.0
        let mut r = DahdsrEnvelope::new(10.0, base).unwrap();
        r.note_on();
        let _ = r.next_sample();
        let _ = r.next_sample(); // level = 0.5
        assert!((r.level() - 0.5).abs() < 1e-12);
        r.note_on();
        assert_eq!(r.level(), 0.0);

        // Legato continues active progression, re-attacks from current level on release
        let mut l = DahdsrEnvelope::new(
            10.0,
            DahdsrConfig {
                trigger_mode: TriggerMode::Legato,
                ..base
            },
        )
        .unwrap();
        l.note_on();
        let _ = l.next_sample();
        let _ = l.next_sample(); // 0.5
        l.note_on();
        assert!((l.level() - 0.5).abs() < 1e-12);
        let s3 = l.next_sample();
        assert!((s3 - 0.75).abs() < 1e-12);
        l.note_off();
        let rel1 = l.next_sample();
        assert!(rel1 < 0.75);
        l.note_on();
        assert_eq!(l.stage(), DahdsrStage::Attack);
        let re_a = l.next_sample();
        assert!(re_a > rel1);

        // Steal starts new attack from current level without click to 0.0
        let mut s = DahdsrEnvelope::new(
            10.0,
            DahdsrConfig {
                trigger_mode: TriggerMode::Steal,
                ..base
            },
        )
        .unwrap();
        s.note_on();
        let _ = s.next_sample();
        let _ = s.next_sample(); // 0.5
        s.note_on();
        let after_steal = s.next_sample();
        assert!(after_steal > 0.5 && after_steal < 1.0);
    }

    #[test]
    fn dahdsr_zero_durations_and_curves() {
        let mut env = DahdsrEnvelope::new(
            48_000.0,
            DahdsrConfig {
                delay_seconds: 0.0,
                attack_seconds: 0.0,
                hold_seconds: 0.0,
                decay_seconds: 0.0,
                sustain_level: 0.4,
                release_seconds: 0.0,
                ..DahdsrConfig::default()
            },
        )
        .unwrap();
        env.note_on();
        assert_eq!(env.stage(), DahdsrStage::Sustain);
        assert_eq!(env.next_sample(), 0.4);
        env.note_off();
        assert_eq!(env.stage(), DahdsrStage::Idle);
        assert_eq!(env.next_sample(), 0.0);

        let exp_mid = shape_unit(0.5, CurveShape::Exponential);
        let lin_mid = shape_unit(0.5, CurveShape::Linear);
        let log_mid = shape_unit(0.5, CurveShape::Logarithmic);
        assert!(exp_mid < lin_mid && lin_mid < log_mid);
        assert_eq!(shape_unit(0.0, CurveShape::Exponential), 0.0);
        assert_eq!(shape_unit(1.0, CurveShape::Exponential), 1.0);
        assert_eq!(shape_unit(0.0, CurveShape::Logarithmic), 0.0);
        assert_eq!(shape_unit(1.0, CurveShape::Logarithmic), 1.0);
    }

    #[test]
    fn mseg_sustain_loop_and_release() {
        let cfg = MsegConfig {
            points: vec![
                MsegPoint {
                    time_seconds: 0.0,
                    level: 0.0,
                    curve: CurveShape::Linear,
                },
                MsegPoint {
                    time_seconds: 0.2,
                    level: 1.0,
                    curve: CurveShape::Linear,
                },
                MsegPoint {
                    time_seconds: 0.4,
                    level: 0.5,
                    curve: CurveShape::Linear,
                },
                MsegPoint {
                    time_seconds: 0.6,
                    level: 0.0,
                    curve: CurveShape::Linear,
                },
            ],
            sustain_index: Some(2),
            loop_range: Some((1, 2)),
        };
        let mut mseg = MsegEnvelope::new(10.0, cfg).unwrap();
        mseg.note_on();
        assert!(mseg.is_active());
        // Segment 0->1 (2 samples): 0.5, 1.0
        assert!((mseg.next_sample() - 0.5).abs() < 1e-12);
        assert!((mseg.next_sample() - 1.0).abs() < 1e-12);
        // Segment 1->2 (2 samples): 0.75, 0.5 -> loops back to 1, level() stays 0.5
        assert!((mseg.next_sample() - 0.75).abs() < 1e-12);
        assert!((mseg.next_sample() - 0.5).abs() < 1e-12);
        assert!((mseg.level() - 0.5).abs() < 1e-12);
        // Looped back to 1->2:
        assert!((mseg.next_sample() - 0.75).abs() < 1e-12);
        assert!((mseg.next_sample() - 0.5).abs() < 1e-12);
        assert!((mseg.level() - 0.5).abs() < 1e-12);

        mseg.note_off();
        // Segment 1->2 finishes or moves to 2->3: at boundary it's at segment 1 -> plays 1->2 then 2->3
        let mut block = [0.0; 6];
        mseg.process_block(&mut block).unwrap();
        assert!(!mseg.is_active());
        assert_eq!(mseg.level(), 0.0);
    }

    #[test]
    fn mseg_early_loop_and_duplicate_note_off_continuity() {
        // Early staccato note_off() before sustain_index must continue smoothly without clicking.
        let mut early = MsegEnvelope::new(
            10.0,
            MsegConfig {
                points: vec![
                    MsegPoint {
                        time_seconds: 0.0,
                        level: 0.0,
                        curve: CurveShape::Linear,
                    },
                    MsegPoint {
                        time_seconds: 0.4,
                        level: 1.0,
                        curve: CurveShape::Linear,
                    },
                    MsegPoint {
                        time_seconds: 0.8,
                        level: 0.0,
                        curve: CurveShape::Linear,
                    },
                ],
                sustain_index: Some(1),
                loop_range: None,
            },
        )
        .unwrap();
        early.note_on();
        assert!((early.next_sample() - 0.25).abs() < 1e-12);
        early.note_off();
        early.note_off(); // duplicate note_off must be a no-op
        assert!((early.next_sample() - 0.50).abs() < 1e-12);
        assert!((early.next_sample() - 0.75).abs() < 1e-12);
        assert!((early.next_sample() - 1.00).abs() < 1e-12);
        assert!((early.next_sample() - 0.75).abs() < 1e-12);
        assert!((early.next_sample() - 0.50).abs() < 1e-12);
        assert!((early.next_sample() - 0.25).abs() < 1e-12);
        assert_eq!(early.next_sample(), 0.0);
        assert!(!early.is_active());

        // Loop + sustain mid-loop note_off() continues from 0.5 -> 0.0 smoothly.
        let mut looped = MsegEnvelope::new(
            10.0,
            MsegConfig {
                points: vec![
                    MsegPoint {
                        time_seconds: 0.0,
                        level: 0.0,
                        curve: CurveShape::Linear,
                    },
                    MsegPoint {
                        time_seconds: 0.2,
                        level: 1.0,
                        curve: CurveShape::Linear,
                    },
                    MsegPoint {
                        time_seconds: 0.4,
                        level: 0.5,
                        curve: CurveShape::Linear,
                    },
                    MsegPoint {
                        time_seconds: 1.4,
                        level: 0.0,
                        curve: CurveShape::Linear,
                    },
                ],
                sustain_index: Some(2),
                loop_range: Some((1, 2)),
            },
        )
        .unwrap();
        looped.note_on();
        let _ = looped.next_sample(); // 0.5
        let _ = looped.next_sample(); // 1.0
        let s3 = looped.next_sample(); // 0.75
        assert!((s3 - 0.75).abs() < 1e-12);
        looped.note_off();
        looped.note_off(); // duplicate note_off
        let s4 = looped.next_sample(); // 0.50 (finishes 1->2)
        assert!((s4 - 0.50).abs() < 1e-12);
        let s5 = looped.next_sample(); // 0.45 (starts 2->3 smoothly from 0.50, not 0.90)
        assert!((s5 - 0.45).abs() < 1e-12);
    }

    #[test]
    fn linear_ramp_mid_ramp_set_time_recomputes_step() {
        let mut lr = LinearRampSmoother::new(10.0, 1.0, 0.0).unwrap();
        lr.set_target(1.0).unwrap();
        assert!((lr.next_sample() - 0.1).abs() < 1e-12);
        assert!((lr.next_sample() - 0.2).abs() < 1e-12);
        // Re-time remaining ramp to 0.4s (4 samples from 0.2 to 1.0 => +0.2/sample)
        lr.set_time(0.4).unwrap();
        assert!((lr.next_sample() - 0.4).abs() < 1e-12);
        assert!((lr.next_sample() - 0.6).abs() < 1e-12);
        assert!((lr.next_sample() - 0.8).abs() < 1e-12);
        assert!((lr.next_sample() - 1.0).abs() < 1e-12);
        assert!(lr.is_settled());
    }

    #[test]
    fn mseg_sustain_hold_without_loop() {
        let cfg = MsegConfig {
            points: vec![
                MsegPoint {
                    time_seconds: 0.0,
                    level: 0.0,
                    curve: CurveShape::Linear,
                },
                MsegPoint {
                    time_seconds: 0.2,
                    level: 0.8,
                    curve: CurveShape::Linear,
                },
                MsegPoint {
                    time_seconds: 0.4,
                    level: 0.0,
                    curve: CurveShape::Linear,
                },
            ],
            sustain_index: Some(1),
            loop_range: None,
        };
        let mut mseg = MsegEnvelope::new(10.0, cfg).unwrap();
        mseg.note_on();
        assert!((mseg.next_sample() - 0.4).abs() < 1e-12);
        assert!((mseg.next_sample() - 0.8).abs() < 1e-12);
        assert!((mseg.next_sample() - 0.8).abs() < 1e-12);
        mseg.note_off();
        assert!((mseg.next_sample() - 0.4).abs() < 1e-12);
        assert_eq!(mseg.next_sample(), 0.0);
        assert!(!mseg.is_active());
    }

    #[test]
    fn lfo_waveforms_tempo_sync_and_reset() {
        let mut lfo = LfoEngine::new(
            100.0,
            LfoConfig {
                waveform: LfoWaveform::SampleAndHold,
                rate: LfoRate::TempoSync {
                    bpm: 120.0,
                    division: TempoDivision::Quarter,
                },
                phase_offset: 0.25,
                polarity: LfoPolarity::Unipolar,
                seed: 42,
            },
        )
        .unwrap();
        assert!((lfo.frequency_hz() - 2.0).abs() < 1e-12);

        let mut run1 = [0.0; 120];
        lfo.process_block(&mut run1).unwrap();
        assert!(run1.iter().all(|&v| (0.0..=1.0).contains(&v)));

        lfo.reset_phase();
        let mut run2 = [0.0; 120];
        lfo.process_block(&mut run2).unwrap();
        assert_eq!(run1, run2);

        for wf in [
            LfoWaveform::Sine,
            LfoWaveform::Triangle,
            LfoWaveform::SawUp,
            LfoWaveform::SawDown,
            LfoWaveform::Square,
        ] {
            let mut w = LfoEngine::new(
                48_000.0,
                LfoConfig {
                    waveform: wf,
                    rate: LfoRate::Hz(5.0),
                    phase_offset: 0.0,
                    polarity: LfoPolarity::Bipolar,
                    seed: 1,
                },
            )
            .unwrap();
            let mut buf = [0.0; 512];
            w.process_block(&mut buf).unwrap();
            assert!(buf.iter().all(|&v| (-1.0..=1.0).contains(&v)));
        }
    }

    #[test]
    fn smoothers_converge_and_flush_denormals() {
        let mut op = OnePoleSmoother::new(1000.0, 0.01, 0.0).unwrap();
        op.set_target(1.0).unwrap();
        let mut prev = 0.0;
        for _ in 0..200 {
            let v = op.next_sample();
            assert!(v >= prev && v <= 1.0);
            prev = v;
        }
        assert!(prev > 0.99);

        op.reset(1e-35).unwrap();
        assert_eq!(op.current().to_bits(), 0u64);

        let mut lr = LinearRampSmoother::new(10.0, 0.5, 0.0).unwrap();
        lr.set_target(1.0).unwrap();
        let mut buf = [0.0; 5];
        lr.process_block(&mut buf).unwrap();
        assert!((buf[0] - 0.2).abs() < 1e-12);
        assert!((buf[4] - 1.0).abs() < 1e-12);
        assert!(lr.is_settled());
    }

    #[test]
    fn matrix_dag_propagation_and_clamping() {
        let mut mat = ModulationMatrix::new(4).unwrap();
        mat.add_route(ModRoute {
            source: 0,
            target: 1,
            depth: 2.0, // clamped to 1.0
            bipolar: true,
        })
        .unwrap();
        mat.add_route(ModRoute {
            source: 1,
            target: 3,
            depth: 0.5,
            bipolar: false,
        })
        .unwrap();
        mat.add_route(ModRoute {
            source: 2,
            target: 3,
            depth: -0.5,
            bipolar: true,
        })
        .unwrap();

        let base = [0.6, 0.2, -0.4, 0.1];
        let mut out = [0.0; 4];
        mat.evaluate(&base, &mut out).unwrap();
        // node 0 = 0.6
        // node 1 = 0.2 + 0.6 * 1.0 = 0.8
        // node 2 = -0.4
        // node 3 = 0.1 + 0.8 * 0.5 + (-0.4) * (-0.5) = 0.1 + 0.4 + 0.2 = 0.7
        assert!((out[0] - 0.6).abs() < 1e-12);
        assert!((out[1] - 0.8).abs() < 1e-12);
        assert!((out[2] + 0.4).abs() < 1e-12);
        assert!((out[3] - 0.7).abs() < 1e-12);
    }
}
