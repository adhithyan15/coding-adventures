//! Conformance test suite for `game-entity-handles` (`GBL-053`).

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashSet};

use game_entity_handles::{
    validate_entity_capacity, validate_entity_generation, validate_entity_slot,
    validate_system_capacity, validate_system_due, validate_system_interval, EntityAllocator,
    EntityError, EntityId, SparseSet, SystemSpec, TickScheduler, INITIAL_GENERATION, MAX_ENTITIES,
    MAX_SYSTEMS, RETIRED_GENERATION,
};

#[test]
fn warrant_scalar_validators_match_domain_boundaries() {
    assert_eq!(validate_entity_capacity(0), Ok(true));
    assert_eq!(validate_entity_capacity(MAX_ENTITIES), Ok(true));
    assert_eq!(
        validate_entity_capacity(MAX_ENTITIES + 1),
        Err(EntityError::CapacityExceeded)
    );

    assert_eq!(validate_system_capacity(0), Ok(true));
    assert_eq!(validate_system_capacity(MAX_SYSTEMS), Ok(true));
    assert_eq!(
        validate_system_capacity(MAX_SYSTEMS + 1),
        Err(EntityError::CapacityExceeded)
    );

    assert_eq!(validate_entity_generation(1), Ok(true));
    assert_eq!(validate_entity_generation(u32::MAX), Ok(true));
    assert_eq!(
        validate_entity_generation(0),
        Err(EntityError::InvalidGeneration)
    );

    assert_eq!(validate_entity_slot(0, 1), Ok(true));
    assert_eq!(validate_entity_slot(63, 64), Ok(true));
    assert_eq!(
        validate_entity_slot(64, 64),
        Err(EntityError::SlotOutOfBounds)
    );
    assert_eq!(
        validate_entity_slot(0, 0),
        Err(EntityError::SlotOutOfBounds)
    );

    assert_eq!(validate_system_interval(1), Ok(true));
    assert_eq!(validate_system_interval(u32::MAX), Ok(true));
    assert_eq!(
        validate_system_interval(0),
        Err(EntityError::InvalidInterval)
    );

    assert_eq!(validate_system_due(5, 4, 5), Ok(true));
    assert_eq!(validate_system_due(4, 4, 5), Ok(false));
    assert_eq!(validate_system_due(9, 4, 5), Ok(true));
    assert_eq!(
        validate_system_due(10, 0, 0),
        Err(EntityError::InvalidInterval)
    );
    assert_eq!(validate_system_due(u64::MAX, 1, u32::MAX), Ok(true));
}

#[test]
fn entity_id_wire_encoding_and_traits() {
    let a = EntityId::new(7, 1).unwrap();
    let b = EntityId::new(7, 2).unwrap();
    let c = EntityId::new(8, 1).unwrap();

    assert_eq!(a.slot(), 7);
    assert_eq!(a.generation(), 1);
    assert_eq!(EntityId::from_u64(a.to_u64()), Ok(a));
    assert_eq!(EntityId::from_u64(b.to_u64()), Ok(b));
    assert_eq!(format!("{a}"), "Entity(7:1)");

    let mut btree = BTreeSet::new();
    btree.insert(c);
    btree.insert(b);
    btree.insert(a);
    let ordered: Vec<EntityId> = btree.into_iter().collect();
    assert_eq!(ordered, vec![a, b, c]);

    let mut hashed = HashSet::new();
    hashed.insert(a);
    hashed.insert(b);
    assert!(hashed.contains(&a));
    assert!(hashed.contains(&b));
    assert!(!hashed.contains(&c));

    assert_eq!(
        EntityId::from_u64(EntityId::INVALID_RAW),
        Err(EntityError::InvalidHandle)
    );
    assert_eq!(
        EntityId::from_u64(0x0000_0000_0000_002A),
        Err(EntityError::InvalidHandle)
    );
    assert_eq!(EntityId::new(0, 0), Err(EntityError::InvalidGeneration));
}

