//! Hostile-input CVE proof suite and seeded 2,500-case fuzz campaign for `dialogue-quest-vm`.
//!
//! Covers:
//! - `CWE-20` / `CWE-117`: non-ASCII/control chars in speaker/line/choice labels,
//!   out-of-range node/flag/counter IDs, bad `GDQ1` magic/version/reserved headers,
//!   truncated buffers at every byte offset, trailing bytes (sealed & unsealed).
//! - `CWE-345`: single-bit flips at every byte position in `GDQ1` wire rejected
//!   atomically without mutating destination `DialogueGraph` or `QuestState`.
//! - `CWE-190`: `i32::MIN`/`i32::MAX` `AddCounter` saturation, `u16::MAX` flag IDs.
//! - `CWE-400` / `CWE-835`: cyclic `auto_next` infinite loops trapped cleanly via
//!   `MAX_AUTO_HOPS`, node/choice/effect/text caps enforced, plus a deterministic
//!   2,500-case hostile wire/step fuzz campaign.

#![forbid(unsafe_code)]

use coding_adventures_sha256::sha256;
use dialogue_quest_vm::{
    decode, encode, wire_len, Choice, Condition, DialogueError, DialogueGraph, DialogueNode,
    DialogueRunner, Effect, FixedText, QuestState, MAX_AUTO_HOPS, MAX_CHOICES_PER_NODE,
    MAX_COUNTERS, MAX_EFFECTS_PER_STEP, MAX_FLAGS, MAX_NODES, MAX_TEXT_LEN, WIRE_TRAILER_BYTES,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_u8(&mut self) -> u8 {
        (self.next_u64() >> 56) as u8
    }

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() >> 48) as u16
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }
}

fn reseal_wire(wire: &mut [u8]) {
    let payload_end = wire.len() - WIRE_TRAILER_BYTES;
    let digest = sha256(&wire[..payload_end]);
    wire[payload_end..].copy_from_slice(&digest);
}

fn build_sentinel() -> (DialogueGraph, QuestState) {
    let mut g = DialogueGraph::with_capacity(8).unwrap();
    g.add_node(DialogueNode::new(
        FixedText::from_str("Sentinel").unwrap(),
        FixedText::from_str("Must remain untouched on any error.").unwrap(),
    ))
    .unwrap();
    let mut q = QuestState::new();
    q.set_flag(7, true).unwrap();
    q.set_counter(3, 12345).unwrap();
    (g, q)
}

fn build_sample_wire() -> Vec<u8> {
    let mut g = DialogueGraph::with_capacity(8).unwrap();
    let n0 = DialogueNode::new(
        FixedText::from_str("NPC").unwrap(),
        FixedText::from_str("Hello traveler.").unwrap(),
    )
    .with_choice(
        Choice::new(FixedText::from_str("Accept quest").unwrap(), Some(1))
            .with_condition(Condition::FlagClear(10))
            .with_effect(Effect::SetFlag(10))
            .unwrap()
            .with_effect(Effect::AddCounter(2, 5))
            .unwrap(),
    )
    .unwrap();
    let n1 = DialogueNode::new(
        FixedText::from_str("NPC").unwrap(),
        FixedText::from_str("Safe travels.").unwrap(),
    );
    g.add_node(n0).unwrap();
    g.add_node(n1).unwrap();

    let mut q = QuestState::new();
    q.set_counter(2, 10).unwrap();
    let mut wire = vec![0u8; wire_len(&g)];
    let n = encode(&g, &q, &mut wire).unwrap();
    wire.truncate(n);
    wire
}

#[test]
fn cwe117_rejects_control_chars_and_non_ascii_in_fixed_text() {
    for b in 0u8..=255u8 {
        let res = FixedText::from_bytes(&[b]);
        if (0x20..=0x7E).contains(&b) {
            assert!(res.is_ok(), "printable ASCII 0x{b:02x} should succeed");
        } else {
            assert_eq!(res, Err(DialogueError::InvalidTextByte));
        }
    }
    assert_eq!(
        FixedText::from_bytes(&[b'A'; MAX_TEXT_LEN + 1]),
        Err(DialogueError::TextTooLong)
    );
    // Lossy sanitizer strips control chars and caps length.
    let sanitized = FixedText::sanitize_lossy(b"hi\n\r\t\x1b[31m!");
    assert_eq!(sanitized.as_str(), "hi????[31m!");
}

