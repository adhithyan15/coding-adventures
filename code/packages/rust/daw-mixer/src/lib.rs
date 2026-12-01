//! # `daw-mixer` — DAW02 Studio Mixer, Acyclic Bus Routing, Automation & True-Peak Limiter
//!
//! Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency studio mixing
//! primitives for DAW synthesis and audio pipelines:
//!
//! - **Multichannel [`AudioBlock`]**: Channel-major `f64` buffers bounded by
//!   [`MAX_CHANNELS`] (`16`), [`MAX_BLOCK_FRAMES`] (`65_536`),
//!   [`MIN_SAMPLE_RATE_HZ`] (`1.0`), and [`MAX_SAMPLE_RATE_HZ`] (`384_000.0`),
//!   with checked `usize` sizing and safe `f32` / `i16` narrowing.
//! - **Channel Strips ([`ChannelStrip`])**: Linear & dB gain, Mute, Exclusive
//!   and Multi [`SoloMode`] logic, polarity invert, `-3 dB` constant-power
//!   stereo/multichannel panning, and pre/post-fader [`AuxSend`]s.
//! - **Acyclic Bus Routing ([`StudioMixer`])**: Up to [`MAX_BUSES`] (`32`)
//!   submix/aux buses, [`MAX_STRIPS`] (`128`) strips, and [`MAX_SENDS`] (`256`)
//!   aux sends with iterative Kahn topological sort and fail-closed cycle rejection.
//! - **Sample-Accurate Automation ([`AutomationLane`])**: Up to
//!   [`MAX_AUTOMATION_POINTS`] (`65_536`) monotonic breakpoints with `Step`,
//!   `Linear`, and `Exponential` interpolation.
//! - **Metering & Safety Limiting ([`MeterDetector`], [`SafetyLimiter`])**:
//!   Sample Peak, overflow-safe RMS, 4x polyphase True-Peak metering, and
//!   lookahead/instantaneous brickwall ceiling limiting with FTZ denormal flushing.
//!
//! ## Zero-CVE Security Invariants
//!
//! - **CWE-20**: All floating-point inputs are validated with `.is_finite()`,
//!   bounds fail closed, and subnormals / `-0.0` are flushed to `+0.0`.
//! - **CWE-190 / CWE-369**: Checked `usize` sizing (`checked_sample_count`) and
//!   zero-divisor guards on sample rate, zero channels/frames, and `linear_to_db(0.0)`.
//! - **CWE-400 / CWE-674 / CWE-835**: Bounded resources and strictly iterative
//!   Kahn topological sort rejecting all routing cycles atomically.
//! - **CWE-681**: Safe `f64 -> f32` and `f64 -> i16` narrowing with finite checks
//!   and explicit clamping before integer casting.

#![forbid(unsafe_code)]
#![warn(rust_2018_idioms)]

pub mod automation;
pub mod block;
pub mod error;
pub mod graph;
pub mod limiter;
pub mod strip;