#[test]
fn allocator_lifo_reuse_and_aba_resistance() {
    let mut alloc = EntityAllocator::new(4).unwrap();
    assert_eq!(alloc.capacity(), 4);
    assert_eq!(alloc.len(), 0);
    assert!(alloc.is_empty());
    assert_eq!(alloc.retired_count(), 0);
    assert_eq!(alloc.available_count(), 4);

    let e0 = alloc.spawn().unwrap();
    let e1 = alloc.spawn().unwrap();
    let e2 = alloc.spawn().unwrap();
    assert_eq!(e0.slot(), 0);
    assert_eq!(e1.slot(), 1);
    assert_eq!(e2.slot(), 2);
    assert_eq!(e0.generation(), INITIAL_GENERATION);
    assert_eq!(alloc.len(), 3);

    // Deterministic LIFO reuse: despawning slot 1 makes it the next popped slot.
    alloc.despawn(e1).unwrap();
    assert!(!alloc.is_alive(e1));
    assert_eq!(alloc.resolve(e1), Err(EntityError::StaleHandle));

    let e1_reused = alloc.spawn().unwrap();
    assert_eq!(e1_reused.slot(), 1);
    assert_eq!(e1_reused.generation(), 2);
    assert!(alloc.is_alive(e1_reused));
    assert!(!alloc.is_alive(e1));

    // Repeated ABA stress on slot 1.
    let mut prior_handles = vec![e1, e1_reused];
    let mut current = e1_reused;
    for expected_gen in 3..=250_u32 {
        alloc.despawn(current).unwrap();
        current = alloc.spawn().unwrap();
        assert_eq!(current.slot(), 1);
        assert_eq!(current.generation(), expected_gen);
        for &old in &prior_handles {
            assert!(!alloc.is_alive(old));
            assert_eq!(alloc.resolve(old), Err(EntityError::StaleHandle));
        }
        prior_handles.push(current);
    }

    // Deterministic ascending slot iteration.
    let alive: Vec<EntityId> = alloc.iter_alive().collect();
    assert_eq!(alive, vec![e0, current, e2]);
}

#[test]
fn allocator_u32_max_generation_retires_permanently() {
    let mut alloc = EntityAllocator::new_with_initial_generation(2, u32::MAX - 1).unwrap();

    // First lifecycle at u32::MAX - 1.
    let s0_penultimate = alloc.spawn().unwrap();
    assert_eq!(s0_penultimate.slot(), 0);
    assert_eq!(s0_penultimate.generation(), u32::MAX - 1);
    alloc.despawn(s0_penultimate).unwrap();
    assert_eq!(alloc.generation_of(0), Ok(RETIRED_GENERATION));
    assert_eq!(alloc.is_retired(0), Ok(false));
    assert_eq!(alloc.retired_count(), 0);

    // Final lifecycle at u32::MAX; despawning saturates & retires slot 0 permanently.
    let s0_final = alloc.spawn().unwrap();
    assert_eq!(s0_final.slot(), 0);
    assert_eq!(s0_final.generation(), RETIRED_GENERATION);
    alloc.despawn(s0_final).unwrap();
    assert_eq!(alloc.generation_of(0), Ok(RETIRED_GENERATION));
    assert_eq!(alloc.is_retired(0), Ok(true));
    assert_eq!(alloc.retired_count(), 1);
    assert!(!alloc.is_alive(s0_penultimate));
    assert!(!alloc.is_alive(s0_final));

    // Slot 0 never re-enters free list; next spawn uses slot 1.
    let s1_penultimate = alloc.spawn().unwrap();
    assert_eq!(s1_penultimate.slot(), 1);
    alloc.despawn(s1_penultimate).unwrap();
    let s1_final = alloc.spawn().unwrap();
    assert_eq!(s1_final.slot(), 1);
    assert_eq!(s1_final.generation(), RETIRED_GENERATION);
    alloc.despawn(s1_final).unwrap();
    assert_eq!(alloc.retired_count(), 2);
    assert_eq!(alloc.available_count(), 0);

    // Exhausted allocator refuses further spawns without wrapping around.
    assert_eq!(alloc.spawn(), Err(EntityError::AllocatorFull));
}

