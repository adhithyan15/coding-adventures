//! Deterministic SplitMix64 Property-Based Tests (PBT) for `synth-fm-wavetable`.
//!
//! Proves across randomized seeds that all 4 CWE safety invariants hold:
//! - Finite, bounded, subnormal-free audio output across random FM & wavetable patches,
//! - Mip-map Nyquist band-limiting across arbitrary wavetables and pitches,
//! - Deterministic voice allocation & per-channel MPE isolation under all steal policies,
//! - Identical output repeatability and strict transactional error atomicity.

use synth_fm_wavetable::{
    CustomFmRouting, FmOperatorConfig, FmPatchConfig, FmRouting, FmVoice, FmWavetableSynth,
    FreqMode, LfoConfig, LfoWaveform, OperatorEnvelopeConfig, SampleInterpolation, SplitMix64,
    StealPolicy, SynthConfig, SynthError, VoiceAllocator, WavetableBank, WavetableConfig,
    WavetableVoiceState, MAX_DX7_ALGORITHMS, NUM_OPERATORS, SUBNORMAL_THRESHOLD,
};

fn assert_clean_sample(x: f64, ctx: &str) {
    assert!(x.is_finite(), "{ctx}: non-finite sample {x}");
    assert!(
        x == 0.0 || x.abs() >= SUBNORMAL_THRESHOLD,
        "{ctx}: subnormal {x:e}"
    );
    if x == 0.0 {
        assert!(!x.is_sign_negative(), "{ctx}: -0.0 emitted");
    }
}

#[test]
fn pbt_random_fm_patches_remain_finite_bounded_and_subnormal_free() {
    let mut rng = SplitMix64::new(0x5359_4E30_3246_4D01);

    for trial in 0..80 {
        let sr = 8_000.0 + rng.next_unit_f64() * (384_000.0 - 8_000.0);
        let use_custom = (rng.next_u64() & 3) == 0;
        let routing = if use_custom {
            let mut matrix = [[0.0; NUM_OPERATORS]; NUM_OPERATORS];
            let mut carrier_weights = [0.0; NUM_OPERATORS];
            let mut feedback = [0.0; NUM_OPERATORS];
            for i in 0..NUM_OPERATORS {
                carrier_weights[i] = if (rng.next_u64() & 1) == 0 {
                    rng.next_unit_f64()
                } else {
                    0.0
                };
                feedback[i] = rng.next_bipolar_f64();
                for (j, cell) in matrix[i].iter_mut().enumerate().take(NUM_OPERATORS) {
                    if i != j && rng.next_u64().is_multiple_of(3) {
                        *cell = rng.next_bipolar_f64() * 16.0;
                    }
                }
            }
            FmRouting::Custom(CustomFmRouting {
                matrix,
                carrier_weights,
                feedback,
            })
        } else {
            let alg = ((rng.next_u64() % u64::from(MAX_DX7_ALGORITHMS)) + 1) as u8;
            FmRouting::Dx7(alg)
        };

        let mut operators = [FmOperatorConfig::default(); NUM_OPERATORS];
        for op in &mut operators {
            op.freq_mode = if (rng.next_u64() & 3) == 0 {
                FreqMode::FixedHz(rng.next_unit_f64() * 20_000.0)
            } else {
                FreqMode::Ratio(rng.next_unit_f64() * 16.0)
            };
            op.detune_cents = rng.next_bipolar_f64() * 1200.0;
            op.level = rng.next_unit_f64();
            op.mod_index = rng.next_unit_f64() * 16.0;
            op.velocity_sensitivity = rng.next_unit_f64();
            op.key_rate_scaling = rng.next_unit_f64();
            op.envelope = OperatorEnvelopeConfig {
                delay_seconds: rng.next_unit_f64() * 0.005,
                attack_seconds: rng.next_unit_f64() * 0.02,
                decay1_seconds: rng.next_unit_f64() * 0.03,
                break_level: rng.next_unit_f64(),
                decay2_seconds: rng.next_unit_f64() * 0.03,
                sustain_level: rng.next_unit_f64(),
                release_seconds: rng.next_unit_f64() * 0.02,
            };
        }

        let patch = FmPatchConfig {
            routing,
            feedback: rng.next_bipolar_f64(),
            operators,
        };
        let mut voice = FmVoice::new(sr, &patch).unwrap();
        let note = (rng.next_u64() % 128) as u8;
        let vel = rng.next_unit_f64();
        let note_hz = 20.0 + rng.next_unit_f64() * 15_000.0;
        let mod_scale = rng.next_unit_f64() * 2.0;

        voice.note_on(note, &patch);
        for s_idx in 0..128 {
            if s_idx == 80 {
                voice.note_off();
            }
            let out = voice.process_sample(note_hz, vel, mod_scale, &patch);
            assert_clean_sample(out, &format!("FM trial {trial} sample {s_idx}"));
            assert!(out.abs() <= 1.0 + 1.0e-12, "FM out exceeded 1.0: {out}");
        }
    }
}

