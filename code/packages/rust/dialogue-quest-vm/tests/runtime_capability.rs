//! Runtime capability conformance gate (`VER08b`) for `dialogue-quest-vm`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates compact `DialogueGraph` instances (`< 16 KiB`, strictly `< 1 MiB`)
//! and wire buffer during Phase A setup prior to arming `Rings::ALL` seccomp +
//! Landlock sandboxing.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use dialogue_quest_vm::{
    decode, encode, validate_auto_hops, validate_choice_count, validate_counter_id,
    validate_effect_count, validate_flag_id, validate_node_count, validate_text_len,
    validate_wire_version, wire_len, Choice, Condition, DialogueError, DialogueGraph, DialogueNode,
    DialogueRunner, Effect, FixedText, QuestState, MAX_AUTO_HOPS, MAX_CHOICES_PER_NODE,
    MAX_COUNTERS, MAX_EFFECTS_PER_STEP, MAX_FLAGS, MAX_NODES, MAX_TEXT_LEN,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    let mut src_graph = DialogueGraph::with_capacity(8).expect("src_graph");
    let n0 = DialogueNode::new(
        FixedText::from_str("Scout").expect("speaker"),
        FixedText::from_str("All clear ahead.").expect("line"),
    )
    .with_choice(
        Choice::new(FixedText::from_str("Proceed").expect("label"), Some(1))
            .with_condition(Condition::FlagClear(0))
            .with_effect(Effect::SetFlag(0))
            .expect("effect"),
    )
    .expect("choice");
    let n1 = DialogueNode::new(
        FixedText::from_str("Scout").expect("speaker"),
        FixedText::from_str("Camp reached.").expect("line"),
    );
    src_graph.add_node(n0).expect("n0");
    src_graph.add_node(n1).expect("n1");

    let mut dst_graph = DialogueGraph::with_capacity(8).expect("dst_graph");
    let mut wire_buf = vec![0u8; 4096];

    Box::new(move || {
        let mut checks = Vec::with_capacity(3);

        let validators_ok = validate_flag_id(0).is_ok()
            && validate_flag_id(MAX_FLAGS as u16) == Err(DialogueError::InvalidFlagId)
            && validate_counter_id((MAX_COUNTERS - 1) as u8).is_ok()
            && validate_node_count(MAX_NODES).is_ok()
            && validate_choice_count(MAX_CHOICES_PER_NODE).is_ok()
            && validate_effect_count(MAX_EFFECTS_PER_STEP).is_ok()
            && validate_text_len(MAX_TEXT_LEN).is_ok()
            && validate_wire_version(1).is_ok()
            && validate_auto_hops(MAX_AUTO_HOPS).is_ok();
        checks.push(check("warrant contract validators", validators_ok));

        let mut quest = QuestState::new();
        let mut runner = DialogueRunner::new();
        let pipeline_ok = runner.start(&src_graph, 0, &quest).is_ok()
            && runner.choose(0, &src_graph, &mut quest) == Ok(Some(1))
            && match encode(&src_graph, &quest, &mut wire_buf) {
                Ok(n) => {
                    let mut dst_quest = QuestState::new();
                    decode(&wire_buf[..n], &mut dst_graph, &mut dst_quest).is_ok()
                        && n == wire_len(&src_graph)
                        && dst_quest.state_digest() == quest.state_digest()
                }
                Err(_) => false,
            };
        checks.push(check("dialogue VM + GDQ1 codec pipeline", pipeline_ok));

        let mut bad_quest = QuestState::new();
        let hostile_ok =
            decode(b"BAD", &mut dst_graph, &mut bad_quest) == Err(DialogueError::TruncatedWire);
        checks.push(check("hostile inputs rejected inside jail", hostile_ok));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/dialogue-quest-vm",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
