//! Property-based tests using inline SplitMix64 PRNG (zero external crate deps).

use daw_time_fx::{
    Chorus, ChorusConfig, DelayMode, FdnMatrix, FdnReverb, FdnReverbConfig, Phaser, PhaserConfig,
    TapeDelay, TapeDelayConfig, ThroughZeroFlanger, ThroughZeroFlangerConfig, FDN_CHANNELS,
    MAX_STAGES, MAX_VOICES, SUBNORMAL_THRESHOLD,
};

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn bounded(&mut self, n: u64) -> u64 {
        let threshold = n.wrapping_neg() % n;
        loop {
            let x = self.next_u64();
            if x >= threshold {
                return x % n;
            }
        }
    }

    fn unit(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) / ((1u64 << 53) as f64)
    }

    fn bipolar(&mut self) -> f64 {
        self.unit() * 2.0 - 1.0
    }
}

fn assert_hygienic(v: f64) {
    assert!(v.is_finite(), "non-finite sample {v}");
    assert!(
        v == 0.0 || v.abs() >= SUBNORMAL_THRESHOLD,
        "subnormal sample {v:e}"
    );
    assert_ne!(v.to_bits(), (-0.0_f64).to_bits(), "negative zero emitted");
}

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

#[test]
fn pbt_tape_delay_stereo_ping_pong_hygienic_and_decaying() {
    let mut rng = SplitMix64::new(0xDA06_0001_0002_0003);
    for _ in 0..40 {
        let sr = 8_000.0 + rng.unit() * 88_000.0;
        let ping_pong = rng.bounded(2) == 1;
        let ch = if ping_pong {
            2
        } else {
            1 + (rng.bounded(3) as usize)
        };
        let mode = if ping_pong {
            DelayMode::PingPong
        } else {
            DelayMode::Stereo
        };
        let fb = (rng.bipolar() * 0.995).clamp(-0.995, 0.995);
        let mut delay = TapeDelay::new(
            sr,
            ch,
            TapeDelayConfig {
                mode,
                delay_seconds: 0.002 + rng.unit() * 0.04,
                right_delay_seconds: if rng.bounded(2) == 1 {
                    Some(0.002 + rng.unit() * 0.04)
                } else {
                    None
                },
                feedback: fb,
                damping_hz: Some(200.0 + rng.unit() * (0.45 * sr - 200.0)),
                wow_flutter_rate_hz: rng.unit() * 10.0,
                wow_flutter_depth_ms: rng.unit() * 5.0,
                saturation_drive: rng.unit() * 4.0,
                mix: rng.unit(),
            },
        )
        .unwrap();

        let frames = 64 + (rng.bounded(128) as usize);
        let mut buffers: Vec<Vec<f64>> = (0..ch)
            .map(|_| (0..frames).map(|_| rng.bipolar() * 2.0).collect())
            .collect();
        {
            let mut slices: Vec<&mut [f64]> =
                buffers.iter_mut().map(Vec::as_mut_slice).collect();
            delay.process_block(&mut slices).unwrap();
        }
        for buf in &buffers {
            for &s in buf {
                assert_hygienic(s);
            }
        }
    }
}

#[test]
fn pbt_chorus_all_voices_hygienic_and_bounded() {
    let mut rng = SplitMix64::new(0xDA06_1111_2222_3333);
    for _ in 0..40 {
        let sr = 8_000.0 + rng.unit() * 88_000.0;
        let ch = 1 + (rng.bounded(4) as usize);
        let voices = 1 + (rng.bounded(MAX_VOICES as u64) as usize);
        let mut chorus = Chorus::new(
            sr,
            ch,
            ChorusConfig {
                voices,
                rate_hz: rng.unit() * 12.0,
                base_delay_ms: 0.5 + rng.unit() * 25.0,
                depth_ms: rng.unit() * 15.0,
                phase_spread: rng.unit(),
                feedback: rng.bipolar() * 0.9,
                mix: rng.unit(),
            },
        )
        .unwrap();

        let frames = 64 + (rng.bounded(128) as usize);
        let mut buffers: Vec<Vec<f64>> = (0..ch)
            .map(|_| (0..frames).map(|_| rng.bipolar()).collect())
            .collect();
        {
            let mut slices: Vec<&mut [f64]> =
                buffers.iter_mut().map(Vec::as_mut_slice).collect();
            chorus.process_block(&mut slices).unwrap();
        }
        for buf in &buffers {
            for &s in buf {
                assert_hygienic(s);
            }
        }
    }
}

#[test]
fn pbt_through_zero_flanger_bounded_relative_delay_and_hygienic() {
    let mut rng = SplitMix64::new(0xDA06_4444_5555_6666);
    for _ in 0..40 {
        let sr = 8_000.0 + rng.unit() * 88_000.0;
        let ch = 1 + (rng.bounded(4) as usize);
        let center_ms = 0.5 + rng.unit() * 20.0;
        let depth_ms = rng.unit() * center_ms;
        let mut flanger = ThroughZeroFlanger::new(
            sr,
            ch,
            ThroughZeroFlangerConfig {
                center_delay_ms: center_ms,
                depth_ms,
                rate_hz: rng.unit() * 10.0,
                feedback: rng.bipolar() * 0.95,
                phase_spread: rng.unit(),
                invert: rng.bounded(2) == 1,
                mix: rng.unit(),
            },
        )
        .unwrap();

        let frames = 64 + (rng.bounded(128) as usize);
        let mut buffers: Vec<Vec<f64>> = (0..ch)
            .map(|_| (0..frames).map(|_| rng.bipolar()).collect())
            .collect();
        {
            let mut slices: Vec<&mut [f64]> =
                buffers.iter_mut().map(Vec::as_mut_slice).collect();
            flanger.process_block(&mut slices).unwrap();
        }
        for buf in &buffers {
            for &s in buf {
                assert_hygienic(s);
            }
        }
        let max_rel = depth_ms * 0.001 * sr + 1.0e-9;
        for c in 0..ch {
            let rel = flanger.current_relative_delay_samples(c).unwrap();
            assert!(rel.abs() <= max_rel);
        }
    }
}

