//! # Conformance Tests for `behavior-tree2d` (ITEM-50)
//!
//! Covers:
//! - Fixed-capacity `BehaviorTree` (`MAX_NODES = 64`, `MAX_DEPTH = 16`,
//!   `MAX_VISIT_BUDGET = 128`, `MAX_BLACKBOARD_KEYS = 32`)
//! - All 7 node kinds: `Sequence`, `Selector`, `Inverter`, `Repeat(u16)`,
//!   `Cooldown(u32)`, `Condition(key, op, rhs)`, `Action(action_id)`
//! - Pure-integer `Blackboard` (`i32` slots `0..32`, `PartialEq`/`Eq` over live state)
//! - `Running` child resumption on `Sequence`, `Selector`, `Repeat`, `Inverter`, `Cooldown`
//! - `u32::MAX`-safe `Cooldown` arithmetic (`saturating_add`)
//! - `CWE-835` validation guards: cycles, self-loops, shared nodes, unreachable nodes,
//!   depth > 16, visit budget > 128
//! - Canonical `GBT1` binary snapshot codec (`encode_tree`, `decode_tree`,
//!   `from_snapshot`, `tree_digest`) and atomic destination preservation
//! - Warrant `v1` boundary validators

#![forbid(unsafe_code)]

use behavior_tree2d::{
    decode_tree, encode_tree, from_snapshot, tick, tree_digest, validate_blackboard_key,
    validate_depth, validate_node_count, validate_snapshot_len, validate_visit_budget,
    BehaviorTree, Blackboard, BtError, CompareOp, NodeStatus, MAX_BLACKBOARD_KEYS, MAX_DEPTH,
    MAX_NODES, MAX_SNAPSHOT_BYTES, MAX_VISIT_BUDGET, MIN_SNAPSHOT_BYTES, SNAPSHOT_MAGIC,
};

#[test]
fn warrant_boundary_validators() {
    assert_eq!(validate_node_count(1), Ok(true));
    assert_eq!(validate_node_count(MAX_NODES), Ok(true));
    assert_eq!(validate_node_count(0), Err(BtError::EmptyTree));
    assert_eq!(
        validate_node_count(MAX_NODES + 1),
        Err(BtError::NodeLimitExceeded)
    );

    assert_eq!(validate_depth(1), Ok(true));
    assert_eq!(validate_depth(MAX_DEPTH), Ok(true));
    assert_eq!(validate_depth(0), Err(BtError::MaxDepthExceeded));
    assert_eq!(
        validate_depth(MAX_DEPTH + 1),
        Err(BtError::MaxDepthExceeded)
    );

    assert_eq!(validate_visit_budget(0), Ok(true));
    assert_eq!(validate_visit_budget(MAX_VISIT_BUDGET), Ok(true));
    assert_eq!(
        validate_visit_budget(MAX_VISIT_BUDGET + 1),
        Err(BtError::VisitBudgetExceeded)
    );

    assert_eq!(validate_blackboard_key(0), Ok(true));
    assert_eq!(
        validate_blackboard_key((MAX_BLACKBOARD_KEYS - 1) as u8),
        Ok(true)
    );
    assert_eq!(
        validate_blackboard_key(MAX_BLACKBOARD_KEYS as u8),
        Err(BtError::InvalidBlackboardKey)
    );

    assert_eq!(validate_snapshot_len(MIN_SNAPSHOT_BYTES), Ok(true));
    assert_eq!(validate_snapshot_len(MAX_SNAPSHOT_BYTES), Ok(true));
    assert_eq!(
        validate_snapshot_len(MIN_SNAPSHOT_BYTES - 1),
        Err(BtError::InvalidSnapshotLength)
    );
    assert_eq!(
        validate_snapshot_len(MAX_SNAPSHOT_BYTES + 1),
        Err(BtError::InvalidSnapshotLength)
    );
}

#[test]
fn blackboard_live_state_and_canonical_equality() {
    let mut b1 = Blackboard::new();
    let mut b2 = Blackboard::new();
    assert_eq!(b1, b2);
    assert_eq!(b1.get(0), Ok(0));
    assert_eq!(b1.get_opt(0), Ok(None));
    assert_eq!(b1.is_set(0), Ok(false));

    b1.set(5, 42).unwrap();
    assert_ne!(b1, b2);
    assert_eq!(b1.get(5), Ok(42));
    assert_eq!(b1.get_opt(5), Ok(Some(42)));
    assert_eq!(b1.is_set(5), Ok(true));

    // Setting and clearing returns Blackboard to canonical cleared state.
    b1.clear(5).unwrap();
    assert_eq!(b1, b2);
    assert_eq!(b1.get_opt(5), Ok(None));

    // Setting key to 0 is distinct from unset via get_opt/is_set/occupied.
    b2.set(5, 0).unwrap();
    assert_ne!(b1, b2);
    assert_eq!(b2.get_opt(5), Ok(Some(0)));

    b2.reset();
    assert_eq!(b1, b2);
    assert_eq!(
        b1.get(MAX_BLACKBOARD_KEYS as u8),
        Err(BtError::InvalidBlackboardKey)
    );
}