#[test]
fn cwe190_integer_saturation_and_id_bounds() {
    let mut q = QuestState::new();
    q.set_counter(0, i32::MAX - 5).unwrap();
    assert_eq!(q.add_counter(0, 100).unwrap(), i32::MAX);

    q.set_counter(1, i32::MIN + 5).unwrap();
    assert_eq!(q.add_counter(1, -100).unwrap(), i32::MIN);

    assert_eq!(q.flag(u16::MAX), Err(DialogueError::InvalidFlagId));
    assert_eq!(
        q.set_flag(MAX_FLAGS as u16, true),
        Err(DialogueError::InvalidFlagId)
    );
    assert_eq!(q.counter(u8::MAX), Err(DialogueError::InvalidCounterId));
    assert_eq!(
        q.add_counter(MAX_COUNTERS as u8, 1),
        Err(DialogueError::InvalidCounterId)
    );
}

#[test]
fn cwe835_cwe400_auto_hop_cycles_and_capacity_caps() {
    // 1. Self-loop auto_next trapped cleanly without mutating runner.
    let mut g = DialogueGraph::with_capacity(32).unwrap();
    let self_loop = DialogueNode::new(
        FixedText::from_str("Loop").unwrap(),
        FixedText::from_str("Forever").unwrap(),
    )
    .with_auto_next(Some(0))
    .unwrap();
    g.add_node(self_loop).unwrap();

    let quest = QuestState::new();
    let mut runner = DialogueRunner::new();
    assert_eq!(
        runner.start(&g, 0, &quest),
        Err(DialogueError::AutoHopLimitExceeded)
    );
    assert_eq!(runner.active_node(), None);

    // 2. Chain of MAX_AUTO_HOPS + 1 hops traps cleanly.
    let mut chain = DialogueGraph::with_capacity(32).unwrap();
    for i in 0..=(MAX_AUTO_HOPS + 1) {
        let mut node = DialogueNode::new(
            FixedText::from_str("Chain").unwrap(),
            FixedText::from_str("Hop").unwrap(),
        );
        if i <= MAX_AUTO_HOPS {
            node = node.with_auto_next(Some((i + 1) as u16)).unwrap();
        }
        chain.add_node(node).unwrap();
    }
    assert_eq!(
        runner.start(&chain, 0, &quest),
        Err(DialogueError::AutoHopLimitExceeded)
    );
    // Starting at node 1 is exactly MAX_AUTO_HOPS hops -> succeeds.
    assert_eq!(
        runner.start(&chain, 1, &quest).unwrap(),
        Some((MAX_AUTO_HOPS + 1) as u16)
    );

    // 3. Choice and effect capacity caps.
    let mut c = Choice::new(FixedText::from_str("c").unwrap(), None);
    for _ in 0..MAX_EFFECTS_PER_STEP {
        c = c.with_effect(Effect::SetFlag(0)).unwrap();
    }
    assert_eq!(
        c.with_effect(Effect::SetFlag(1)),
        Err(DialogueError::EffectCapacityExceeded)
    );

    let mut n = DialogueNode::new(FixedText::empty(), FixedText::empty());
    for _ in 0..MAX_CHOICES_PER_NODE {
        n = n.with_choice(c).unwrap();
    }
    assert_eq!(n.with_choice(c), Err(DialogueError::ChoiceCapacityExceeded));

    // 4. Node capacity cap.
    let mut full = DialogueGraph::new();
    let empty_node = DialogueNode::new(FixedText::empty(), FixedText::empty());
    for _ in 0..MAX_NODES {
        full.add_node(empty_node).unwrap();
    }
    assert_eq!(
        full.add_node(empty_node),
        Err(DialogueError::NodeCapacityExceeded)
    );
}

