//! Hostile-input security proofs and 2,000-case seeded fuzz suite for `game-entity-handles`.
//!
//! Covers:
//! - `CWE-416`: stale, despawned, post-reset, retired, and forged handles across allocator & sparse set
//! - `CWE-190`: `u32::MAX` generation saturation/retirement (zero wrap-around) & `u64::MAX` tick arithmetic
//! - `CWE-400`: capacity > `MAX_ENTITIES` / `MAX_SYSTEMS`, `usize::MAX`, exhausted allocator, full scheduler
//! - `CWE-20` / `CWE-125`: generation-0 wire sentinels, OOB slots, zero-interval systems, duplicate IDs,
//!   undersized output buffers with atomic rollback, and atomic `SparseSet::insert_batch` rollback
//! - Seeded 2,000-case hostile fuzz campaign (`SplitMix64`) checking all structural invariants after every op.

#![forbid(unsafe_code)]

use game_entity_handles::{
    validate_system_due, EntityAllocator, EntityError, EntityId, SparseSet, SystemSpec,
    TickScheduler, MAX_ENTITIES, MAX_SYSTEMS, RETIRED_GENERATION,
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

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() >> 48) as u16
    }

    fn next_i16(&mut self) -> i16 {
        self.next_u16() as i16
    }
}

#[test]
fn cwe_400_capacity_and_resource_bounds_enforced() {
    assert_eq!(
        EntityAllocator::new(MAX_ENTITIES + 1),
        Err(EntityError::CapacityExceeded)
    );
    assert_eq!(
        EntityAllocator::new(usize::MAX),
        Err(EntityError::CapacityExceeded)
    );
    assert_eq!(
        SparseSet::<u64>::with_capacity(MAX_ENTITIES + 1).err(),
        Some(EntityError::CapacityExceeded)
    );
    assert_eq!(
        SparseSet::<u64>::with_capacity(usize::MAX).err(),
        Some(EntityError::CapacityExceeded)
    );
    assert_eq!(
        TickScheduler::with_capacity(MAX_SYSTEMS + 1),
        Err(EntityError::CapacityExceeded)
    );
    assert_eq!(
        TickScheduler::with_capacity(usize::MAX),
        Err(EntityError::CapacityExceeded)
    );

    let mut zero_alloc = EntityAllocator::new(0).unwrap();
    assert_eq!(zero_alloc.spawn(), Err(EntityError::AllocatorFull));

    let mut small_alloc = EntityAllocator::new(2).unwrap();
    let _ = small_alloc.spawn().unwrap();
    let _ = small_alloc.spawn().unwrap();
    assert_eq!(small_alloc.spawn(), Err(EntityError::AllocatorFull));

    let mut sched = TickScheduler::with_capacity(2).unwrap();
    sched.register_system(1, 0, 0, 1, 0).unwrap();
    sched.register_system(2, 0, 0, 1, 0).unwrap();
    let snap = sched.clone();
    assert_eq!(
        sched.register_system(3, 0, 0, 1, 0),
        Err(EntityError::CapacityExceeded)
    );
    assert_eq!(sched, snap);
}

