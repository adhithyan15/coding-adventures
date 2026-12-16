# game-entity-handles

Pure Tier 0 (`"capabilities": []`), zero-hot-loop-allocation, ABA-safe generational entity handle allocator, dense sparse-set component store, and deterministic tick-order scheduler for Rust (`GBL-053`).

---

## Overview

1. **Generational Handles (`EntityId`):**
   - Compact 8-byte `Copy`, `Eq`, `Ord`, `Hash` handle pairing `slot: u32` (`0..capacity`) with `generation: u32` (`1..=u32::MAX`).
   - Stable `to_u64()` / `from_u64()` wire encoding rejecting generation `0` sentinels (`EntityError::InvalidHandle`).
2. **Bounded Entity Allocator (`EntityAllocator`):**
   - Pre-allocated fixed capacity capped at `MAX_ENTITIES = 65_536` (`CWE-400`).
   - Deterministic LIFO free-list reuse policy: initial and post-reset spawns yield `0, 1, 2, ...`, and despawned slots are reused LIFO with incremented generation.
   - Slots reaching `u32::MAX` saturate and permanently retire (`retired_count()`) rather than wrapping around, making ABA handle aliasing mathematically impossible (`CWE-190` / `CWE-416`).
   - Zero heap allocations during `spawn`, `despawn`, `resolve`, `is_alive`, `clear_reset`, and `iter_alive` (deterministic ascending slot order).
3. **Dense Sparse-Set Component Store (`SparseSet<T>`):**
   - Fixed-capacity pre-allocated sparse/dense arrays (`<= MAX_ENTITIES`) storing `(EntityId, T)` densely so stale or mismatched-generation handles are always rejected (`None` / `Err(EntityError::StaleHandle)`).
   - O(1) `insert`, `get`, `get_mut`, `try_get`, `try_get_mut`, `remove` (swap-remove keeping dense array contiguous), `contains`, `clear`, `prune_stale`, and deterministic dense slice iteration with zero heap allocations after `with_capacity`.
   - Atomic `insert_batch` validation prevents partial corruption on out-of-bounds or stale inputs.
4. **Deterministic Tick Scheduler (`TickScheduler`):**
   - Fixed-capacity (`<= MAX_SYSTEMS = 256`) canonical stage-ordered scheduler executing systems in strict `(stage, priority, system_id)` order with zero hash-map nondeterminism.
   - `plan_tick(tick, out_ids)` is pure and zero-alloc, rejecting `interval_ticks == 0`, duplicate `system_id`, capacity overflow, or undersized `out_ids` atomically.

---

## Architectural Guarantees

- **`CAP001` (Zero Ambient Authority):** `"capabilities": []` in `required_capabilities.json`; no filesystem, network, clock, process, environment, or thread access.
- **`CAP002` (Zero Unsafe):** `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]`.
- **100% Pure Integer:** Zero floating-point arithmetic or `libm` calls.
- **Zero-Allocation Hot Path (`VER07`):** Verified with `CountingAllocator` (`max_alloc_bytes: Some(0)`) in `tests/microbenchmarks.rs`.
- **26-CWE Weakness Closure (`VER15`):** `assurance-profile.json` and `assurance_report.json` record the full closure/exclusion matrix.

---

## Usage

```rust
use game_entity_handles::{EntityAllocator, SparseSet, TickScheduler};

let mut alloc = EntityAllocator::new(64)?;
let mut positions = SparseSet::<(i32, i32)>::with_capacity(64)?;
let mut sched = TickScheduler::with_capacity(16)?;

let hero = alloc.spawn()?;
positions.insert_alive(&alloc, hero, (10, 20))?;

sched.register_system(1, 0, 0, 1, 0)?;
sched.register_system(2, 1, -5, 2, 0)?;

let mut due = [0_u32; 16];
let n = sched.plan_tick(2, &mut due)?;
assert_eq!(&due[..n], &[1, 2]);

alloc.despawn(hero)?;
assert!(!alloc.is_alive(hero));
assert_eq!(positions.prune_stale(&alloc), 1);
# Ok::<(), game_entity_handles::EntityError>(())
```

---

## Testing

```text
cargo test --locked -p game-entity-handles -- --nocapture
cargo test --locked -p game-entity-handles --release -- --nocapture
cargo clippy --locked -p game-entity-handles --all-targets -- -D warnings
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
```
