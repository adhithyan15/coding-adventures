//! # Pure Deterministic 2D Grid Navigation (`GBL-054`)
//!
//! Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`,
//! 100% pure integer, zero-heap-allocation hot-path 2D grid pathfinding and
//! flow/distance-field crate (`BFS`, `Dijkstra`, `A*`, and multi-goal distance fields).
//!
//! ## Architectural Overview
//!
//! ```text
//!   NavGrid (width x height <= 65_536, cell cost in 0..=10_000, 0 = wall)
//!         │
//!         ▼
//!   NavScratch (pre-allocated generation-stamped seen/closed + indexed min-heap)
//!         │
//!         ├──► find_path_into (Bfs | Dijkstra | AStar)
//!         │        ├── Cardinal4 / Octile8NoCornerCut / Octile8AllowCornerCut
//!         │        ├── Integer costs: cardinal = cost * 10, diagonal = cost * 14
//!         │        ├── Tie-break: (f_score, h_score, g_score, y, x) & N,E,S,W,NE,SE,SW,NW
//!         │        └── Atomic out_path validation + CWE-835 max_expansions cap
//!         │
//!         └──► compute_distance_field_into (multi-goal Dijkstra flow field)
//! ```
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** Declares `"capabilities": []` in
//!   `required_capabilities.json` with zero filesystem, network, clock, process,
//!   environment, or threading access.
//! * **Zero Unsafe & Zero Floats (`CAP002`):** Enforces `#![forbid(unsafe_code)]`,
//!   `#![deny(missing_docs)]`, and 100% pure integer fixed-point arithmetic (`* 10`
//!   and `* 14`) with zero `f32`/`f64`/`libm` usage, guaranteeing bit-identical
//!   paths across all platforms.
//! * **Zero-Allocation Hot Path (`VER07`):** Once [`NavScratch`] is allocated,
//!   repeated calls to [`NavGrid::find_path_into`] and
//!   [`NavGrid::compute_distance_field_into`] perform **0 bytes** of heap
//!   allocation, including across `u32::MAX` generation stamp wraps.
//! * **Hardened Against Hostile Inputs:** Rejects zero or oversized grids
//!   (`CWE-400`), cell costs above [`MAX_CELL_COST`] (`CWE-190`), out-of-bounds or
//!   impassable endpoints (`CWE-20`), undersized scratchpads, and unbounded
//!   searches (`max_expansions <= MAX_EXPANSIONS`, `CWE-835`). Output slices are
//!   validated atomically and remain untouched on any `Err`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;
mod heap;

use core::fmt;

pub use capabilities::PureCapabilities;
pub use heap::NavScratch;
use heap::{HeapNode, NONE_PARENT};

// ---------------------------------------------------------------------------
// Public Constants
// ---------------------------------------------------------------------------

/// Maximum grid width or height in cells (`256`, `CWE-400`).
pub const MAX_GRID_DIM: u16 = 256;

/// Maximum total cells in a [`NavGrid`] (`256 * 256 = 65_536`, `CWE-400`).
pub const MAX_GRID_CELLS: usize = 65_536;

/// Maximum passable per-cell traversal cost (`10_000`, `CWE-190`).
///
/// Cost `0` represents an impassable wall; costs `1..=10_000` represent
/// passable terrain weights.
pub const MAX_CELL_COST: u16 = 10_000;

/// Maximum search node expansions permitted per query (`65_536`, `CWE-835`).
pub const MAX_EXPANSIONS: u32 = 65_536;

/// Fixed-point cost multiplier for cardinal (`N, E, S, W`) steps (`10`).
pub const CARDINAL_STEP_SCALE: u64 = 10;

/// Fixed-point cost multiplier for diagonal (`NE, SE, SW, NW`) steps (`14`).
pub const DIAGONAL_STEP_SCALE: u64 = 14;

/// Sentinel distance written to unreachable cells in distance fields (`u64::MAX`).
pub const UNREACHABLE_DISTANCE: u64 = u64::MAX;

// ---------------------------------------------------------------------------
// Warrant Contract Scalar Validators (VER04m)
// ---------------------------------------------------------------------------

/// Validate grid dimensions against `1..=MAX_GRID_DIM` and `w * h <= MAX_GRID_CELLS`.
#[inline]
pub const fn validate_grid_dims(width: u16, height: u16) -> Result<bool, NavError> {
    if width == 0 || height == 0 || width > MAX_GRID_DIM || height > MAX_GRID_DIM {
        return Err(NavError::InvalidDimensions);
    }
    let cells = (width as usize) * (height as usize);
    if cells > MAX_GRID_CELLS {
        return Err(NavError::InvalidDimensions);
    }
    Ok(true)
}

