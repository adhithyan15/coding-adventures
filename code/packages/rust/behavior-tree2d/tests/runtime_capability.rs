//! # VER08b runtime capability conformance for `behavior-tree2d`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure
//! computation). This test proves it at run time inside a sandboxed process.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use behavior_tree2d::{
    decode_tree, encode_tree, tick, tree_digest, BehaviorTree, Blackboard, CompareOp, NodeStatus,
    MAX_SNAPSHOT_BYTES,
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
    std::panic::set_hook(Box::new(|_| {}));

    let mut base = BehaviorTree::new();
    let cond = base.add_condition(0, CompareOp::Ge, 10).expect("cond");
    let act = base.add_action(1).expect("action");
    let cd = base.add_cooldown(act, 3).expect("cooldown");
    let seq = base.add_sequence(&[cond, cd]).expect("seq");
    base.set_root(seq).expect("root");
    base.validate().expect("validate");

    Box::new(move || {
        let mut checks = Vec::new();
        let mut tree = base;
        let mut bb = Blackboard::new();
        let bb_ok = bb.set(0, 15).is_ok();
        checks.push(check("blackboard_setup", bb_ok));

        let mut handler = |_id: u32, _bb: &mut Blackboard, _t: u32| NodeStatus::Success;
        let tick_ok = tick(&mut tree, &mut bb, &mut handler, 10) == Ok(NodeStatus::Success)
            && tick(&mut tree, &mut bb, &mut handler, 11) == Ok(NodeStatus::Failure);
        checks.push(check("tick_and_cooldown", tick_ok));

        let mut buf = [0u8; MAX_SNAPSHOT_BYTES];
        let mut restored = BehaviorTree::new();
        let codec_ok = match encode_tree(&tree, &mut buf) {
            Ok(len) => {
                decode_tree(&buf[..len], &mut restored).is_ok()
                    && restored == tree
                    && tree_digest(&restored) == tree_digest(&tree)
            }
            Err(_) => false,
        };
        checks.push(check("gbt1_snapshot_codec", codec_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/behavior-tree2d",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
