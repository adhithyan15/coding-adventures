//! Conformance and determinism suite for `dialogue-quest-vm` (`ITEM-41`).

#![forbid(unsafe_code)]

use dialogue_quest_vm::{
    decode, encode, validate_auto_hops, validate_choice_count, validate_counter_id,
    validate_effect_count, validate_flag_id, validate_node_count, validate_text_len,
    validate_wire_version, wire_len, Choice, Condition, DialogueError, DialogueGraph, DialogueNode,
    DialogueRunner, Effect, FixedText, PureCapabilities, QuestState, MAX_AUTO_HOPS,
    MAX_CHOICES_PER_NODE, MAX_COUNTERS, MAX_EFFECTS_PER_STEP, MAX_FLAGS, MAX_NODES, MAX_TEXT_LEN,
    WIRE_VERSION,
};

#[test]
fn warrant_validators_match_exact_boundaries() {
    assert_eq!(validate_flag_id(0), Ok(true));
    assert_eq!(validate_flag_id((MAX_FLAGS - 1) as u16), Ok(true));
    assert_eq!(
        validate_flag_id(MAX_FLAGS as u16),
        Err(DialogueError::InvalidFlagId)
    );

    assert_eq!(validate_counter_id(0), Ok(true));
    assert_eq!(validate_counter_id((MAX_COUNTERS - 1) as u8), Ok(true));
    assert_eq!(
        validate_counter_id(MAX_COUNTERS as u8),
        Err(DialogueError::InvalidCounterId)
    );

    assert_eq!(validate_node_count(0), Ok(true));
    assert_eq!(validate_node_count(MAX_NODES), Ok(true));
    assert_eq!(
        validate_node_count(MAX_NODES + 1),
        Err(DialogueError::NodeCapacityExceeded)
    );

    assert_eq!(validate_choice_count(0), Ok(true));
    assert_eq!(validate_choice_count(MAX_CHOICES_PER_NODE), Ok(true));
    assert_eq!(
        validate_choice_count(MAX_CHOICES_PER_NODE + 1),
        Err(DialogueError::ChoiceCapacityExceeded)
    );

    assert_eq!(validate_effect_count(0), Ok(true));
    assert_eq!(validate_effect_count(MAX_EFFECTS_PER_STEP), Ok(true));
    assert_eq!(
        validate_effect_count(MAX_EFFECTS_PER_STEP + 1),
        Err(DialogueError::EffectCapacityExceeded)
    );

    assert_eq!(validate_text_len(0), Ok(true));
    assert_eq!(validate_text_len(MAX_TEXT_LEN), Ok(true));
    assert_eq!(
        validate_text_len(MAX_TEXT_LEN + 1),
        Err(DialogueError::TextTooLong)
    );

    assert_eq!(validate_wire_version(WIRE_VERSION), Ok(true));
    assert_eq!(
        validate_wire_version(0),
        Err(DialogueError::UnsupportedVersion)
    );
    assert_eq!(
        validate_wire_version(2),
        Err(DialogueError::UnsupportedVersion)
    );

    assert_eq!(validate_auto_hops(0), Ok(true));
    assert_eq!(validate_auto_hops(MAX_AUTO_HOPS), Ok(true));
    assert_eq!(
        validate_auto_hops(MAX_AUTO_HOPS + 1),
        Err(DialogueError::AutoHopLimitExceeded)
    );
}

#[test]
fn quest_state_flags_counters_and_digest_determinism() {
    let _cap = PureCapabilities;
    let mut q = QuestState::new();
    let d0 = q.state_digest();

    for id in 0..MAX_FLAGS as u16 {
        assert!(!q.flag(id).unwrap());
        q.set_flag(id, id % 3 == 0).unwrap();
    }
    for id in 0..MAX_FLAGS as u16 {
        assert_eq!(q.flag(id).unwrap(), id % 3 == 0);
    }

    for id in 0..MAX_COUNTERS as u8 {
        q.set_counter(id, (id as i32) * 10 - 100).unwrap();
        assert_eq!(q.add_counter(id, 5).unwrap(), (id as i32) * 10 - 95);
    }

    assert!(q.eval(Condition::Always).unwrap());
    assert!(q.eval(Condition::FlagSet(0)).unwrap());
    assert!(q.eval(Condition::FlagClear(1)).unwrap());
    assert!(q.eval(Condition::CounterEq(0, -95)).unwrap());
    assert!(q.eval(Condition::CounterGe(1, -85)).unwrap());
    assert!(q.eval(Condition::CounterLt(1, -84)).unwrap());

    let d1 = q.state_digest();
    assert_ne!(d0, d1);

    // Atomic apply_all: if the second effect is invalid, the first must NOT be applied.
    let err = q.apply_all(&[Effect::SetFlag(1), Effect::SetFlag(MAX_FLAGS as u16)]);
    assert_eq!(err, Err(DialogueError::InvalidFlagId));
    assert!(!q.flag(1).unwrap());
    assert_eq!(q.state_digest(), d1);
}