#[test]
fn cwe_416_stale_forged_and_post_reset_handles_rejected() {
    let mut alloc = EntityAllocator::new(4).unwrap();
    let mut store = SparseSet::with_capacity(4).unwrap();

    let h1 = alloc.spawn().unwrap();
    store.insert_alive(&alloc, h1, 42_u32).unwrap();
    alloc.despawn(h1).unwrap();

    // Re-spawn at same slot -> gen 2; stale gen-1 handle must fail everywhere.
    let h2 = alloc.spawn().unwrap();
    assert_eq!(h1.slot(), h2.slot());
    assert_ne!(h1.generation(), h2.generation());
    assert!(!alloc.is_alive(h1));
    assert_eq!(alloc.resolve(h1), Err(EntityError::StaleHandle));
    assert_eq!(alloc.despawn(h1), Err(EntityError::StaleHandle));
    assert_eq!(
        store.insert_alive(&alloc, h1, 99),
        Err(EntityError::StaleHandle)
    );

    // Even before h2 inserts, h1 is still stored in sparse_set from before despawn;
    // once h2 inserts, h1 must be rejected on get, get_mut, remove, and insert!
    store.insert_alive(&alloc, h2, 77).unwrap();
    assert_eq!(store.get(h1), None);
    assert_eq!(store.get_mut(h1), None);
    assert_eq!(store.try_get(h1), Err(EntityError::StaleHandle));
    assert_eq!(store.remove(h1), Err(EntityError::StaleHandle));
    assert_eq!(store.insert(h1, 88), Err(EntityError::StaleHandle));
    assert_eq!(store.get(h2), Some(&77));

    // Forged handles with OOB slots or bad generations.
    let forged_oob = EntityId::from_u64((1_u64 << 32) | (u32::MAX as u64)).unwrap();
    assert!(!alloc.is_alive(forged_oob));
    assert_eq!(alloc.resolve(forged_oob), Err(EntityError::SlotOutOfBounds));
    assert_eq!(alloc.despawn(forged_oob), Err(EntityError::SlotOutOfBounds));
    assert_eq!(store.get(forged_oob), None);
    assert_eq!(store.try_get(forged_oob), Err(EntityError::SlotOutOfBounds));
    assert_eq!(
        store.insert(forged_oob, 1),
        Err(EntityError::SlotOutOfBounds)
    );
    assert_eq!(store.remove(forged_oob), Err(EntityError::SlotOutOfBounds));

    // Post-reset invalidation.
    alloc.clear_reset();
    assert!(!alloc.is_alive(h2));
    assert_eq!(alloc.resolve(h2), Err(EntityError::StaleHandle));
    assert_eq!(
        store.insert_alive(&alloc, h2, 123),
        Err(EntityError::StaleHandle)
    );
    assert_eq!(store.prune_stale(&alloc), 1);
    assert!(store.is_empty());
}

#[test]
fn cwe_190_generation_saturation_and_tick_overflow_immunity() {
    let mut alloc = EntityAllocator::new_with_initial_generation(1, RETIRED_GENERATION).unwrap();
    let max_handle = alloc.spawn().unwrap();
    assert_eq!(max_handle.generation(), RETIRED_GENERATION);
    alloc.despawn(max_handle).unwrap();
    assert_eq!(alloc.retired_count(), 1);
    assert_eq!(alloc.generation_of(0), Ok(RETIRED_GENERATION));
    assert_eq!(alloc.spawn(), Err(EntityError::AllocatorFull));
    assert!(!alloc.is_alive(max_handle));

    // Zero-generation wire handles must always be rejected.
    assert_eq!(EntityId::from_u64(0), Err(EntityError::InvalidHandle));
    assert_eq!(
        EntityId::from_u64(0x0000_0000_FFFF_FFFF),
        Err(EntityError::InvalidHandle)
    );
    assert_eq!(
        EntityAllocator::new_with_initial_generation(4, 0),
        Err(EntityError::InvalidGeneration)
    );

    // Tick u64::MAX overflow / division-by-zero checks.
    assert_eq!(
        validate_system_due(u64::MAX, 0, 0),
        Err(EntityError::InvalidInterval)
    );
    assert_eq!(validate_system_due(u64::MAX, 1, 0), Ok(true));
    assert_eq!(validate_system_due(u64::MAX, u32::MAX, u32::MAX), Ok(true));
    assert_eq!(validate_system_due(0, u32::MAX, u32::MAX), Ok(false));

    let mut sched = TickScheduler::new();
    sched.register_system(1, 0, 0, 1, 0).unwrap();
    sched.register_system(2, 0, 1, u32::MAX, u32::MAX).unwrap();
    let mut out = [0_u32; 2];
    let n = sched.plan_tick(u64::MAX, &mut out).unwrap();
    assert_eq!(n, 2);
    assert_eq!(out, [1, 2]);
}

