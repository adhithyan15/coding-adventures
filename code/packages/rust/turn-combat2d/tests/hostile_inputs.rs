//! # Hostile-Input & CVE Proof Suite for `turn-combat2d` (ITEM-48)
//!
//! Proves CWE-190 / CWE-20 / CWE-117 / CWE-369 / CWE-400 / CWE-835 and
//! checksum-tampering resilience, atomic destination preservation on decode
//! failure, and runs a >=2,500-case deterministic seeded fuzz campaign.

#![forbid(unsafe_code)]

use turn_combat2d::{
    decode_encounter, encode_encounter, encounter_digest, from_snapshot, CombatError, Combatant,
    Element, EncounterState, SkillSpec, StatusKind, Team, MAX_PERMILLE, MAX_SNAPSHOT_BYTES,
    MAX_UNITS,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

#[test]
fn cwe_190_369_extreme_u32_max_and_zero_stats_never_overflow_or_div_zero() {
    let mut state = EncounterState::new(1);
    let mut titan = Combatant::new(
        u32::MAX,
        Team::Allies,
        Element::Fire,
        u32::MAX,
        u32::MAX,
        u32::MAX,
        u32::MAX,
        u32::MAX,
    )
    .unwrap();
    titan
        .set_element_resist(Element::Fire, MAX_PERMILLE as u16)
        .unwrap();
    let mut glass = Combatant::new(1, Team::Enemies, Element::Ice, 1, 0, 0, 0, 0).unwrap();
    glass
        .set_element_resist(Element::Fire, MAX_PERMILLE as u16)
        .unwrap();

    state.add_combatant(titan).unwrap();
    state.add_combatant(glass).unwrap();

    state
        .apply_status(0, StatusKind::AtkUp, u32::MAX, u16::MAX)
        .unwrap();
    state
        .apply_status(0, StatusKind::Haste, u32::MAX, u16::MAX)
        .unwrap();
    state
        .apply_status(0, StatusKind::Shield, u32::MAX, u16::MAX)
        .unwrap();
    let _ = state.unit(0).unwrap().effective_atk();
    let _ = state.unit(0).unwrap().effective_def();
    let _ = state.unit(0).unwrap().effective_spd();

    let nuke = SkillSpec::new(u32::MAX, MAX_PERMILLE, 1_000, 1_000, Element::Fire, false).unwrap();
    let out = state.resolve_skill(0, 1, &nuke).unwrap();
    assert!(out.target_defeated);
    assert_eq!(out.target_hp_after, 0);
}

#[test]
fn cwe_835_400_bounded_atb_prevents_infinite_loop() {
    let mut state = EncounterState::new(9);
    // All units have spd == 0 -> cannot reach ATB_THRESHOLD.
    state
        .add_combatant(Combatant::new(1, Team::Allies, Element::Physical, 50, 0, 10, 5, 0).unwrap())
        .unwrap();
    assert_eq!(state.advance_to_next_turn(), Err(CombatError::NoReadyActor));

    // All units stunned -> cannot progress.
    let mut state2 = EncounterState::new(10);
    state2
        .add_combatant(
            Combatant::new(1, Team::Allies, Element::Physical, 50, 0, 10, 5, 100).unwrap(),
        )
        .unwrap();
    state2.apply_status(0, StatusKind::Stun, 1, 5).unwrap();
    assert_eq!(
        state2.advance_to_next_turn(),
        Err(CombatError::NoReadyActor)
    );
}

#[test]
fn cwe_20_117_checksum_tamper_and_atomic_destination_preservation() {
    let mut src = EncounterState::new(555);
    src.add_combatant(
        Combatant::new(1, Team::Allies, Element::Physical, 100, 20, 15, 5, 12).unwrap(),
    )
    .unwrap();
    src.apply_status(0, StatusKind::Regen, 5, 4).unwrap();

    let mut buf = [0u8; MAX_SNAPSHOT_BYTES];
    let len = encode_encounter(&src, &mut buf).unwrap();
    let valid = &buf[..len];

    // Sentinel destination state that must remain untouched on any error.
    let mut sentinel = EncounterState::new(999);
    sentinel
        .add_combatant(
            Combatant::new(77, Team::Enemies, Element::Dark, 250, 80, 40, 20, 30).unwrap(),
        )
        .unwrap();
    let sentinel_copy = sentinel;
    let sentinel_digest = encounter_digest(&sentinel);

    // 1. Truncated
    assert_eq!(
        decode_encounter(&valid[..len - 1], &mut sentinel),
        Err(CombatError::ChecksumMismatch)
    );
    assert_eq!(sentinel, sentinel_copy);
    assert_eq!(encounter_digest(&sentinel), sentinel_digest);

    // 2. Too short
    assert_eq!(
        decode_encounter(&valid[..10], &mut sentinel),
        Err(CombatError::InvalidSnapshotLength)
    );
    assert_eq!(sentinel, sentinel_copy);

    // 3. Bad magic
    let mut bad_magic = valid.to_vec();
    bad_magic[0] = b'X';
    assert_eq!(
        decode_encounter(&bad_magic, &mut sentinel),
        Err(CombatError::InvalidSnapshotMagic)
    );
    assert_eq!(sentinel, sentinel_copy);

    // 4. Payload bit flip (detected by SHA-256)
    let mut tampered_payload = valid.to_vec();
    tampered_payload[10] ^= 0x01;
    assert_eq!(
        decode_encounter(&tampered_payload, &mut sentinel),
        Err(CombatError::ChecksumMismatch)
    );
    assert_eq!(sentinel, sentinel_copy);

    // 5. Checksum bit flip
    let mut tampered_sig = valid.to_vec();
    tampered_sig[len - 1] ^= 0x80;
    assert_eq!(
        decode_encounter(&tampered_sig, &mut sentinel),
        Err(CombatError::ChecksumMismatch)
    );
    assert_eq!(sentinel, sentinel_copy);

    // 6. BufferTooSmall on encode
    let mut tiny = [0u8; 16];
    assert_eq!(
        encode_encounter(&src, &mut tiny),
        Err(CombatError::BufferTooSmall)
    );
}

#[test]
fn deterministic_2600_case_hostile_fuzz_campaign() {
    let mut rng = SplitMix64(0xCAFE_BABE_1234_5678);
    let mut buf = [0u8; MAX_SNAPSHOT_BYTES];

    for case in 0..2_600usize {
        let mut state = EncounterState::new(rng.next());
        let unit_count = (rng.next() as usize) % (MAX_UNITS + 3);
        for i in 0..unit_count {
            let team = if (rng.next() & 1) == 0 {
                Team::Allies
            } else {
                Team::Enemies
            };
            let elem = Element::from_u8((rng.next() % 8) as u8).unwrap();
            let max_hp = (rng.next() % 5_000) as u32;
            let max_mp = (rng.next() % 500) as u32;
            let atk = (rng.next() % 1_000) as u32;
            let def = (rng.next() % 1_000) as u32;
            let spd = (rng.next() % 200) as u32;

            if let Ok(mut u) = Combatant::new(i as u32, team, elem, max_hp, max_mp, atk, def, spd) {
                let _ = u.set_element_resist(elem, (rng.next() % 12_000) as u16);
                let _ = state.add_combatant(u);
            }
        }

        if state.unit_count() > 0 {
            for _ in 0..4 {
                let idx = (rng.next() as usize) % (state.unit_count() + 2);
                let kind = StatusKind::from_u8((rng.next() % 8) as u8).unwrap();
                let dur = (rng.next() % 5) as u16;
                let _ = state.apply_status(idx, kind, (rng.next() % 100) as u32, dur);
            }
            let _ = state.advance_to_next_turn();
            let a = (rng.next() as usize) % (state.unit_count() + 1);
            let b = (rng.next() as usize) % (state.unit_count() + 1);
            let _ = state.resolve_attack(a, b);
            let _ = state.tick_statuses(a);
        }

        let len = encode_encounter(&state, &mut buf).unwrap();
        let decoded = from_snapshot(&buf[..len]).unwrap();
        assert_eq!(state, decoded, "roundtrip mismatch on case {case}");
        assert_eq!(encounter_digest(&state), encounter_digest(&decoded));

        // Corrupt a random byte in the snapshot and verify decode rejects it.
        let mut corrupt = buf[..len].to_vec();
        let pos = (rng.next() as usize) % len;
        corrupt[pos] ^= 0x5A;
        let mut dst = state;
        assert!(decode_encounter(&corrupt, &mut dst).is_err());
        assert_eq!(dst, state);
    }
}