pub use automation::{AutomationCurve, AutomationLane, AutomationPoint};
pub use block::AudioBlock;
pub use error::{
    checked_sample_count, db_to_linear, f64_to_f32_audio, f64_to_f32_finite, f64_to_i16_pcm,
    flush_denormal, linear_to_db, validate_channels, validate_finite, validate_frames,
    validate_gain_db, validate_gain_linear, validate_pan, validate_sample_rate, MixerError,
    MAX_AUTOMATION_POINTS, MAX_AUTOMATION_SECONDS, MAX_BLOCK_FRAMES, MAX_BUSES, MAX_CHANNELS,
    MAX_GAIN_DB, MAX_GAIN_LINEAR, MAX_LOOKAHEAD_SECONDS, MAX_RELEASE_SECONDS, MAX_SAMPLE_RATE_HZ,
    MAX_SENDS, MAX_STRIPS, MIN_GAIN_DB, MIN_GAIN_LINEAR, MIN_RELEASE_SECONDS, MIN_SAMPLE_RATE_HZ,
    SUBNORMAL_THRESHOLD, SUBNORMAL_THRESHOLD_F32,
};
pub use graph::{Bus, StudioMixer};
pub use limiter::{LimiterTelemetry, MeterDetector, MeterSnapshot, SafetyLimiter, SafetyLimiterConfig};
pub use strip::{channel_pan_gain, constant_power_gains, AuxSend, ChannelStrip, SoloMode};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_roundtrip_and_pan_energy_conservation() {
        let blk = AudioBlock::from_channels(48_000.0, &[&[0.5, -0.5], &[0.25, -0.25]]).unwrap();
        let mut interleaved = [0.0_f32; 4];
        blk.to_interleaved_f32(&mut interleaved).unwrap();
        assert_eq!(interleaved, [0.5, 0.25, -0.5, -0.25]);

        let recovered = AudioBlock::from_interleaved_f32(2, 2, 48_000.0, &interleaved).unwrap();
        assert_eq!(recovered, blk);

        for p in [-1.0, -0.5, 0.0, 0.35, 1.0] {
            let (l, r) = constant_power_gains(p).unwrap();
            let energy = l * l + r * r;
            assert!((energy - 1.0).abs() < 1e-12, "pan {p} energy={energy}");
        }
    }

    #[test]
    fn strip_solo_exclusive_and_multi_with_pre_post_sends() {
        // 3 buses: 0=Master, 1=ReverbAux (parent=Master), 2=Submix (parent=Master)
        let mut mixer = StudioMixer::new(2, 4, 48_000.0, 3).unwrap();
        let mut s0 = ChannelStrip::new(2).unwrap();
        s0.set_gain_linear(0.5).unwrap();
        s0.set_pan(-1.0).unwrap(); // hard left -> (1.0, 0.0)
        s0.add_send(AuxSend::new(1, 0.25, true).unwrap()).unwrap(); // pre-fader send

        let mut s1 = ChannelStrip::new(2).unwrap();
        s1.set_gain_linear(1.0).unwrap();
        s1.set_pan(1.0).unwrap(); // hard right -> (0.0, 1.0)
        s1.add_send(AuxSend::new(1, 0.5, false).unwrap()).unwrap(); // post-fader send

        mixer.add_strip(s0).unwrap();
        mixer.add_strip(s1).unwrap();

        let in0 = AudioBlock::from_channels(48_000.0, &[&[1.0; 4], &[1.0; 4]]).unwrap();
        let in1 = AudioBlock::from_channels(48_000.0, &[&[0.8; 4], &[0.8; 4]]).unwrap();

        // Exclusive solo on strip 0: strip 1 silenced on main/post-fader,
        // strip 0's pre-fader send still hits Aux 1.
        mixer.set_strip_solo(0, true, SoloMode::Exclusive).unwrap();
        let mut out = AudioBlock::new(2, 4, 48_000.0).unwrap();
        let buses = mixer.process_with_bus_outputs(&[in0.clone(), in1.clone()]).unwrap();
        mixer.process(&[in0.clone(), in1.clone()], &mut out).unwrap();
        assert_eq!(buses[0], out);

        // Submix bus 2 gets s0 post-fader (gain 0.5, hard left -> L=0.5, R=0.0)
        assert!((buses[2].channel(0).unwrap()[0] - 0.5).abs() < 1e-12);
        assert_eq!(buses[2].channel(1).unwrap()[0], 0.0);
        // Aux bus 1 gets s0 pre-fader (0.25 on both L & R), s1 post-fader muted by solo
        assert!((buses[1].channel(0).unwrap()[0] - 0.25).abs() < 1e-12);
        assert!((buses[1].channel(1).unwrap()[0] - 0.25).abs() < 1e-12);

        // Exclusive solo on strip 1 automatically un-solos strip 0
        mixer.set_strip_solo(1, true, SoloMode::Exclusive).unwrap();
        assert!(!mixer.strips()[0].is_soloed());
        assert!(mixer.strips()[1].is_soloed());

        // Multi-solo allows both strips
        mixer.set_strip_solo(0, true, SoloMode::Multi).unwrap();
        assert!(mixer.strips()[0].is_soloed());
        assert!(mixer.strips()[1].is_soloed());
    }

    #[test]
    fn strip_polarity_invert_and_db_gain_roundtrip() {
        let lin = db_to_linear(-6.0).unwrap();
        let db = linear_to_db(lin).unwrap();
        assert!((db - (-6.0)).abs() < 1e-12);

        let mut strip = ChannelStrip::new(0).unwrap();
        strip.set_polarity_invert(true);
        strip.set_pan(-1.0).unwrap();
        let input = AudioBlock::from_channels(48_000.0, &[&[0.5, -0.25]]).unwrap();
        let mut out = AudioBlock::new(1, 2, 48_000.0).unwrap();
        strip.process_into(&input, false, &mut out).unwrap();
        assert_eq!(out.channel(0).unwrap(), &[-0.5, 0.25]);
    }

    #[test]
    fn automation_lane_step_linear_and_exponential_curves() {
        let mut lane = AutomationLane::new(0.0).unwrap();
        lane.add_point(AutomationPoint {
            time_seconds: 0.0,
            value: 0.0,
            curve: AutomationCurve::Linear,
        })
        .unwrap();
        lane.add_point(AutomationPoint {
            time_seconds: 0.5,
            value: 1.0,
            curve: AutomationCurve::Step,
        })
        .unwrap();
        lane.add_point(AutomationPoint {
            time_seconds: 1.0,
            value: 2.0,
            curve: AutomationCurve::Exponential,
        })
        .unwrap();
        lane.add_point(AutomationPoint {
            time_seconds: 2.0,
            value: 4.0,
            curve: AutomationCurve::Linear,
        })
        .unwrap();

        assert!((lane.value_at_time(0.25).unwrap() - 0.5).abs() < 1e-12);
        assert!((lane.value_at_time(0.75).unwrap() - 1.0).abs() < 1e-12);
        let exp_mid = lane.value_at_time(1.5).unwrap();
        assert!(exp_mid > 2.0 && exp_mid < 3.0);

        let mut block = [0.0; 4];
        lane.render_block(0.0, 4.0, &mut block).unwrap();
        assert!((block[0] - 0.0).abs() < 1e-12);
        assert!((block[1] - 0.5).abs() < 1e-12);
        assert!((block[2] - 1.0).abs() < 1e-12);
        assert!((block[3] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn meter_detects_intersample_true_peak_and_limiter_enforces_ceiling() {
        // Adjacent +0.95 samples produce > 1.06 inter-sample true peak
        let mut blk =
            AudioBlock::from_channels(48_000.0, &[&[0.0, 0.95, 0.95, 0.0], &[0.0, 0.95, 0.95, 0.0]])
                .unwrap();
        let snap = MeterDetector::measure_block(&blk).unwrap();
        assert!((snap.sample_peak - 0.95).abs() < 1e-12);
        assert!(snap.true_peak > 1.0, "expected inter-sample peak > 1.0, got {}", snap.true_peak);
        assert!(snap.true_peak >= snap.sample_peak);

        let ceiling = db_to_linear(-1.0).unwrap();
        let mut limiter = SafetyLimiter::new(
            2,
            48_000.0,
            SafetyLimiterConfig {
                ceiling_linear: ceiling,
                lookahead_seconds: 0.0,
                release_seconds: 0.05,
            },
        )
        .unwrap();
        let tel = limiter.process_block(&mut blk).unwrap();
        assert!(tel.output_peak <= ceiling + 1e-12);
        for &s in blk.samples() {
            assert!(s.abs() <= ceiling + 1e-12);
        }
        let post = MeterDetector::measure_block(&blk).unwrap();
        assert!(
            post.true_peak <= ceiling + 1e-9,
            "post true_peak {} exceeded ceiling {}",
            post.true_peak,
            ceiling
        );
    }

    #[test]
    fn bus_graph_diamond_dag_succeeds_and_cycle_fails_atomically() {
        // 0=Master, 1=SubA -> 0, 2=SubB -> 0, 3=Src -> parent 1 + send -> 2 (diamond DAG)
        let mut mixer = StudioMixer::new(2, 4, 48_000.0, 4).unwrap();
        mixer.set_bus_parent(3, Some(1)).unwrap();
        mixer
            .add_bus_send(3, AuxSend::new(2, 0.5, false).unwrap())
            .unwrap();
        assert_eq!(mixer.topo_order().len(), 4);

        // Attempting 0 -> 3 introduces cycle 3 -> 1 -> 0 -> 3; must fail atomically
        let prev_buses = mixer.buses().to_vec();
        let prev_order = mixer.topo_order().to_vec();
        let err = mixer.set_bus_parent(0, Some(3)).unwrap_err();
        assert!(matches!(err, MixerError::CycleDetected { .. }));
        assert_eq!(mixer.buses(), prev_buses.as_slice());
        assert_eq!(mixer.topo_order(), prev_order.as_slice());
    }
}