#[test]
fn cwe_20_atomic_rollback_on_scheduler_and_sparse_set_batches() {
    let mut sched = TickScheduler::with_capacity(4).unwrap();
    assert_eq!(
        SystemSpec::new(1, 0, 0, 0, 0),
        Err(EntityError::InvalidInterval)
    );
    assert_eq!(
        sched.register_system(1, 0, 0, 0, 0),
        Err(EntityError::InvalidInterval)
    );
    assert!(sched.is_empty());

    sched.register_system(10, 0, 0, 1, 0).unwrap();
    sched.register_system(20, 0, 1, 1, 0).unwrap();
    sched.register_system(30, 1, 0, 1, 0).unwrap();
    let snap = sched.clone();
    assert_eq!(
        sched.register_system(20, 2, 0, 1, 0),
        Err(EntityError::DuplicateSystemId)
    );
    assert_eq!(sched, snap);

    // Undersized out_ids must fail atomically without overwriting sentinel bytes!
    let mut too_small = [0xDEAD_BEEF_u32; 2];
    assert_eq!(
        sched.plan_tick(1, &mut too_small),
        Err(EntityError::BufferTooSmall)
    );
    assert_eq!(too_small, [0xDEAD_BEEF_u32; 2]);

    // SparseSet::insert_batch atomic rollback on trailing OOB slot.
    let mut store = SparseSet::with_capacity(4).unwrap();
    let e0 = EntityId::new(0, 2).unwrap();
    let e1 = EntityId::new(1, 1).unwrap();
    store.insert(e0, 10_u32).unwrap();
    let store_snap = store.clone();

    let oob_batch = [(e0, 99), (e1, 50), (EntityId::new(4, 1).unwrap(), 1)];
    assert_eq!(
        store.insert_batch(&oob_batch),
        Err(EntityError::SlotOutOfBounds)
    );
    assert_eq!(store, store_snap);
    assert!(store.verify_invariants());

    // SparseSet::insert_batch atomic rollback on stale handle vs existing store.
    let stale_batch = [(e1, 50), (EntityId::new(0, 1).unwrap(), 123)];
    assert_eq!(
        store.insert_batch(&stale_batch),
        Err(EntityError::StaleHandle)
    );
    assert_eq!(store, store_snap);
    assert!(store.verify_invariants());

    // SparseSet::insert_batch atomic rollback on intra-batch conflicting generations (> 512 path too).
    let mut big_store = SparseSet::with_capacity(1024).unwrap();
    let mut big_batch = Vec::with_capacity(600);
    for slot in 0..599_u32 {
        big_batch.push((EntityId::new(slot, 1).unwrap(), slot));
    }
    big_batch.push((EntityId::new(42, 2).unwrap(), 999));
    assert_eq!(
        big_store.insert_batch(&big_batch),
        Err(EntityError::StaleHandle)
    );
    assert!(big_store.is_empty());
    assert!(big_store.verify_invariants());
}

