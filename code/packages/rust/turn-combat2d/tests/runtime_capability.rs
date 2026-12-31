//! # VER08b runtime capability conformance for `turn-combat2d`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure
//! computation). This test proves it at run time inside a sandboxed process.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use turn_combat2d::{
    decode_encounter, encode_encounter, encounter_digest, Combatant, Element, EncounterState,
    SkillSpec, StatusKind, Team, MAX_SNAPSHOT_BYTES,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    let mut base = EncounterState::new(0xA1B2_C3D4_E5F6_0718);
    let hero =
        Combatant::new(1, Team::Allies, Element::Fire, 120, 40, 28, 10, 25).expect("valid hero");
    let enemy =
        Combatant::new(2, Team::Enemies, Element::Ice, 100, 20, 18, 8, 18).expect("valid enemy");
    base.add_combatant(hero).expect("add hero");
    base.add_combatant(enemy).expect("add enemy");

    Box::new(move || {
        let mut checks = Vec::new();
        let mut state = base;

        let actor_ok = state.advance_to_next_turn().is_ok() && state.next_actor().is_some();
        checks.push(check("atb_scheduler", actor_ok));

        let skill = SkillSpec::new(5, 1_250, 1_000, 0, Element::Fire, false).expect("skill");
        let combat_ok = state.resolve_skill(0, 1, &skill).is_ok()
            && state.apply_status(1, StatusKind::Burn, 4, 2).is_ok()
            && state.tick_statuses(1).is_ok();
        checks.push(check("combat_and_status", combat_ok));

        let mut buf = [0u8; MAX_SNAPSHOT_BYTES];
        let mut restored = EncounterState::new(0);
        let codec_ok = match encode_encounter(&state, &mut buf) {
            Ok(len) => {
                decode_encounter(&buf[..len], &mut restored).is_ok()
                    && restored == state
                    && encounter_digest(&restored) == encounter_digest(&state)
            }
            Err(_) => false,
        };
        checks.push(check("gtc1_snapshot_codec", codec_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/turn-combat2d",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
