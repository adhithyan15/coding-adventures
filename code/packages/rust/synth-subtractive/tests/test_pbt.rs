//! Deterministic property-based tests (inline `SplitMix64`, zero external deps)
//! for `synth-subtractive` (`SYN01`).

use synth_subtractive::{
    AdsrConfig, FilterKind, FilterMode, LadderFilter, LadderFilterConfig, LfoConfig, LfoWaveform,
    OscWaveform, PolyBlepOscConfig, PolyBlepOscillator, StealPolicy, SubtractiveSynth,
    SubtractiveSynthConfig, VoiceAllocator, ZdfSvfConfig, ZdfSvfFilter, MAX_UNISON, MAX_VOICES,
    SUBNORMAL_THRESHOLD,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_unit(&mut self) -> f64 {
        const SCALE: f64 = 1.0 / ((1u64 << 53) as f64);
        ((self.next_u64() >> 11) as f64) * SCALE
    }

    fn range_f64(&mut self, min: f64, max: f64) -> f64 {
        min + (max - min) * self.next_unit()
    }

    fn range_usize(&mut self, min: usize, max_inclusive: usize) -> usize {
        min + ((self.next_u64() as usize) % (max_inclusive - min + 1))
    }
}

#[test]
fn pbt_polyblep_oscillator_determinism_and_boundedness() {
    let mut rng = SplitMix64(0x5359_4E30_3101_0001);
    let waveforms = [
        OscWaveform::Saw,
        OscWaveform::Square,
        OscWaveform::Triangle,
        OscWaveform::Sine,
        OscWaveform::SubOsc,
        OscWaveform::Noise,
    ];

    for _ in 0..64 {
        let sr = rng.range_f64(8_000.0, 192_000.0);
        let wf = waveforms[rng.range_usize(0, waveforms.len() - 1)];
        let freq = rng.range_f64(20.0, 0.45 * sr);
        let duty = rng.range_f64(0.05, 0.95);
        let unison = rng.range_usize(1, MAX_UNISON);
        let detune = rng.range_f64(0.0, 1200.0);
        let spread = rng.range_f64(0.0, 1.0);
        let seed = rng.next_u64();

        let cfg = PolyBlepOscConfig {
            waveform: wf,
            freq_hz: freq,
            duty_cycle: duty,
            unison_voices: unison,
            detune_cents: detune,
            stereo_spread: spread,
            seed,
        };
        let mut a = PolyBlepOscillator::new(sr, cfg.clone()).unwrap();
        let mut b = PolyBlepOscillator::new(sr, cfg).unwrap();

        let frames = rng.range_usize(16, 256);
        let (mut al, mut ar) = (vec![0.0; frames], vec![0.0; frames]);
        let (mut bl, mut br) = (vec![0.0; frames], vec![0.0; frames]);
        a.render_stereo_block(&mut al, &mut ar).unwrap();
        b.render_stereo_block(&mut bl, &mut br).unwrap();

        for i in 0..frames {
            assert_eq!(al[i].to_bits(), bl[i].to_bits());
            assert_eq!(ar[i].to_bits(), br[i].to_bits());
            assert!(al[i].is_finite() && al[i].abs() <= 1.5);
            assert!(ar[i].is_finite() && ar[i].abs() <= 1.5);
            assert!(al[i] == 0.0 || al[i].abs() >= SUBNORMAL_THRESHOLD);
        }
    }
}

#[test]
fn pbt_zdf_svf_lyapunov_decay_and_bounded_output() {
    let mut rng = SplitMix64(0x5359_4E30_3102_0002);
    let modes = [
        FilterMode::Lowpass,
        FilterMode::Highpass,
        FilterMode::Bandpass,
        FilterMode::Notch,
    ];

    for _ in 0..64 {
        let sr = rng.range_f64(1_000.0, 192_000.0);
        let mode = modes[rng.range_usize(0, 3)];
        let fc = rng.range_f64(20.0, 0.45 * sr);
        let res = rng.range_f64(0.0, 0.995);
        let drive = rng.range_f64(0.1, 10.0);

        let mut svf = ZdfSvfFilter::new(
            sr,
            ZdfSvfConfig {
                mode,
                cutoff_hz: fc,
                resonance: res,
                drive,
            },
        )
        .unwrap();
        assert!(svf.g_coeff() >= SUBNORMAL_THRESHOLD);

        // Excite with extreme alternating finite samples.
        for _ in 0..32 {
            let x = match rng.range_usize(0, 3) {
                0 => f64::MAX,
                1 => -f64::MAX,
                2 => rng.range_f64(-1.0, 1.0),
                _ => 1.0e-312,
            };
            let y = svf.process_sample(x).unwrap();
            assert!(y.is_finite());
            assert!(y == 0.0 || y.abs() >= SUBNORMAL_THRESHOLD);
        }

        // Zero-input phase must decay monotonically even under dynamic cutoff changes.
        let mut prev_e = svf.total_energy_sq();
        for step in 0..128 {
            if step % 7 == 0 {
                let new_fc = rng.range_f64(20.0, 0.45 * sr);
                svf.set_cutoff(new_fc).unwrap();
            }
            let y = svf.process_sample(0.0).unwrap();
            assert!(y.is_finite());
            let e = svf.total_energy_sq();
            assert!(e.is_finite());
            assert!(e <= prev_e + 1.0e-12 * prev_e.max(1.0));
            prev_e = e;
        }
    }
}

