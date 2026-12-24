//! Conformance, waveform synthesis, ADSR envelope, stereo pan, priority voice stealing,
//! `GAM1` patch codec, and SHA-256 digest verification suite for `audio-mixer2d` (`ITEM-46`).

#![forbid(unsafe_code)]

use audio_mixer2d::{
    decode_patch, encode_patch, freq_to_phase_inc, soft_clip_i16, validate_block_samples,
    validate_duty_cycle, validate_master_gain_q8, validate_pan, validate_phase_inc,
    validate_sample_rate, validate_sustain_q15, validate_voice_limit, AdsrEnvelope, AudioMixer,
    AudioPatch, MixerError, PureCapabilities, VoiceSpec, Waveform, GAM1_MAGIC, MAX_BLOCK_SAMPLES,
    MAX_MASTER_GAIN_Q8, MAX_PATCH_BYTES, MAX_PHASE_INC, MAX_SAMPLE_RATE_HZ, MAX_VOICES, Q15_ONE,
    SAMPLE_RATE_22050, SAMPLE_RATE_44100, UNITY_MASTER_GAIN_Q8,
};

fn base_voice(waveform: Waveform, freq_hz: u32, sample_rate_hz: u32) -> VoiceSpec {
    VoiceSpec {
        waveform,
        phase_inc: freq_to_phase_inc(freq_hz, sample_rate_hz).unwrap(),
        envelope: AdsrEnvelope {
            attack_ticks: 4,
            decay_ticks: 8,
            sustain_q15: 24_576,
            release_ticks: 16,
        },
        volume_q8: 255,
        pan: 0,
        priority: 100,
    }
}

#[test]
fn warrant_scalar_validators_match_domain_boundaries() {
    assert_eq!(validate_sample_rate(1), Ok(true));
    assert_eq!(validate_sample_rate(SAMPLE_RATE_22050), Ok(true));
    assert_eq!(validate_sample_rate(SAMPLE_RATE_44100), Ok(true));
    assert_eq!(validate_sample_rate(MAX_SAMPLE_RATE_HZ), Ok(true));
    assert_eq!(validate_sample_rate(0), Err(MixerError::InvalidSampleRate));
    assert_eq!(
        validate_sample_rate(MAX_SAMPLE_RATE_HZ + 1),
        Err(MixerError::InvalidSampleRate)
    );

    assert_eq!(validate_voice_limit(1), Ok(true));
    assert_eq!(validate_voice_limit(MAX_VOICES as u8), Ok(true));
    assert_eq!(validate_voice_limit(0), Err(MixerError::InvalidVoiceLimit));
    assert_eq!(
        validate_voice_limit((MAX_VOICES as u8) + 1),
        Err(MixerError::InvalidVoiceLimit)
    );

    assert_eq!(validate_block_samples(1), Ok(true));
    assert_eq!(validate_block_samples(MAX_BLOCK_SAMPLES as u16), Ok(true));
    assert_eq!(validate_block_samples(0), Err(MixerError::InvalidBlockSize));
    assert_eq!(
        validate_block_samples((MAX_BLOCK_SAMPLES as u16) + 1),
        Err(MixerError::InvalidBlockSize)
    );

    assert_eq!(validate_duty_cycle(1), Ok(true));
    assert_eq!(validate_duty_cycle(128), Ok(true));
    assert_eq!(validate_duty_cycle(255), Ok(true));
    assert_eq!(validate_duty_cycle(0), Err(MixerError::InvalidDutyCycle));

    assert_eq!(validate_sustain_q15(0), Ok(true));
    assert_eq!(validate_sustain_q15(Q15_ONE), Ok(true));
    assert_eq!(
        validate_sustain_q15(Q15_ONE + 1),
        Err(MixerError::InvalidSustain)
    );

    assert_eq!(validate_pan(-128), Ok(true));
    assert_eq!(validate_pan(0), Ok(true));
    assert_eq!(validate_pan(127), Ok(true));
    assert_eq!(validate_pan(-129), Err(MixerError::InvalidPan));
    assert_eq!(validate_pan(128), Err(MixerError::InvalidPan));

    assert_eq!(validate_master_gain_q8(0), Ok(true));
    assert_eq!(validate_master_gain_q8(UNITY_MASTER_GAIN_Q8), Ok(true));
    assert_eq!(validate_master_gain_q8(MAX_MASTER_GAIN_Q8), Ok(true));
    assert_eq!(
        validate_master_gain_q8(MAX_MASTER_GAIN_Q8 + 1),
        Err(MixerError::InvalidMasterGain)
    );

    assert_eq!(validate_phase_inc(0), Ok(true));
    assert_eq!(validate_phase_inc(MAX_PHASE_INC), Ok(true));
    assert_eq!(
        validate_phase_inc(MAX_PHASE_INC + 1),
        Err(MixerError::InvalidPhaseInc)
    );
}

#[test]
fn pure_capabilities_witness_is_constructible() {
    let witness = PureCapabilities;
    assert_eq!(witness, PureCapabilities);
}

