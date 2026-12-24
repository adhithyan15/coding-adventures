//! Runtime capability conformance gate (`VER08b`) for `input2d-action-map`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates compact stack/fixed buffers (`< 4 KiB`, strictly `< 1 MiB`)
//! during Phase A setup prior to arming `Rings::ALL` seccomp + Landlock sandboxing.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use input2d_action_map::{
    coyote_window, decode_frame, encode_frame, validate_action_id, validate_binding_count,
    validate_frame_len, validate_raw_code, validate_stream_count, ActionMap, InputError,
    InputFrame, GIN1_MIN_FRAME_LEN, MAX_ACTIONS, MAX_BINDINGS, MAX_FRAME_BYTES, MAX_RAW_CODE,
    MAX_STREAM_FRAMES,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    let mut map = ActionMap::new();
    let _ = map.bind(0, 32);
    let _ = map.bind(1, 65);
    let _ = map.bind(2, 68);
    let mut wire = [0_u8; 256];
    let mut decoded = InputFrame::new();

    Box::new(move || {
        let mut checks = Vec::with_capacity(4);

        let validators_ok = validate_action_id(0).is_ok()
            && validate_action_id(31).is_ok()
            && validate_action_id(MAX_ACTIONS as u8) == Err(InputError::InvalidActionId)
            && validate_raw_code(MAX_RAW_CODE).is_ok()
            && validate_raw_code(MAX_RAW_CODE + 1) == Err(InputError::InvalidRawCode)
            && validate_binding_count(MAX_BINDINGS).is_ok()
            && validate_binding_count(MAX_BINDINGS + 1) == Err(InputError::BindingTableFull)
            && validate_frame_len(GIN1_MIN_FRAME_LEN).is_ok()
            && validate_frame_len(MAX_FRAME_BYTES).is_ok()
            && validate_frame_len(GIN1_MIN_FRAME_LEN - 1) == Err(InputError::InvalidFrameLength)
            && validate_frame_len(MAX_FRAME_BYTES + 1) == Err(InputError::FrameTooLarge)
            && validate_stream_count(MAX_STREAM_FRAMES).is_ok()
            && validate_stream_count(MAX_STREAM_FRAMES + 1) == Err(InputError::TooManyFrames);
        checks.push(check("warrant contract validators", validators_ok));

        map.reset_state();
        let step_ok = map.step(&[32, 68], 10).is_ok()
            && map.just_pressed(0) == Ok(true)
            && map.axis8(3, 4, 1, 2).map(|a| a.x) == Ok(1)
            && map.consume_buffered(0, 4) == Ok(true)
            && map.consume_buffered(0, 4) == Ok(false)
            && coyote_window(false, 8, 10, 4);
        checks.push(check("step + edge + buffer + coyote zero-alloc", step_ok));

        let digest_ok = map.input_digest() != [0_u8; 32];
        let codec_ok = if let Ok(frame) = map.to_frame(&[32, 68]) {
            if let Ok(len) = encode_frame(&frame, &mut wire) {
                decode_frame(&wire[..len], &mut decoded) == Ok(len) && decoded == frame
            } else {
                false
            }
        } else {
            false
        };
        checks.push(check(
            "sha256 digest + gin1 codec zero-alloc",
            digest_ok && codec_ok,
        ));

        let hostile_ok = map.step(&[MAX_RAW_CODE + 1], 11) == Err(InputError::InvalidRawCode);
        checks.push(check("hostile input bounds enforced", hostile_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/input2d-action-map",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