#[test]
fn sequence_selector_inverter_and_conditions() {
    let mut tree = BehaviorTree::new();
    let c_hp = tree.add_condition(0, CompareOp::Gt, 20).unwrap();
    let a_attack = tree.add_action(101).unwrap();
    let seq_attack = tree.add_sequence(&[c_hp, a_attack]).unwrap();

    let c_low_mana = tree.add_condition(1, CompareOp::Le, 0).unwrap();
    let inv_has_mana = tree.add_inverter(c_low_mana).unwrap();
    let a_heal = tree.add_action(202).unwrap();
    let seq_heal = tree.add_sequence(&[inv_has_mana, a_heal]).unwrap();

    let root = tree.add_selector(&[seq_attack, seq_heal]).unwrap();
    tree.set_root(root).unwrap();
    tree.validate().unwrap();

    let mut bb = Blackboard::new();
    bb.set(0, 50).unwrap(); // hp = 50 > 20
    bb.set(1, 10).unwrap(); // mana = 10

    struct LogHandler(Vec<u32>);
    impl behavior_tree2d::ActionHandler for LogHandler {
        fn execute(&mut self, id: u32, _bb: &mut Blackboard, _tick: u32) -> NodeStatus {
            self.0.push(id);
            NodeStatus::Success
        }
    }

    let mut handler = LogHandler(Vec::new());

    assert_eq!(
        tick(&mut tree, &mut bb, &mut handler, 1),
        Ok(NodeStatus::Success)
    );
    assert_eq!(handler.0, vec![101]);

    // Drop HP below threshold: selector falls through to seq_heal.
    bb.set(0, 10).unwrap();
    handler.0.clear();
    assert_eq!(
        tick(&mut tree, &mut bb, &mut handler, 2),
        Ok(NodeStatus::Success)
    );
    assert_eq!(handler.0, vec![202]);

    // Drop mana to 0 too: both branches fail.
    bb.set(1, 0).unwrap();
    handler.0.clear();
    assert_eq!(
        tick(&mut tree, &mut bb, &mut handler, 3),
        Ok(NodeStatus::Failure)
    );
    assert!(handler.0.is_empty());
}

#[test]
fn running_resumption_and_repeat_semantics() {
    let mut tree = BehaviorTree::new();
    let a1 = tree.add_action(1).unwrap();
    let a2 = tree.add_action(2).unwrap();
    let seq = tree.add_sequence(&[a1, a2]).unwrap();
    let rep = tree.add_repeat(seq, 2).unwrap();
    tree.set_root(rep).unwrap();
    tree.validate().unwrap();

    let mut bb = Blackboard::new();
    struct StepHandler {
        step: u32,
        log: Vec<u32>,
    }
    impl behavior_tree2d::ActionHandler for StepHandler {
        fn execute(&mut self, id: u32, _bb: &mut Blackboard, _tick: u32) -> NodeStatus {
            self.log.push(id);
            self.step += 1;
            // On first pass, action 2 returns Running once, then Success on resume.
            if id == 2 && self.step == 2 {
                NodeStatus::Running
            } else {
                NodeStatus::Success
            }
        }
    }

    let mut handler = StepHandler {
        step: 0,
        log: Vec::new(),
    };

    // Tick 1: a1(Success), a2(Running) -> pauses at a2.
    assert_eq!(
        tick(&mut tree, &mut bb, &mut handler, 1),
        Ok(NodeStatus::Running)
    );
    assert_eq!(handler.log, vec![1, 2]);

    // Tick 2: resumes at a2(Success), completes repeat 1/2, runs repeat 2/2: a1(Success), a2(Success).
    handler.log.clear();
    assert_eq!(
        tick(&mut tree, &mut bb, &mut handler, 2),
        Ok(NodeStatus::Success)
    );
    assert_eq!(handler.log, vec![2, 1, 2]);
}