#[test]
fn allocator_clear_reset_bumps_live_generations_and_retires_max() {
    let mut alloc = EntityAllocator::new(3).unwrap();
    let e0 = alloc.spawn().unwrap();
    let e1 = alloc.spawn().unwrap();
    alloc.despawn(e1).unwrap(); // slot 1 now at gen 2, dead

    // Slot 0 and slot 2? Let's spawn one more (LIFO pops slot 1 at gen 2).
    let e1_g2 = alloc.spawn().unwrap();
    assert_eq!(e1_g2.slot(), 1);
    assert_eq!(e1_g2.generation(), 2);

    alloc.clear_reset();
    assert_eq!(alloc.len(), 0);
    assert!(alloc.is_empty());
    assert!(!alloc.is_alive(e0));
    assert!(!alloc.is_alive(e1));
    assert!(!alloc.is_alive(e1_g2));
    assert_eq!(alloc.generation_of(0), Ok(2));
    assert_eq!(alloc.generation_of(1), Ok(3));
    assert_eq!(alloc.generation_of(2), Ok(1)); // untouched dead slot stays at 1

    // Spawns after clear_reset issue slots 0, 1, 2 deterministically with bumped gens.
    let post0 = alloc.spawn().unwrap();
    let post1 = alloc.spawn().unwrap();
    let post2 = alloc.spawn().unwrap();
    assert_eq!(post0, EntityId::new(0, 2).unwrap());
    assert_eq!(post1, EntityId::new(1, 3).unwrap());
    assert_eq!(post2, EntityId::new(2, 1).unwrap());

    // Live slot at u32::MAX retires during clear_reset.
    let mut max_alloc = EntityAllocator::new_with_initial_generation(2, u32::MAX).unwrap();
    let live_max = max_alloc.spawn().unwrap();
    max_alloc.clear_reset();
    assert!(!max_alloc.is_alive(live_max));
    assert_eq!(max_alloc.retired_count(), 1);
    assert_eq!(max_alloc.is_retired(0), Ok(true));
    assert_eq!(max_alloc.is_retired(1), Ok(false));
    let only_remaining = max_alloc.spawn().unwrap();
    assert_eq!(only_remaining.slot(), 1);
    assert_eq!(max_alloc.spawn(), Err(EntityError::AllocatorFull));
}

#[test]
fn sparse_set_swap_remove_and_stale_rejection() {
    let mut alloc = EntityAllocator::new(8).unwrap();
    let mut store = SparseSet::with_capacity(8).unwrap();
    assert!(store.is_empty());
    assert_eq!(store.capacity(), 8);

    let e0 = alloc.spawn().unwrap();
    let e1 = alloc.spawn().unwrap();
    let e2 = alloc.spawn().unwrap();

    assert_eq!(store.insert(e0, 100_u32), Ok(None));
    assert_eq!(store.insert(e1, 200_u32), Ok(None));
    assert_eq!(store.insert(e2, 300_u32), Ok(None));
    assert_eq!(store.insert(e1, 250_u32), Ok(Some(200)));
    assert_eq!(store.len(), 3);
    assert!(store.verify_invariants());

    if let Some(val) = store.get_mut(e1) {
        *val += 5;
    }
    assert_eq!(store.get(e1), Some(&255));

    // Swap-remove middle element (e0 at dense 0): moves e2 into dense 0.
    assert_eq!(store.remove(e0), Ok(100));
    assert_eq!(store.len(), 2);
    assert!(store.verify_invariants());
    assert_eq!(store.get(e0), None);
    assert_eq!(store.try_get(e0), Err(EntityError::StaleHandle));
    assert_eq!(store.get(e1), Some(&255));
    assert_eq!(store.get(e2), Some(&300));
    assert_eq!(store.as_slice(), &[(e2, 300), (e1, 255)]);

    // Despawn e1 and respawn at slot 1 (gen 2) without removing e1 from sparse set.
    alloc.despawn(e1).unwrap();
    let e1_new = alloc.spawn().unwrap();
    assert_eq!(e1_new.slot(), e1.slot());
    assert_eq!(e1_new.generation(), 2);

    // Stale handle e1 still cannot see/remove e1_new, and e1_new is absent until inserted.
    assert_eq!(store.get(e1_new), None);
    assert!(!store.contains(e1_new));
    assert_eq!(store.remove(e1_new), Err(EntityError::StaleHandle));

    // Inserting newer generation replaces orphaned slot cleanly; old handle is then rejected.
    assert_eq!(store.insert(e1_new, 999), Ok(None));
    assert_eq!(store.get(e1), None);
    assert_eq!(store.get(e1_new), Some(&999));
    assert_eq!(store.insert(e1, 111), Err(EntityError::StaleHandle));
    assert!(store.verify_invariants());

    // Prune stale cleans out any entities no longer alive in allocator.
    alloc.despawn(e2).unwrap();
    assert_eq!(store.prune_stale(&alloc), 1);
    assert_eq!(store.len(), 1);
    assert_eq!(store.as_slice(), &[(e1_new, 999)]);
    assert!(store.verify_invariants());

    store.clear();
    assert!(store.is_empty());
    assert!(store.verify_invariants());
}

