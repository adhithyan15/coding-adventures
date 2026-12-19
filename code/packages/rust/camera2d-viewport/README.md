# camera2d-viewport

Pure, zero-ambient-authority (`"capabilities": []`), `#![forbid(unsafe_code)]`, 100% pure integer `Q24.8` fixed-point (`SUBPX_PER_PX = 256`, zero `f32`/`f64`/`libm`) deterministic 2D camera, viewport culling, screen shake, and multi-layer parallax scrolling crate (`ITEM-29a`, Phase 3 Brick 4).

---

## Overview

1. **Viewport & World Bounds (`ViewportRect`, `WorldBounds`, `CameraConfig`):**
   - Bounded viewport pixel dimensions (`1..=MAX_VIEWPORT_DIM = 4096`).
   - Strictly ordered `Q24.8` subpixel world bounds (`min_x < max_x`, `min_y < max_y`) with widening `i64` span math (`CWE-190`).
   - Configurable deadzone (`deadzone_w_subpx`, `deadzone_h_subpx`), directional lookahead (`lookahead_x_subpx`, `lookahead_y_subpx`), rational integer smoothing (`1 <= smooth_num <= smooth_den`, `0 < smooth_den <= 1024`), and trauma screen-shake parameters (`shake_max_px`, `trauma_decay_per_tick`).
2. **Deterministic 2D Camera (`Camera2D`):**
   - Compact `Copy` struct (`size_of::<Camera2D>() <= 256` bytes) with zero heap allocations across every operation (`new`, `snap_to_target`, `step`, `add_trauma`, `pixel_origin`, `world_to_screen_px`, `screen_to_world_subpx`, `visible_tile_range`, `parallax_scroll_px`, `is_aabb_visible`).
   - Centers cleanly when a world axis is smaller than the viewport without overflow or oscillation.
   - Snaps viewport origin and world coordinates via Euclidean division (`div_euclid(SUBPX_PER_PX)`) so `tilemap2d` and `sprite-oam` never suffer relative subpixel shimmer.
3. **Deterministic Screen Shake:**
   - Quadratic trauma intensity curve (`trauma^2` in `u64` scaled to `shake_max_px * 256`) driven by an internal pure integer `SplitMix64` PRNG seeded at camera construction — bit-exact across platforms with zero `std::time` or OS entropy.
4. **Tile Frustum Culling & Multi-Layer Parallax (`TileRange`, `ParallaxLayer`):**
   - `visible_tile_range` computes `[min_tx..max_tx, min_ty..max_ty]` clamped to `[0..grid_w, 0..grid_h]` with optional `pad_tiles` padding for `tilemap2d` / `paint-batch-tiles`.
   - `is_aabb_visible` performs half-open `Q24.8` frustum culling aligned with `visible_tile_range`.
   - `ParallaxLayer` computes rational `(scroll_num / scroll_den)` offsets with optional Euclidean tile-wrap modulo (`wrap_w_px`, `wrap_h_px`) in `i64` intermediate math, safe across `i32::MIN..=i32::MAX`.

---

## Architectural Guarantees

- **`CAP001` (Zero Ambient Authority):** `"capabilities": []` in `required_capabilities.json`; no filesystem, network, clock, process, environment, or thread access.
- **`CAP002` (Zero Unsafe):** `#![forbid(unsafe_code)]` and `#![deny(missing_docs)]`.
- **Zero-Allocation Hot Path (`VER07`):** Verified with `CountingAllocator` (`max_alloc_bytes: Some(0)`) in `tests/microbenchmarks.rs`.
- **Atomic Rollback on `Err`:** `Camera2D::set_config` validates and computes clamped coordinates before mutating state.
- **26-CWE Weakness Closure (`VER15`):** `assurance-profile.json` and `assurance_report.json` record the full 26-CWE closure/exclusion matrix.

---

## Usage

```rust
use camera2d_viewport::{
    px_to_subpx, Camera2D, CameraConfig, ParallaxLayer, ViewportRect, WorldBounds, MAX_TRAUMA,
};

let vp = ViewportRect::new(320, 240)?;
let bounds = WorldBounds::from_pixels(0, 0, 2048, 1024)?;
let cfg = CameraConfig::new(
    vp,
    bounds,
    px_to_subpx(32)?,
    px_to_subpx(24)?,
    px_to_subpx(48)?,
    0,
    1,
    4,
    12,
    4096,
)?;

let mut cam = Camera2D::new(cfg, 0x5EED_CAFE)?;
cam.snap_to_target(px_to_subpx(500)?, px_to_subpx(350)?);
cam.add_trauma(MAX_TRAUMA / 2);
cam.step(px_to_subpx(560)?, px_to_subpx(350)?, 1, 0);

let origin_px = cam.pixel_origin();
let tiles = cam.visible_tile_range(16, 16, 128, 64, 1)?;
let bg_layer = ParallaxLayer::new(1, 2, 1, 4, 256, 128)?;
let bg_scroll = cam.parallax_scroll_px(&bg_layer)?;
let screen_pt = cam.world_to_screen_px(px_to_subpx(560)?, px_to_subpx(350)?);
assert!(origin_px.0 >= 0 && !tiles.is_empty());
assert!(bg_scroll.0 >= 0 && screen_pt.0 >= 0);
# Ok::<(), camera2d_viewport::CameraError>(())
```

---

## Testing

```text
cargo fmt -p camera2d-viewport -- --check
cargo clippy --locked -p camera2d-viewport --all-targets -- -D warnings
cargo test --locked -p camera2d-viewport -- --nocapture
cargo test --locked -p camera2d-viewport --release -- --nocapture
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
cargo run --locked --manifest-path ca-capability-analyzer/Cargo.toml -- --dir camera2d-viewport --check-module
cargo run --locked --manifest-path ca-capability-analyzer/Cargo.toml -- --dir camera2d-viewport --verify-cert camera2d-viewport/effect_certificate.json
```
