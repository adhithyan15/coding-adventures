//! Dedicated hostile-input security test suite for `synth-fm-wavetable` (SYN02).
//!
//! Covers all 4 CWE families:
//! - CWE-20 (Input / Config / MIDI / Algorithm validation)
//! - CWE-190 / CWE-369 / CWE-681 (Overflow, Div-by-Zero, NaN/Inf, IEEE-754 subnormals, envelope lockup)
//! - CWE-400 / CWE-674 / CWE-835 (Resource caps, DoS bounds, 64-voice stress, zero infinite loops)
//! - Transactional atomicity and MPE channel isolation.

use synth_fm_wavetable::{
    warrant_clamp_feedback_bps, warrant_clamp_mod_index_bps, warrant_flush_denormal_scaled,
    warrant_validate_algorithm, warrant_validate_block_len, warrant_validate_midi_event,
    warrant_validate_sample_rate, warrant_validate_voice_count, warrant_validate_wavetable_dims,
    CustomFmRouting, EnvelopeStage, FmOperatorConfig, FmPatchConfig, FmRouting, FmVoice,
    FmWavetableSynth, FreqMode, LfoConfig, OperatorEnvelope, OperatorEnvelopeConfig,
    StealPolicy, SynthConfig, SynthError, VoiceAllocator, WavetableBank, MAX_BLOCK_SAMPLES,
    MAX_FRAMES, MAX_FRAME_LEN, MAX_UNISON, MAX_VOICES, MAX_WAVETABLE_SAMPLE,
    SUBNORMAL_THRESHOLD, apply_wavefolder, warp_phase_distortion,
};

fn assert_no_hw_subnormal(x: f64, ctx: &str) {
    assert!(x.is_finite(), "{ctx}: non-finite value {x}");
    assert!(
        x == 0.0 || x.abs() >= SUBNORMAL_THRESHOLD,
        "{ctx}: sub-FTZ / hardware subnormal value {x:e}"
    );
    if x == 0.0 {
        assert!(!x.is_sign_negative(), "{ctx}: negative zero -0.0 emitted");
    }
}

#[test]
fn hostile_cwe_20_rejects_invalid_sample_rates_algorithms_and_configs() {
    for &bad_sr in &[
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        0.0,
        -48_000.0,
        7_999.999,
        384_000.001,
        1.0e-300,
    ] {
        assert_eq!(
            FmWavetableSynth::new(bad_sr, SynthConfig::default()).unwrap_err(),
            SynthError::InvalidSampleRate
        );
    }

    // Boundary valid sample rates
    assert!(FmWavetableSynth::new(8_000.0, SynthConfig::default()).is_ok());
    assert!(FmWavetableSynth::new(384_000.0, SynthConfig::default()).is_ok());

    for &bad_alg in &[0_u8, 33_u8, 255_u8] {
        let mut cfg = SynthConfig::default();
        cfg.fm_patch.routing = FmRouting::Dx7(bad_alg);
        assert_eq!(
            FmWavetableSynth::new(48_000.0, cfg).unwrap_err(),
            SynthError::InvalidAlgorithm
        );
    }

    // NaN / Inf / out-of-range parameters across FM, Wavetable, LFO, Envelope, Master
    let mut cfg = SynthConfig::default();
    cfg.fm_patch.feedback = f64::NAN;
    assert!(FmWavetableSynth::new(48_000.0, cfg).is_err());

    let mut cfg = SynthConfig::default();
    cfg.fm_patch.feedback = 1.0001;
    assert!(FmWavetableSynth::new(48_000.0, cfg).is_err());

    let mut cfg = SynthConfig::default();
    cfg.fm_patch.operators[0].mod_index = f64::INFINITY;
    assert!(FmWavetableSynth::new(48_000.0, cfg).is_err());

    let mut cfg = SynthConfig::default();
    cfg.fm_patch.operators[2].freq_mode = FreqMode::Ratio(64.1);
    assert!(FmWavetableSynth::new(48_000.0, cfg).is_err());

    let mut cfg = SynthConfig::default();
    cfg.fm_patch.operators[3].freq_mode = FreqMode::FixedHz(-1.0);
    assert!(FmWavetableSynth::new(48_000.0, cfg).is_err());

    let mut custom = CustomFmRouting::default();
    custom.matrix[0][1] = 16.5;
    let mut cfg = SynthConfig::default();
    cfg.fm_patch.routing = FmRouting::Custom(custom);
    assert!(FmWavetableSynth::new(48_000.0, cfg).is_err());

    let mut custom = CustomFmRouting::default();
    custom.matrix[2][3] = f64::NAN;
    let mut cfg = SynthConfig::default();
    cfg.fm_patch.routing = FmRouting::Custom(custom);
    assert!(FmWavetableSynth::new(48_000.0, cfg).is_err());

    let mut cfg = SynthConfig::default();
    cfg.wavetable.unison_voices = 0;
    assert!(FmWavetableSynth::new(48_000.0, cfg).is_err());

    let mut cfg = SynthConfig::default();
    cfg.wavetable.unison_voices = 9;
    assert!(FmWavetableSynth::new(48_000.0, cfg).is_err());

    let mut cfg = SynthConfig::default();
    cfg.wavetable.wavefold_drive = 0.5;
    assert!(FmWavetableSynth::new(48_000.0, cfg).is_err());

    let mut cfg = SynthConfig::default();
    cfg.wavetable.spectral_tilt = f64::NEG_INFINITY;
    assert!(FmWavetableSynth::new(48_000.0, cfg).is_err());

    let cfg = SynthConfig {
        lfo: LfoConfig {
            rate_hz: 201.0,
            ..LfoConfig::default()
        },
        ..Default::default()
    };
    assert!(FmWavetableSynth::new(48_000.0, cfg).is_err());
}

