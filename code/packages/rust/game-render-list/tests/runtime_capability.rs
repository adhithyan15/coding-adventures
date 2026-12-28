//! Runtime capability conformance gate (`VER08b`) for `game-render-list`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates compact `RenderList` instances (`< 8 KiB`, strictly `< 1 MiB`)
//! and stack wire buffer during Phase A setup prior to arming `Rings::ALL` seccomp +
//! Landlock sandboxing.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use game_render_list::{
    decode, encode, validate_command_tag, validate_max_clip_depth, validate_max_commands,
    validate_viewport_dim, validate_wire_len, validate_wire_version, DrawCommand, IntRect,
    RenderError, RenderList, MAX_CLIP_DEPTH, MAX_COMMANDS, MAX_VIEWPORT_DIM, MAX_WIRE_BYTES,
    MIN_WIRE_BYTES,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    // Pre-allocate compact render lists (< 8 KiB) during Phase A before sandboxing.
    let mut src_list = RenderList::new(64, 8).expect("src_list");
    let mut dst_list = RenderList::new(64, 8).expect("dst_list");
    let mut wire_buf = vec![0u8; 2048];

    Box::new(move || {
        let mut checks = Vec::with_capacity(4);

        let validators_ok = validate_max_commands(1).is_ok()
            && validate_max_commands(MAX_COMMANDS).is_ok()
            && validate_max_commands(0) == Err(RenderError::InvalidCommandCapacity)
            && validate_max_clip_depth(MAX_CLIP_DEPTH).is_ok()
            && validate_viewport_dim(MAX_VIEWPORT_DIM).is_ok()
            && validate_viewport_dim(0) == Err(RenderError::InvalidViewport)
            && validate_wire_version(1).is_ok()
            && validate_command_tag(6).is_ok()
            && validate_wire_len(MIN_WIRE_BYTES).is_ok()
            && validate_wire_len(MAX_WIRE_BYTES).is_ok();
        checks.push(check("warrant contract validators", validators_ok));

        let pipeline_ok = if src_list.begin_frame(1, 320, 240).is_ok() {
            let _ = src_list.submit_clear(-1, 0, 0x1020_30FF);
            let _ = src_list.push_clip(0, 0, IntRect::new(0, 0, 320, 240));
            let _ = src_list.fill_rect(0, 5, IntRect::new(10, 10, 20, 20), 0xFF00_00FF);
            let _ = src_list.submit(
                0,
                2,
                DrawCommand::Sprite {
                    sheet_id: 1,
                    frame_index: 0,
                    dst_x: 4,
                    dst_y: 4,
                    width: 16,
                    height: 16,
                    flip_flags: 0,
                    palette_bank: 0,
                    tint_rgba: 0xFFFF_FFFF,
                },
            );
            let _ = src_list.pop_clip(0, 10);
            match src_list.finalize() {
                Ok(frame) => {
                    let expected_digest = frame.digest();
                    match encode(&frame, &mut wire_buf) {
                        Ok(n) => match decode(&wire_buf[..n], &mut dst_list) {
                            Ok(decoded) => {
                                decoded.digest() == expected_digest && decoded.len() == 5
                            }
                            Err(_) => false,
                        },
                        Err(_) => false,
                    }
                }
                Err(_) => false,
            }
        } else {
            false
        };
        checks.push(check("render list + GRL1 codec pipeline", pipeline_ok));

        let hostile_ok = src_list.begin_frame(2, 0, 240) == Err(RenderError::InvalidViewport)
            && decode(b"BAD", &mut dst_list) == Err(RenderError::TruncatedWire);
        checks.push(check("hostile inputs rejected inside jail", hostile_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/game-render-list",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
