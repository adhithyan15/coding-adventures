//! Runtime capability conformance gate (`VER08b`) for `game-anim-tick`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates compact clip banks and event scratch (`< 16 KiB`, strictly `< 1 MiB`)
//! during Phase A setup prior to arming `Rings::ALL` seccomp + Landlock sandboxing.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use game_anim_tick::{
    validate_bank_clip_count, validate_bank_total_frames, validate_clip_frame_count,
    validate_frame_duration, validate_speed_ratio, validate_state_count, validate_step_ticks,
    validate_transition_count, AnimBank, AnimBox, AnimError, AnimEvent, AnimFrame,
    AnimStateMachine, AnimStateSpec, LoopMode, MAX_STEP_TICKS,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    // Pre-allocate compact clip bank (< 16 KiB) during Phase A before sandboxing.
    let mut bank = AnimBank::with_capacity(4, 16).expect("bank");
    let idle = bank
        .add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(0, 2, 0, 0, false, false, 10, AnimBox::new(-4, -8, 8, 16))
                    .expect("f0"),
                AnimFrame::new(1, 2, 0, 0, false, false, 11, AnimBox::new(-4, -8, 8, 16))
                    .expect("f1"),
            ],
        )
        .expect("idle");
    let attack = bank
        .add_clip(
            LoopMode::OnceHold,
            &[
                AnimFrame::new(2, 2, 2, 0, false, false, 20, AnimBox::new(4, -6, 12, 8))
                    .expect("f2"),
                AnimFrame::new(3, 2, 4, 0, false, false, 21, AnimBox::new(6, -6, 14, 8))
                    .expect("f3"),
            ],
        )
        .expect("attack");
    let mut sm_template = AnimStateMachine::new(
        &bank,
        &[
            AnimStateSpec::new(idle, None),
            AnimStateSpec::new(attack, Some(0)),
        ],
        0,
    )
    .expect("sm");
    sm_template
        .add_transition(&bank, 0, 1, 1, attack, true)
        .expect("transition");
    let mut events = [AnimEvent {
        clip_id: 0,
        frame_index: 0,
        event_tag: 0,
        tick_offset: 0,
    }; 16];

    Box::new(move || {
        let mut checks = Vec::with_capacity(4);

        let validators_ok = validate_frame_duration(1).is_ok()
            && validate_frame_duration(0) == Err(AnimError::ZeroFrameDuration)
            && validate_clip_frame_count(256).is_ok()
            && validate_bank_clip_count(256).is_ok()
            && validate_bank_total_frames(16_384).is_ok()
            && validate_step_ticks(MAX_STEP_TICKS).is_ok()
            && validate_speed_ratio(3, 2).is_ok()
            && validate_speed_ratio(1, 0) == Err(AnimError::InvalidSpeedRatio)
            && validate_state_count(64).is_ok()
            && validate_transition_count(256).is_ok();
        checks.push(check("warrant contract validators", validators_ok));

        let mut sm = sm_template;
        let pipeline_ok = match sm.sync_player(&bank) {
            Ok(mut player) => {
                let trig_ok = sm.trigger(&mut player, &bank, 1).is_ok();
                match sm.step_with_auto_transition(&mut player, &bank, 6, &mut events) {
                    Ok(summary) => {
                        trig_ok
                            && sm.current_state() == 0
                            && summary.events_emitted >= 2
                            && player.current_frame(&bank).is_ok()
                    }
                    Err(_) => false,
                }
            }
            Err(_) => false,
        };
        checks.push(check(
            "animation player + state machine pipeline",
            pipeline_ok,
        ));

        let hostile_ok = match sm.sync_player(&bank) {
            Ok(mut player) => {
                player.step(&bank, MAX_STEP_TICKS + 1, &mut events).is_err()
                    && player.set_speed(1, 0).is_err()
            }
            Err(_) => false,
        };
        checks.push(check(
            "hostile step ticks and zero denominator rejected",
            hostile_ok,
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/game-anim-tick",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
