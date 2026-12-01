//! Property-based tests using inline SplitMix64 PRNG (zero external crate deps).

use daw_envelope_lfo::{
    CurveShape, DahdsrConfig, DahdsrEnvelope, EnvelopeLfoError, LfoConfig, LfoEngine, LfoPolarity,
    LfoRate, LfoWaveform, LinearRampSmoother, ModRoute, ModulationMatrix, MsegConfig, MsegEnvelope,
    MsegPoint, OnePoleSmoother, TempoDivision, TriggerMode, MAX_MOD_NODES, MAX_MOD_ROUTES,
    MAX_STAGES, SUBNORMAL_THRESHOLD,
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
fn pbt_dahdsr_invariants_across_curves_and_triggers() {
    let mut rng = SplitMix64::new(0xDA01_0001_0002_0003);
    let curves = [
        CurveShape::Linear,
        CurveShape::Exponential,
        CurveShape::Logarithmic,
    ];
    let modes = [
        TriggerMode::Retrigger,
        TriggerMode::Legato,
        TriggerMode::Steal,
    ];

    for _ in 0..80 {
        let sr = 100.0 + rng.unit() * 96_000.0;
        let cfg = DahdsrConfig {
            delay_seconds: rng.unit() * 0.01,
            attack_seconds: rng.unit() * 0.02,
            hold_seconds: rng.unit() * 0.01,
            decay_seconds: rng.unit() * 0.02,
            sustain_level: rng.unit(),
            release_seconds: rng.unit() * 0.02,
            attack_curve: curves[rng.bounded(3) as usize],
            decay_curve: curves[rng.bounded(3) as usize],
            release_curve: curves[rng.bounded(3) as usize],
            trigger_mode: modes[rng.bounded(3) as usize],
        };
        let mut env = DahdsrEnvelope::new(sr, cfg).unwrap();
        env.note_on();
        let mut block = vec![0.0; 128];
        env.process_block(&mut block).unwrap();
        for &s in &block {
            assert_hygienic(s, 0.0, 1.0);
        }
        // Re-trigger mid-stream
        env.note_on();
        env.process_block(&mut block).unwrap();
        for &s in &block {
            assert_hygienic(s, 0.0, 1.0);
        }
        env.note_off();
        env.process_block(&mut block).unwrap();
        for &s in &block {
            assert_hygienic(s, 0.0, 1.0);
        }
    }
}

#[test]
fn pbt_mseg_monotonic_breakpoints_and_bounded_output() {
    let mut rng = SplitMix64::new(0xDA01_1111_2222_3333);
    let curves = [
        CurveShape::Linear,
        CurveShape::Exponential,
        CurveShape::Logarithmic,
    ];

    for _ in 0..60 {
        let count = 2 + rng.bounded((MAX_STAGES - 1) as u64) as usize;
        let mut t = 0.0;
        let mut points = Vec::with_capacity(count);
        for i in 0..count {
            if i > 0 {
                t += 0.001 + rng.unit() * 0.02;
            }
            points.push(MsegPoint {
                time_seconds: t,
                level: rng.unit(),
                curve: curves[rng.bounded(3) as usize],
            });
        }
        let sustain_idx = if count >= 3 && rng.bounded(2) == 0 {
            Some(1 + rng.bounded((count - 2) as u64) as usize)
        } else {
            None
        };
        let mut env = MsegEnvelope::new(
            1_000.0 + rng.unit() * 47_000.0,
            MsegConfig {
                points,
                sustain_index: sustain_idx,
                loop_range: None,
            },
        )
        .unwrap();
        env.note_on();
        let mut buf = [0.0; 256];
        env.process_block(&mut buf).unwrap();
        for &s in &buf {
            assert_hygienic(s, 0.0, 1.0);
        }
        env.note_off();
        env.process_block(&mut buf).unwrap();
        for &s in &buf {
            assert_hygienic(s, 0.0, 1.0);
        }
    }
}

#[test]
fn pbt_lfo_determinism_and_range() {
    let mut rng = SplitMix64::new(0xDA01_4444_5555_6666);
    let waveforms = [
        LfoWaveform::Sine,
        LfoWaveform::Triangle,
        LfoWaveform::SawUp,
        LfoWaveform::SawDown,
        LfoWaveform::Square,
        LfoWaveform::SampleAndHold,
    ];
    let divisions = [
        TempoDivision::Whole,
        TempoDivision::Half,
        TempoDivision::Quarter,
        TempoDivision::Eighth,
        TempoDivision::Sixteenth,
        TempoDivision::DottedQuarter,
        TempoDivision::TripletEighth,
    ];

    for _ in 0..60 {
        let sr = 1000.0 + rng.unit() * 95_000.0;
        let wf = waveforms[rng.bounded(waveforms.len() as u64) as usize];
        let pol = if rng.bounded(2) == 0 {
            LfoPolarity::Bipolar
        } else {
            LfoPolarity::Unipolar
        };
        let rate = if rng.bounded(2) == 0 {
            LfoRate::Hz(rng.unit() * 50.0)
        } else {
            LfoRate::TempoSync {
                bpm: 40.0 + rng.unit() * 200.0,
                division: divisions[rng.bounded(divisions.len() as u64) as usize],
            }
        };
        let cfg = LfoConfig {
            waveform: wf,
            rate,
            phase_offset: rng.unit(),
            polarity: pol,
            seed: rng.next_u64(),
        };
        let mut lfo = LfoEngine::new(sr, cfg).unwrap();
        let mut a = [0.0; 128];
        lfo.process_block(&mut a).unwrap();
        let (lo, hi) = match pol {
            LfoPolarity::Bipolar => (-1.0, 1.0),
            LfoPolarity::Unipolar => (0.0, 1.0),
        };
        for &s in &a {
            assert_hygienic(s, lo, hi);
        }
        lfo.reset_phase();
        let mut b = [0.0; 128];
        lfo.process_block(&mut b).unwrap();
        assert_eq!(a, b);
    }
}

#[test]
fn pbt_smoothers_never_overshoot_target() {
    let mut rng = SplitMix64::new(0xDA01_7777_8888_9999);
    for _ in 0..60 {
        let sr = 100.0 + rng.unit() * 48_000.0;
        let time = rng.unit() * 0.05;
        let init = rng.bipolar() * 10.0;
        let target = rng.bipolar() * 10.0;
        let lo = init.min(target) - 1e-12;
        let hi = init.max(target) + 1e-12;

        let mut op = OnePoleSmoother::new(sr, time, init).unwrap();
        op.set_target(target).unwrap();
        for _ in 0..128 {
            let v = op.next_sample();
            assert_hygienic(v, lo, hi);
        }

        let mut lr = LinearRampSmoother::new(sr, time, init).unwrap();
        lr.set_target(target).unwrap();
        for _ in 0..128 {
            let v = lr.next_sample();
            assert_hygienic(v, lo, hi);
        }
    }
}

#[test]
fn pbt_modulation_matrix_dags_accept_and_reverse_edges_reject() {
    let mut rng = SplitMix64::new(0xDA01_AAAA_BBBB_CCCC);
    for _ in 0..40 {
        let n = 4 + rng.bounded((MAX_MOD_NODES - 4) as u64) as usize;
        let mut mat = ModulationMatrix::new(n).unwrap();
        // Forward-only DAG edges i -> j (i < j)
        let route_count = 1 + rng.bounded((MAX_MOD_ROUTES / 2) as u64) as usize;
        for _ in 0..route_count {
            let a = rng.bounded((n - 1) as u64) as u16;
            let b = (a as usize + 1 + rng.bounded((n - 1 - a as usize) as u64) as usize) as u16;
            mat.add_route(ModRoute {
                source: a,
                target: b,
                depth: rng.bipolar() * 2.0,
                bipolar: rng.bounded(2) == 0,
            })
            .unwrap();
        }
        let base: Vec<f64> = (0..n).map(|_| rng.bipolar()).collect();
        let mut out = vec![0.0; n];
        mat.evaluate(&base, &mut out).unwrap();
        for &v in &out {
            assert_hygienic(v, -1.0, 1.0);
        }

        // Adding a reverse edge of an existing route must always fail with CycleDetected
        if let Some(first) = mat.routes().first().copied() {
            let res = mat.add_route(ModRoute {
                source: first.target,
                target: first.source,
                depth: 0.5,
                bipolar: true,
            });
            assert!(matches!(res, Err(EnvelopeLfoError::CycleDetected { .. })));
        }
    }
}