#[test]
fn hostile_cwe_400_enforces_voice_wavetable_and_block_resource_caps() {
    // Voice caps: 0 and 65 rejected; 64 accepted
    for &bad_v in &[0_usize, MAX_VOICES + 1, usize::MAX] {
        let cfg = SynthConfig {
            max_voices: bad_v,
            ..Default::default()
        };
        assert_eq!(
            FmWavetableSynth::new(48_000.0, cfg).unwrap_err(),
            SynthError::InvalidVoiceCount
        );
    }

    // Wavetable bank dimension caps
    assert!(WavetableBank::from_frames(vec![]).is_err());
    assert!(WavetableBank::from_frames(vec![vec![0.0; 64]; MAX_FRAMES + 1]).is_err());
    assert!(WavetableBank::from_frames(vec![vec![0.0; 32]]).is_err()); // < 64
    assert!(WavetableBank::from_frames(vec![vec![0.0; 1000]]).is_err()); // non-power-of-two
    assert!(WavetableBank::from_frames(vec![vec![0.0; MAX_FRAME_LEN * 2]]).is_err()); // > 4096
    assert!(WavetableBank::from_frames(vec![vec![0.0; 64], vec![0.0; 128]]).is_err()); // mismatch
    assert!(WavetableBank::from_frames(vec![vec![f64::NAN; 64]]).is_err());
    assert!(WavetableBank::from_frames(vec![vec![f64::INFINITY; 64]]).is_err());

    // Max valid wavetable: 64 frames x 4096 samples
    let max_bank = WavetableBank::pwm_sweep(MAX_FRAMES, MAX_FRAME_LEN).unwrap();
    assert_eq!(max_bank.num_frames(), MAX_FRAMES);
    assert_eq!(max_bank.frame_len(), MAX_FRAME_LEN);

    // Block size caps & transactional rollback
    let mut synth = FmWavetableSynth::new(48_000.0, SynthConfig::default()).unwrap();
    synth.note_on(0, 60, 0.9).unwrap();
    let before_slots = synth.voice_slots().to_vec();

    let mut empty = [];
    let mut empty_r = [];
    assert_eq!(
        synth.render_block(&mut empty, &mut empty_r).unwrap_err(),
        SynthError::InvalidBlockSize
    );

    let mut l_mis = [42.0; 16];
    let mut r_mis = [99.0; 8];
    assert_eq!(
        synth.render_block(&mut l_mis, &mut r_mis).unwrap_err(),
        SynthError::InvalidBlockSize
    );
    assert_eq!(l_mis, [42.0; 16]);
    assert_eq!(r_mis, [99.0; 8]);

    let mut l_over = vec![7.0; MAX_BLOCK_SAMPLES + 1];
    let mut r_over = vec![8.0; MAX_BLOCK_SAMPLES + 1];
    assert_eq!(
        synth.render_block(&mut l_over, &mut r_over).unwrap_err(),
        SynthError::InvalidBlockSize
    );
    assert!(l_over.iter().all(|&x| x == 7.0));
    assert!(r_over.iter().all(|&x| x == 8.0));
    assert_eq!(synth.voice_slots(), before_slots.as_slice());

    // Exact MAX_BLOCK_SAMPLES succeeds
    let mut l_max = vec![0.0; MAX_BLOCK_SAMPLES];
    let mut r_max = vec![0.0; MAX_BLOCK_SAMPLES];
    assert!(synth.render_block(&mut l_max, &mut r_max).is_ok());
}