#[test]
fn cwe345_cwe20_single_bit_flips_and_wire_tampering_preserve_destination() {
    let wire = build_sample_wire();
    let (sentinel_g, sentinel_q) = build_sentinel();

    // Every single-bit flip at every byte offset must fail with IntegrityCheckFailed
    // and leave destination untouched.
    for byte_idx in 0..wire.len() {
        for bit in 0..8u8 {
            let mut tampered = wire.clone();
            tampered[byte_idx] ^= 1u8 << bit;
            let mut g = sentinel_g.clone();
            let mut q = sentinel_q;
            assert_eq!(
                decode(&tampered, &mut g, &mut q),
                Err(DialogueError::IntegrityCheckFailed)
            );
            assert_eq!(g, sentinel_g);
            assert_eq!(q, sentinel_q);
        }
    }

    // Truncated at every length < wire.len().
    for trunc in 0..wire.len() {
        let mut g = sentinel_g.clone();
        let mut q = sentinel_q;
        assert!(decode(&wire[..trunc], &mut g, &mut q).is_err());
        assert_eq!(g, sentinel_g);
        assert_eq!(q, sentinel_q);
    }

    // Resealed bad magic, version, reserved flags, and trailing bytes.
    let mut bad_magic = wire.clone();
    bad_magic[0] = b'X';
    reseal_wire(&mut bad_magic);
    let (mut g, mut q) = build_sentinel();
    assert_eq!(
        decode(&bad_magic, &mut g, &mut q),
        Err(DialogueError::InvalidMagic)
    );
    assert_eq!((&g, &q), (&sentinel_g, &sentinel_q));

    let mut bad_ver = wire.clone();
    bad_ver[4..6].copy_from_slice(&2u16.to_le_bytes());
    reseal_wire(&mut bad_ver);
    assert_eq!(
        decode(&bad_ver, &mut g, &mut q),
        Err(DialogueError::UnsupportedVersion)
    );

    let mut bad_flags = wire.clone();
    bad_flags[6..8].copy_from_slice(&1u16.to_le_bytes());
    reseal_wire(&mut bad_flags);
    assert_eq!(
        decode(&bad_flags, &mut g, &mut q),
        Err(DialogueError::InvalidWireHeader)
    );

    let mut trailing = Vec::with_capacity(wire.len() + 1);
    trailing.extend_from_slice(&wire[..wire.len() - WIRE_TRAILER_BYTES]);
    trailing.push(0xAA);
    trailing.extend_from_slice(&[0u8; WIRE_TRAILER_BYTES]);
    reseal_wire(&mut trailing);
    assert_eq!(
        decode(&trailing, &mut g, &mut q),
        Err(DialogueError::TrailingBytes)
    );
    assert_eq!((&g, &q), (&sentinel_g, &sentinel_q));
}

#[test]
fn fuzz_2500_hostile_wire_and_vm_steps() {
    let mut rng = SplitMix64(0xD1A1_060E_2026_0041);
    let base_wire = build_sample_wire();
    let (sentinel_g, sentinel_q) = build_sentinel();
    let mut buf = vec![0u8; 2048];
    for case in 0..2500usize {
        if case % 2 == 0 {
            // Hostile wire fuzzing: mutate or synthesize arbitrary bytes, optionally reseal.
            let len = (rng.next_u16() as usize % 600) + 1;
            buf.resize(len, 0);
            if case % 4 == 0 && len >= base_wire.len() {
                buf[..base_wire.len()].copy_from_slice(&base_wire);
                let mut_pos = rng.next_u16() as usize % (base_wire.len() - WIRE_TRAILER_BYTES);
                buf[mut_pos] ^= rng.next_u8() | 1;
                if len == base_wire.len() {
                    reseal_wire(&mut buf);
                }
            } else {
                for b in &mut buf {
                    *b = rng.next_u8();
                }
                if len >= 332 && case % 6 == 0 {
                    buf[0..4].copy_from_slice(b"GDQ1");
                    buf[4..6].copy_from_slice(&1u16.to_le_bytes());
                    buf[6..8].copy_from_slice(&0u16.to_le_bytes());
                    buf[10..12].copy_from_slice(&0u16.to_le_bytes());
                    reseal_wire(&mut buf);
                }
            }
            let mut dst_g = sentinel_g.clone();
            let mut dst_q = sentinel_q;
            if decode(&buf, &mut dst_g, &mut dst_q).is_err() {
                assert_eq!(dst_g, sentinel_g);
                assert_eq!(dst_q, sentinel_q);
            }
        } else {
            // Hostile VM step fuzzing: out-of-range IDs, choice indices, and counter arithmetic.
            let mut q = QuestState::new();
            let flag_id = rng.next_u16();
            let counter_id = rng.next_u8();
            let delta = rng.next_u32() as i32;
            let _ = q.set_flag(flag_id, rng.next_u8() & 1 == 1);
            let _ = q.add_counter(counter_id, delta);
            let _ = q.add_counter(counter_id, delta);
            let mut runner = DialogueRunner::new();
            let _ = runner.start(&sentinel_g, rng.next_u16(), &q);
            let _ = runner.available_choices(&sentinel_g, &q);
            let _ = runner.choose(rng.next_u8() as usize, &sentinel_g, &mut q);
        }
    }
}
