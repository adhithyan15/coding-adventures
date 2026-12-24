//! Hostile-input CVE proof suite and seeded >= 2,500-case fuzz campaign for
//! `audio-mixer2d` (`ITEM-46`).
//!
//! Covers:
//! - `CWE-20`: invalid sample rates (`0`, `> 96_000`), voice limits (`0`, `> 16`),
//!   block sizes (`0`, `> 2_048`, odd stereo), `duty_q8 == 0`, `sustain_q15 > 32_767`,
//!   `master_gain_q8 > 1_024`, `phase_inc > MAX_PHASE_INC` rejected atomically.
//! - `CWE-190` / `CWE-369`: `u32::MAX` / `u16::MAX` / `i64::MIN` / `i64::MAX` arithmetic
//!   boundaries and zero-denominator / zero-tick ADSR paths with zero overflow or panic.
//! - `CWE-117`: error `Display` outputs contain no control characters (`\r`, `\n`, `\x1b`).
//! - `CWE-345` / checksum tampering: bit flips in `GAM1` header, payload, or trailing SHA-256
//!   fail with `ChecksumMismatch` / `MalformedPatch` while preserving `dest` atomically.
//! - `CWE-400` / `CWE-835`: 10,000-iteration trigger/render/steal flood stays strictly bounded.
//! - Deterministic `2,600`-case hostile fuzz campaign.

#![forbid(unsafe_code)]

use audio_mixer2d::{
    decode_patch, encode_patch, freq_to_phase_inc, soft_clip_i16, AdsrEnvelope, AudioMixer,
    AudioPatch, MixerError, VoiceSpec, Waveform, MAX_BLOCK_SAMPLES, MAX_MASTER_GAIN_Q8,
    MAX_PATCH_BYTES, MAX_PHASE_INC, MAX_SAMPLE_RATE_HZ, MAX_VOICES, Q15_ONE, SAMPLE_RATE_44100,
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

    fn next_u8(&mut self) -> u8 {
        (self.next_u64() >> 56) as u8
    }

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() >> 48) as u16
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }
}

fn baseline_patch() -> AudioPatch {
    let mut patch = AudioPatch {
        sample_rate_hz: SAMPLE_RATE_44100,
        max_voices: 4,
        master_gain_q8: 256,
        voice_count: 2,
        ..AudioPatch::default()
    };
    patch.voices[0] = VoiceSpec {
        waveform: Waveform::Square { duty_q8: 128 },
        phase_inc: freq_to_phase_inc(440, SAMPLE_RATE_44100).unwrap(),
        envelope: AdsrEnvelope::default(),
        volume_q8: 200,
        pan: -64,
        priority: 100,
    };
    patch.voices[1] = VoiceSpec {
        waveform: Waveform::LfsrNoise,
        phase_inc: freq_to_phase_inc(880, SAMPLE_RATE_44100).unwrap(),
        envelope: AdsrEnvelope::default(),
        volume_q8: 180,
        pan: 64,
        priority: 90,
    };
    patch
}