#[test]
fn hostile_cwe_681_ultra_short_envelope_and_denormal_ftz_hygiene() {
    // Ultra-short non-zero attack times must NEVER overflow 1/(t*sr) -> +Inf -> 0.0
    for &(sr, atk) in &[
        (8_000.0, 1.0e-309),
        (48_000.0, 1.0e-314),
        (384_000.0, 1.0e-12),
        (8_000.0, 0.0),
    ] {
        let cfg = OperatorEnvelopeConfig {
            delay_seconds: 1.0e-310,
            attack_seconds: atk,
            decay1_seconds: 1.0e-310,
            break_level: 0.6,
            decay2_seconds: 0.01,
            sustain_level: 0.5,
            release_seconds: 1.0e-310,
        };
        let mut env = OperatorEnvelope::new(sr, cfg).unwrap();
        env.trigger(127, 1.0); // max positive key-rate scaling!
        let first = env.next_sample();
        assert!(
            first > 0.9,
            "sr={sr} atk={atk:e}: envelope locked at {first} instead of peaking"
        );
        assert_ne!(env.stage(), EnvelopeStage::Attack);
    }

    // Denormal decay & FTZ test in spectral tilt + envelopes
    let mut cfg = SynthConfig::default();
    cfg.wavetable.spectral_tilt = -0.95;
    cfg.amp_envelope = OperatorEnvelopeConfig::adsr(0.0, 0.005, 0.0, 0.005);
    for op in &mut cfg.fm_patch.operators {
        op.envelope = OperatorEnvelopeConfig::adsr(0.0, 0.005, 0.0, 0.005);
    }
    let mut synth = FmWavetableSynth::new(48_000.0, cfg).unwrap();
    synth.note_on(0, 60, 1.0e-25).unwrap(); // very tiny finite velocity
    let mut l = [0.0; 256];
    let mut r = [0.0; 256];
    for blk in 0..20 {
        synth.render_block(&mut l, &mut r).unwrap();
        for i in 0..256 {
            assert_no_hw_subnormal(l[i], &format!("block {blk} L[{i}]"));
            assert_no_hw_subnormal(r[i], &format!("block {blk} R[{i}]"));
        }
    }
}

#[test]
fn hostile_cwe_20_midi_mpe_isolation_and_amp_level_validation() {
    let mut alloc = VoiceAllocator::new(4, StealPolicy::Quietest).unwrap();

    // Out-of-bounds channels / notes / velocities / slots rejected
    assert_eq!(alloc.allocate(16, 60, 0.5).unwrap_err(), SynthError::OutOfRange("midi_channel"));
    assert_eq!(alloc.allocate(0, 128, 0.5).unwrap_err(), SynthError::OutOfRange("midi_note"));
    assert!(alloc.allocate(0, 60, f64::NAN).is_err());
    assert!(alloc.allocate(0, 60, -0.01).is_err());
    assert!(alloc.allocate(0, 60, 1.01).is_err());
    assert!(alloc.set_channel_pitch_bend(0, 96.1).is_err());
    assert!(alloc.set_channel_pitch_bend(0, f64::NAN).is_err());
    assert!(alloc.set_amp_level(4, 0.5).is_err());
    assert!(alloc.set_amp_level(0, f64::NAN).is_err());
    assert!(alloc.set_amp_level(0, 1.5).is_err());

    // Cross-channel MPE isolation check
    alloc.set_channel_pitch_bend(1, 48.0).unwrap();
    alloc.set_channel_aftertouch(1, 0.95).unwrap();
    alloc.set_channel_cc74(1, 0.88).unwrap();
    let s1 = alloc.allocate(1, 60, 0.8).unwrap().slot;
    assert_eq!(alloc.slots()[s1].pitch_bend_semitones, 48.0);
    alloc.release_note(1, 60).unwrap();
    alloc.mark_idle(s1).unwrap();

    // Channel 2 fresh note must NOT inherit channel 1's MPE state
    let s2 = alloc.allocate(2, 64, 0.8).unwrap().slot;
    assert_eq!(alloc.slots()[s2].pitch_bend_semitones, 0.0);
    assert_eq!(alloc.slots()[s2].aftertouch, 0.0);
    assert_eq!(alloc.slots()[s2].cc74, 0.5);

    // Polyphonic key aftertouch preserved when another note triggers on same channel
    let mut synth = FmWavetableSynth::new(48_000.0, SynthConfig::default()).unwrap();
    let slot_a = synth.note_on(0, 60, 0.8).unwrap();
    synth.set_note_aftertouch(0, 60, 0.92).unwrap();
    let slot_b = synth.note_on(0, 64, 0.8).unwrap();
    assert_ne!(slot_a, slot_b);
    assert_eq!(synth.voice_slots()[slot_a].aftertouch, 0.92);
    assert_eq!(synth.voice_slots()[slot_b].aftertouch, 0.0);
}

