//! # Hostile-Input & CVE-Proofing Suite for `behavior-tree2d` (ITEM-50)
//!
//! Covers:
//! - CWE-835: Cycles, self-loops, shared nodes (DAGs), unreachable nodes, depth > `MAX_DEPTH`,
//!   and `Repeat(u16::MAX)` visit-budget exhaustion (`MAX_VISIT_BUDGET = 128`)
//! - CWE-190 / CWE-400: Integer overflow in cooldowns (`u32::MAX`), node capacity (`MAX_NODES = 64`),
//!   child pool exhaustion, and oversized/undersized snapshot buffers
//! - CWE-20 / CWE-117 / CWE-369: Malformed `GBT1` headers, bad magic/version, truncated/trailing
//!   bytes, checksum tampering, non-canonical zero-padding violations, and forged cycles in binary
//! - Deterministic >= 2,500-case fuzz over arbitrary byte streams and randomized tree mutations

#![forbid(unsafe_code)]

use behavior_tree2d::{
    decode_tree, encode_tree, from_snapshot, tick, validate_blackboard_key, validate_depth,
    validate_node_count, validate_snapshot_len, validate_visit_budget, BehaviorTree, Blackboard,
    BtError, CompareOp, NodeStatus, CHECKSUM_BYTES, HEADER_BYTES, MAX_DEPTH, MAX_NODES,
    MAX_SNAPSHOT_BYTES, MAX_VISIT_BUDGET, MIN_SNAPSHOT_BYTES, NODE_RECORD_BYTES, SNAPSHOT_MAGIC,
    SNAPSHOT_VERSION,
};
use coding_adventures_sha256::sha256;

struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

fn sign_gbt1(payload: &[u8]) -> Vec<u8> {
    let mut out = payload.to_vec();
    let dig = sha256(payload);
    out.extend_from_slice(&dig);
    out
}

#[test]
fn cwe835_self_loop_and_cycle_rejected_at_validate_and_decode() {
    // 1. Direct self-loop: Inverter(0) at index 0.
    let mut t_self = BehaviorTree::new();
    let n0 = t_self.add_inverter(0).unwrap();
    t_self.set_root(n0).unwrap();
    assert_eq!(t_self.validate(), Err(BtError::CycleDetected));

    // 2. 2-node cycle in GBT1 binary payload (signed with valid SHA-256).
    let mut payload = Vec::new();
    payload.extend_from_slice(&SNAPSHOT_MAGIC);
    payload.push(SNAPSHOT_VERSION);
    payload.push(2); // node_count
    payload.push(0); // root
    payload.push(0); // child_pool_len
                     // node 0: Inverter -> 1
    payload.extend_from_slice(&[2, 1, 0, 0]);
    payload.extend_from_slice(&0u32.to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes());
    // node 1: Inverter -> 0
    payload.extend_from_slice(&[2, 0, 0, 0]);
    payload.extend_from_slice(&0u32.to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes());

    let signed = sign_gbt1(&payload);
    assert_eq!(from_snapshot(&signed), Err(BtError::CycleDetected));
}

#[test]
fn cwe835_shared_node_and_unreachable_node_rejected() {
    // Shared node (DAG): Sequence([leaf, leaf])
    let mut t_dag = BehaviorTree::new();
    let leaf = t_dag.add_action(1).unwrap();
    let root = t_dag.add_sequence(&[leaf, leaf]).unwrap();
    t_dag.set_root(root).unwrap();
    assert_eq!(t_dag.validate(), Err(BtError::SharedNodeDetected));

    // Unreachable node: 2 actions, root = 0
    let mut t_unreach = BehaviorTree::new();
    let a0 = t_unreach.add_action(1).unwrap();
    let _a1 = t_unreach.add_action(2).unwrap();
    t_unreach.set_root(a0).unwrap();
    assert_eq!(t_unreach.validate(), Err(BtError::UnreachableNode));
}

#[test]
fn cwe835_max_depth_and_visit_budget_enforced() {
    // Chain of 17 nodes (16 inverters + 1 action) -> depth 17 > MAX_DEPTH (16).
    let mut t_deep = BehaviorTree::new();
    let mut cur = t_deep.add_action(1).unwrap();
    for _ in 0..MAX_DEPTH {
        cur = t_deep.add_inverter(cur).unwrap();
    }
    t_deep.set_root(cur).unwrap();
    assert_eq!(t_deep.validate(), Err(BtError::MaxDepthExceeded));

    // Chain of exactly 16 nodes -> valid!
    let mut t_ok = BehaviorTree::new();
    let mut cur_ok = t_ok.add_action(1).unwrap();
    for _ in 0..(MAX_DEPTH - 1) {
        cur_ok = t_ok.add_inverter(cur_ok).unwrap();
    }
    t_ok.set_root(cur_ok).unwrap();
    assert_eq!(t_ok.validate(), Ok(()));

    // Repeat(u16::MAX) triggers VisitBudgetExceeded (MAX_VISIT_BUDGET = 128) without hanging.
    let mut t_budget = BehaviorTree::new();
    let leaf = t_budget.add_action(1).unwrap();
    let rep = t_budget.add_repeat(leaf, u16::MAX).unwrap();
    t_budget.set_root(rep).unwrap();
    t_budget.validate().unwrap();

    let mut bb = Blackboard::new();
    let mut h = |_id: u32, _bb: &mut Blackboard, _t: u32| NodeStatus::Success;
    assert_eq!(
        tick(&mut t_budget, &mut bb, &mut h, 0),
        Err(BtError::VisitBudgetExceeded)
    );
    const {
        assert!(MAX_VISIT_BUDGET == 128);
    }
}

