//! Runtime capability conformance gate (`VER08b`) for `window-cadence-input`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates compact stream buffers (`< 16 KiB`, strictly `< 1 MiB`) during
//! Phase A setup prior to arming `Rings::ALL` seccomp + Landlock sandboxing so
//! glibc never issues `mremap` or dynamic allocations during the sandboxed Phase B exercise.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use window_cadence_input::{
    decode_stream_into, encode_stream_into, replay_stream_verify, validate_axis_sym,
    validate_deadzone_milli, validate_max_catchup_ticks, validate_refresh_hz,
    validate_stream_blob_bytes, validate_stream_frame_count, CadenceConfig, CadenceInputError,
    CadenceScheduler, DeadzoneConfig, ElementState, GamepadAxisInput, InputNormalizer,
    InputStreamFrame, InputStreamHeader, InputStreamRecorder, ModifiersState, RawInputSample,
    RefreshRate, STREAM_FRAME_BYTES, STREAM_HEADER_BYTES, STREAM_TRAILER_BYTES,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    // Pre-allocate compact buffers (< 1 MiB) during Phase A before sandboxing.
    let cfg = CadenceConfig::cadence_config_from_refresh(RefreshRate::Hz120).expect("cfg");
    let dz = DeadzoneConfig::deadzone_default();
    let header = InputStreamHeader::stream_header_new(&cfg, dz, 0).expect("header");
    let mut rec = InputStreamRecorder::stream_recorder_with_capacity(header, 64).expect("rec");
    let mut rec_dec =
        InputStreamRecorder::stream_recorder_with_capacity(header, 64).expect("rec_dec");
    let mut blob = vec![0_u8; STREAM_HEADER_BYTES + 64 * STREAM_FRAME_BYTES + STREAM_TRAILER_BYTES];

    Box::new(move || {
        let mut checks = Vec::with_capacity(6);

        let validators_ok = validate_refresh_hz(120).is_ok()
            && validate_refresh_hz(0) == Err(CadenceInputError::InvalidRefreshRate)
            && validate_max_catchup_ticks(8).is_ok()
            && validate_deadzone_milli(150).is_ok()
            && validate_stream_frame_count(65_536).is_ok()
            && validate_stream_blob_bytes(224, 2).is_ok()
            && validate_axis_sym(-32767).is_ok()
            && validate_axis_sym(-32768) == Err(CadenceInputError::ValueOutOfBounds);
        checks.push(check("warrant contract validators", validators_ok));

        let mut sched = match CadenceScheduler::scheduler_from_config(cfg) {
            Ok(s) => s,
            Err(_) => {
                checks.push(check("scheduler init", false));
                return checks;
            }
        };
        let mut norm = match InputNormalizer::normalizer_new(0, dz) {
            Ok(n) => n,
            Err(_) => {
                checks.push(check("normalizer init", false));
                return checks;
            }
        };
        let _ = norm.normalizer_bind_scancode(0x11, 0);

        let _ = rec.stream_recorder_clear(header);
        let interval = RefreshRate::Hz120
            .refresh_interval_ns()
            .unwrap_or(8_333_333);
        let mut now = 1_000_000_000_u64;
        let _ = sched.scheduler_step(now);

        let mut pipeline_ok = true;
        for tick in 1..=8_u64 {
            now += interval;
            let cad = match sched.scheduler_step(now) {
                Ok(c) => c,
                Err(_) => {
                    pipeline_ok = false;
                    break;
                }
            };
            let samples = [
                RawInputSample::sample_keyboard(
                    now,
                    0,
                    0x11,
                    ElementState::Pressed,
                    ModifiersState::default(),
                ),
                RawInputSample::sample_gamepad(
                    now + 50_000,
                    0,
                    0,
                    true,
                    0b1,
                    GamepadAxisInput::I16 {
                        left_x: 20_000,
                        left_y: -15_000,
                        right_x: 0,
                        right_y: 0,
                        left_trigger: 10_000,
                        right_trigger: 0,
                    },
                ),
            ];
            match norm.normalizer_process_batch(tick, &samples) {
                Ok(gf) => {
                    if let Ok(entry) = InputStreamFrame::stream_frame_new(
                        gf,
                        cad.sim_ticks_to_run,
                        cad.should_present,
                        cad.spiral_clamped,
                    ) {
                        if rec.stream_recorder_push(entry).is_err() {
                            pipeline_ok = false;
                            break;
                        }
                    } else {
                        pipeline_ok = false;
                        break;
                    }
                }
                Err(_) => {
                    pipeline_ok = false;
                    break;
                }
            }
        }
        checks.push(check("cadence + input normalization pipeline", pipeline_ok));

        let codec_ok = match encode_stream_into(&rec, &mut blob) {
            Ok(n) => match decode_stream_into(&blob[..n], &mut rec_dec) {
                Ok(cnt) => cnt == 8 && replay_stream_verify(&rec_dec).is_ok(),
                Err(_) => false,
            },
            Err(_) => false,
        };
        checks.push(check("stream encode/decode/replay", codec_ok));

        let hostile_rejected = sched.scheduler_step(1).is_err()
            && norm
                .normalizer_process_batch(
                    9,
                    &[RawInputSample::sample_pointer(
                        now + 100_000,
                        0,
                        f64::NAN,
                        0.0,
                        0.0,
                        0.0,
                        0,
                    )],
                )
                .is_err();
        checks.push(check(
            "hostile timestamp and NaN rejected",
            hostile_rejected,
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/window-cadence-input",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