/// Validate a cell traversal cost (`0` = impassable wall, `1..=MAX_CELL_COST` = passable).
#[inline]
pub const fn validate_cell_cost(cost: u16) -> Result<bool, NavError> {
    if cost > MAX_CELL_COST {
        return Err(NavError::InvalidCellCost);
    }
    Ok(true)
}

/// Validate a search expansion limit (`1..=MAX_EXPANSIONS`, `CWE-835`).
#[inline]
pub const fn validate_max_expansions(limit: u32) -> Result<bool, NavError> {
    if limit == 0 || limit > MAX_EXPANSIONS {
        return Err(NavError::InvalidExpansionLimit);
    }
    Ok(true)
}

/// Validate that `(x, y)` lies strictly inside a valid `width x height` grid.
#[inline]
pub const fn validate_coord(x: u16, y: u16, width: u16, height: u16) -> Result<bool, NavError> {
    if let Err(e) = validate_grid_dims(width, height) {
        return Err(e);
    }
    if x >= width || y >= height {
        return Err(NavError::OutOfBounds);
    }
    Ok(true)
}

/// Validate that an output path buffer can atomically hold `path_len` coordinates.
#[inline]
pub const fn validate_path_buffer(buf_len: usize, path_len: usize) -> Result<bool, NavError> {
    if path_len == 0 || path_len > MAX_GRID_CELLS || buf_len < path_len {
        return Err(NavError::BufferTooSmall);
    }
    Ok(true)
}

// ---------------------------------------------------------------------------
// Core Public Types
// ---------------------------------------------------------------------------

/// Integer 2D grid coordinate `(x, y)` with `x < width` and `y < height`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NavCoord {
    /// Column index (`0..width`).
    pub x: u16,
    /// Row index (`0..height`).
    pub y: u16,
}

impl NavCoord {
    /// Construct a new grid coordinate.
    #[inline]
    pub const fn new(x: u16, y: u16) -> Self {
        Self { x, y }
    }
}

/// Grid movement connectivity topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Topology {
    /// Four orthogonal neighbors (`N, E, S, W`).
    Cardinal4,
    /// Eight neighbors (`N, E, S, W, NE, SE, SW, NW`); diagonal moves require
    /// both adjacent orthogonal flank cells to be passable.
    Octile8NoCornerCut,
    /// Eight neighbors (`N, E, S, W, NE, SE, SW, NW`); diagonal moves are
    /// permitted even when an adjacent orthogonal flank cell is impassable.
    Octile8AllowCornerCut,
}

/// Deterministic pathfinding algorithm selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavAlgorithm {
    /// Breadth-first search minimizing hop count in canonical neighbor order.
    Bfs,
    /// Uniform-cost search minimizing exact fixed-point integer traversal cost.
    Dijkstra,
    /// Informed search using an exact admissible and consistent integer heuristic
    /// guaranteed to match Dijkstra's optimal path cost.
    AStar,
}

/// Result of a bounded pathfinding query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavOutcome {
    /// A valid contiguous path from `start` to `goal` was written into `out_path[..path_len]`.
    Found {
        /// Number of coordinates written into `out_path` (inclusive of `start` and `goal`).
        path_len: usize,
        /// Exact integer path traversal cost (`0` when `start == goal`).
        total_cost: u64,
        /// Number of frontier nodes popped during search (`<= max_expansions`).
        expansions: u32,
    },
    /// No passable path exists between `start` and `goal`.
    Unreachable {
        /// Number of frontier nodes popped before exhausting reachable space.
        expansions: u32,
    },
    /// Search stopped cleanly after reaching `max_expansions` (`CWE-835` bound).
    ExpansionLimitReached {
        /// Number of frontier nodes popped when the limit was reached.
        expansions: u32,
    },
}

/// Result of a bounded multi-goal distance field computation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistanceFieldOutcome {
    /// All reachable cells within `max_expansions` were settled.
    Complete {
        /// Number of cells with finite distance written (`< UNREACHABLE_DISTANCE`).
        reachable_cells: usize,
        /// Number of frontier nodes popped during computation.
        expansions: u32,
    },
    /// Computation stopped cleanly at `max_expansions` (`CWE-835` bound).
    ExpansionLimitReached {
        /// Number of cells settled before hitting the limit.
        reachable_cells: usize,
        /// Number of frontier nodes popped when the limit was reached.
        expansions: u32,
    },
}