#[test]
fn branching_dialogue_and_auto_hops_work_end_to_end() {
    let mut graph = DialogueGraph::with_capacity(16).unwrap();

    // Node 0: Guard greeting with 2 choices (one gated by flag 5).
    let n0 = DialogueNode::new(
        FixedText::from_str("Guard").unwrap(),
        FixedText::from_str("Halt! State your business.").unwrap(),
    )
    .with_choice(
        Choice::new(FixedText::from_str("Show royal pass").unwrap(), Some(1))
            .with_condition(Condition::FlagSet(5))
            .with_effect(Effect::AddCounter(0, 10))
            .unwrap(),
    )
    .unwrap()
    .with_choice(
        Choice::new(FixedText::from_str("Bribe (50 gold)").unwrap(), Some(2))
            .with_condition(Condition::CounterGe(1, 50))
            .with_effect(Effect::AddCounter(1, -50))
            .unwrap()
            .with_effect(Effect::SetFlag(6))
            .unwrap(),
    )
    .unwrap();

    // Node 1: Auto-forwards to Node 3.
    let n1 = DialogueNode::new(
        FixedText::from_str("Guard").unwrap(),
        FixedText::from_str("Passing through...").unwrap(),
    )
    .with_auto_next(Some(3))
    .unwrap();

    // Node 2: Bribe accepted, ends conversation.
    let n2 = DialogueNode::new(
        FixedText::from_str("Guard").unwrap(),
        FixedText::from_str("Go on then.").unwrap(),
    );

    // Node 3: Final welcome.
    let n3 = DialogueNode::new(
        FixedText::from_str("Captain").unwrap(),
        FixedText::from_str("Welcome to the keep.").unwrap(),
    );

    assert_eq!(graph.add_node(n0).unwrap(), 0);
    assert_eq!(graph.add_node(n1).unwrap(), 1);
    assert_eq!(graph.add_node(n2).unwrap(), 2);
    assert_eq!(graph.add_node(n3).unwrap(), 3);

    let mut quest = QuestState::new();
    quest.set_counter(1, 75).unwrap();

    let mut runner = DialogueRunner::new();
    assert_eq!(runner.start(&graph, 0, &quest).unwrap(), Some(0));

    // Only choice 1 (Bribe) is available because flag 5 is clear.
    let avail = runner.available_choices(&graph, &quest).unwrap();
    assert_eq!(avail.as_slice(), &[1]);
    assert_eq!(
        runner.choose(0, &graph, &mut quest),
        Err(DialogueError::ConditionNotMet)
    );

    // Choose bribe -> lands on Node 2, gold drops to 25, flag 6 set.
    assert_eq!(runner.choose(1, &graph, &mut quest).unwrap(), Some(2));
    assert_eq!(quest.counter(1).unwrap(), 25);
    assert!(quest.flag(6).unwrap());

    // Now test royal pass with auto_next chain (1 -> 3).
    quest.set_flag(5, true).unwrap();
    assert_eq!(runner.start(&graph, 0, &quest).unwrap(), Some(0));
    assert_eq!(
        runner.available_choices(&graph, &quest).unwrap().as_slice(),
        &[0]
    );
    assert_eq!(runner.choose(0, &graph, &mut quest).unwrap(), Some(3));
    assert_eq!(quest.counter(0).unwrap(), 10);
}

#[test]
fn gdq1_wire_roundtrip_is_bit_exact() {
    let mut src_graph = DialogueGraph::with_capacity(8).unwrap();
    let n0 = DialogueNode::new(
        FixedText::from_str("Merchant").unwrap(),
        FixedText::from_str("Care to trade?").unwrap(),
    )
    .with_choice(
        Choice::new(FixedText::from_str("Buy potion").unwrap(), Some(1))
            .with_condition(Condition::CounterGe(0, 10))
            .with_effect(Effect::AddCounter(0, -10))
            .unwrap()
            .with_effect(Effect::SetFlag(12))
            .unwrap(),
    )
    .unwrap();
    let n1 = DialogueNode::new(
        FixedText::from_str("Merchant").unwrap(),
        FixedText::from_str("Pleasure doing business.").unwrap(),
    );
    src_graph.add_node(n0).unwrap();
    src_graph.add_node(n1).unwrap();

    let mut src_quest = QuestState::new();
    src_quest.set_flag(3, true).unwrap();
    src_quest.set_flag(255, true).unwrap();
    src_quest.set_counter(0, 42).unwrap();
    src_quest.set_counter(63, -999).unwrap();

    let mut wire = vec![0u8; wire_len(&src_graph)];
    let written = encode(&src_graph, &src_quest, &mut wire).unwrap();
    assert_eq!(written, wire.len());

    let mut dst_graph = DialogueGraph::with_capacity(8).unwrap();
    let mut dst_quest = QuestState::new();
    decode(&wire, &mut dst_graph, &mut dst_quest).unwrap();

    assert_eq!(dst_graph, src_graph);
    assert_eq!(dst_quest, src_quest);
    assert_eq!(dst_quest.state_digest(), src_quest.state_digest());
}