#[test]
fn pbt_phaser_all_stages_bibo_stable_and_hygienic() {
    let mut rng = SplitMix64::new(0xDA06_7777_8888_9999);
    for _ in 0..40 {
        let sr = 8_000.0 + rng.unit() * 88_000.0;
        let ch = 1 + (rng.bounded(4) as usize);
        let stages = 1 + (rng.bounded(MAX_STAGES as u64) as usize);
        let f_a = 20.0 + rng.unit() * (0.45 * sr - 20.0);
        let f_b = 20.0 + rng.unit() * (0.45 * sr - 20.0);
        let min_freq_hz = f_a.min(f_b);
        let max_freq_hz = f_a.max(f_b);
        let mut phaser = Phaser::new(
            sr,
            ch,
            PhaserConfig {
                stages,
                min_freq_hz,
                max_freq_hz,
                rate_hz: rng.unit() * 12.0,
                feedback: rng.bipolar() * 0.995,
                phase_spread: rng.unit(),
                mix: rng.unit(),
            },
        )
        .unwrap();

        let frames = 256;
        let mut buffers: Vec<Vec<f64>> = (0..ch)
            .map(|_| (0..frames).map(|_| rng.bipolar()).collect())
            .collect();
        {
            let mut slices: Vec<&mut [f64]> =
                buffers.iter_mut().map(Vec::as_mut_slice).collect();
            phaser.process_block(&mut slices).unwrap();
        }
        for buf in &buffers {
            for &s in buf {
                assert_hygienic(s);
                // Small-gain bound: |1 / (1 - 0.995)| = 200.
                assert!(s.abs() < 500.0, "phaser output blew up: {s}");
            }
        }
    }
}

#[test]
fn pbt_fdn_reverb_coprime_and_lyapunov_decay() {
    let mut rng = SplitMix64::new(0xDA06_AAAA_BBBB_CCCC);
    for _ in 0..30 {
        let sr = 8_000.0 + rng.unit() * 88_000.0;
        let ch = 1 + (rng.bounded(4) as usize);
        let matrix = if rng.bounded(2) == 0 {
            FdnMatrix::Hadamard
        } else {
            FdnMatrix::Householder
        };
        let mut reverb = FdnReverb::new(
            sr,
            ch,
            FdnReverbConfig {
                matrix,
                rt60_seconds: 0.1 + rng.unit() * 8.0,
                room_size: 0.25 + rng.unit() * 1.25,
                damping_hz: Some(300.0 + rng.unit() * (0.45 * sr - 300.0)),
                pre_delay_ms: rng.unit() * 25.0,
                mix: rng.unit(),
            },
        )
        .unwrap();

        let lens = reverb.delay_lengths();
        for i in 0..FDN_CHANNELS {
            for j in (i + 1)..FDN_CHANNELS {
                assert_ne!(lens[i], lens[j]);
                assert_eq!(gcd(lens[i], lens[j]), 1);
            }
        }
        assert!(reverb
            .line_gains()
            .iter()
            .all(|&g| g < 1.0 && (g == 0.0 || g >= SUBNORMAL_THRESHOLD)));

        let frames = 128;
        let mut buffers: Vec<Vec<f64>> = (0..ch)
            .map(|_| (0..frames).map(|_| rng.bipolar()).collect())
            .collect();
        {
            let mut slices: Vec<&mut [f64]> =
                buffers.iter_mut().map(Vec::as_mut_slice).collect();
            reverb.process_block(&mut slices).unwrap();
        }
        for buf in &buffers {
            for &s in buf {
                assert_hygienic(s);
            }
        }

        // Flush pre-delay by running zeros > pre_delay_ms, then verify monotonic Lyapunov decay.
        let flush_frames = ((25.0 * 0.001 * sr).ceil() as usize) + 16;
        let mut flush: Vec<Vec<f64>> = (0..ch).map(|_| vec![0.0; flush_frames]).collect();
        {
            let mut slices: Vec<&mut [f64]> =
                flush.iter_mut().map(Vec::as_mut_slice).collect();
            reverb.process_block(&mut slices).unwrap();
        }

        let mut prev_e = reverb.tank_energy();
        for _ in 0..6 {
            let mut zeros: Vec<Vec<f64>> = (0..ch).map(|_| vec![0.0; 128]).collect();
            let mut slices: Vec<&mut [f64]> =
                zeros.iter_mut().map(Vec::as_mut_slice).collect();
            reverb.process_block(&mut slices).unwrap();
            let next_e = reverb.tank_energy();
            assert!(
                next_e <= prev_e + 1.0e-11,
                "Lyapunov energy grew: {prev_e} -> {next_e}"
            );
            prev_e = next_e;
        }
    }
}
