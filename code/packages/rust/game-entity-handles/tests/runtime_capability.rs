//! Runtime capability conformance gate (`VER08b`) for `game-entity-handles`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Pre-allocates compact entity, sparse-set, and scheduler buffers (`<< 1 MiB`)
//! during Phase A setup prior to arming `Rings::ALL` seccomp + Landlock sandboxing
//! so glibc never issues dynamic allocations during the sandboxed Phase B exercise.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use game_entity_handles::{
    validate_entity_capacity, validate_entity_generation, validate_entity_slot,
    validate_system_capacity, validate_system_due, validate_system_interval, EntityAllocator,
    EntityError, EntityId, SparseSet, TickScheduler, MAX_ENTITIES, MAX_SYSTEMS,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    // Pre-allocate compact buffers (< 1 MiB) during Phase A before sandboxing.
    let mut alloc = EntityAllocator::new(64).expect("allocator");
    let mut store = SparseSet::<u64>::with_capacity(64).expect("sparse_set");
    let mut sched = TickScheduler::with_capacity(16).expect("scheduler");
    let _ = sched.register_system(10, 0, 0, 1, 0);
    let _ = sched.register_system(20, 1, -5, 2, 0);
    let mut plan_buf = [0_u32; 16];

    Box::new(move || {
        let mut checks = Vec::with_capacity(5);

        let validators_ok = validate_entity_capacity(MAX_ENTITIES).is_ok()
            && validate_entity_capacity(MAX_ENTITIES + 1) == Err(EntityError::CapacityExceeded)
            && validate_system_capacity(MAX_SYSTEMS).is_ok()
            && validate_system_capacity(MAX_SYSTEMS + 1) == Err(EntityError::CapacityExceeded)
            && validate_entity_generation(1).is_ok()
            && validate_entity_generation(0) == Err(EntityError::InvalidGeneration)
            && validate_entity_slot(63, 64).is_ok()
            && validate_entity_slot(64, 64) == Err(EntityError::SlotOutOfBounds)
            && validate_system_interval(1).is_ok()
            && validate_system_interval(0) == Err(EntityError::InvalidInterval)
            && validate_system_due(5, 4, 5) == Ok(true);
        checks.push(check("warrant contract validators", validators_ok));

        let mut lifecycle_ok = false;
        if let (Ok(e0), Ok(e1)) = (alloc.spawn(), alloc.spawn()) {
            if store.insert_alive(&alloc, e0, 111).is_ok()
                && store.insert_alive(&alloc, e1, 222).is_ok()
                && alloc.despawn(e0).is_ok()
            {
                if let Ok(e0_next) = alloc.spawn() {
                    lifecycle_ok = !alloc.is_alive(e0)
                        && alloc.is_alive(e0_next)
                        && store.insert_alive(&alloc, e0, 999) == Err(EntityError::StaleHandle)
                        && store.remove(e1) == Ok(222)
                        && store.verify_invariants();
                }
            }
        }
        checks.push(check("allocator and sparse-set lifecycle", lifecycle_ok));

        let plan_ok = match sched.plan_tick(2, &mut plan_buf) {
            Ok(2) => plan_buf[0] == 10 && plan_buf[1] == 20,
            _ => false,
        };
        checks.push(check("deterministic tick planning", plan_ok));

        let hostile_ok = EntityId::from_u64(0) == Err(EntityError::InvalidHandle)
            && sched.plan_tick(2, &mut plan_buf[..1]) == Err(EntityError::BufferTooSmall);
        checks.push(check("hostile wire handle and buffer check", hostile_ok));

        alloc.clear_reset();
        store.clear();
        checks.push(check(
            "zero-alloc clear_reset and store clear",
            alloc.is_empty() && store.is_empty(),
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/game-entity-handles",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