#[test]
fn cwe20_invalid_configs_and_bounds_rejected_atomically() {
    for &bad_sr in &[0, MAX_SAMPLE_RATE_HZ + 1, u32::MAX] {
        assert_eq!(
            AudioMixer::new(bad_sr, 4),
            Err(MixerError::InvalidSampleRate)
        );
        assert_eq!(
            freq_to_phase_inc(440, bad_sr),
            Err(MixerError::InvalidSampleRate)
        );
    }

    for &bad_voices in &[0, (MAX_VOICES as u8) + 1, u8::MAX] {
        assert_eq!(
            AudioMixer::new(SAMPLE_RATE_44100, bad_voices),
            Err(MixerError::InvalidVoiceLimit)
        );
    }

    let mut mixer = AudioMixer::new(SAMPLE_RATE_44100, 4).unwrap();
    let baseline_digest = mixer.mixer_digest();

    assert_eq!(
        mixer.set_master_gain_q8(MAX_MASTER_GAIN_Q8 + 1),
        Err(MixerError::InvalidMasterGain)
    );
    assert_eq!(mixer.mixer_digest(), baseline_digest);

    let mut empty_buf = [];
    assert_eq!(
        mixer.render_block(&mut empty_buf),
        Err(MixerError::InvalidBlockSize)
    );
    assert_eq!(
        mixer.render_stereo_block(&mut empty_buf),
        Err(MixerError::InvalidBlockSize)
    );

    let mut odd_stereo = [0i16; 3];
    assert_eq!(
        mixer.render_stereo_block(&mut odd_stereo),
        Err(MixerError::InvalidBlockSize)
    );

    let mut oversized = vec![0i16; MAX_BLOCK_SAMPLES + 1];
    assert_eq!(
        mixer.render_block(&mut oversized),
        Err(MixerError::InvalidBlockSize)
    );

    let mut oversized_stereo = vec![0i16; MAX_BLOCK_SAMPLES * 2 + 2];
    assert_eq!(
        mixer.render_stereo_block(&mut oversized_stereo),
        Err(MixerError::InvalidBlockSize)
    );
    assert_eq!(mixer.mixer_digest(), baseline_digest);

    // Invalid VoiceSpecs leave mixer state untouched.
    let bad_duty = VoiceSpec {
        waveform: Waveform::Square { duty_q8: 0 },
        ..VoiceSpec::default()
    };
    assert_eq!(
        mixer.trigger_voice(&bad_duty),
        Err(MixerError::InvalidDutyCycle)
    );

    let bad_phase = VoiceSpec {
        phase_inc: MAX_PHASE_INC + 1,
        ..VoiceSpec::default()
    };
    assert_eq!(
        mixer.trigger_voice(&bad_phase),
        Err(MixerError::InvalidPhaseInc)
    );

    let bad_sustain = VoiceSpec {
        envelope: AdsrEnvelope {
            sustain_q15: Q15_ONE + 1,
            ..AdsrEnvelope::default()
        },
        ..VoiceSpec::default()
    };
    assert_eq!(
        mixer.trigger_voice(&bad_sustain),
        Err(MixerError::InvalidSustain)
    );
    assert_eq!(mixer.mixer_digest(), baseline_digest);
}

#[test]
fn cwe190_cwe369_and_cwe117_extremes_and_error_display_safe() {
    assert_eq!(soft_clip_i16(i64::MAX), i16::MAX);
    assert_eq!(soft_clip_i16(i64::MIN), i16::MIN);

    let mut mixer = AudioMixer::new(MAX_SAMPLE_RATE_HZ, MAX_VOICES as u8).unwrap();
    mixer.set_master_gain_q8(MAX_MASTER_GAIN_Q8).unwrap();

    // Zero attack/decay/release ticks must never divide by zero.
    let zero_adsr = VoiceSpec {
        waveform: Waveform::Triangle,
        phase_inc: MAX_PHASE_INC,
        envelope: AdsrEnvelope {
            attack_ticks: 0,
            decay_ticks: 0,
            sustain_q15: Q15_ONE,
            release_ticks: 0,
        },
        volume_q8: u8::MAX,
        pan: i8::MIN,
        priority: u8::MAX,
    };
    let h = mixer.trigger_voice(&zero_adsr).unwrap();
    let mut out = [0i16; 16];
    mixer.render_block(&mut out).unwrap();
    mixer.release_voice(h).unwrap();
    assert_eq!(mixer.active_voice_count(), 0);

    let errors = [
        MixerError::InvalidSampleRate,
        MixerError::InvalidVoiceLimit,
        MixerError::InvalidBlockSize,
        MixerError::InvalidDutyCycle,
        MixerError::InvalidSustain,
        MixerError::InvalidPan,
        MixerError::InvalidMasterGain,
        MixerError::InvalidPhaseInc,
        MixerError::InvalidVoiceHandle,
        MixerError::NoVoiceAvailable,
        MixerError::BufferTooSmall,
        MixerError::MalformedPatch,
        MixerError::ChecksumMismatch,
    ];
    for err in errors {
        let s = err.to_string();
        assert!(!s.bytes().any(|b| b < 0x20 || b == 0x7f));
    }
}