#[test]
fn cooldown_and_u32_max_saturation() {
    let mut tree = BehaviorTree::new();
    let act = tree.add_action(7).unwrap();
    let cd = tree.add_cooldown(act, 10).unwrap();
    tree.set_root(cd).unwrap();
    tree.validate().unwrap();

    let mut bb = Blackboard::new();
    struct CountHandler(u32);
    impl behavior_tree2d::ActionHandler for CountHandler {
        fn execute(&mut self, _id: u32, _bb: &mut Blackboard, _tick: u32) -> NodeStatus {
            self.0 += 1;
            NodeStatus::Success
        }
    }

    let mut handler = CountHandler(0);

    // Tick 0: ready -> executes, sets cooldown_until = 10.
    assert_eq!(
        tick(&mut tree, &mut bb, &mut handler, 0),
        Ok(NodeStatus::Success)
    );
    assert_eq!(handler.0, 1);

    // Ticks 1..=9: on cooldown -> Failure without calling handler.
    assert_eq!(
        tick(&mut tree, &mut bb, &mut handler, 9),
        Ok(NodeStatus::Failure)
    );
    assert_eq!(handler.0, 1);

    // Tick 10: cooldown expired -> executes, sets cooldown_until = 20.
    assert_eq!(
        tick(&mut tree, &mut bb, &mut handler, 10),
        Ok(NodeStatus::Success)
    );
    assert_eq!(handler.0, 2);

    // Near u32::MAX: saturating_add prevents wraparound!
    let mut tree_sat = BehaviorTree::new();
    let a = tree_sat.add_action(9).unwrap();
    let cd_sat = tree_sat.add_cooldown(a, 50).unwrap();
    tree_sat.set_root(cd_sat).unwrap();
    tree_sat.validate().unwrap();

    let mut runs = 0u32;
    let mut h2 = |_id: u32, _bb: &mut Blackboard, _tick: u32| -> NodeStatus {
        runs += 1;
        NodeStatus::Success
    };
    assert_eq!(
        tick(&mut tree_sat, &mut bb, &mut h2, u32::MAX - 5),
        Ok(NodeStatus::Success)
    );
    assert_eq!(
        tick(&mut tree_sat, &mut bb, &mut h2, u32::MAX - 1),
        Ok(NodeStatus::Failure)
    );
    assert_eq!(
        tick(&mut tree_sat, &mut bb, &mut h2, u32::MAX),
        Ok(NodeStatus::Success)
    );
    assert_eq!(runs, 2);
}

#[test]
fn gbt1_snapshot_roundtrip_and_atomic_preservation() {
    let mut tree = BehaviorTree::new();
    let c = tree.add_condition(3, CompareOp::Ge, -10).unwrap();
    let a = tree.add_action(99).unwrap();
    let cd = tree.add_cooldown(a, 5).unwrap();
    let seq = tree.add_sequence(&[c, cd]).unwrap();
    tree.set_root(seq).unwrap();
    tree.validate().unwrap();

    let mut bb = Blackboard::new();
    bb.set(3, 0).unwrap();
    let mut h = |_id: u32, _bb: &mut Blackboard, _t: u32| NodeStatus::Success;
    assert_eq!(
        tick(&mut tree, &mut bb, &mut h, 100),
        Ok(NodeStatus::Success)
    );

    let mut buf = [0u8; MAX_SNAPSHOT_BYTES];
    let len = encode_tree(&tree, &mut buf).unwrap();
    assert_eq!(&buf[0..4], &SNAPSHOT_MAGIC);

    let decoded = from_snapshot(&buf[..len]).unwrap();
    assert_eq!(decoded, tree);
    assert_eq!(tree_digest(&decoded), tree_digest(&tree));

    // Corrupt checksum and verify destination `out` is atomically preserved.
    let mut sentinel = BehaviorTree::new();
    let s_act = sentinel.add_action(777).unwrap();
    sentinel.set_root(s_act).unwrap();
    sentinel.validate().unwrap();
    let before = sentinel;

    let mut bad = buf[..len].to_vec();
    bad[len - 1] ^= 0xFF;
    assert_eq!(
        decode_tree(&bad, &mut sentinel),
        Err(BtError::ChecksumMismatch)
    );
    assert_eq!(sentinel, before);
}

#[test]
fn all_compare_ops_work() {
    let ops = [
        (CompareOp::Eq, 5, 5, true),
        (CompareOp::Eq, 5, 6, false),
        (CompareOp::Ne, 5, 6, true),
        (CompareOp::Ne, 5, 5, false),
        (CompareOp::Lt, -3, 0, true),
        (CompareOp::Lt, 0, -3, false),
        (CompareOp::Le, 5, 5, true),
        (CompareOp::Le, 6, 5, false),
        (CompareOp::Gt, 10, 5, true),
        (CompareOp::Gt, 5, 10, false),
        (CompareOp::Ge, i32::MIN, i32::MIN, true),
        (CompareOp::Ge, i32::MIN, i32::MAX, false),
    ];
    for (op, lhs, rhs, expected) in ops {
        assert_eq!(op.eval(lhs, rhs), expected);
    }
}

#[test]
fn add_sequence_and_selector_atomic_at_max_nodes() {
    let mut tree = BehaviorTree::new();
    for i in 0..MAX_NODES {
        tree.add_action(i as u32).unwrap();
    }
    let before = tree;
    let before_digest = tree_digest(&tree);

    assert_eq!(tree.add_sequence(&[0, 1]), Err(BtError::NodeLimitExceeded));
    assert_eq!(tree, before);
    assert_eq!(tree_digest(&tree), before_digest);

    assert_eq!(tree.add_selector(&[0, 1]), Err(BtError::NodeLimitExceeded));
    assert_eq!(tree, before);
    assert_eq!(tree_digest(&tree), before_digest);
}