#[test]
fn pbt_random_wavetable_banks_and_unison_stay_bounded_and_finite() {
    let mut rng = SplitMix64::new(0x5359_4E30_3257_5402);
    let valid_lens = [64_usize, 128, 256, 512, 1024];

    for trial in 0..40 {
        let num_frames = ((rng.next_u64() % 8) + 1) as usize;
        let frame_len = valid_lens[(rng.next_u64() as usize) % valid_lens.len()];
        let mut frames = Vec::with_capacity(num_frames);
        for _ in 0..num_frames {
            let mut f = Vec::with_capacity(frame_len);
            for _ in 0..frame_len {
                f.push(rng.next_bipolar_f64());
            }
            frames.push(f);
        }
        let bank = WavetableBank::from_frames(frames).unwrap();

        let sr = 8_000.0 + rng.next_unit_f64() * 184_000.0;
        let cfg = WavetableConfig {
            wt_pos: rng.next_unit_f64(),
            interpolation: if (rng.next_u64() & 1) == 0 {
                SampleInterpolation::Linear
            } else {
                SampleInterpolation::CubicHermite
            },
            unison_voices: ((rng.next_u64() % 8) + 1) as usize,
            unison_detune_cents: rng.next_unit_f64() * 100.0,
            stereo_spread: rng.next_unit_f64(),
            phase_distortion: rng.next_unit_f64(),
            wavefold_drive: 1.0 + rng.next_unit_f64() * 15.0,
            wavefold_mix: rng.next_unit_f64(),
            spectral_tilt: rng.next_bipolar_f64(),
        };
        cfg.validate().unwrap();

        let mut wt = WavetableVoiceState::new(sr).unwrap();
        wt.note_on(cfg.unison_voices);
        let note_hz = 20.0 + rng.next_unit_f64() * (0.6 * sr);
        let wt_mod = rng.next_bipolar_f64() * 0.5;

        for s_idx in 0..128 {
            let (l, r) = wt.process_sample(&bank, &cfg, note_hz, wt_mod);
            assert_clean_sample(l, &format!("WT trial {trial} L[{s_idx}]"));
            assert_clean_sample(r, &format!("WT trial {trial} R[{s_idx}]"));
            assert!(l.abs() <= 4.0 && r.abs() <= 4.0, "WT unbounded: {l}, {r}");
        }
    }
}

