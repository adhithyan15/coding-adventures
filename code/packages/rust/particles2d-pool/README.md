# particles2d-pool

Pure, deterministic, 100% integer / `Q24.8` fixed-point (zero `f32`/`f64`/`libm`), zero-heap-allocation-hot-loop 2D particle emitter and pre-allocated pool crate (`ITEM-38`).

---

## Overview

1. **Bounded Pre-Allocated `ParticlePool`:**
   - Caller-configured capacity bounded by `1..=MAX_PARTICLES` (`4_096`, `CWE-400`).
   - Pre-allocated fixed-slot array (`Vec<PoolSlot>`) paired with an explicit `free_stack` and an intrusive doubly-linked birth-order list (`head` = oldest, `tail` = newest).
   - `emit_burst`, `step`, `clear`, `snapshot_particles`, and `state_digest` perform **0 B** of heap allocation after `ParticlePool::new`.
2. **Deterministic `EmitterSpec` & Local `SplitMix64` PRNG:**
   - `emit_burst(spec, seed: u64)` seeds a local `SplitMix64` PRNG with zero global state.
   - Samples burst speed in `[speed_min_q8, speed_max_q8]`, direction from a 256-entry `Q14` integer unit-circle table masked by `spread_mask`, and lifetime in `[ttl_min, ttl_max]` (up to `MAX_BURST = 256`).
   - Supports `OverflowPolicy::DropNew` and `OverflowPolicy::OverwriteOldest` (O(1) eviction of the oldest live particle).
3. **`Q24.8` Kinematics & Pure-Integer RGBA32 Interpolation:**
   - `step(gravity_y_q8, drag_shift)` applies `saturating_add` gravity, symmetric integer velocity damping (`v - v / (1 << drag_shift)` for `drag_shift in 1..=8`, `0` = no drag), saturating `Q24.8` Euler position integration, TTL decrement & recycling, and exact per-channel integer RGBA32 lerp `(t * end + (max - t) * start) / max`.
   - `state_digest() -> [u8; 32]` hashes pool configuration and canonical live particles via `coding_adventures_sha256` for bit-exact headless parity.

---

## Architectural Guarantees

- **`CAP001` (Zero Ambient Authority):** `"capabilities": []` in `required_capabilities.json`; no filesystem, network, clock, process, environment, or threading access.
- **`CAP002` (Zero Unsafe & Zero Floats):** `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, and 100% pure integer arithmetic.
- **Zero-Allocation Hot Path (`VER07`):** Verified with `CountingAllocator` (`max_alloc_bytes: Some(0)`) in `tests/microbenchmarks.rs`.
- **26-CWE Weakness Closure (`VER15`):** `assurance-profile.json` and `assurance_report.json` record the full closure/exclusion matrix.

---

## Usage

```rust
use particles2d_pool::{
    EmitterSpec, OverflowPolicy, ParticlePool, ParticleSnapshot, Q8_ONE,
};

let mut pool = ParticlePool::new(128, OverflowPolicy::OverwriteOldest)?;
let spec = EmitterSpec {
    origin_x_q8: 10 * Q8_ONE,
    origin_y_q8: 20 * Q8_ONE,
    count: 16,
    speed_min_q8: Q8_ONE,
    speed_max_q8: 3 * Q8_ONE,
    gravity_y_q8: Q8_ONE / 4,
    drag_shift: 2,
    ttl_min: 4,
    ttl_max: 8,
    size_px: 2,
    color_start_rgba: 0xFF80_00FF,
    color_end_rgba: 0x0000_0000,
    kind: 1,
    spread_mask: 0xFF,
};

pool.emit_burst(&spec, 0xCAFE_BABE)?;
pool.step_with_spec(&spec)?;

let mut out = [ParticleSnapshot::default(); 16];
let n = pool.snapshot_particles(&mut out);
assert_eq!(n, 16);

let digest = pool.state_digest();
assert_ne!(digest, [0_u8; 32]);
# Ok::<(), particles2d_pool::ParticleError>(())
```

---

## Testing

```text
cargo fmt -p particles2d-pool -- --check
cargo clippy --locked -p particles2d-pool --all-targets -- -D warnings
cargo test --locked -p particles2d-pool --release
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
```