/// Typed error returned by grid construction, mutation, and search operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavError {
    /// Grid dimensions are zero, exceed [`MAX_GRID_DIM`], or `width * height > MAX_GRID_CELLS`.
    InvalidDimensions,
    /// Coordinate `(x, y)` lies outside grid bounds.
    OutOfBounds,
    /// Cell traversal cost exceeds [`MAX_CELL_COST`].
    InvalidCellCost,
    /// Start, goal, or distance-field target cell is an impassable wall (`cost == 0`).
    ImpassableEndpoint,
    /// Expansion limit is `0` or exceeds [`MAX_EXPANSIONS`].
    InvalidExpansionLimit,
    /// Provided [`NavScratch`] capacity is smaller than `grid.cell_count()`.
    ScratchTooSmall,
    /// Caller output slice (`out_path` or `out_distances`) is too small; left untouched.
    BufferTooSmall,
    /// Distance-field goal slice is empty.
    EmptyGoals,
    /// Distance-field goal slice exceeds [`MAX_GRID_CELLS`].
    TooManyGoals,
    /// Checked integer arithmetic overflowed.
    ArithmeticOverflow,
}

impl fmt::Display for NavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions => write!(f, "invalid grid or scratch dimensions"),
            Self::OutOfBounds => write!(f, "grid coordinate out of bounds"),
            Self::InvalidCellCost => write!(f, "cell cost exceeds MAX_CELL_COST"),
            Self::ImpassableEndpoint => write!(f, "endpoint cell is impassable"),
            Self::InvalidExpansionLimit => write!(f, "invalid expansion limit"),
            Self::ScratchTooSmall => write!(f, "scratch workspace smaller than grid cell count"),
            Self::BufferTooSmall => write!(f, "caller output buffer too small"),
            Self::EmptyGoals => write!(f, "distance field requires at least one goal"),
            Self::TooManyGoals => write!(f, "distance field goal count exceeds MAX_GRID_CELLS"),
            Self::ArithmeticOverflow => write!(f, "checked integer arithmetic overflow"),
        }
    }
}

impl std::error::Error for NavError {}

// ---------------------------------------------------------------------------
// Neighbor Expansion Table (Fixed Canonical Order)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct NeighborStep {
    dx: i8,
    dy: i8,
    scale: u64,
    is_diagonal: bool,
}

const CARDINAL_STEPS: [NeighborStep; 4] = [
    NeighborStep {
        dx: 0,
        dy: -1,
        scale: CARDINAL_STEP_SCALE,
        is_diagonal: false,
    }, // N
    NeighborStep {
        dx: 1,
        dy: 0,
        scale: CARDINAL_STEP_SCALE,
        is_diagonal: false,
    }, // E
    NeighborStep {
        dx: 0,
        dy: 1,
        scale: CARDINAL_STEP_SCALE,
        is_diagonal: false,
    }, // S
    NeighborStep {
        dx: -1,
        dy: 0,
        scale: CARDINAL_STEP_SCALE,
        is_diagonal: false,
    }, // W
];

const OCTILE_STEPS: [NeighborStep; 8] = [
    NeighborStep {
        dx: 0,
        dy: -1,
        scale: CARDINAL_STEP_SCALE,
        is_diagonal: false,
    }, // N
    NeighborStep {
        dx: 1,
        dy: 0,
        scale: CARDINAL_STEP_SCALE,
        is_diagonal: false,
    }, // E
    NeighborStep {
        dx: 0,
        dy: 1,
        scale: CARDINAL_STEP_SCALE,
        is_diagonal: false,
    }, // S
    NeighborStep {
        dx: -1,
        dy: 0,
        scale: CARDINAL_STEP_SCALE,
        is_diagonal: false,
    }, // W
    NeighborStep {
        dx: 1,
        dy: -1,
        scale: DIAGONAL_STEP_SCALE,
        is_diagonal: true,
    }, // NE
    NeighborStep {
        dx: 1,
        dy: 1,
        scale: DIAGONAL_STEP_SCALE,
        is_diagonal: true,
    }, // SE
    NeighborStep {
        dx: -1,
        dy: 1,
        scale: DIAGONAL_STEP_SCALE,
        is_diagonal: true,
    }, // SW
    NeighborStep {
        dx: -1,
        dy: -1,
        scale: DIAGONAL_STEP_SCALE,
        is_diagonal: true,
    }, // NW
];

#[inline]
const fn topology_steps(topology: Topology) -> &'static [NeighborStep] {
    match topology {
        Topology::Cardinal4 => &CARDINAL_STEPS,
        Topology::Octile8NoCornerCut | Topology::Octile8AllowCornerCut => &OCTILE_STEPS,
    }
}