#[test]
fn gam1_tampering_and_truncation_preserve_destination_atomically() {
    let patch = baseline_patch();
    let mut wire = [0u8; MAX_PATCH_BYTES];
    let len = encode_patch(&patch, &mut wire).unwrap();

    let sentinel = AudioPatch {
        sample_rate_hz: 22_050,
        max_voices: 3,
        master_gain_q8: 111,
        voice_count: 0,
        ..AudioPatch::default()
    };

    // Every single bit-flip position in the valid wire must fail and preserve `dest`.
    for idx in 0..len {
        let mut corrupted = wire[..len].to_vec();
        corrupted[idx] ^= 0x01;
        let mut dest = sentinel;
        let res = decode_patch(&corrupted, &mut dest);
        assert!(res.is_err(), "bit flip at byte {idx} was accepted");
        assert_eq!(dest, sentinel, "dest mutated on error at byte {idx}");
    }

    // Truncated buffers must fail and preserve `dest`.
    for trunc in 0..len {
        let mut dest = sentinel;
        assert!(decode_patch(&wire[..trunc], &mut dest).is_err());
        assert_eq!(dest, sentinel);
    }
}

#[test]
fn cwe400_cwe835_bounded_flood_and_2600_case_hostile_fuzz() {
    let mut mixer = AudioMixer::new(SAMPLE_RATE_44100, MAX_VOICES as u8).unwrap();
    let mut block = [0i16; 64];
    let spec = VoiceSpec {
        waveform: Waveform::Sawtooth,
        phase_inc: 0x0100_0000,
        envelope: AdsrEnvelope::default(),
        volume_q8: 128,
        pan: 0,
        priority: 50,
    };

    for _ in 0..10_000 {
        let _ = mixer.trigger_voice(&spec);
        mixer.render_block(&mut block).unwrap();
        assert!(mixer.active_voice_count() <= MAX_VOICES);
    }

    let mut rng = SplitMix64(0xCAFE_BABE_1234_5678);
    let mut stereo_buf = [0i16; 128];
    let mut wire = [0u8; MAX_PATCH_BYTES];
    let mut fuzz_mixer = AudioMixer::new(SAMPLE_RATE_44100, MAX_VOICES as u8).unwrap();
    let mut dest_patch = baseline_patch();

    for case in 0..2_600 {
        let wf = match rng.next_u8() % 4 {
            0 => Waveform::Square {
                duty_q8: rng.next_u8(),
            },
            1 => Waveform::Triangle,
            2 => Waveform::Sawtooth,
            _ => Waveform::LfsrNoise,
        };
        let voice = VoiceSpec {
            waveform: wf,
            phase_inc: rng.next_u32(),
            envelope: AdsrEnvelope {
                attack_ticks: rng.next_u16() % 32,
                decay_ticks: rng.next_u16() % 32,
                sustain_q15: rng.next_u16(),
                release_ticks: rng.next_u16() % 32,
            },
            volume_q8: rng.next_u8(),
            pan: rng.next_u8() as i8,
            priority: rng.next_u8(),
        };

        let expect_ok = voice.validate().is_ok();
        let before_digest = fuzz_mixer.mixer_digest();
        let res = fuzz_mixer.trigger_voice(&voice);
        if !expect_ok {
            assert!(res.is_err(), "case {case} invalid voice accepted");
            assert_eq!(fuzz_mixer.mixer_digest(), before_digest);
        }

        if case % 5 == 0 {
            let frames = ((rng.next_u8() as usize) % 64).max(1);
            fuzz_mixer
                .render_stereo_block(&mut stereo_buf[..frames * 2])
                .unwrap();
        }

        if case % 13 == 0 {
            // Mutate random bytes into wire and ensure decode_patch never panics or corrupts dest.
            let len = ((rng.next_u16() as usize) % MAX_PATCH_BYTES).max(1);
            for b in &mut wire[..len] {
                *b = rng.next_u8();
            }
            let snapshot = dest_patch;
            if decode_patch(&wire[..len], &mut dest_patch).is_err() {
                assert_eq!(dest_patch, snapshot);
            }
        }
    }
}