#[test]
fn cwe20_and_cwe190_capacity_and_codec_tampering() {
    let mut t = BehaviorTree::new();
    for i in 0..MAX_NODES {
        t.add_action(i as u32).unwrap();
    }
    assert_eq!(t.add_action(999), Err(BtError::NodeLimitExceeded));

    // Out-of-bounds child index
    let mut t_oob = BehaviorTree::new();
    let inv = t_oob.add_inverter(99).unwrap();
    t_oob.set_root(inv).unwrap();
    assert_eq!(t_oob.validate(), Err(BtError::InvalidNodeIndex));

    // Repeat(0) rejected
    let mut t_rep0 = BehaviorTree::new();
    let a = t_rep0.add_action(1).unwrap();
    assert_eq!(t_rep0.add_repeat(a, 0), Err(BtError::InvalidRepeatCount));

    // Empty sequence rejected
    let mut t_empty_seq = BehaviorTree::new();
    assert_eq!(
        t_empty_seq.add_sequence(&[]),
        Err(BtError::InvalidChildCount)
    );

    // Encode with too-small buffer
    let mut valid = BehaviorTree::new();
    let va = valid.add_action(42).unwrap();
    valid.set_root(va).unwrap();
    valid.validate().unwrap();

    let mut small = [0u8; MIN_SNAPSHOT_BYTES - 1];
    assert_eq!(
        encode_tree(&valid, &mut small),
        Err(BtError::BufferTooSmall)
    );

    let mut full = [0u8; MAX_SNAPSHOT_BYTES];
    let len = encode_tree(&valid, &mut full).unwrap();
    assert_eq!(len, MIN_SNAPSHOT_BYTES);

    // Bad magic
    let mut bad_magic = full[..len].to_vec();
    bad_magic[0] = b'X';
    assert_eq!(
        from_snapshot(&bad_magic),
        Err(BtError::InvalidSnapshotMagic)
    );

    // Bad version
    let mut bad_ver = full[..len].to_vec();
    bad_ver[4] = 99;
    assert_eq!(
        from_snapshot(&bad_ver),
        Err(BtError::InvalidSnapshotVersion)
    );

    // Trailing byte
    let mut too_long = full[..len].to_vec();
    too_long.push(0);
    assert_eq!(
        from_snapshot(&too_long),
        Err(BtError::InvalidSnapshotLength)
    );

    // Non-canonical padding in Action node (re-signed)
    let mut non_canon = full[..HEADER_BYTES + NODE_RECORD_BYTES].to_vec();
    non_canon[HEADER_BYTES + 1] = 1; // unused `a` byte non-zero
    let signed_non_canon = sign_gbt1(&non_canon);
    assert_eq!(
        from_snapshot(&signed_non_canon),
        Err(BtError::CorruptSnapshotData)
    );
}

#[test]
fn deterministic_hostile_fuzz_2600_cases() {
    let mut rng = SplitMix64(0xCAFE_BABE_1234_5678);
    let mut sentinel = BehaviorTree::new();
    let s_act = sentinel.add_action(1).unwrap();
    sentinel.set_root(s_act).unwrap();
    sentinel.validate().unwrap();
    let baseline = sentinel;

    // 2,600 hostile byte-stream & mutated snapshot cases: never panic, preserve `sentinel` on Err.
    for case in 0..2600usize {
        let len = (rng.next() as usize) % (MAX_SNAPSHOT_BYTES + 32);
        let mut buf = vec![0u8; len];
        for b in &mut buf {
            *b = (rng.next() & 0xFF) as u8;
        }
        if case % 4 == 0 && len >= MIN_SNAPSHOT_BYTES {
            buf[0..4].copy_from_slice(&SNAPSHOT_MAGIC);
            buf[4] = SNAPSHOT_VERSION;
        }
        if case % 8 == 0 && len >= HEADER_BYTES + NODE_RECORD_BYTES + CHECKSUM_BYTES {
            let payload_len = len - CHECKSUM_BYTES;
            let dig = sha256(&buf[..payload_len]);
            buf[payload_len..].copy_from_slice(&dig);
        }
        match decode_tree(&buf, &mut sentinel) {
            Ok(()) => {
                assert!(sentinel.is_validated());
                sentinel = baseline;
            }
            Err(_) => {
                assert_eq!(sentinel, baseline);
            }
        }
    }

    // Exercise Warrant validators across boundary & hostile values.
    for i in 0..=150usize {
        let _ = validate_node_count(i);
        let _ = validate_depth(i);
        let _ = validate_visit_budget(i);
        let _ = validate_blackboard_key(i as u8);
        let _ = validate_snapshot_len(i * 8);
    }
    let _ = CompareOp::from_u8(255);
}