#[test]
fn seeded_2000_case_hostile_fuzz_campaign() {
    let mut rng = SplitMix64(0x6B6F_6D61_6E64_0053);
    let cap = 32_usize;
    let mut alloc = EntityAllocator::new(cap).unwrap();
    let mut store = SparseSet::<u64>::with_capacity(cap).unwrap();
    let mut sched = TickScheduler::with_capacity(16).unwrap();
    let mut known_handles: Vec<EntityId> = Vec::new();
    let mut expected_alive: Vec<Option<EntityId>> = vec![None; cap];

    for step in 0..2_000_usize {
        match rng.next_u32() % 9 {
            0 | 1 => {
                // Spawn entity.
                let res = alloc.spawn();
                match res {
                    Ok(id) => {
                        let slot = id.slot() as usize;
                        assert!(slot < cap);
                        assert!(expected_alive[slot].is_none());
                        expected_alive[slot] = Some(id);
                        known_handles.push(id);
                        assert!(alloc.is_alive(id));
                    }
                    Err(EntityError::AllocatorFull) => {
                        assert_eq!(alloc.len() + alloc.retired_count(), cap);
                    }
                    Err(other) => panic!("unexpected spawn error at step {step}: {other}"),
                }
            }
            2 => {
                // Despawn known or forged handle.
                let target = if !known_handles.is_empty() && rng.next_u32().is_multiple_of(3) {
                    let idx = (rng.next_u32() as usize) % known_handles.len();
                    known_handles[idx]
                } else {
                    EntityId::from_u64(rng.next_u64() | (1_u64 << 32)).unwrap()
                };
                let slot = target.slot() as usize;
                let was_expected = slot < cap && expected_alive[slot] == Some(target);
                let res = alloc.despawn(target);
                if slot >= cap {
                    assert_eq!(res, Err(EntityError::SlotOutOfBounds));
                } else if was_expected {
                    assert_eq!(res, Ok(()));
                    expected_alive[slot] = None;
                    assert!(!alloc.is_alive(target));
                } else {
                    assert_eq!(res, Err(EntityError::StaleHandle));
                }
            }
            3 => {
                // SparseSet insert (live or hostile/forged).
                let target = if !known_handles.is_empty() && !rng.next_u32().is_multiple_of(4) {
                    let idx = (rng.next_u32() as usize) % known_handles.len();
                    known_handles[idx]
                } else {
                    EntityId::from_u64(rng.next_u64() | (1_u64 << 32)).unwrap()
                };
                let val = rng.next_u64();
                let res = store.insert_alive(&alloc, target, val);
                if (target.slot() as usize) >= cap {
                    assert_eq!(res, Err(EntityError::SlotOutOfBounds));
                } else if alloc.is_alive(target) {
                    assert!(res.is_ok());
                    assert_eq!(store.get(target), Some(&val));
                } else {
                    assert_eq!(res, Err(EntityError::StaleHandle));
                }
            }
            4 => {
                // SparseSet remove (live or hostile).
                let target = if !known_handles.is_empty() && !rng.next_u32().is_multiple_of(3) {
                    let idx = (rng.next_u32() as usize) % known_handles.len();
                    known_handles[idx]
                } else {
                    EntityId::from_u64(rng.next_u64() | (1_u64 << 32)).unwrap()
                };
                let res = store.remove(target);
                if (target.slot() as usize) >= cap {
                    assert_eq!(res, Err(EntityError::SlotOutOfBounds));
                } else if res.is_ok() {
                    assert_eq!(store.get(target), None);
                }
            }
            5 => {
                // Prune stale components.
                let pruned = store.prune_stale(&alloc);
                assert!(pruned <= cap);
                for (id, _) in store.iter() {
                    assert!(alloc.is_alive(*id));
                }
            }
            6 => {
                // Periodic clear_reset (every ~128 steps on average).
                if rng.next_u32().is_multiple_of(16) {
                    alloc.clear_reset();
                    expected_alive.fill(None);
                    assert_eq!(alloc.len(), 0);
                    for &old in &known_handles {
                        assert!(!alloc.is_alive(old));
                    }
                    if known_handles.len() > 256 {
                        known_handles.drain(..128);
                    }
                }
            }
            7 => {
                // Scheduler adversarial register/unregister.
                let sys_id = rng.next_u32() % 24;
                let stage = rng.next_u16() % 4;
                let prio = rng.next_i16();
                let interval = if rng.next_u32().is_multiple_of(5) {
                    0
                } else {
                    (rng.next_u32() % 8) + 1
                };
                let phase = rng.next_u32() % 8;
                let snap = sched.clone();
                let res = sched.register_system(sys_id, stage, prio, interval, phase);
                if interval == 0 {
                    assert_eq!(res, Err(EntityError::InvalidInterval));
                    assert_eq!(sched, snap);
                } else if res.is_err() {
                    assert_eq!(sched, snap);
                }
                if rng.next_u32().is_multiple_of(3) {
                    let _ = sched.unregister(rng.next_u32() % 24);
                }
            }
            _ => {
                // Scheduler plan_tick with normal or undersized buffer.
                let tick = rng.next_u64();
                let mut full_buf = [0_u32; 16];
                let count = sched.plan_tick(tick, &mut full_buf).unwrap();
                assert!(count <= sched.len());

                // Verify strict canonical order on registered systems.
                for pair in sched.systems().windows(2) {
                    let k0 = (pair[0].stage, pair[0].priority, pair[0].system_id);
                    let k1 = (pair[1].stage, pair[1].priority, pair[1].system_id);
                    assert!(k0 < k1);
                }

                if count > 0 {
                    let mut short = vec![0xCAFE_BABE_u32; count - 1];
                    assert_eq!(
                        sched.plan_tick(tick, &mut short),
                        Err(EntityError::BufferTooSmall)
                    );
                    assert!(short.iter().all(|&x| x == 0xCAFE_BABE));
                }
            }
        }

        // Check global allocator + sparse-set invariants after EVERY step.
        assert_eq!(
            alloc.len() + alloc.retired_count() + alloc.available_count(),
            alloc.capacity()
        );
        assert!(store.verify_invariants());
        let alive_slots: Vec<u32> = alloc.iter_alive().map(EntityId::slot).collect();
        assert!(alive_slots.windows(2).all(|w| w[0] < w[1]));
    }
}