#[test]
fn hostile_64_voice_stress_and_extreme_frequencies_stay_finite() {
    let mut cfg = SynthConfig {
        max_voices: MAX_VOICES,
        ..Default::default()
    };
    cfg.wavetable.unison_voices = MAX_UNISON;
    cfg.wavetable.unison_detune_cents = 100.0;
    cfg.wavetable.wavefold_drive = 16.0;
    cfg.wavetable.wavefold_mix = 1.0;
    cfg.wavetable.phase_distortion = 0.95;
    cfg.wavetable.spectral_tilt = 1.0;
    cfg.fm_patch.feedback = 1.0;
    for op in &mut cfg.fm_patch.operators {
        op.mod_index = 16.0;
        op.freq_mode = FreqMode::Ratio(64.0);
    }

    let mut synth = FmWavetableSynth::new(48_000.0, cfg).unwrap();
    for v in 0..MAX_VOICES {
        let ch = (v % 16) as u8;
        let note = (36 + v) as u8;
        synth.note_on(ch, note, 1.0).unwrap();
    }
    assert_eq!(synth.active_voice_count(), MAX_VOICES);

    // Extreme ±96 semitone pitch bend pushing frequencies far past Nyquist
    for ch in 0..16 {
        synth.set_pitch_bend(ch, 96.0).unwrap();
    }

    let mut l = vec![0.0_f64; 1024];
    let mut r = vec![0.0_f64; 1024];
    for blk in 0..10 {
        synth.render_block(&mut l, &mut r).unwrap();
        for i in 0..1024 {
            assert_no_hw_subnormal(l[i], &format!("64-voice stress blk {blk} L[{i}]"));
            assert_no_hw_subnormal(r[i], &format!("64-voice stress blk {blk} R[{i}]"));
            assert!(l[i].abs() <= 1.0 + 1.0e-12);
            assert!(r[i].abs() <= 1.0 + 1.0e-12);
        }
    }

    // Nyquist-muted FM operator with non-zero Ratio must emit 0.0 (no stuck DC)
    let nyq_patch = FmPatchConfig {
        routing: FmRouting::Dx7(32),
        operators: [FmOperatorConfig {
            freq_mode: FreqMode::FixedHz(190_000.0),
            level: 1.0,
            ..FmOperatorConfig::default()
        }; 6],
        ..Default::default()
    };
    let mut fm_voice = FmVoice::new(48_000.0, &nyq_patch).unwrap();
    fm_voice.note_on(60, &nyq_patch);
    for _ in 0..64 {
        assert_eq!(fm_voice.process_sample(440.0, 1.0, 1.0, &nyq_patch), 0.0);
    }
}

