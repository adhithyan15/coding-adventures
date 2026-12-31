//! # Conformance Tests for `turn-combat2d` (ITEM-48)
//!
//! Covers:
//! - Fixed-capacity `EncounterState` (`MAX_UNITS = 16`, `MAX_STATUSES_PER_UNIT = 8`,
//!   `MAX_ELEMENTS = 8`)
//! - Deterministic ATB / speed-tie-broken turn-order scheduler (`advance_to_next_turn`, `next_actor`)
//! - Pure-integer combat resolution (`resolve_attack`, `resolve_skill`) with permille
//!   hit, crit, and elemental multipliers
//! - Bounded status-effect application, stacking/refreshing, and tick decay
//!   (`apply_status`, `tick_statuses`)
//! - Clean `PartialEq`/`Eq` over live units and statuses (no dead-slot drift)
//! - Canonical LE binary snapshot codec `GTC1` (`encode_encounter`, `decode_encounter`,
//!   `from_snapshot`, `encounter_digest`)
//! - Warrant `v0` boundary validators

#![forbid(unsafe_code)]

use turn_combat2d::{
    decode_encounter, encode_encounter, encounter_digest, from_snapshot, validate_element,
    validate_hp, validate_permille, validate_snapshot_len, validate_status_count,
    validate_unit_count, CombatError, Combatant, Element, EncounterState, SkillSpec, StatusKind,
    Team, ATB_THRESHOLD, MAX_ELEMENTS, MAX_PERMILLE, MAX_SNAPSHOT_BYTES, MAX_STATUSES_PER_UNIT,
    MAX_UNITS, MIN_SNAPSHOT_BYTES, SNAPSHOT_MAGIC,
};

fn make_unit(id: u32, team: Team, hp: u32, atk: u32, def: u32, spd: u32) -> Combatant {
    Combatant::new(id, team, Element::Physical, hp, 50, atk, def, spd).unwrap()
}

#[test]
fn fixed_capacity_limits_enforced() {
    let mut state = EncounterState::new(42);
    for i in 0..MAX_UNITS {
        let team = if i % 2 == 0 {
            Team::Allies
        } else {
            Team::Enemies
        };
        let idx = state
            .add_combatant(make_unit(i as u32, team, 100, 20, 10, 10))
            .unwrap();
        assert_eq!(idx, i);
    }
    assert_eq!(state.unit_count(), MAX_UNITS);
    assert_eq!(
        state.add_combatant(make_unit(99, Team::Allies, 100, 20, 10, 10)),
        Err(CombatError::UnitLimitExceeded)
    );

    let all_kinds = [
        StatusKind::Poison,
        StatusKind::Burn,
        StatusKind::Regen,
        StatusKind::Haste,
        StatusKind::Slow,
        StatusKind::Shield,
        StatusKind::Stun,
        StatusKind::AtkUp,
    ];
    assert_eq!(all_kinds.len(), MAX_STATUSES_PER_UNIT);
    for &kind in &all_kinds {
        state.apply_status(0, kind, 5, 3).unwrap();
    }
    assert_eq!(state.unit(0).unwrap().status_count(), MAX_STATUSES_PER_UNIT);

    // Stacking an existing status succeeds even when all 8 slots are occupied.
    state.apply_status(0, StatusKind::Poison, 10, 5).unwrap();
    assert_eq!(state.unit(0).unwrap().status_count(), MAX_STATUSES_PER_UNIT);
}

#[test]
fn atb_scheduler_deterministic_tie_breaking() {
    let mut state = EncounterState::new(7);
    let mut u0 = make_unit(20, Team::Allies, 100, 10, 5, 100);
    let mut u1 = make_unit(10, Team::Enemies, 100, 10, 5, 100);
    let mut u2 = make_unit(5, Team::Enemies, 100, 10, 5, 150);
    u0.atb_gauge = ATB_THRESHOLD;
    u1.atb_gauge = ATB_THRESHOLD;
    u2.atb_gauge = ATB_THRESHOLD;

    state.add_combatant(u0).unwrap();
    state.add_combatant(u1).unwrap();
    state.add_combatant(u2).unwrap();

    // Highest speed (u2: spd=150) wins among equal atb_gauge.
    assert_eq!(state.next_actor(), Some(2));

    // If u2 is stunned, u0 and u1 tie on atb_gauge and spd -> lowest id (u1: id=10) wins.
    state.apply_status(2, StatusKind::Stun, 1, 2).unwrap();
    assert_eq!(state.next_actor(), Some(1));

    // Advance from zero ATB.
    let mut fresh = EncounterState::new(99);
    fresh
        .add_combatant(make_unit(1, Team::Allies, 100, 10, 5, 50))
        .unwrap();
    fresh
        .add_combatant(make_unit(2, Team::Enemies, 100, 10, 5, 125))
        .unwrap();
    let actor = fresh.advance_to_next_turn().unwrap();
    assert_eq!(actor, 1);
    assert!(fresh.unit(1).unwrap().atb_gauge >= ATB_THRESHOLD);
}