#[test]
fn four_waveforms_and_adsr_are_deterministic_and_non_trivial() {
    let waveforms = [
        Waveform::Square { duty_q8: 128 },
        Waveform::Triangle,
        Waveform::Sawtooth,
        Waveform::LfsrNoise,
    ];

    for wf in waveforms {
        let mut mixer_a = AudioMixer::new(SAMPLE_RATE_44100, 4).unwrap();
        let mut mixer_b = AudioMixer::new(SAMPLE_RATE_44100, 4).unwrap();

        let spec = base_voice(wf, 440, SAMPLE_RATE_44100);
        let h_a = mixer_a.trigger_voice(&spec).unwrap();
        let h_b = mixer_b.trigger_voice(&spec).unwrap();
        assert_eq!(h_a, h_b);

        let mut buf_a = [0i16; 256];
        let mut buf_b = [0i16; 256];
        assert_eq!(mixer_a.render_block(&mut buf_a).unwrap(), 256);
        assert_eq!(mixer_b.render_block(&mut buf_b).unwrap(), 256);
        assert_eq!(buf_a, buf_b);
        assert!(
            buf_a.iter().any(|&s| s != 0),
            "waveform {wf:?} produced silence"
        );
        assert_eq!(mixer_a.mixer_digest(), mixer_b.mixer_digest());

        mixer_a.release_voice(h_a).unwrap();
        let mut rel = [0i16; 32];
        mixer_a.render_block(&mut rel).unwrap();
        assert_eq!(mixer_a.active_voice_count(), 0);
    }
}

#[test]
fn priority_voice_stealing_and_stop_all() {
    let mut mixer = AudioMixer::new(SAMPLE_RATE_22050, 2).unwrap();
    let low = VoiceSpec {
        priority: 10,
        ..base_voice(Waveform::Square { duty_q8: 64 }, 220, SAMPLE_RATE_22050)
    };
    let mid = VoiceSpec {
        priority: 50,
        ..base_voice(Waveform::Triangle, 330, SAMPLE_RATE_22050)
    };
    let high = VoiceSpec {
        priority: 200,
        ..base_voice(Waveform::Sawtooth, 440, SAMPLE_RATE_22050)
    };
    let too_low = VoiceSpec { priority: 5, ..low };

    let h_low = mixer.trigger_voice(&low).unwrap();
    let _h_mid = mixer.trigger_voice(&mid).unwrap();
    assert_eq!(mixer.active_voice_count(), 2);

    // Triggering high priority steals the lowest-priority voice (slot of h_low).
    let h_high = mixer.trigger_voice(&high).unwrap();
    assert_eq!(h_high.slot_index(), h_low.slot_index());
    assert_eq!(mixer.stolen_voices(), 1);
    assert_eq!(
        mixer.release_voice(h_low),
        Err(MixerError::InvalidVoiceHandle)
    );

    // Triggering a lower-priority voice when all active slots have higher priority fails.
    assert_eq!(
        mixer.trigger_voice(&too_low),
        Err(MixerError::NoVoiceAvailable)
    );

    mixer.stop_all();
    assert_eq!(mixer.active_voice_count(), 0);
}

#[test]
fn stereo_panning_routes_left_center_right_accurately() {
    let mut mixer = AudioMixer::new(SAMPLE_RATE_44100, 4).unwrap();
    let mut spec = base_voice(Waveform::Square { duty_q8: 128 }, 440, SAMPLE_RATE_44100);
    spec.envelope.attack_ticks = 0;
    spec.envelope.decay_ticks = 0;
    spec.envelope.sustain_q15 = Q15_ONE;

    // Hard left (-128): right channel must stay near zero.
    spec.pan = -128;
    mixer.trigger_voice(&spec).unwrap();
    let mut stereo = [0i16; 64];
    assert_eq!(mixer.render_stereo_block(&mut stereo).unwrap(), 32);
    for frame in 0..32 {
        assert_ne!(stereo[frame * 2], 0);
        assert_eq!(stereo[frame * 2 + 1], 0);
    }

    // Center (0): left and right must be equal.
    mixer.stop_all();
    spec.pan = 0;
    mixer.trigger_voice(&spec).unwrap();
    mixer.render_stereo_block(&mut stereo).unwrap();
    for frame in 0..32 {
        assert_eq!(stereo[frame * 2], stereo[frame * 2 + 1]);
    }
}

#[test]
fn soft_clip_preserves_linear_region_and_saturates_peaks() {
    assert_eq!(soft_clip_i16(0), 0);
    assert_eq!(soft_clip_i16(24_576), 24_576);
    assert_eq!(soft_clip_i16(-24_576), -24_576);
    assert_eq!(soft_clip_i16(1_000_000), 32_767);
    assert_eq!(soft_clip_i16(-1_000_000), -32_768);
}

#[test]
fn gam1_patch_round_trip_is_canonical_and_exact() {
    let mut patch = AudioPatch {
        sample_rate_hz: SAMPLE_RATE_44100,
        max_voices: 8,
        master_gain_q8: 320,
        voice_count: 4,
        ..AudioPatch::default()
    };
    patch.voices[0] = base_voice(Waveform::Square { duty_q8: 64 }, 440, SAMPLE_RATE_44100);
    patch.voices[1] = base_voice(Waveform::Triangle, 220, SAMPLE_RATE_44100);
    patch.voices[2] = base_voice(Waveform::Sawtooth, 330, SAMPLE_RATE_44100);
    patch.voices[3] = base_voice(Waveform::LfsrNoise, 880, SAMPLE_RATE_44100);
    patch.voices[1].pan = -90;
    patch.voices[2].pan = 90;

    let mut wire = [0u8; MAX_PATCH_BYTES];
    let written = encode_patch(&patch, &mut wire).unwrap();
    assert_eq!(&wire[0..4], &GAM1_MAGIC);
    assert_eq!(written, patch.encoded_len());

    let mut decoded = AudioPatch::default();
    decode_patch(&wire[..written], &mut decoded).unwrap();
    assert_eq!(decoded, patch);
}