#[test]
fn warrant_mirror_operations_match_contract() {
    assert_eq!(warrant_validate_sample_rate(8_000), Ok(true));
    assert_eq!(warrant_validate_sample_rate(384_000), Ok(true));
    assert_eq!(
        warrant_validate_sample_rate(7_999),
        Err(SynthError::InvalidSampleRate)
    );
    assert_eq!(
        warrant_validate_sample_rate(384_001),
        Err(SynthError::InvalidSampleRate)
    );

    assert_eq!(warrant_validate_algorithm(1), Ok(true));
    assert_eq!(warrant_validate_algorithm(32), Ok(true));
    assert_eq!(
        warrant_validate_algorithm(0),
        Err(SynthError::InvalidAlgorithm)
    );
    assert_eq!(
        warrant_validate_algorithm(33),
        Err(SynthError::InvalidAlgorithm)
    );

    assert_eq!(warrant_validate_voice_count(64), Ok(true));
    assert_eq!(
        warrant_validate_voice_count(0),
        Err(SynthError::InvalidVoiceCount)
    );
    assert_eq!(
        warrant_validate_voice_count(65),
        Err(SynthError::InvalidVoiceCount)
    );

    assert_eq!(warrant_validate_block_len(4096), Ok(true));
    assert_eq!(
        warrant_validate_block_len(0),
        Err(SynthError::InvalidBlockSize)
    );
    assert_eq!(
        warrant_validate_block_len(4097),
        Err(SynthError::InvalidBlockSize)
    );

    assert_eq!(warrant_validate_wavetable_dims(64, 2048), Ok(true));
    assert!(warrant_validate_wavetable_dims(0, 2048).is_err());
    assert!(warrant_validate_wavetable_dims(65, 2048).is_err());
    assert!(warrant_validate_wavetable_dims(8, 8192).is_err());

    assert_eq!(warrant_validate_midi_event(15, 127, 10_000), Ok(true));
    assert_eq!(
        warrant_validate_midi_event(16, 60, 5_000),
        Err(SynthError::OutOfRange("midi_channel"))
    );
    assert_eq!(
        warrant_validate_midi_event(0, 128, 5_000),
        Err(SynthError::OutOfRange("midi_note"))
    );
    assert_eq!(
        warrant_validate_midi_event(0, 60, 10_001),
        Err(SynthError::InvalidParameter("velocity"))
    );

    assert_eq!(warrant_clamp_feedback_bps(25_000), 10_000);
    assert_eq!(warrant_clamp_feedback_bps(-25_000), -10_000);
    assert_eq!(warrant_clamp_mod_index_bps(500_000), 160_000);
    assert_eq!(warrant_flush_denormal_scaled(0), 0);
    assert_eq!(warrant_flush_denormal_scaled(1), 1);
}

#[test]
fn regression_envelope_absorption_and_peak_hold_stages() {
    let sr = 48_000.0;
    // Regression 1a: tiny delta over long duration must NOT wedge at 1.0 via IEEE-754 absorption
    let cfg = OperatorEnvelopeConfig {
        delay_seconds: 0.0,
        attack_seconds: 0.0,
        decay1_seconds: 10.0,
        break_level: 1.0 - 1.0e-12,
        decay2_seconds: 0.01,
        sustain_level: 0.0,
        release_seconds: 0.01,
    };
    let mut env = OperatorEnvelope::new(sr, cfg).unwrap();
    env.trigger(60, 0.0);
    assert_eq!(env.next_sample(), 1.0);
    assert_eq!(env.stage(), EnvelopeStage::Decay1);
    for _ in 0..485_000 {
        env.next_sample();
    }
    assert_eq!(env.stage(), EnvelopeStage::Sustain);
    assert_eq!(env.current_level(), 0.0);

    // Regression 1b: break_level == 1.0 with decay1_seconds > 0.0 holds peak for configured duration
    let hold_cfg = OperatorEnvelopeConfig {
        delay_seconds: 0.0,
        attack_seconds: 0.0,
        decay1_seconds: 0.5,
        break_level: 1.0,
        decay2_seconds: 0.0,
        sustain_level: 0.0,
        release_seconds: 0.01,
    };
    let mut hold_env = OperatorEnvelope::new(sr, hold_cfg).unwrap();
    hold_env.trigger(60, 0.0);
    for _ in 0..7_200 {
        // 0.15s < 0.50s
        let v = hold_env.next_sample();
        assert_eq!(v, 1.0);
    }
    assert_eq!(hold_env.stage(), EnvelopeStage::Decay1);
    for _ in 0..17_000 {
        hold_env.next_sample();
    }
    assert_eq!(hold_env.stage(), EnvelopeStage::Sustain);
    assert_eq!(hold_env.current_level(), 0.0);
}