#[test]
fn tick_scheduler_canonical_order_and_cadence() {
    let mut sched = TickScheduler::new();
    assert_eq!(sched.capacity(), MAX_SYSTEMS);
    assert!(sched.is_empty());

    // Register out of order across stages, negative/positive priorities, and tie-break IDs.
    sched.register_system(30, 2, 0, 1, 0).unwrap();
    sched.register_system(20, 1, 5, 2, 0).unwrap();
    sched.register_system(15, 1, -10, 1, 0).unwrap();
    sched.register_system(10, 1, -10, 1, 0).unwrap();
    sched.register_system(40, 0, 0, 3, 2).unwrap();

    let canonical_ids: Vec<u32> = sched.systems().iter().map(|s| s.system_id).collect();
    assert_eq!(canonical_ids, vec![40, 10, 15, 20, 30]);

    let mut buf = [0_u32; 8];
    // Tick 0: 10, 15, 20, 30 due; 40 has phase 2 so not due yet.
    let n0 = sched.plan_tick(0, &mut buf).unwrap();
    assert_eq!(&buf[..n0], &[10, 15, 20, 30]);

    // Tick 1: 10, 15, 30 due (20 has interval 2; 40 starts at phase 2).
    let n1 = sched.plan_tick(1, &mut buf).unwrap();
    assert_eq!(&buf[..n1], &[10, 15, 30]);

    // Tick 2: 40 (phase 2), 10, 15, 20 (even), 30 all due.
    let n2 = sched.plan_tick(2, &mut buf).unwrap();
    assert_eq!(&buf[..n2], &[40, 10, 15, 20, 30]);

    // Unregister and verify deterministic remaining schedule.
    let removed = sched.unregister(15).unwrap();
    assert_eq!(removed, SystemSpec::new(15, 1, -10, 1, 0).unwrap());
    let n2_after = sched.plan_tick(2, &mut buf).unwrap();
    assert_eq!(&buf[..n2_after], &[40, 10, 20, 30]);

    // u64::MAX tick cadence boundary (note: u64::MAX = u32::MAX * (2^32 + 1), so phase=0 is due).
    sched.clear();
    sched.register_system(77, 0, 0, 1, u32::MAX).unwrap();
    sched.register_system(88, 0, 1, u32::MAX, 0).unwrap();
    sched.register_system(99, 0, 2, u32::MAX, 1).unwrap();
    let n_max = sched.plan_tick(u64::MAX, &mut buf).unwrap();
    assert_eq!(&buf[..n_max], &[77, 88]);
}
