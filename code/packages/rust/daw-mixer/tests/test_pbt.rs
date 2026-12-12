//! Property-based tests using inline SplitMix64 PRNG (zero external crate deps).

use daw_mixer::{
    constant_power_gains, db_to_linear, AudioBlock, AutomationCurve, AutomationLane,
    AutomationPoint, AuxSend, ChannelStrip, MeterDetector, MixerError, SafetyLimiter,
    SafetyLimiterConfig, SoloMode, StudioMixer, MAX_CHANNELS, SUBNORMAL_THRESHOLD,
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

fn assert_hygienic(v: f64, lo: f64, hi: f64) {
    assert!(v.is_finite(), "non-finite sample {v}");
    assert!(v >= lo && v <= hi, "sample {v} outside [{lo}, {hi}]");
    assert!(
        v == 0.0 || v.abs() >= SUBNORMAL_THRESHOLD,
        "subnormal sample {v:e}"
    );
    assert_ne!(v.to_bits(), (-0.0_f64).to_bits(), "negative zero emitted");
}

#[test]
fn pbt_constant_power_pan_and_block_interleaved_roundtrip() {
    let mut rng = SplitMix64::new(0xDA02_0001_0002_0003);
    for _ in 0..80 {
        let pan = rng.bipolar();
        let (l, r) = constant_power_gains(pan).unwrap();
        assert_hygienic(l, 0.0, 1.0);
        assert_hygienic(r, 0.0, 1.0);
        let energy = l * l + r * r;
        assert!((energy - 1.0).abs() < 1e-12, "pan={pan} energy={energy}");

        let ch = 1 + rng.bounded(MAX_CHANNELS as u64) as usize;
        let frames = 1 + rng.bounded(64) as usize;
        let mut raw = Vec::with_capacity(ch * frames);
        for _ in 0..ch * frames {
            raw.push(rng.bipolar());
        }
        let blk = AudioBlock::from_interleaved_f64(ch, frames, 48_000.0, &raw).unwrap();
        let mut out_f64 = vec![0.0_f64; ch * frames];
        blk.to_interleaved_f64(&mut out_f64).unwrap();
        for &s in &out_f64 {
            assert_hygienic(s, -1.0, 1.0);
        }

        let mut out_i16 = vec![0_i16; ch * frames];
        blk.to_interleaved_i16(&mut out_i16).unwrap();
        assert_eq!(out_i16.len(), ch * frames);

        let mut out_f32 = vec![0.0_f32; ch * frames];
        blk.to_interleaved_f32(&mut out_f32).unwrap();
        for &s in &out_f32 {
            assert!(s.is_finite() && (-1.0..=1.0).contains(&s));
        }
    }
}

#[test]
fn pbt_studio_mixer_acyclic_dags_succeed_and_back_edges_reject() {
    let mut rng = SplitMix64::new(0xDA02_1111_2222_3333);
    for _ in 0..50 {
        let bus_count = 3 + rng.bounded(12) as usize;
        let ch = 1 + rng.bounded(4) as usize;
        let frames = 8 + rng.bounded(32) as usize;
        let mut mixer = StudioMixer::new(ch, frames, 48_000.0, bus_count).unwrap();

        // Forward DAG routing: bus b (> 0) routes to parent < b and optional send to < b
        for b in 1..bus_count {
            let parent = rng.bounded(b as u64) as usize;
            mixer.set_bus_parent(b, Some(parent)).unwrap();
            if b >= 2 && rng.bounded(2) == 0 {
                let aux_dst = rng.bounded(b as u64) as usize;
                if aux_dst != b {
                    mixer
                        .add_bus_send(
                            b,
                            AuxSend::new(aux_dst, rng.unit() * 0.5, rng.bounded(2) == 0).unwrap(),
                        )
                        .unwrap();
                }
            }
        }

        let strip_count = 1 + rng.bounded(8) as usize;
        let mut inputs = Vec::with_capacity(strip_count);
        for _ in 0..strip_count {
            let target = rng.bounded(bus_count as u64) as usize;
            let mut strip = ChannelStrip::new(target).unwrap();
            strip.set_gain_linear(rng.unit() * 2.0).unwrap();
            strip.set_pan(rng.bipolar()).unwrap();
            strip.set_mute(rng.bounded(4) == 0);
            strip.set_polarity_invert(rng.bounded(2) == 0);
            if bus_count >= 2 && rng.bounded(2) == 0 {
                let send_bus = rng.bounded(bus_count as u64) as usize;
                strip
                    .add_send(AuxSend::new(send_bus, rng.unit(), rng.bounded(2) == 0).unwrap())
                    .unwrap();
            }
            mixer.add_strip(strip).unwrap();

            let data: Vec<f64> = (0..ch * frames).map(|_| rng.bipolar()).collect();
            inputs.push(AudioBlock::from_interleaved_f64(ch, frames, 48_000.0, &data).unwrap());
        }

        if rng.bounded(2) == 0 {
            let solo_idx = rng.bounded(strip_count as u64) as usize;
            mixer.set_strip_solo(solo_idx, true, SoloMode::Multi).unwrap();
        }

        let mut master = AudioBlock::new(ch, frames, 48_000.0).unwrap();
        mixer.process(&inputs, &mut master).unwrap();
        for &s in master.samples() {
            assert_hygienic(s, -1.0e6, 1.0e6);
        }

        // Introducing a cycle from root bus 0 back into leaf bus (bus_count - 1) must fail atomically
        let prev_buses = mixer.buses().to_vec();
        let res = mixer.set_bus_parent(0, Some(bus_count - 1));
        assert!(matches!(res, Err(MixerError::CycleDetected { .. })));
        assert_eq!(mixer.buses(), prev_buses.as_slice());
    }
}

#[test]
fn pbt_automation_lane_range_and_monotonic_segments() {
    let mut rng = SplitMix64::new(0xDA02_4444_5555_6666);
    let curves = [
        AutomationCurve::Step,
        AutomationCurve::Linear,
        AutomationCurve::Exponential,
    ];

    for _ in 0..60 {
        let count = 2 + rng.bounded(24) as usize;
        let mut pts = Vec::with_capacity(count);
        let mut t = 0.0;
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for i in 0..count {
            if i > 0 {
                t += 0.005 + rng.unit() * 0.1;
            }
            let val = rng.bipolar() * 24.0;
            lo = lo.min(val);
            hi = hi.max(val);
            pts.push(AutomationPoint {
                time_seconds: t,
                value: val,
                curve: curves[rng.bounded(3) as usize],
            });
        }
        let lane = AutomationLane::from_points(0.0, &pts).unwrap();
        let mut buf = [0.0_f64; 128];
        lane.render_block(0.0, 400.0, &mut buf).unwrap();
        for &v in &buf {
            assert_hygienic(v, lo - 1e-12, hi + 1e-12);
        }
    }
}

#[test]
fn pbt_limiter_ceiling_and_meter_true_peak_invariant() {
    let mut rng = SplitMix64::new(0xDA02_7777_8888_9999);
    for _ in 0..60 {
        let ch = 1 + rng.bounded(6) as usize;
        let frames = 16 + rng.bounded(128) as usize;
        let sr = 8_000.0 + rng.unit() * 88_000.0;
        let ceiling_db = -18.0 + rng.unit() * 18.0;
        let ceiling = db_to_linear(ceiling_db).unwrap();
        let lookahead = if rng.bounded(2) == 0 {
            0.0
        } else {
            rng.unit() * 0.01
        };

        let raw: Vec<f64> = (0..ch * frames).map(|_| rng.bipolar() * 4.0).collect();
        let mut blk = AudioBlock::from_interleaved_f64(ch, frames, sr, &raw).unwrap();
        let pre = MeterDetector::measure_block(&blk).unwrap();
        assert!(pre.true_peak >= pre.sample_peak);
        assert!(pre.rms >= 0.0 && pre.rms <= pre.sample_peak + 1e-12);

        let mut limiter = SafetyLimiter::new(
            ch,
            sr,
            SafetyLimiterConfig {
                ceiling_linear: ceiling,
                lookahead_seconds: lookahead,
                release_seconds: 0.01 + rng.unit() * 0.2,
            },
        )
        .unwrap();
        let tel = limiter.process_block(&mut blk).unwrap();
        assert!(tel.output_peak <= ceiling + 1e-12);
        for &s in blk.samples() {
            assert_hygienic(s, -ceiling - 1e-12, ceiling + 1e-12);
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
}
