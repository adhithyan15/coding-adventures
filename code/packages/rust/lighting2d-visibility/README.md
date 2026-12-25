# lighting2d-visibility

Pure, deterministic, 100% integer (zero `f32`/`f64`/`libm`), zero-heap-allocation-hot-loop 2D field-of-view (symmetric shadowcasting), fog-of-war, and multi-source tile lighting crate (`ITEM-36`).

---

## Overview

1. **Bounded Grid & Fog-of-War (`VisibilityGrid`):**
   - Dimensions `width`, `height` in `1..=MAX_WIDTH` / `1..=MAX_HEIGHT` (`256`), with total cells `<= MAX_CELLS` (`65_536`, `CWE-400`).
   - Per-cell opacity (`CellOpacity::{Transparent, Opaque}`), fog-of-war state (`VisibilityState::{Unexplored = 0, Explored = 1, Visible = 2}`), and integer light level (`u8`, `0..=255`).
   - Pre-allocates all scratch buffers (`fov_stack`, `bfs_queue`, `visited_gen`) at construction so `compute_fov`, `compute_lighting`, `clear_visibility`, `reset_fog`, `clear_lighting`, and `state_digest` perform **0 B** of heap allocation on the hot path.
2. **Pure-Integer Symmetric Shadowcasting FOV (`compute_fov`):**
   - Iterative 8-octant symmetric shadowcasting with exact rational slopes (`Slope { num: i64, den: i64 }`, widened to `i128` for overflow-proof cross-multiplication and rounding) and an explicit bounded stack (`CWE-674` safe).
   - Radius bounded to `0..=MAX_FOV_RADIUS` (`64`).
   - Guarantees **symmetry** (`A` sees `B` iff `B` sees `A` for transparent tiles within radius), **origin always visible**, and **no light/sight leaking diagonally through 2-wall corners**.
   - Automatically demotes previously `Visible` tiles to `Explored` and promotes newly visible tiles to `Visible`.
3. **Bounded Multi-Source Integer Tile Lighting (`compute_lighting`):**
   - Accepts up to `MAX_LIGHT_SOURCES` (`128`) point lights (`LightSource { x, y, radius, intensity, falloff }`, `radius <= MAX_LIGHT_RADIUS = 32`).
   - Deterministic 4-cardinal BFS propagation with linear integer attenuation (`intensity.saturating_sub(dist * falloff)`) and associative/commutative `LightCombineMode::{Max, SaturatingAdd}` — 100% independent of light source slice order.
   - Deterministic SHA-256 `state_digest()` over dimensions, opacity, visibility, and lighting buffers via `coding_adventures_sha256`.

---

## Architectural Guarantees

- **`CAP001` (Zero Ambient Authority):** `"capabilities": []` in `required_capabilities.json`; no filesystem, network, clock, process, environment, or threading access.
- **`CAP002` (Zero Unsafe & Zero Floats):** `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, and 100% pure integer arithmetic.
- **Zero-Allocation Hot Path (`VER07`):** Verified with `CountingAllocator` (`max_alloc_bytes: Some(0)`) in `tests/microbenchmarks.rs`.
- **26-CWE Weakness Closure (`VER15`):** `assurance-profile.json` and `assurance_report.json` record the full closure/exclusion matrix.

---

## Usage

```rust
use lighting2d_visibility::{
    CellOpacity, LightCombineMode, LightSource, VisibilityGrid, VisibilityState,
};

let mut grid = VisibilityGrid::new(16, 16)?;
grid.set_opacity(5, 4, CellOpacity::Opaque)?;
grid.set_opacity(4, 5, CellOpacity::Opaque)?;

grid.compute_fov(4, 4, 8)?;
assert_eq!(grid.visibility(4, 4)?, VisibilityState::Visible);
assert_eq!(grid.visibility(5, 5)?, VisibilityState::Unexplored);

let lights = [
    LightSource::new(4, 4, 6, 200, 25),
    LightSource::new(10, 10, 5, 160, 20),
];
grid.compute_lighting(&lights, LightCombineMode::SaturatingAdd)?;
assert_eq!(grid.light_level(4, 4)?, 200);

let digest = grid.state_digest();
assert_ne!(digest, [0_u8; 32]);
# Ok::<(), lighting2d_visibility::VisibilityError>(())
```

---

## Testing

```text
cargo fmt -p lighting2d-visibility -- --check
cargo clippy --locked -p lighting2d-visibility --all-targets -- -D warnings
cargo test --locked -p lighting2d-visibility --release
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
```