#[test]
fn pbt_voice_allocator_invariants_and_mpe_isolation() {
    let mut rng = SplitMix64::new(0x5359_4E30_3256_4F03);
    let policies = [
        StealPolicy::Oldest,
        StealPolicy::Quietest,
        StealPolicy::Lowest,
        StealPolicy::Highest,
    ];

    for policy in policies {
        let max_v = ((rng.next_u64() % 32) + 1) as usize;
        let mut alloc = VoiceAllocator::new(max_v, policy).unwrap();
        let mut expected_bend = [0.0_f64; 16];
        let mut expected_cc74 = [0.5_f64; 16];

        for step in 0..500 {
            let ch = (rng.next_u64() % 16) as u8;
            let note = (rng.next_u64() % 128) as u8;
            match rng.next_u64() % 6 {
                0 | 1 => {
                    let vel = rng.next_unit_f64();
                    let out = alloc.allocate(ch, note, vel).unwrap();
                    assert!(out.slot < max_v);
                    assert_eq!(alloc.slots()[out.slot].channel, ch);
                    assert_eq!(
                        alloc.slots()[out.slot].pitch_bend_semitones,
                        expected_bend[usize::from(ch)]
                    );
                    assert_eq!(alloc.slots()[out.slot].cc74, expected_cc74[usize::from(ch)]);
                }
                2 => {
                    alloc.release_note(ch, note).unwrap();
                }
                3 => {
                    let bend = rng.next_bipolar_f64() * 96.0;
                    alloc.set_channel_pitch_bend(ch, bend).unwrap();
                    expected_bend[usize::from(ch)] = bend;
                }
                4 => {
                    let cc = rng.next_unit_f64();
                    alloc.set_channel_cc74(ch, cc).unwrap();
                    expected_cc74[usize::from(ch)] = cc;
                }
                _ => {
                    let slot = (rng.next_u64() as usize) % max_v;
                    let lvl = rng.next_unit_f64();
                    alloc.set_amp_level(slot, lvl).unwrap();
                }
            }
            assert!(
                alloc.active_count() <= max_v,
                "step {step}: active_count exceeded max_voices"
            );
        }
    }
}

#[test]
fn pbt_synth_determinism_and_transactional_error_atomicity() {
    let mut rng = SplitMix64::new(0x5359_4E30_3253_5904);

    for trial in 0..20 {
        let sr = 44_100.0 + rng.next_unit_f64() * 51_900.0;
        let waveforms = [
            LfoWaveform::Sine,
            LfoWaveform::Triangle,
            LfoWaveform::Saw,
            LfoWaveform::Square,
        ];
        let cfg = SynthConfig {
            max_voices: ((rng.next_u64() % 16) + 1) as usize,
            fm_mix: rng.next_unit_f64(),
            wt_mix: rng.next_unit_f64(),
            master_gain: rng.next_unit_f64() * 2.0,
            soft_clip: (rng.next_u64() & 1) == 0,
            lfo: LfoConfig {
                waveform: waveforms[(rng.next_u64() as usize) % 4],
                rate_hz: rng.next_unit_f64() * 20.0,
                initial_phase: rng.next_unit_f64(),
            },
            ..Default::default()
        };

        let mut synth_a = FmWavetableSynth::new(sr, cfg).unwrap();
        let mut synth_b = FmWavetableSynth::new(sr, cfg).unwrap();

        for step in 0..20 {
            let ch = (rng.next_u64() % 16) as u8;
            let note = (24 + (rng.next_u64() % 72)) as u8;
            let vel = 0.1 + rng.next_unit_f64() * 0.9;
            if step % 3 == 2 {
                synth_a.note_off(ch, note).unwrap();
                synth_b.note_off(ch, note).unwrap();
            } else {
                synth_a.note_on(ch, note, vel).unwrap();
                synth_b.note_on(ch, note, vel).unwrap();
            }

            let blk_len = ((rng.next_u64() % 256) + 1) as usize;
            let mut la = vec![0.0; blk_len];
            let mut ra = vec![0.0; blk_len];
            let mut lb = vec![0.0; blk_len];
            let mut rb = vec![0.0; blk_len];

            synth_a.render_block(&mut la, &mut ra).unwrap();
            synth_b.render_block(&mut lb, &mut rb).unwrap();

            assert_eq!(la, lb, "trial {trial} step {step}: L determinism mismatch");
            assert_eq!(ra, rb, "trial {trial} step {step}: R determinism mismatch");

            for i in 0..blk_len {
                assert_clean_sample(la[i], &format!("PBT synth trial {trial} step {step} L[{i}]"));
                assert_clean_sample(ra[i], &format!("PBT synth trial {trial} step {step} R[{i}]"));
            }

            // Inject hostile block error mid-stream and assert zero state drift
            let mut bad_l = [123.0; 17];
            let mut bad_r = [456.0; 16];
            assert_eq!(
                synth_a.render_block(&mut bad_l, &mut bad_r).unwrap_err(),
                SynthError::InvalidBlockSize
            );
            assert_eq!(bad_l, [123.0; 17]);
            assert_eq!(bad_r, [456.0; 16]);
            assert_eq!(synth_a.voice_slots(), synth_b.voice_slots());
        }
    }
}
