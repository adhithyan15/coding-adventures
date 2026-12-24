//! Runtime capability conformance gate (`VER08b`) for `audio-mixer2d`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates a compact `AudioMixer` and PCM / `GAM1` buffers during Phase A setup
//! prior to arming `Rings::ALL` seccomp + Landlock sandboxing so glibc never issues
//! `mremap` or dynamic allocations during the sandboxed Phase B exercise.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use audio_mixer2d::{
    decode_patch, encode_patch, freq_to_phase_inc, validate_block_samples, validate_duty_cycle,
    validate_master_gain_q8, validate_pan, validate_phase_inc, validate_sample_rate,
    validate_sustain_q15, validate_voice_limit, AdsrEnvelope, AudioMixer, AudioPatch, MixerError,
    VoiceSpec, Waveform, MAX_BLOCK_SAMPLES, MAX_MASTER_GAIN_Q8, MAX_PATCH_BYTES, MAX_PHASE_INC,
    MAX_SAMPLE_RATE_HZ, MAX_VOICES, Q15_ONE, SAMPLE_RATE_44100,
};
use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    let mut mixer = AudioMixer::new(SAMPLE_RATE_44100, 8).expect("mixer");
    let mut mono = vec![0i16; 256];
    let mut stereo = vec![0i16; 512];
    let mut wire = [0u8; MAX_PATCH_BYTES];
    let mut patch = AudioPatch {
        sample_rate_hz: SAMPLE_RATE_44100,
        max_voices: 8,
        master_gain_q8: 256,
        voice_count: 1,
        ..AudioPatch::default()
    };
    patch.voices[0] = VoiceSpec {
        waveform: Waveform::Square { duty_q8: 128 },
        phase_inc: freq_to_phase_inc(440, SAMPLE_RATE_44100).expect("phase"),
        envelope: AdsrEnvelope::default(),
        volume_q8: 255,
        pan: -32,
        priority: 100,
    };
    let mut decoded = AudioPatch::default();

    Box::new(move || {
        let mut checks = Vec::with_capacity(4);

        let validators_ok = validate_sample_rate(SAMPLE_RATE_44100).is_ok()
            && validate_sample_rate(0) == Err(MixerError::InvalidSampleRate)
            && validate_sample_rate(MAX_SAMPLE_RATE_HZ + 1) == Err(MixerError::InvalidSampleRate)
            && validate_voice_limit(MAX_VOICES as u8).is_ok()
            && validate_voice_limit(0) == Err(MixerError::InvalidVoiceLimit)
            && validate_block_samples(MAX_BLOCK_SAMPLES as u16).is_ok()
            && validate_block_samples(0) == Err(MixerError::InvalidBlockSize)
            && validate_duty_cycle(128).is_ok()
            && validate_duty_cycle(0) == Err(MixerError::InvalidDutyCycle)
            && validate_sustain_q15(Q15_ONE).is_ok()
            && validate_sustain_q15(Q15_ONE + 1) == Err(MixerError::InvalidSustain)
            && validate_pan(-128).is_ok()
            && validate_pan(128) == Err(MixerError::InvalidPan)
            && validate_master_gain_q8(MAX_MASTER_GAIN_Q8).is_ok()
            && validate_master_gain_q8(MAX_MASTER_GAIN_Q8 + 1)
                == Err(MixerError::InvalidMasterGain)
            && validate_phase_inc(MAX_PHASE_INC).is_ok()
            && validate_phase_inc(MAX_PHASE_INC + 1) == Err(MixerError::InvalidPhaseInc);
        checks.push(check("warrant contract validators", validators_ok));

        mixer.stop_all();
        let h = mixer.trigger_voice(&patch.voices[0]).is_ok();
        let mono_ok = mixer.render_block(&mut mono).is_ok() && mono.iter().any(|&s| s != 0);
        let stereo_ok = mixer.render_stereo_block(&mut stereo).is_ok();
        checks.push(check(
            "trigger + render mono/stereo zero-alloc",
            h && mono_ok && stereo_ok,
        ));

        let digest_ok = mixer.mixer_digest() != [0u8; 32];
        let codec_ok = encode_patch(&patch, &mut wire)
            .and_then(|len| decode_patch(&wire[..len], &mut decoded))
            .is_ok()
            && decoded == patch;
        checks.push(check(
            "gam1 codec + sha256 digest zero-alloc",
            digest_ok && codec_ok,
        ));

        let mut bad_wire = wire;
        bad_wire[0] ^= 1;
        let hostile_ok = decode_patch(&bad_wire[..64], &mut decoded).is_err();
        checks.push(check("hostile patch rejected atomically", hostile_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/audio-mixer2d",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
