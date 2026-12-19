# physics2d-kinematic

Pure integer fixed-point, deterministic 2D tilemap swept-AABB kinematic character controller for Rust (`ITEM-28`).

---

## Overview

1. **Bounded Tile Solidity Map (`TileColliderGrid`):**
   - Dimensions `width: u16`, `height: u16` (`1..=MAX_GRID_DIM = 256`, `width * height <= 65_536`).
   - Configurable subpixel tile scale `tile_size_subpx: i32` (`1..=MAX_TILE_SUBPX = 65_536`, default `16 * 256 = 4096` with `SUBPX_PER_PX = 256` = `Q24.8` fixed-point).
   - Solidity variants `TileSolidity::{Empty, Solid, OneWayPlatform, Hazard}` backed by a pre-allocated `Vec<TileSolidity>` with zero-allocation `set_tile`, `get_tile`, `fill`, and `fill_rect`.
2. **2D Platformer Kinematic Step (`step_body` / `TileColliderGrid::step_body`):**
   - Axis-separated (`X` then `Y`) swept-AABB resolution split across bounded substeps (`1..=max_substeps <= 16`, `CWE-835`) so high-velocity bodies never tunnel through 1-tile walls or floors.
   - Supports ground/air acceleration, ground friction, coyote time (`coyote_window_ticks`), jump buffering (`jump_buffer_window_ticks`), rational variable jump cut (`jump_cut_num / jump_cut_den`), one-way platform pass-up/land/drop-through, wall-slide fall clamping (`wall_slide_max_fall_subpx`), hazard overlap detection, and optional world-boundary clamping.
3. **2D Top-Down Kinematic Mode (`step_topdown_body` / `TileColliderGrid::step_topdown_body`):**
   - 8-way acceleration and friction with zero gravity and swept-AABB wall sliding against `Solid` tiles (`OneWayPlatform` tiles remain passable).

---

## Architectural Guarantees

- **`CAP001` (Zero Ambient Authority):** `"capabilities": []` in `required_capabilities.json`; zero filesystem, network, clock, process, randomness, environment, or thread access.
- **`CAP002` (Zero Unsafe & Zero Floats):** `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, zero third-party dependencies, and 100% pure integer `i32`/`i64` arithmetic (zero `f32`/`f64`/`libm`).
- **`CWE-190` Checked/Widening Math & Atomic Rollback:** All intermediate geometry and velocity computations widen to `i64` and check `i32::try_from` before committing; any `Err` leaves `KinematicBody2D` byte-for-byte unchanged.
- **Zero-Allocation Hot Path (`VER07`):** Verified with `CountingAllocator` (`max_alloc_bytes: Some(0)`) in `tests/microbenchmarks.rs`.
- **26-CWE Weakness Closure (`VER15`):** `assurance-profile.json` and `assurance_report.json` record the full closure/exclusion matrix.

---

## Usage

```rust
use physics2d_kinematic::{
    step_body, KinematicBody2D, KinematicConfig, KinematicInput, TileColliderGrid,
    TileSolidity, DEFAULT_TILE_SUBPX,
};

let mut grid = TileColliderGrid::new(16, 12, DEFAULT_TILE_SUBPX)?;
grid.fill_rect(0, 10, 16, 2, TileSolidity::Solid)?;

let cfg = KinematicConfig::default();
let mut body = KinematicBody2D::new(2 * DEFAULT_TILE_SUBPX, 8 * DEFAULT_TILE_SUBPX, 2048, 3072)?;

let contacts = step_body(
    &grid,
    &mut body,
    &cfg,
    KinematicInput {
        move_x: 1,
        jump_pressed: true,
        jump_held: true,
        ..KinematicInput::default()
    },
)?;
assert!(!grid.body_overlaps_solid(&body)?);
assert!(contacts.substeps_used >= 1);
# Ok::<(), physics2d_kinematic::PhysicsError>(())
```

---

## Testing

```text
cargo test --locked -p physics2d-kinematic -- --nocapture
cargo test --locked -p physics2d-kinematic --release -- --nocapture
cargo clippy --locked -p physics2d-kinematic --all-targets -- -D warnings
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
```