/// Exact admissible and consistent pure-integer heuristic:
/// - `Cardinal4`: `(dx + dy) * 10 * min_cost`
/// - `Octile8*`: `(14 * min(dx, dy) + 10 * |dx - dy|) * min_cost`
#[inline]
const fn compute_heuristic(
    from: NavCoord,
    goal: NavCoord,
    topology: Topology,
    min_passable_cost: u16,
) -> u64 {
    let dx = from.x.abs_diff(goal.x) as u64;
    let dy = from.y.abs_diff(goal.y) as u64;
    let mc = min_passable_cost as u64;
    match topology {
        Topology::Cardinal4 => (dx + dy) * CARDINAL_STEP_SCALE * mc,
        Topology::Octile8NoCornerCut | Topology::Octile8AllowCornerCut => {
            let (d_min, d_max) = if dx <= dy { (dx, dy) } else { (dy, dx) };
            (d_min * DIAGONAL_STEP_SCALE + (d_max - d_min) * CARDINAL_STEP_SCALE) * mc
        }
    }
}

// ---------------------------------------------------------------------------
// Bounded 2D Cost Grid
// ---------------------------------------------------------------------------

/// Bounded row-major 2D navigation cost grid (`1..=256` per axis, `<= 65_536` cells).
///
/// Each cell stores a `u16` entry cost:
/// - `0`: impassable wall
/// - `1..=MAX_CELL_COST` (`10_000`): passable traversal cost
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavGrid {
    width: u16,
    height: u16,
    cells: Vec<u16>,
    min_passable_cost: u16,
    min_cost_count: usize,
}

impl NavGrid {
    /// Create a uniform `width x height` navigation grid initialized to `default_cost`.
    ///
    /// Enforces `1..=MAX_GRID_DIM`, `width * height <= MAX_GRID_CELLS`, and
    /// `default_cost <= MAX_CELL_COST`.
    pub fn new(width: u16, height: u16, default_cost: u16) -> Result<Self, NavError> {
        let _ = validate_grid_dims(width, height)?;
        let _ = validate_cell_cost(default_cost)?;
        let len = usize::from(width) * usize::from(height);
        let min_cost_count = if default_cost == 0 { 0 } else { len };
        Ok(Self {
            width,
            height,
            cells: vec![default_cost; len],
            min_passable_cost: default_cost,
            min_cost_count,
        })
    }

    /// Construct a `width x height` navigation grid from a row-major slice of costs.
    ///
    /// Rejects dimension mismatches (`BufferTooSmall` / `InvalidDimensions`) or
    /// any cell exceeding [`MAX_CELL_COST`].
    pub fn from_costs(width: u16, height: u16, costs: &[u16]) -> Result<Self, NavError> {
        let _ = validate_grid_dims(width, height)?;
        let expected_len = usize::from(width) * usize::from(height);
        if costs.len() != expected_len {
            return Err(NavError::InvalidDimensions);
        }
        for &c in costs {
            let _ = validate_cell_cost(c)?;
        }
        let mut grid = Self {
            width,
            height,
            cells: costs.to_vec(),
            min_passable_cost: 0,
            min_cost_count: 0,
        };
        grid.recompute_min_cost();
        Ok(grid)
    }

    /// Grid width in cells.
    #[inline]
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// Grid height in cells.
    #[inline]
    pub const fn height(&self) -> u16 {
        self.height
    }