#[test]
fn regression_wavetable_sample_bounds_and_shaper_sanitization() {
    // Huge finite wavetable samples that would overflow FFT must be rejected cleanly
    assert_eq!(
        WavetableBank::from_frames(vec![vec![1.0e307; 64]]).unwrap_err(),
        SynthError::InvalidWavetable("wavetable sample magnitude exceeds MAX_WAVETABLE_SAMPLE")
    );
    assert!(WavetableBank::from_frames(vec![vec![MAX_WAVETABLE_SAMPLE + 0.01; 64]]).is_err());
    assert!(WavetableBank::from_frames(vec![vec![MAX_WAVETABLE_SAMPLE; 64]]).is_ok());

    // Public shapers must never return NaN/Inf on hostile inputs
    for &bad in &[f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.0] {
        let pd1 = warp_phase_distortion(bad, 0.5);
        let pd2 = warp_phase_distortion(0.25, bad);
        let wf1 = apply_wavefolder(bad, 4.0, 0.5);
        let wf2 = apply_wavefolder(0.5, bad, bad);
        for val in [pd1, pd2, wf1, wf2] {
            assert!(val.is_finite(), "shaper emitted non-finite {val}");
            assert!(!val.is_sign_negative() || val != 0.0);
        }
    }
}

#[test]
fn regression_fm_quietest_steal_zero_hz_mute_and_allocator_ftz() {
    // Regression 3a: Pure FM StealPolicy::Quietest must track FM carrier envelope level
    let mut cfg = SynthConfig {
        max_voices: 2,
        steal_policy: StealPolicy::Quietest,
        fm_mix: 1.0,
        wt_mix: 0.0,
        ..Default::default()
    };
    // Carrier OP1 decays to 0 in 5 ms; OP3 muted
    cfg.fm_patch.routing = FmRouting::Dx7(32);
    for op in &mut cfg.fm_patch.operators {
        op.level = 0.0;
        op.envelope = OperatorEnvelopeConfig::adsr(0.0, 0.005, 0.0, 0.005);
    }
    cfg.fm_patch.operators[0].level = 1.0;

    let mut synth = FmWavetableSynth::new(48_000.0, cfg).unwrap();
    let slot0 = synth.note_on(0, 60, 1.0).unwrap();
    let mut l = [0.0; 1024];
    let mut r = [0.0; 1024];
    synth.render_block(&mut l, &mut r).unwrap(); // > 21 ms, slot0 FM carrier has decayed to 0.0
    assert_eq!(synth.voice_slots()[slot0].amp_level, 0.0);

    let slot1 = synth.note_on(0, 64, 0.6).unwrap();
    let mut l1 = [0.0; 8];
    let mut r1 = [0.0; 8];
    synth.render_block(&mut l1, &mut r1).unwrap();
    assert!(synth.voice_slots()[slot1].amp_level > 0.5);

    // Next note_on must steal quiet slot0, NOT loud slot1
    let stolen_slot = synth.note_on(0, 67, 0.8).unwrap();
    assert_eq!(stolen_slot, slot0);
    assert_eq!(synth.voice_slots()[slot1].note, 64);

    // Regression 3b: FmVoice 0 Hz emits strictly 0.0 (not stuck DC)
    let zero_patch = FmPatchConfig {
        routing: FmRouting::Dx7(32),
        operators: [FmOperatorConfig {
            freq_mode: FreqMode::FixedHz(0.0),
            level: 1.0,
            envelope: OperatorEnvelopeConfig::adsr(0.0, 0.0, 1.0, 0.01),
            ..FmOperatorConfig::default()
        }; 6],
        ..Default::default()
    };
    let mut fm_voice = FmVoice::new(48_000.0, &zero_patch).unwrap();
    fm_voice.note_on(60, &zero_patch);
    for _ in 0..32 {
        assert_eq!(fm_voice.process_sample(440.0, 1.0, 1.0, &zero_patch), 0.0);
    }

    // Regression 3c: VoiceAllocator flushes hardware subnormals and -0.0
    let mut alloc = VoiceAllocator::new(2, StealPolicy::Oldest).unwrap();
    let tiny = f64::from_bits(1); // ~4.94e-324 hardware subnormal
    let slot = alloc.allocate(0, 60, tiny).unwrap().slot;
    assert_eq!(alloc.slots()[slot].velocity, 0.0);
    alloc.set_channel_pitch_bend(0, tiny).unwrap();
    alloc.set_channel_aftertouch(0, tiny).unwrap();
    alloc.set_note_aftertouch(0, 60, tiny).unwrap();
    alloc.set_channel_cc74(0, tiny).unwrap();
    alloc.set_channel_pitch_bend(0, -0.0).unwrap();
    let s = alloc.slots()[slot];
    assert_no_hw_subnormal(s.velocity, "alloc velocity");
    assert_no_hw_subnormal(s.pitch_bend_semitones, "alloc pitch_bend");
    assert_no_hw_subnormal(s.aftertouch, "alloc aftertouch");
    assert_no_hw_subnormal(s.cc74, "alloc cc74");
}