#[test]
fn combat_resolution_attack_skill_elem_crit_and_heal() {
    let mut state = EncounterState::new(12345);
    let hero = make_unit(1, Team::Allies, 120, 40, 10, 25);
    let mut boss = make_unit(2, Team::Enemies, 200, 30, 100, 15);
    boss.set_element_resist(Element::Fire, 2_000).unwrap(); // 2.0x weak to Fire
    boss.set_element_resist(Element::Ice, 0).unwrap(); // Immune to Ice

    state.add_combatant(hero).unwrap();
    state.add_combatant(boss).unwrap();

    // Guaranteed hit + guaranteed crit Fire skill:
    // raw = 40 * 1500 / 1000 = 60; crit = 60 * 1500 / 1000 = 90;
    // def mitigation = 90 * 100 / (100 + 100) = 45;
    // fire weakness = 45 * 2000 / 1000 = 90.
    let fire_slash = SkillSpec::new(10, 1_500, 1_000, 1_000, Element::Fire, false).unwrap();
    let out = state.resolve_skill(0, 1, &fire_slash).unwrap();
    assert!(out.hit);
    assert!(out.crit);
    assert_eq!(out.amount, 90);
    assert_eq!(out.target_hp_after, 110);
    assert!(!out.target_defeated);
    assert_eq!(state.unit(0).unwrap().mp, 40);

    // Ice immune skill deals 0 damage.
    let ice_bolt = SkillSpec::new(5, 2_000, 1_000, 0, Element::Ice, false).unwrap();
    let out_ice = state.resolve_skill(0, 1, &ice_bolt).unwrap();
    assert!(out_ice.hit);
    assert_eq!(out_ice.amount, 0);
    assert_eq!(out_ice.target_hp_after, 110);

    // Self-heal skill restores up to max_hp.
    state.unit_mut(0).unwrap().hp = 50;
    let heal = SkillSpec::new(5, 1_000, 1_000, 0, Element::Light, true).unwrap();
    let out_heal = state.resolve_skill(0, 0, &heal).unwrap();
    assert_eq!(out_heal.amount, 40);
    assert_eq!(out_heal.target_hp_after, 90);

    // Basic attack works and decrements ATB when ready.
    state.unit_mut(0).unwrap().atb_gauge = ATB_THRESHOLD;
    let atk_out = state.resolve_attack(0, 1).unwrap();
    assert_eq!(state.unit(0).unwrap().atb_gauge, 0);
    assert!(atk_out.target_hp_after <= 110);
}

#[test]
fn status_stacking_tick_decay_and_no_dead_slot_drift() {
    let mut a = EncounterState::new(77);
    a.add_combatant(make_unit(1, Team::Allies, 100, 20, 10, 20))
        .unwrap();
    let mut b = a;

    // Apply Poison (1 turn, 10 dmg), stack it, then tick once -> expires & compacts!
    a.apply_status(0, StatusKind::Poison, 10, 1).unwrap();
    a.apply_status(0, StatusKind::Poison, 10, 1).unwrap();
    let report = a.tick_statuses(0).unwrap();
    assert_eq!(report.damage_taken, 20);
    assert_eq!(report.expired_count, 1);
    assert!(!report.defeated);
    assert_eq!(a.unit(0).unwrap().hp, 80);
    assert_eq!(a.unit(0).unwrap().status_count(), 0);

    // Compare against `b` whose HP is 80 and never had Poison: must be equal (no dead-slot drift!).
    b.unit_mut(0).unwrap().hp = 80;
    assert_eq!(a, b);
    assert_eq!(encounter_digest(&a), encounter_digest(&b));
}

#[test]
fn gtc1_snapshot_roundtrip_and_digest() {
    let mut state = EncounterState::new(0xDEAD_BEEF_CAFE_BABE);
    let mut u0 = make_unit(1, Team::Allies, 150, 30, 12, 22);
    u0.set_element_resist(Element::Lightning, 500).unwrap();
    let u1 = make_unit(2, Team::Enemies, 90, 18, 8, 16);
    state.add_combatant(u0).unwrap();
    state.add_combatant(u1).unwrap();
    state.apply_status(0, StatusKind::Haste, 1, 3).unwrap();
    state.apply_status(1, StatusKind::Burn, 7, 2).unwrap();

    let mut buf = [0u8; MAX_SNAPSHOT_BYTES];
    let len = encode_encounter(&state, &mut buf).unwrap();
    assert!((MIN_SNAPSHOT_BYTES..=MAX_SNAPSHOT_BYTES).contains(&len));
    assert_eq!(&buf[0..4], &SNAPSHOT_MAGIC);

    let restored = from_snapshot(&buf[..len]).unwrap();
    assert_eq!(state, restored);
    assert_eq!(encounter_digest(&state), encounter_digest(&restored));

    let mut dst = EncounterState::new(0);
    decode_encounter(&buf[..len], &mut dst).unwrap();
    assert_eq!(state, dst);
}

#[test]
fn warrant_boundary_validators_match_spec() {
    assert_eq!(validate_unit_count(MAX_UNITS), Ok(true));
    assert_eq!(
        validate_unit_count(MAX_UNITS + 1),
        Err(CombatError::UnitLimitExceeded)
    );
    assert_eq!(validate_status_count(MAX_STATUSES_PER_UNIT), Ok(true));
    assert_eq!(
        validate_status_count(MAX_STATUSES_PER_UNIT + 1),
        Err(CombatError::StatusLimitExceeded)
    );
    assert_eq!(validate_element((MAX_ELEMENTS - 1) as u8), Ok(true));
    assert_eq!(
        validate_element(MAX_ELEMENTS as u8),
        Err(CombatError::InvalidElement)
    );
    assert_eq!(validate_permille(MAX_PERMILLE), Ok(true));
    assert_eq!(
        validate_permille(MAX_PERMILLE + 1),
        Err(CombatError::InvalidStat)
    );
    assert_eq!(validate_hp(50, 100), Ok(true));
    assert_eq!(validate_hp(101, 100), Err(CombatError::InvalidStat));
    assert_eq!(validate_snapshot_len(MIN_SNAPSHOT_BYTES), Ok(true));
    assert_eq!(
        validate_snapshot_len(MIN_SNAPSHOT_BYTES - 1),
        Err(CombatError::InvalidSnapshotLength)
    );
}
