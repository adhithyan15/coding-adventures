# game-grid-nav

Pure, deterministic, 100% integer, zero-heap-allocation hot-path 2D grid navigation and pathfinding crate (`GBL-054`).

---

## Overview

1. **Bounded 2D Cost Grid (`NavGrid`):**
   - Dimensions `width`, `height` in `1..=MAX_GRID_DIM` (`256`), with total cells `<= MAX_GRID_CELLS` (`65_536`, `CWE-400`).
   - Per-cell traversal cost `u16`: `0` = impassable wall, `1..=MAX_CELL_COST` (`10_000`) = passable entry weight (`CWE-190`).
   - Bounds-checked `get_cost`, `is_passable`, `set_cost`, and in-place zero-alloc `fill_cost`.
2. **Pre-Allocated Zero-Alloc Search Workspace (`NavScratch`):**
   - Allocated once via `NavScratch::for_grid(width, height)` or `NavScratch::new(max_cells)`.
   - Uses generation-stamped `seen_gen` / `closed_gen` arrays and an indexed binary min-heap so `find_path_into` and `compute_distance_field_into` perform **0 bytes** of heap allocation across repeated queries.
   - Wraps `u32::MAX` generation stamps cleanly in-place with zero allocations so stale visits never alias (`CWE-190`).
3. **Deterministic Algorithms & Canonical Tie-Breaking:**
   - `NavAlgorithm::{Bfs, Dijkstra, AStar}` over `Topology::{Cardinal4, Octile8NoCornerCut, Octile8AllowCornerCut}`.
   - Fixed-point integer step costs: cardinal = `cell_cost * 10`, diagonal = `cell_cost * 14`.
   - Exact admissible and consistent integer heuristics (`Manhattan * 10 * min_cost` for `Cardinal4`, `(14 * min(dx, dy) + 10 * |dx - dy|) * min_cost` for `Octile8*`), ensuring `AStar` always matches `Dijkstra`'s optimal cost.
   - Strict heap order `(f_score, h_score, g_score, y, x)` and fixed neighbor order (`N, E, S, W`, then `NE, SE, SW, NW`).
   - Explicit `max_expansions` (`1..=MAX_EXPANSIONS`, `CWE-835`) and atomic `out_path` / `out_distances` validation (`CWE-20`).
4. **Multi-Goal Distance / Flow Fields (`compute_distance_field_into`):**
   - Zero-alloc reverse-edge multi-goal Dijkstra distance field + `next_step_from_distance_field` helper for tactics, tower defense, and roguelike AI.

---

## Architectural Guarantees

- **`CAP001` (Zero Ambient Authority):** `"capabilities": []` in `required_capabilities.json`; no filesystem, network, clock, process, environment, or thread access.
- **`CAP002` (Zero Unsafe & Zero Floats):** `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, and 100% integer arithmetic.
- **Zero-Allocation Hot Path (`VER07`):** Verified with `CountingAllocator` (`max_alloc_bytes: Some(0)`) in `tests/microbenchmarks.rs`.
- **26-CWE Weakness Closure (`VER15`):** `assurance-profile.json` and `assurance_report.json` record the full closure/exclusion matrix.

---

## Usage

```rust
use game_grid_nav::{
    NavAlgorithm, NavCoord, NavGrid, NavOutcome, NavScratch, Topology, MAX_EXPANSIONS,
};

let mut grid = NavGrid::new(8, 8, 1)?;
grid.set_cost(NavCoord::new(3, 2), 0)?; // impassable wall

let mut scratch = NavScratch::for_grid(8, 8)?;
let mut path = [NavCoord::new(0, 0); 64];

let outcome = grid.find_path_into(
    NavCoord::new(0, 0),
    NavCoord::new(7, 7),
    NavAlgorithm::AStar,
    Topology::Octile8NoCornerCut,
    MAX_EXPANSIONS,
    &mut scratch,
    &mut path,
)?;

if let NavOutcome::Found { path_len, total_cost, .. } = outcome {
    assert!(path_len >= 2);
    assert!(total_cost > 0);
    assert_eq!(path[0], NavCoord::new(0, 0));
    assert_eq!(path[path_len - 1], NavCoord::new(7, 7));
}
# Ok::<(), game_grid_nav::NavError>(())
```

---

## Testing

```text
cargo test --locked -p game-grid-nav -- --nocapture
cargo test --locked -p game-grid-nav --release -- --nocapture
cargo clippy --locked -p game-grid-nav --all-targets -- -D warnings
cargo test --locked -p coding_adventures_warrant_grammar --test v0_compat
```