#[test]
fn pbt_ladder_filter_stability_across_all_modes_and_extreme_inputs() {
    let mut rng = SplitMix64(0x5359_4E30_3103_0003);
    let modes = [
        FilterMode::Lowpass,
        FilterMode::Highpass,
        FilterMode::Bandpass,
        FilterMode::Notch,
    ];

    for _ in 0..64 {
        let sr = rng.range_f64(1_000.0, 192_000.0);
        let mode = modes[rng.range_usize(0, 3)];
        let fc = rng.range_f64(20.0, 0.45 * sr);
        let res = rng.range_f64(0.0, 0.99);
        let drive = rng.range_f64(0.1, 10.0);

        let mut ladder = LadderFilter::new(
            sr,
            LadderFilterConfig {
                mode,
                cutoff_hz: fc,
                resonance: res,
                drive,
            },
        )
        .unwrap();
        assert!(ladder.g_coeff() >= SUBNORMAL_THRESHOLD);

        for _ in 0..64 {
            let x = match rng.range_usize(0, 3) {
                0 => f64::MAX,
                1 => -f64::MAX,
                2 => rng.range_f64(-2.0, 2.0),
                _ => -1.0e-315,
            };
            let y = ladder.process_sample(x).unwrap();
            assert!(y.is_finite() && y.abs() < 1.0e4);
            assert!(y == 0.0 || y.abs() >= SUBNORMAL_THRESHOLD);
        }

        let start_e = ladder.total_energy_sq();
        for _ in 0..4096 {
            let y = ladder.process_sample(0.0).unwrap();
            assert!(y.is_finite());
        }
        let end_e = ladder.total_energy_sq();
        assert!(end_e <= start_e + 1.0e-12);
    }
}

#[test]
fn pbt_voice_allocator_invariants_across_all_steal_policies() {
    let mut rng = SplitMix64(0x5359_4E30_3104_0004);
    let policies = [
        StealPolicy::Oldest,
        StealPolicy::Quietest,
        StealPolicy::Lowest,
        StealPolicy::Highest,
    ];

    for &policy in &policies {
        for _ in 0..16 {
            let max_v = rng.range_usize(1, MAX_VOICES);
            let mut alloc = VoiceAllocator::new(max_v, policy).unwrap();

            for _ in 0..200 {
                let ch = rng.range_usize(0, 15) as u8;
                let note = rng.range_usize(0, 127) as u8;
                if rng.next_unit() < 0.7 {
                    let vel = rng.range_f64(0.05, 1.0);
                    let (idx, _) = alloc.allocate(ch, note, vel).unwrap();
                    alloc.set_amp_level(idx, rng.range_f64(0.0, 1.0)).unwrap();
                } else {
                    let released = alloc.release(ch, note).unwrap();
                    for idx in released {
                        if rng.next_unit() < 0.5 {
                            alloc.mark_idle(idx);
                        }
                    }
                }
                assert!(alloc.active_count() <= max_v);
            }
        }
    }
}

#[test]
fn pbt_subtractive_synth_mpe_and_chunk_partition_invariance() {
    let mut rng = SplitMix64(0x5359_4E30_3105_0005);
    let kinds = [FilterKind::ZdfSvf, FilterKind::Ladder];
    let lfo_waves = [
        LfoWaveform::Sine,
        LfoWaveform::Triangle,
        LfoWaveform::Saw,
        LfoWaveform::Square,
        LfoWaveform::SampleAndHold,
    ];

    for _ in 0..24 {
        let sr = rng.range_f64(22_050.0, 96_000.0);
        let kind = kinds[rng.range_usize(0, 1)];
        let cfg = SubtractiveSynthConfig {
            max_voices: rng.range_usize(2, 16),
            osc1_waveform: OscWaveform::Saw,
            osc2_waveform: OscWaveform::Square,
            unison_voices: rng.range_usize(1, 4),
            filter_kind: kind,
            filter_cutoff_hz: rng.range_f64(100.0, 0.4 * sr),
            filter_resonance: rng.range_f64(0.0, 0.9),
            lfo_config: LfoConfig {
                waveform: lfo_waves[rng.range_usize(0, 4)],
                rate_hz: rng.range_f64(0.1, 20.0),
                bipolar: true,
                seed: rng.next_u64(),
            },
            amp_adsr: AdsrConfig {
                attack_seconds: 0.002,
                decay_seconds: 0.05,
                sustain_level: 0.7,
                release_seconds: 0.05,
            },
            ..SubtractiveSynthConfig::default()
        };

        let mut whole = SubtractiveSynth::new(sr, cfg.clone()).unwrap();
        let mut chunked = SubtractiveSynth::new(sr, cfg).unwrap();

        for ch in 0..3u8 {
            let note = rng.range_usize(36, 84) as u8;
            let vel = rng.range_f64(0.2, 1.0);
            let bend = rng.range_f64(-96.0, 96.0);
            let cc74 = rng.range_f64(0.0, 1.0);
            let at = rng.range_f64(0.0, 1.0);
            for s in [&mut whole, &mut chunked] {
                s.note_on(ch, note, vel).unwrap();
                s.set_pitch_bend(ch, bend).unwrap();
                s.set_cc74(ch, cc74).unwrap();
                s.set_aftertouch(ch, at).unwrap();
            }
        }

        let total = 256;
        let split = rng.range_usize(1, total - 1);
        let (mut wl, mut wr) = (vec![0.0; total], vec![0.0; total]);
        let (mut cl, mut cr) = (vec![0.0; total], vec![0.0; total]);

        whole.render_block(&mut wl, &mut wr).unwrap();
        chunked
            .render_block(&mut cl[..split], &mut cr[..split])
            .unwrap();
        chunked
            .render_block(&mut cl[split..], &mut cr[split..])
            .unwrap();

        for i in 0..total {
            assert_eq!(wl[i].to_bits(), cl[i].to_bits());
            assert_eq!(wr[i].to_bits(), cr[i].to_bits());
            assert!(wl[i].is_finite() && wr[i].is_finite());
        }
    }
}