    /// Total cell count (`width as usize * height as usize`).
    #[inline]
    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }

    /// Minimum passable cell cost currently present on the grid (`0` if all cells are walls).
    #[inline]
    pub const fn min_passable_cost(&self) -> u16 {
        self.min_passable_cost
    }

    /// Returns `true` if `coord` lies within `[0, width) x [0, height)`.
    #[inline]
    pub const fn in_bounds(&self, coord: NavCoord) -> bool {
        coord.x < self.width && coord.y < self.height
    }

    /// Read the row-major cell cost slice.
    #[inline]
    pub fn cells(&self) -> &[u16] {
        &self.cells
    }

    #[inline]
    fn idx_of(&self, coord: NavCoord) -> Result<usize, NavError> {
        let _ = validate_coord(coord.x, coord.y, self.width, self.height)?;
        Ok(usize::from(coord.y) * usize::from(self.width) + usize::from(coord.x))
    }

    /// Bounds-checked cell cost query.
    #[inline]
    pub fn get_cost(&self, coord: NavCoord) -> Result<u16, NavError> {
        let idx = self.idx_of(coord)?;
        Ok(self.cells[idx])
    }

    /// Bounds-checked passability query (`cost > 0`).
    #[inline]
    pub fn is_passable(&self, coord: NavCoord) -> Result<bool, NavError> {
        Ok(self.get_cost(coord)? > 0)
    }

    /// Bounds-checked in-place cell cost mutation (`0` = wall, `1..=MAX_CELL_COST` = passable).
    pub fn set_cost(&mut self, coord: NavCoord, cost: u16) -> Result<(), NavError> {
        let _ = validate_cell_cost(cost)?;
        let idx = self.idx_of(coord)?;
        let old = self.cells[idx];
        if old == cost {
            return Ok(());
        }
        self.cells[idx] = cost;

        if cost > 0 && (self.min_passable_cost == 0 || cost < self.min_passable_cost) {
            self.min_passable_cost = cost;
            self.min_cost_count = 1;
        } else if cost > 0 && cost == self.min_passable_cost {
            self.min_cost_count += 1;
        } else if old == self.min_passable_cost && self.min_passable_cost > 0 {
            self.min_cost_count = self.min_cost_count.saturating_sub(1);
            if self.min_cost_count == 0 {
                self.recompute_min_cost();
            }
        }
        Ok(())
    }

    /// Fill every cell on the grid in place with `cost` using zero heap allocations.
    pub fn fill_cost(&mut self, cost: u16) -> Result<(), NavError> {
        let _ = validate_cell_cost(cost)?;
        self.cells.fill(cost);
        self.min_passable_cost = cost;
        self.min_cost_count = if cost == 0 { 0 } else { self.cells.len() };
        Ok(())
    }

    fn recompute_min_cost(&mut self) {
        let mut min_cost = 0_u16;
        let mut count = 0_usize;
        for &c in &self.cells {
            if c == 0 {
                continue;
            }
            if min_cost == 0 || c < min_cost {
                min_cost = c;
                count = 1;
            } else if c == min_cost {
                count += 1;
            }
        }
        self.min_passable_cost = min_cost;
        self.min_cost_count = count;
    }

    #[inline]
    fn can_step(
        &self,
        x: u16,
        y: u16,
        step: NeighborStep,
        topology: Topology,
    ) -> Option<(u16, u16, usize, u64)> {
        let nx_i32 = i32::from(x) + i32::from(step.dx);
        let ny_i32 = i32::from(y) + i32::from(step.dy);
        if nx_i32 < 0
            || ny_i32 < 0
            || nx_i32 >= i32::from(self.width)
            || ny_i32 >= i32::from(self.height)
        {
            return None;
        }
        let nx = nx_i32 as u16;
        let ny = ny_i32 as u16;
        let w = usize::from(self.width);
        let n_idx = usize::from(ny) * w + usize::from(nx);
        let n_cost = self.cells[n_idx];
        if n_cost == 0 {
            return None;
        }
        if matches!(topology, Topology::Octile8NoCornerCut) && step.is_diagonal {
            let flank_x = self.cells[usize::from(y) * w + usize::from(nx)];
            let flank_y = self.cells[usize::from(ny) * w + usize::from(x)];
            if flank_x == 0 || flank_y == 0 {
                return None;
            }
        }
        Some((nx, ny, n_idx, u64::from(n_cost)))
    }

    /// Find a deterministic path from `start` to `goal` into caller-owned `out_path`,
    /// performing **zero heap allocations** using `scratch`.
    ///
    /// - Validates `start`, `goal`, passability, `max_expansions`, and `scratch`
    ///   capacity before searching.
    /// - Validates `out_path.len() >= path_len` atomically before writing any
    ///   coordinate; `out_path` is left completely untouched on `Err(...)`,
    ///   `Unreachable`, or `ExpansionLimitReached`.
    #[allow(clippy::too_many_arguments)]
    pub fn find_path_into(
        &self,
        start: NavCoord,
        goal: NavCoord,
        algo: NavAlgorithm,
        topology: Topology,
        max_expansions: u32,
        scratch: &mut NavScratch,
        out_path: &mut [NavCoord],
    ) -> Result<NavOutcome, NavError> {
        let _ = validate_max_expansions(max_expansions)?;
        let start_idx = self.idx_of(start)?;
        let goal_idx = self.idx_of(goal)?;
        if self.cells[start_idx] == 0 || self.cells[goal_idx] == 0 {
            return Err(NavError::ImpassableEndpoint);
        }
        if scratch.capacity() < self.cells.len() {
            return Err(NavError::ScratchTooSmall);
        }

        let gen = scratch.begin_search();
        match algo {
            NavAlgorithm::Bfs => self.run_bfs(
                start_idx,
                goal_idx,
                topology,
                max_expansions,
                gen,
                scratch,
                out_path,
            ),
            NavAlgorithm::Dijkstra | NavAlgorithm::AStar => self.run_best_first(
                start,
                goal,
                start_idx,
                goal_idx,
                algo,
                topology,
                max_expansions,
                gen,
                scratch,
                out_path,
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_bfs(
        &self,
        start_idx: usize,
        goal_idx: usize,
        topology: Topology,
        max_expansions: u32,
        gen: u32,
        scratch: &mut NavScratch,
        out_path: &mut [NavCoord],
    ) -> Result<NavOutcome, NavError> {
        scratch.seen_gen[start_idx] = gen;
        scratch.g_score[start_idx] = 0;
        scratch.parent[start_idx] = NONE_PARENT;
        scratch.bfs_push(start_idx as u32)?;

        let steps = topology_steps(topology);
        let w = usize::from(self.width);
        let mut head = 0_usize;
        let mut expansions = 0_u32;

        while head < scratch.bfs_queue.len() {
            if expansions >= max_expansions {
                return Ok(NavOutcome::ExpansionLimitReached { expansions });
            }
            let curr_idx = scratch.bfs_queue[head] as usize;
            head += 1;
            expansions += 1;

            if curr_idx == goal_idx {
                let path_len = write_path_atomic(
                    self.width,
                    start_idx,
                    goal_idx,
                    self.cells.len(),
                    &scratch.parent,
                    out_path,
                )?;
                return Ok(NavOutcome::Found {
                    path_len,
                    total_cost: scratch.g_score[goal_idx],
                    expansions,
                });
            }

            let cx = (curr_idx % w) as u16;
            let cy = (curr_idx / w) as u16;
            let curr_g = scratch.g_score[curr_idx];

            for &step in steps {
                let Some((_nx, _ny, n_idx, n_cost)) = self.can_step(cx, cy, step, topology) else {
                    continue;
                };
                if scratch.is_seen(n_idx, gen) {
                    continue;
                }
                let step_cost = n_cost
                    .checked_mul(step.scale)
                    .ok_or(NavError::ArithmeticOverflow)?;
                let next_g = curr_g
                    .checked_add(step_cost)
                    .ok_or(NavError::ArithmeticOverflow)?;
                scratch.seen_gen[n_idx] = gen;
                scratch.g_score[n_idx] = next_g;
                scratch.parent[n_idx] = curr_idx as u32;
                scratch.bfs_push(n_idx as u32)?;
            }
        }

        Ok(NavOutcome::Unreachable { expansions })
    }

    #[allow(clippy::too_many_arguments)]
    fn run_best_first(
        &self,
        start: NavCoord,
        goal: NavCoord,
        start_idx: usize,
        goal_idx: usize,
        algo: NavAlgorithm,
        topology: Topology,
        max_expansions: u32,
        gen: u32,
        scratch: &mut NavScratch,
        out_path: &mut [NavCoord],
    ) -> Result<NavOutcome, NavError> {
        let min_cost = self.min_passable_cost.max(1);
        let start_h = match algo {
            NavAlgorithm::AStar => compute_heuristic(start, goal, topology, min_cost),
            NavAlgorithm::Dijkstra | NavAlgorithm::Bfs => 0,
        };
        scratch.parent[start_idx] = NONE_PARENT;
        scratch.heap_insert(
            HeapNode {
                f_score: start_h,
                h_score: start_h,
                g_score: 0,
                y: start.y,
                x: start.x,
                idx: start_idx as u32,
            },
            gen,
        )?;

        let steps = topology_steps(topology);
        let mut expansions = 0_u32;

        while !scratch.heap.is_empty() {
            if expansions >= max_expansions {
                return Ok(NavOutcome::ExpansionLimitReached { expansions });
            }
            let Some(curr) = scratch.heap_pop() else {
                break;
            };
            let curr_idx = curr.idx as usize;
            expansions += 1;

            if curr_idx == goal_idx {
                let path_len = write_path_atomic(
                    self.width,
                    start_idx,
                    goal_idx,
                    self.cells.len(),
                    &scratch.parent,
                    out_path,
                )?;
                return Ok(NavOutcome::Found {
                    path_len,
                    total_cost: curr.g_score,
                    expansions,
                });
            }

            scratch.mark_closed(curr_idx, gen);

            for &step in steps {
                let Some((nx, ny, n_idx, n_cost)) = self.can_step(curr.x, curr.y, step, topology)
                else {
                    continue;
                };
                if scratch.is_closed(n_idx, gen) {
                    continue;
                }
                let step_cost = n_cost
                    .checked_mul(step.scale)
                    .ok_or(NavError::ArithmeticOverflow)?;
                let next_g = curr
                    .g_score
                    .checked_add(step_cost)
                    .ok_or(NavError::ArithmeticOverflow)?;

                if !scratch.is_seen(n_idx, gen) {
                    let h = match algo {
                        NavAlgorithm::AStar => {
                            compute_heuristic(NavCoord::new(nx, ny), goal, topology, min_cost)
                        }
                        NavAlgorithm::Dijkstra | NavAlgorithm::Bfs => 0,
                    };
                    let f = next_g.checked_add(h).ok_or(NavError::ArithmeticOverflow)?;
                    scratch.parent[n_idx] = curr_idx as u32;
                    scratch.heap_insert(
                        HeapNode {
                            f_score: f,
                            h_score: h,
                            g_score: next_g,
                            y: ny,
                            x: nx,
                            idx: n_idx as u32,
                        },
                        gen,
                    )?;
                } else if next_g < scratch.g_score[n_idx] {
                    let h = match algo {
                        NavAlgorithm::AStar => {
                            compute_heuristic(NavCoord::new(nx, ny), goal, topology, min_cost)
                        }
                        NavAlgorithm::Dijkstra | NavAlgorithm::Bfs => 0,
                    };
                    let f = next_g.checked_add(h).ok_or(NavError::ArithmeticOverflow)?;
                    scratch.parent[n_idx] = curr_idx as u32;
                    scratch.heap_decrease_key(HeapNode {
                        f_score: f,
                        h_score: h,
                        g_score: next_g,
                        y: ny,
                        x: nx,
                        idx: n_idx as u32,
                    });
                }
            }
        }

        Ok(NavOutcome::Unreachable { expansions })
    }

    /// Compute a zero-allocation multi-goal integer distance/flow field into
    /// caller-provided `out_distances`.
    ///
    /// For every reachable cell `u`, `out_distances[u]` equals the exact minimum
    /// fixed-point traversal cost to walk **from `u` to the nearest goal** in
    /// `goals` under `topology` (matching [`NavGrid::find_path_into`] with
    /// [`NavAlgorithm::Dijkstra`]). Unreachable cells receive
    /// [`UNREACHABLE_DISTANCE`] (`u64::MAX`).
    ///
    /// All inputs (`goals`, `max_expansions`, `scratch.capacity()`, and
    /// `out_distances.len()`) are validated **before** mutating `out_distances`.
    pub fn compute_distance_field_into(
        &self,
        goals: &[NavCoord],
        topology: Topology,
        max_expansions: u32,
        scratch: &mut NavScratch,
        out_distances: &mut [u64],
    ) -> Result<DistanceFieldOutcome, NavError> {
        let _ = validate_max_expansions(max_expansions)?;
        if goals.is_empty() {
            return Err(NavError::EmptyGoals);
        }
        if goals.len() > MAX_GRID_CELLS {
            return Err(NavError::TooManyGoals);
        }
        for &g in goals {
            let g_idx = self.idx_of(g)?;
            if self.cells[g_idx] == 0 {
                return Err(NavError::ImpassableEndpoint);
            }
        }
        if scratch.capacity() < self.cells.len() {
            return Err(NavError::ScratchTooSmall);
        }
        if out_distances.len() < self.cells.len() {
            return Err(NavError::BufferTooSmall);
        }

        let cell_count = self.cells.len();
        out_distances[..cell_count].fill(UNREACHABLE_DISTANCE);
        let gen = scratch.begin_search();

        for &g in goals {
            let g_idx = usize::from(g.y) * usize::from(self.width) + usize::from(g.x);
            if !scratch.is_seen(g_idx, gen) {
                scratch.parent[g_idx] = NONE_PARENT;
                scratch.heap_insert(
                    HeapNode {
                        f_score: 0,
                        h_score: 0,
                        g_score: 0,
                        y: g.y,
                        x: g.x,
                        idx: g_idx as u32,
                    },
                    gen,
                )?;
            }
        }

        let steps = topology_steps(topology);
        let mut expansions = 0_u32;
        let mut reachable_cells = 0_usize;

        while !scratch.heap.is_empty() {
            if expansions >= max_expansions {
                return Ok(DistanceFieldOutcome::ExpansionLimitReached {
                    reachable_cells,
                    expansions,
                });
            }
            let Some(curr) = scratch.heap_pop() else {
                break;
            };
            let curr_idx = curr.idx as usize;
            expansions += 1;
            scratch.mark_closed(curr_idx, gen);
            out_distances[curr_idx] = curr.g_score;
            reachable_cells += 1;

            // Reverse-edge relaxation: walking from neighbor `u` into `curr`
            // pays `curr`'s entry cost (`cells[curr_idx] * step.scale`).
            let curr_entry_cost = u64::from(self.cells[curr_idx]);

            for &step in steps {
                let Some((ux, uy, u_idx, _u_cost)) = self.can_step(curr.x, curr.y, step, topology)
                else {
                    continue;
                };
                if scratch.is_closed(u_idx, gen) {
                    continue;
                }
                let step_cost = curr_entry_cost
                    .checked_mul(step.scale)
                    .ok_or(NavError::ArithmeticOverflow)?;
                let next_g = curr
                    .g_score
                    .checked_add(step_cost)
                    .ok_or(NavError::ArithmeticOverflow)?;

                if !scratch.is_seen(u_idx, gen) {
                    scratch.parent[u_idx] = curr_idx as u32;
                    scratch.heap_insert(
                        HeapNode {
                            f_score: next_g,
                            h_score: 0,
                            g_score: next_g,
                            y: uy,
                            x: ux,
                            idx: u_idx as u32,
                        },
                        gen,
                    )?;
                } else if next_g < scratch.g_score[u_idx] {
                    scratch.parent[u_idx] = curr_idx as u32;
                    scratch.heap_decrease_key(HeapNode {
                        f_score: next_g,
                        h_score: 0,
                        g_score: next_g,
                        y: uy,
                        x: ux,
                        idx: u_idx as u32,
                    });
                }
            }
        }

        Ok(DistanceFieldOutcome::Complete {
            reachable_cells,
            expansions,
        })
    }

    /// Select the deterministic optimal next step from `from` along a precomputed
    /// distance field (`distances`), returning `Ok(None)` if `from` is already at a
    /// goal (`distances[from] == 0`) or unreachable (`distances[from] == UNREACHABLE_DISTANCE`).
    pub fn next_step_from_distance_field(
        &self,
        distances: &[u64],
        from: NavCoord,
        topology: Topology,
    ) -> Result<Option<NavCoord>, NavError> {
        let from_idx = self.idx_of(from)?;
        if self.cells[from_idx] == 0 {
            return Err(NavError::ImpassableEndpoint);
        }
        if distances.len() < self.cells.len() {
            return Err(NavError::BufferTooSmall);
        }
        let here_dist = distances[from_idx];
        if here_dist == 0 || here_dist == UNREACHABLE_DISTANCE {
            return Ok(None);
        }

        let steps = topology_steps(topology);
        let mut best_coord: Option<NavCoord> = None;
        let mut best_total = UNREACHABLE_DISTANCE;

        for &step in steps {
            let Some((nx, ny, n_idx, n_cost)) = self.can_step(from.x, from.y, step, topology)
            else {
                continue;
            };
            let n_dist = distances[n_idx];
            if n_dist == UNREACHABLE_DISTANCE {
                continue;
            }
            let step_cost = n_cost
                .checked_mul(step.scale)
                .ok_or(NavError::ArithmeticOverflow)?;
            let total = n_dist
                .checked_add(step_cost)
                .ok_or(NavError::ArithmeticOverflow)?;

            let candidate = NavCoord::new(nx, ny);
            let better = match best_coord {
                None => true,
                Some(prev) => {
                    total < best_total || (total == best_total && (ny, nx) < (prev.y, prev.x))
                }
            };
            if better {
                best_total = total;
                best_coord = Some(candidate);
            }
        }

        Ok(best_coord)
    }
}

fn write_path_atomic(
    width: u16,
    start_idx: usize,
    goal_idx: usize,
    cell_count: usize,
    parent: &[u32],
    out_path: &mut [NavCoord],
) -> Result<usize, NavError> {
    let mut len = 0_usize;
    let mut cur = goal_idx;
    loop {
        len = len.checked_add(1).ok_or(NavError::ArithmeticOverflow)?;
        if len > cell_count {
            return Err(NavError::ArithmeticOverflow);
        }
        if cur == start_idx {
            break;
        }
        let p = parent[cur];
        if p == NONE_PARENT || (p as usize) >= cell_count {
            return Err(NavError::ArithmeticOverflow);
        }
        cur = p as usize;
    }

    let _ = validate_path_buffer(out_path.len(), len)?;

    let w = usize::from(width);
    let mut write_cur = goal_idx;
    for slot in out_path[..len].iter_mut().rev() {
        let x = (write_cur % w) as u16;
        let y = (write_cur / w) as u16;
        *slot = NavCoord::new(x, y);
        if write_cur == start_idx {
            break;
        }
        write_cur = parent[write_cur] as usize;
    }
    Ok(len)
}
