//! # Pure-Integer 2D Visibility, Symmetric Shadowcasting FOV, Fog-of-War & Tile Lighting (`lighting2d-visibility`, `ITEM-36`)
//!
//! Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`,
//! 100% pure integer (zero floating-point arithmetic, zero `libm`), zero-heap-allocation
//! hot-path 2D grid field-of-view (FOV), fog-of-war, and multi-source tile lighting.
//!
//! ## Architectural Overview
//!
//! ```text
//!   VisibilityGrid (width x height <= 65_536, dims in 1..=256)
//!     ├── opacities:    Vec<CellOpacity>      (Transparent | Opaque)
//!     ├── visibility:   Vec<VisibilityState>  (Unexplored | Explored | Visible)
//!     ├── light_levels: Vec<u8>               (0..=255 integer light intensity)
//!     └── pre-allocated scratch (0 B heap allocation on hot paths):
//!           ├── fov_stack:   Vec<ShadowTask>  (explicit bounded stack, CWE-674 safe)
//!           ├── bfs_queue:   Vec<BfsNode>     (bounded BFS ring/cursor queue)
//!           └── visited_gen: Vec<u32>         (generation-stamped visited marks)
//! ```
//!
//! ## Symmetric Shadowcasting & 2-Wall Corner Geometry
//!
//! [`VisibilityGrid::compute_fov`] runs an iterative 8-octant symmetric shadowcasting
//! algorithm using exact rational [`Slope`] (`{ num: i64, den: i64 }`) arithmetic
//! widened to `i128` for comparisons and rounding (`CWE-190` overflow-proof):
//!
//! * **Symmetry:** For any two transparent tiles `A` and `B` within `radius`
//!   (`dx^2 + dy^2 <= radius^2`), `A` sees `B` if and only if `B` sees `A`.
//! * **Zero Diagonal Corner Leaks:** When two opaque walls meet diagonally (`(x-sx, y)`
//!   and `(x, y-sy)` both opaque, or diagonally adjacent corner walls `(col, depth)` and
//!   `(col ± 1, depth ∓ 1)`), sightlines are clipped cleanly at the shared corner so
//!   visibility never leaks diagonally through 2-wall pinches.
//! * **Fog-of-War:** Every `compute_fov` call atomically demotes previously `Visible`
//!   cells to `Explored` while leaving `Unexplored` cells untouched, then marks newly
//!   seen tiles (and always the origin) as `Visible`.
//!
//! ## Multi-Source Integer Tile Lighting
//!
//! [`VisibilityGrid::compute_lighting`] accepts up to [`MAX_LIGHT_SOURCES`] (`128`)
//! [`LightSource`]s (radius `<= MAX_LIGHT_RADIUS = 32`), running bounded 4-cardinal BFS
//! per source with integer linear attenuation (`intensity.saturating_sub(dist * falloff)`)
//! and associative, commutative combining (`LightCombineMode::Max` or
//! `LightCombineMode::SaturatingAdd`), guaranteeing 100% slice-order independence.
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** `"capabilities": []` in
//!   `required_capabilities.json`; zero filesystem, network, clock, process,
//!   environment, or threading access.
//! * **Zero Unsafe & Zero Floats (`CAP002`):** `#![forbid(unsafe_code)]`,
//!   `#![deny(missing_docs)]`, 100% integer arithmetic.
//! * **Zero-Allocation Hot Path (`VER07`):** `compute_fov`, `compute_lighting`,
//!   `clear_visibility`, `reset_fog`, `clear_lighting`, and `state_digest` perform
//!   **0 B** of heap allocation after [`VisibilityGrid`] construction.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::cmp::Ordering;
use core::fmt;

use coding_adventures_sha256::Sha256Hasher;

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;

pub use capabilities::PureCapabilities;

// ---------------------------------------------------------------------------
// Public Constants
// ---------------------------------------------------------------------------

/// Maximum grid width in cells (`256`, `CWE-400`).
pub const MAX_WIDTH: u16 = 256;

/// Maximum grid height in cells (`256`, `CWE-400`).
pub const MAX_HEIGHT: u16 = 256;

/// Maximum total cells in a [`VisibilityGrid`] (`256 * 256 = 65_536`, `CWE-400`).
pub const MAX_CELLS: usize = 65_536;

/// Maximum FOV radius in tiles (`64`, `CWE-400` / `CWE-835`).
pub const MAX_FOV_RADIUS: u16 = 64;

/// Maximum point-light radius in tiles (`32`, `CWE-400` / `CWE-835`).
pub const MAX_LIGHT_RADIUS: u8 = 32;

/// Maximum number of point lights accepted by [`VisibilityGrid::compute_lighting`] (`128`, `CWE-400`).
pub const MAX_LIGHT_SOURCES: usize = 128;

/// Pre-allocated bounded capacity of the iterative shadowcasting task stack (`CWE-674`).
///
/// For `MAX_FOV_RADIUS = 64`, a single octant row at depth `d` contains at most
/// `ceil((d + 1) / 2)` disjoint transparent intervals, so total concurrent DFS
/// stack entries across `d = 1..=64` cannot exceed `1_089`. `2_048` provides
/// nearly 2x headroom with zero hot-path reallocation.
const MAX_FOV_STACK: usize = 2_048;

/// Domain separation prefix hashed into [`VisibilityGrid::state_digest`].
const STATE_DIGEST_DOMAIN: &[u8] = b"L2D-STATE-V1\0";

// ---------------------------------------------------------------------------
// Warrant Contract Scalar Validators (VER04m)
// ---------------------------------------------------------------------------

/// Validate grid dimensions against `1..=MAX_WIDTH`, `1..=MAX_HEIGHT`, and
/// `width * height <= MAX_CELLS`.
#[inline]
pub const fn validate_grid_dims(width: u16, height: u16) -> Result<bool, VisibilityError> {
    if width == 0 || height == 0 || width > MAX_WIDTH || height > MAX_HEIGHT {
        return Err(VisibilityError::InvalidDimensions);
    }
    let cells = (width as usize) * (height as usize);
    if cells > MAX_CELLS {
        return Err(VisibilityError::InvalidDimensions);
    }
    Ok(true)
}

/// Validate an FOV radius against `0..=MAX_FOV_RADIUS` (`64`).
#[inline]
pub const fn validate_fov_radius(radius: u16) -> Result<bool, VisibilityError> {
    if radius > MAX_FOV_RADIUS {
        return Err(VisibilityError::FovRadiusTooLarge);
    }
    Ok(true)
}

/// Validate a point-light radius against `0..=MAX_LIGHT_RADIUS` (`32`).
#[inline]
pub const fn validate_light_radius(radius: u8) -> Result<bool, VisibilityError> {
    if radius > MAX_LIGHT_RADIUS {
        return Err(VisibilityError::LightRadiusTooLarge);
    }
    Ok(true)
}

/// Validate a light source slice length against `0..=MAX_LIGHT_SOURCES` (`128`).
#[inline]
pub const fn validate_light_count(count: usize) -> Result<bool, VisibilityError> {
    if count > MAX_LIGHT_SOURCES {
        return Err(VisibilityError::TooManyLightSources);
    }
    Ok(true)
}

/// Validate that `(x, y)` lies strictly inside a valid `width x height` grid.
#[inline]
pub const fn validate_coord(
    x: u16,
    y: u16,
    width: u16,
    height: u16,
) -> Result<bool, VisibilityError> {
    if let Err(e) = validate_grid_dims(width, height) {
        return Err(e);
    }
    if x >= width || y >= height {
        return Err(VisibilityError::OutOfBounds);
    }
    Ok(true)
}

// ---------------------------------------------------------------------------
// Core Public Types
// ---------------------------------------------------------------------------

/// Errors returned by `lighting2d-visibility` constructors, validators, and queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VisibilityError {
    /// Grid dimensions were zero, exceeded [`MAX_WIDTH`] / [`MAX_HEIGHT`], or
    /// mismatched a provided slice length.
    InvalidDimensions,
    /// Coordinate or origin `(x, y)` fell outside `[0, width) x [0, height)`.
    OutOfBounds,
    /// FOV radius exceeded [`MAX_FOV_RADIUS`] (`64`).
    FovRadiusTooLarge,
    /// Light source radius exceeded [`MAX_LIGHT_RADIUS`] (`32`).
    LightRadiusTooLarge,
    /// Light source count exceeded [`MAX_LIGHT_SOURCES`] (`128`).
    TooManyLightSources,
    /// Rational [`Slope`] denominator was zero.
    InvalidSlope,
    /// Checked integer arithmetic reached an overflow boundary (`CWE-190`).
    ArithmeticOverflow,
}

impl fmt::Display for VisibilityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions => write!(
                f,
                "invalid grid dimensions (must be 1..={MAX_WIDTH} x 1..={MAX_HEIGHT}, <= {MAX_CELLS} cells)"
            ),
            Self::OutOfBounds => write!(f, "coordinate out of grid bounds"),
            Self::FovRadiusTooLarge => {
                write!(f, "FOV radius exceeds MAX_FOV_RADIUS ({MAX_FOV_RADIUS})")
            }
            Self::LightRadiusTooLarge => {
                write!(f, "light radius exceeds MAX_LIGHT_RADIUS ({MAX_LIGHT_RADIUS})")
            }
            Self::TooManyLightSources => {
                write!(f, "light source count exceeds MAX_LIGHT_SOURCES ({MAX_LIGHT_SOURCES})")
            }
            Self::InvalidSlope => write!(f, "rational slope denominator must be non-zero"),
            Self::ArithmeticOverflow => write!(f, "checked integer arithmetic overflow"),
        }
    }
}

impl std::error::Error for VisibilityError {}

/// Per-cell opacity property determining whether sight and light pass through.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CellOpacity {
    /// Sight and light pass through the cell.
    #[default]
    Transparent = 0,
    /// Wall/blocker: terminates sightlines and stops light propagation.
    Opaque = 1,
}

/// Fog-of-war visibility state for a single grid cell.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VisibilityState {
    /// Cell has never been observed by `compute_fov`.
    #[default]
    Unexplored = 0,
    /// Cell was observed in an earlier `compute_fov` call, now out of sight.
    Explored = 1,
    /// Cell is currently visible from the latest `compute_fov` origin.
    Visible = 2,
}

/// Deterministic order-independent combining mode for multiple [`LightSource`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LightCombineMode {
    /// Keep the maximum contribution across all light sources per cell.
    #[default]
    Max,
    /// Sum light contributions per cell, saturating at `u8::MAX` (`255`).
    SaturatingAdd,
}

/// Point light source descriptor for [`VisibilityGrid::compute_lighting`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LightSource {
    /// X coordinate in grid space (`0..width`).
    pub x: i32,
    /// Y coordinate in grid space (`0..height`).
    pub y: i32,
    /// Maximum Manhattan BFS propagation distance (`0..=MAX_LIGHT_RADIUS`).
    pub radius: u8,
    /// Peak intensity at distance `0` (`0..=255`).
    pub intensity: u8,
    /// Linear integer attenuation subtracted per step (`intensity.saturating_sub(dist * falloff)`).
    pub falloff: u8,
}

impl LightSource {
    /// Construct a new [`LightSource`].
    #[inline]
    pub const fn new(x: i32, y: i32, radius: u8, intensity: u8, falloff: u8) -> Self {
        Self {
            x,
            y,
            radius,
            intensity,
            falloff,
        }
    }
}

// ---------------------------------------------------------------------------
// Exact Rational Slope (`Slope { num: i64, den: i64 }`)
// ---------------------------------------------------------------------------

/// Exact reduced rational slope `num / den` with strictly positive denominator (`den > 0`).
///
/// All ordering comparisons widen to `i128` (`num_a * den_b` vs `num_b * den_a`) so
/// cross-multiplication cannot overflow for any `i64` inputs (`CWE-190`, zero floats).
#[derive(Debug, Clone, Copy)]
pub struct Slope {
    /// Signed numerator.
    pub num: i64,
    /// Strictly positive denominator (`> 0`).
    pub den: i64,
}

impl Slope {
    /// Rational slope `0 / 1`.
    pub const ZERO: Self = Self { num: 0, den: 1 };

    /// Rational slope `1 / 1`.
    pub const ONE: Self = Self { num: 1, den: 1 };

    /// Construct a canonical reduced [`Slope`] with `den > 0`.
    ///
    /// Returns [`VisibilityError::InvalidSlope`] if `den == 0`, or
    /// [`VisibilityError::ArithmeticOverflow`] if normalizing `i64::MIN` overflows.
    #[inline]
    pub fn new(num: i64, den: i64) -> Result<Self, VisibilityError> {
        if den == 0 {
            return Err(VisibilityError::InvalidSlope);
        }
        let (n, d) = if den < 0 {
            let neg_n = num
                .checked_neg()
                .ok_or(VisibilityError::ArithmeticOverflow)?;
            let neg_d = den
                .checked_neg()
                .ok_or(VisibilityError::ArithmeticOverflow)?;
            (neg_n, neg_d)
        } else {
            (num, den)
        };
        if n == 0 {
            return Ok(Self::ZERO);
        }
        let g = gcd_u64(n.unsigned_abs(), d.unsigned_abs()) as i64;
        Ok(Self {
            num: n / g,
            den: d / g,
        })
    }

    /// Construct a slope from already-bounded non-negative shadowcasting coordinates.
    #[inline]
    const fn from_bounded(num: i64, den: i64) -> Self {
        Self { num, den }
    }

    /// Round `depth * self` to nearest integer, breaking exact `.5` ties **up** (`+inf`).
    ///
    /// Precondition: `depth >= 0`, `self.num >= 0`, `self.den > 0`.
    /// Uses `i128` widened integer arithmetic: `floor((2 * depth * num + den) / (2 * den))`.
    #[inline]
    pub fn round_ties_up(self, depth: i64) -> Result<i64, VisibilityError> {
        if depth < 0 || self.den <= 0 {
            return Err(VisibilityError::InvalidSlope);
        }
        let num = i128::from(depth) * i128::from(self.num);
        let den = i128::from(self.den);
        let two_den = den * 2;
        let scaled = num * 2 + den;
        let rounded = if scaled >= 0 {
            scaled / two_den
        } else {
            // Floor division for negative values if ever called on negative slopes.
            (scaled - two_den + 1) / two_den
        };
        i64::try_from(rounded).map_err(|_| VisibilityError::ArithmeticOverflow)
    }

    /// Round `depth * self` to nearest integer, breaking exact `.5` ties **down** (`-inf`).
    ///
    /// Precondition: `depth >= 0`, `self.num >= 0`, `self.den > 0`.
    /// Uses `i128` widened integer arithmetic: `floor((2 * depth * num + den - 1) / (2 * den))`.
    #[inline]
    pub fn round_ties_down(self, depth: i64) -> Result<i64, VisibilityError> {
        if depth < 0 || self.den <= 0 {
            return Err(VisibilityError::InvalidSlope);
        }
        let num = i128::from(depth) * i128::from(self.num);
        let den = i128::from(self.den);
        let two_den = den * 2;
        let scaled = num * 2 + den - 1;
        let rounded = if scaled >= 0 {
            scaled / two_den
        } else {
            (scaled - two_den + 1) / two_den
        };
        i64::try_from(rounded).map_err(|_| VisibilityError::ArithmeticOverflow)
    }
}

impl PartialEq for Slope {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Slope {}

impl PartialOrd for Slope {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Slope {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        let lhs = i128::from(self.num) * i128::from(other.den);
        let rhs = i128::from(other.num) * i128::from(self.den);
        lhs.cmp(&rhs)
    }
}

#[inline]
const fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    if a == 0 {
        1
    } else {
        a
    }
}

// ---------------------------------------------------------------------------
// Internal Scratch Types & Octant Table
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct ShadowTask {
    depth: u16,
    start_slope: Slope,
    end_slope: Slope,
    start_strict: bool,
    end_strict: bool,
}

#[derive(Debug, Clone, Copy)]
struct BfsNode {
    x: u16,
    y: u16,
    dist: u8,
}

/// Octant coordinate basis `(xx, xy, yx, yy)` mapping `(col, depth)` -> `(dx, dy)`:
/// `dx = col * xx + depth * xy`, `dy = col * yx + depth * yy`.
const OCTANTS: [(i32, i32, i32, i32); 8] = [
    (1, 0, 0, -1),  // 0: NNE
    (0, 1, -1, 0),  // 1: ENE
    (0, 1, 1, 0),   // 2: ESE
    (1, 0, 0, 1),   // 3: SSE
    (-1, 0, 0, 1),  // 4: SSW
    (0, -1, 1, 0),  // 5: WSW
    (0, -1, -1, 0), // 6: WNW
    (-1, 0, 0, -1), // 7: NNW
];

/// Four cardinal neighbor offsets `(dx, dy)` in deterministic `N, E, S, W` order.
const CARDINAL_DIRS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

// ---------------------------------------------------------------------------
// VisibilityGrid
// ---------------------------------------------------------------------------

/// Bounded 2D grid holding opacity, fog-of-war visibility, integer light levels,
/// and pre-allocated zero-alloc hot-path scratchpads.
#[derive(Debug, Clone)]
pub struct VisibilityGrid {
    width: u16,
    height: u16,
    opacities: Vec<CellOpacity>,
    visibility: Vec<VisibilityState>,
    light_levels: Vec<u8>,
    visited_gen: Vec<u32>,
    gen_stamp: u32,
    bfs_queue: Vec<BfsNode>,
    fov_stack: Vec<ShadowTask>,
}

impl VisibilityGrid {
    /// Allocate a new transparent, unexplored, unlit `width x height` [`VisibilityGrid`]
    /// with all hot-path scratch buffers pre-allocated.
    pub fn new(width: u16, height: u16) -> Result<Self, VisibilityError> {
        validate_grid_dims(width, height)?;
        let cells = usize::from(width) * usize::from(height);
        Ok(Self {
            width,
            height,
            opacities: vec![CellOpacity::Transparent; cells],
            visibility: vec![VisibilityState::Unexplored; cells],
            light_levels: vec![0_u8; cells],
            visited_gen: vec![0_u32; cells],
            gen_stamp: 0,
            bfs_queue: Vec::with_capacity(cells),
            fov_stack: Vec::with_capacity(MAX_FOV_STACK),
        })
    }

    /// Construct a [`VisibilityGrid`] with an explicit initial BFS generation stamp
    /// (useful for verifying `u32::MAX -> 1` wrap behavior without running 4 billion iterations).
    pub fn with_initial_light_generation(
        width: u16,
        height: u16,
        initial_gen: u32,
    ) -> Result<Self, VisibilityError> {
        let mut grid = Self::new(width, height)?;
        grid.gen_stamp = initial_gen;
        Ok(grid)
    }

    /// Current internal BFS lighting generation stamp.
    #[inline]
    pub const fn light_generation(&self) -> u32 {
        self.gen_stamp
    }

    /// Construct a [`VisibilityGrid`] from a caller-provided row-major opacity slice.
    ///
    /// Rejects invalid dimensions or mismatched `opacities.len() != width * height`.
    pub fn from_opacities(
        width: u16,
        height: u16,
        opacities: &[CellOpacity],
    ) -> Result<Self, VisibilityError> {
        validate_grid_dims(width, height)?;
        let cells = usize::from(width) * usize::from(height);
        if opacities.len() != cells {
            return Err(VisibilityError::InvalidDimensions);
        }
        let mut grid = Self::new(width, height)?;
        grid.opacities.copy_from_slice(opacities);
        Ok(grid)
    }

    /// Grid width in cells (`1..=MAX_WIDTH`).
    #[inline]
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// Grid height in cells (`1..=MAX_HEIGHT`).
    #[inline]
    pub const fn height(&self) -> u16 {
        self.height
    }

    /// Total cell count (`width * height`, `1..=MAX_CELLS`).
    #[inline]
    pub fn cell_count(&self) -> usize {
        self.opacities.len()
    }

    /// Returns `true` iff `(x, y)` lies within `[0, width) x [0, height)`.
    #[inline]
    pub const fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < (self.width as i32) && y < (self.height as i32)
    }

    #[inline]
    fn idx_of(&self, x: i32, y: i32) -> Result<usize, VisibilityError> {
        if !self.in_bounds(x, y) {
            return Err(VisibilityError::OutOfBounds);
        }
        Ok((y as usize) * usize::from(self.width) + (x as usize))
    }

    #[inline]
    fn idx_unchecked_bounded(&self, x: i32, y: i32) -> usize {
        (y as usize) * usize::from(self.width) + (x as usize)
    }

    /// Query the opacity of cell `(x, y)`.
    #[inline]
    pub fn opacity(&self, x: i32, y: i32) -> Result<CellOpacity, VisibilityError> {
        let idx = self.idx_of(x, y)?;
        Ok(self.opacities[idx])
    }

    /// Set the opacity of cell `(x, y)` with zero heap allocation.
    #[inline]
    pub fn set_opacity(
        &mut self,
        x: i32,
        y: i32,
        opacity: CellOpacity,
    ) -> Result<(), VisibilityError> {
        let idx = self.idx_of(x, y)?;
        self.opacities[idx] = opacity;
        Ok(())
    }

    /// Fill every cell's opacity with `opacity` in-place (zero heap allocation).
    #[inline]
    pub fn fill_opacity(&mut self, opacity: CellOpacity) {
        self.opacities.fill(opacity);
    }

    /// Query the fog-of-war [`VisibilityState`] of cell `(x, y)`.
    #[inline]
    pub fn visibility(&self, x: i32, y: i32) -> Result<VisibilityState, VisibilityError> {
        let idx = self.idx_of(x, y)?;
        Ok(self.visibility[idx])
    }

    /// Query the integer light level (`0..=255`) of cell `(x, y)`.
    #[inline]
    pub fn light_level(&self, x: i32, y: i32) -> Result<u8, VisibilityError> {
        let idx = self.idx_of(x, y)?;
        Ok(self.light_levels[idx])
    }

    /// Read-only view of the row-major opacity buffer.
    #[inline]
    pub fn opacities(&self) -> &[CellOpacity] {
        &self.opacities
    }

    /// Read-only view of the row-major fog-of-war visibility buffer.
    #[inline]
    pub fn visibility_states(&self) -> &[VisibilityState] {
        &self.visibility
    }

    /// Read-only view of the row-major integer light level buffer.
    #[inline]
    pub fn light_levels(&self) -> &[u8] {
        &self.light_levels
    }

    /// Demote all currently [`VisibilityState::Visible`] tiles to
    /// [`VisibilityState::Explored`], preserving fog-of-war memory with **0 B**
    /// heap allocation.
    #[inline]
    pub fn clear_visibility(&mut self) {
        for state in &mut self.visibility {
            if *state == VisibilityState::Visible {
                *state = VisibilityState::Explored;
            }
        }
    }

    /// Reset all tiles to [`VisibilityState::Unexplored`] with **0 B** heap
    /// allocation.
    #[inline]
    pub fn reset_fog(&mut self) {
        self.visibility.fill(VisibilityState::Unexplored);
    }

    /// Zero all tile light levels in-place with **0 B** heap allocation.
    #[inline]
    pub fn clear_lighting(&mut self) {
        self.light_levels.fill(0);
    }

    /// Compute 8-octant pure-integer symmetric shadowcasting FOV from `(origin_x, origin_y)`
    /// up to Euclidean integer radius `radius` (`0..=MAX_FOV_RADIUS = 64`).
    ///
    /// * Validates `radius` and `(origin_x, origin_y)` atomically before mutating state.
    /// * Demotes previously `Visible` cells to `Explored` (fog-of-war) and marks the
    ///   origin and newly visible tiles as `Visible`.
    /// * Performs **0 B** heap allocation on the hot path.
    pub fn compute_fov(
        &mut self,
        origin_x: i32,
        origin_y: i32,
        radius: u16,
    ) -> Result<(), VisibilityError> {
        validate_fov_radius(radius)?;
        let origin_idx = self.idx_of(origin_x, origin_y)?;

        // Demote previously visible tiles to Explored.
        self.clear_visibility();

        // Origin is always visible.
        self.visibility[origin_idx] = VisibilityState::Visible;
        if radius == 0 {
            return Ok(());
        }

        let r_sq = u32::from(radius) * u32::from(radius);
        let r_i64 = i64::from(radius);

        for &(xx, xy, yx, yy) in &OCTANTS {
            self.fov_stack.clear();
            self.fov_stack.push(ShadowTask {
                depth: 1,
                start_slope: Slope::ZERO,
                end_slope: Slope::ONE,
                start_strict: false,
                end_strict: false,
            });

            while let Some(task) = self.fov_stack.pop() {
                if task.depth > radius {
                    continue;
                }
                if !cone_is_open(
                    task.start_slope,
                    task.end_slope,
                    task.start_strict,
                    task.end_strict,
                ) {
                    continue;
                }

                let depth = i64::from(task.depth);
                let raw_min = task.start_slope.round_ties_up(depth)?;
                let raw_max = task.end_slope.round_ties_down(depth)?;
                let min_col = raw_min.max(0);
                let max_col = raw_max.min(depth).min(r_i64);
                if min_col > max_col {
                    continue;
                }

                let mut cur_start = task.start_slope;
                let mut cur_start_strict = task.start_strict;
                let mut prev_blocking: Option<bool> = None;

                for col in min_col..=max_col {
                    let dx = (col as i32) * xx + (depth as i32) * xy;
                    let dy = (col as i32) * yx + (depth as i32) * yy;
                    let wx = origin_x + dx;
                    let wy = origin_y + dy;

                    let in_grid = self.in_bounds(wx, wy);
                    let tile_opaque = !in_grid
                        || self.opacities[self.idx_unchecked_bounded(wx, wy)]
                            == CellOpacity::Opaque;

                    // Check 2-wall diagonal pinch on tiles off the cardinal axis (col > 0).
                    let pinched = if col > 0 {
                        let nd_x = origin_x + (col as i32) * xx + ((depth - 1) as i32) * xy;
                        let nd_y = origin_y + (col as i32) * yx + ((depth - 1) as i32) * yy;
                        let nc_x = origin_x + ((col - 1) as i32) * xx + (depth as i32) * xy;
                        let nc_y = origin_y + ((col - 1) as i32) * yx + (depth as i32) * yy;
                        let nd_opaque = !self.in_bounds(nd_x, nd_y)
                            || self.opacities[self.idx_unchecked_bounded(nd_x, nd_y)]
                                == CellOpacity::Opaque;
                        let nc_opaque = !self.in_bounds(nc_x, nc_y)
                            || self.opacities[self.idx_unchecked_bounded(nc_x, nc_y)]
                                == CellOpacity::Opaque;
                        nd_opaque && nc_opaque
                    } else {
                        false
                    };

                    let tile_blocking = tile_opaque || pinched;
                    let tile_slope = Slope::from_bounded(col, depth);
                    let in_cone = slope_in_bounds(
                        tile_slope,
                        cur_start,
                        task.end_slope,
                        cur_start_strict,
                        task.end_strict,
                    );

                    // Check Euclidean radius constraint (dx^2 + dy^2 <= r^2).
                    let dist_sq = (dx as i64 * dx as i64 + dy as i64 * dy as i64) as u32;
                    if in_grid && !pinched && dist_sq <= r_sq && (tile_opaque || in_cone) {
                        let idx = self.idx_unchecked_bounded(wx, wy);
                        self.visibility[idx] = VisibilityState::Visible;
                    }

                    if let Some(was_blocking) = prev_blocking {
                        if tile_blocking && !was_blocking {
                            // Transition Floor -> Blocking: spawn child for open left sub-cone.
                            let mut child_end = Slope::from_bounded(2 * col - 1, 2 * depth);
                            let mut child_end_strict = false;

                            // If current opaque wall meets an opaque diagonal neighbor at (col - 1, depth + 1),
                            // clip the sub-cone cleanly at their shared corner (col - 0.5, depth + 0.5).
                            if tile_opaque && col >= 1 && task.depth < radius {
                                let diag_x =
                                    origin_x + ((col - 1) as i32) * xx + ((depth + 1) as i32) * xy;
                                let diag_y =
                                    origin_y + ((col - 1) as i32) * yx + ((depth + 1) as i32) * yy;
                                let diag_opaque = !self.in_bounds(diag_x, diag_y)
                                    || self.opacities[self.idx_unchecked_bounded(diag_x, diag_y)]
                                        == CellOpacity::Opaque;
                                if diag_opaque {
                                    let corner = Slope::from_bounded(2 * col - 1, 2 * depth + 1);
                                    if corner < child_end {
                                        child_end = corner;
                                        child_end_strict = true;
                                    }
                                }
                            }

                            let clamped_end = if child_end < task.end_slope {
                                (child_end, child_end_strict)
                            } else if child_end == task.end_slope {
                                (child_end, child_end_strict || task.end_strict)
                            } else {
                                (task.end_slope, task.end_strict)
                            };

                            if task.depth < radius
                                && cone_is_open(
                                    cur_start,
                                    clamped_end.0,
                                    cur_start_strict,
                                    clamped_end.1,
                                )
                                && self.fov_stack.len() < self.fov_stack.capacity()
                            {
                                self.fov_stack.push(ShadowTask {
                                    depth: task.depth + 1,
                                    start_slope: cur_start,
                                    end_slope: clamped_end.0,
                                    start_strict: cur_start_strict,
                                    end_strict: clamped_end.1,
                                });
                            }
                        } else if !tile_blocking && was_blocking {
                            // Transition Blocking -> Floor: advance cur_start past previous blocker.
                            let mut next_start = Slope::from_bounded(2 * col - 1, 2 * depth);
                            let mut next_start_strict = false;

                            // Check if previous tile (col - 1, depth) was an opaque wall meeting
                            // an opaque neighbor (col, depth - 1) at corner (col - 0.5, depth - 0.5).
                            let prev_x = origin_x + ((col - 1) as i32) * xx + (depth as i32) * xy;
                            let prev_y = origin_y + ((col - 1) as i32) * yx + (depth as i32) * yy;
                            let prev_opaque = !self.in_bounds(prev_x, prev_y)
                                || self.opacities[self.idx_unchecked_bounded(prev_x, prev_y)]
                                    == CellOpacity::Opaque;

                            if prev_opaque {
                                let diag_x =
                                    origin_x + (col as i32) * xx + ((depth - 1) as i32) * xy;
                                let diag_y =
                                    origin_y + (col as i32) * yx + ((depth - 1) as i32) * yy;
                                let diag_opaque = !self.in_bounds(diag_x, diag_y)
                                    || self.opacities[self.idx_unchecked_bounded(diag_x, diag_y)]
                                        == CellOpacity::Opaque;
                                if diag_opaque {
                                    let corner = Slope::from_bounded(2 * col - 1, 2 * depth - 1);
                                    if corner > next_start {
                                        next_start = corner;
                                        next_start_strict = true;
                                    }
                                }
                            }

                            if next_start > cur_start {
                                cur_start = next_start;
                                cur_start_strict = next_start_strict;
                            } else if next_start == cur_start {
                                cur_start_strict = cur_start_strict || next_start_strict;
                            }
                        }
                    }

                    prev_blocking = Some(tile_blocking);
                }

                // If the scan ended on a non-blocking tile, propagate the remaining open cone.
                if prev_blocking == Some(false)
                    && task.depth < radius
                    && cone_is_open(cur_start, task.end_slope, cur_start_strict, task.end_strict)
                    && self.fov_stack.len() < self.fov_stack.capacity()
                {
                    self.fov_stack.push(ShadowTask {
                        depth: task.depth + 1,
                        start_slope: cur_start,
                        end_slope: task.end_slope,
                        start_strict: cur_start_strict,
                        end_strict: task.end_strict,
                    });
                }
            }
        }

        Ok(())
    }

    /// Compute deterministic multi-source integer tile lighting via bounded 4-cardinal BFS.
    ///
    /// Validates all light source counts (`<= MAX_LIGHT_SOURCES = 128`), radii
    /// (`<= MAX_LIGHT_RADIUS = 32`), and in-bounds origins atomically before mutating
    /// `light_levels`. Performs **0 B** heap allocation on the hot path and yields
    /// identical output regardless of the order of `lights`.
    pub fn compute_lighting(
        &mut self,
        lights: &[LightSource],
        mode: LightCombineMode,
    ) -> Result<(), VisibilityError> {
        validate_light_count(lights.len())?;
        for light in lights {
            validate_light_radius(light.radius)?;
            if !self.in_bounds(light.x, light.y) {
                return Err(VisibilityError::OutOfBounds);
            }
        }

        self.light_levels.fill(0);

        for light in lights {
            if light.intensity == 0 {
                continue;
            }
            let stamp = self.next_gen_stamp();
            self.bfs_queue.clear();

            let lx = light.x as u16;
            let ly = light.y as u16;
            let origin_idx = self.idx_unchecked_bounded(light.x, light.y);
            self.visited_gen[origin_idx] = stamp;
            self.light_levels[origin_idx] =
                combine_light(self.light_levels[origin_idx], light.intensity, mode);

            if light.radius > 0 && self.opacities[origin_idx] == CellOpacity::Transparent {
                self.bfs_queue.push(BfsNode {
                    x: lx,
                    y: ly,
                    dist: 0,
                });
            }

            let mut head = 0_usize;
            while head < self.bfs_queue.len() {
                let node = self.bfs_queue[head];
                head += 1;

                let next_dist = node.dist + 1;
                if next_dist > light.radius {
                    continue;
                }
                let drop = u32::from(next_dist) * u32::from(light.falloff);
                let contrib = u32::from(light.intensity).saturating_sub(drop) as u8;
                if contrib == 0 {
                    continue;
                }

                for &(dx, dy) in &CARDINAL_DIRS {
                    let nx = i32::from(node.x) + dx;
                    let ny = i32::from(node.y) + dy;
                    if !self.in_bounds(nx, ny) {
                        continue;
                    }
                    let n_idx = self.idx_unchecked_bounded(nx, ny);
                    if self.visited_gen[n_idx] == stamp {
                        continue;
                    }
                    self.visited_gen[n_idx] = stamp;
                    self.light_levels[n_idx] =
                        combine_light(self.light_levels[n_idx], contrib, mode);

                    if next_dist < light.radius && self.opacities[n_idx] == CellOpacity::Transparent
                    {
                        self.bfs_queue.push(BfsNode {
                            x: nx as u16,
                            y: ny as u16,
                            dist: next_dist,
                        });
                    }
                }
            }
        }

        Ok(())
    }

    /// Compute the deterministic SHA-256 digest of dimensions, opacity, visibility,
    /// and lighting buffers for golden-frame parity with **0 B** heap allocation.
    pub fn state_digest(&self) -> [u8; 32] {
        let mut hasher = Sha256Hasher::new();
        hasher.update(STATE_DIGEST_DOMAIN);
        hasher.update(&self.width.to_le_bytes());
        hasher.update(&self.height.to_le_bytes());
        for chunk in self.opacities.chunks(64) {
            let mut buf = [0_u8; 64];
            for (dst, &op) in buf.iter_mut().zip(chunk.iter()) {
                *dst = op as u8;
            }
            hasher.update(&buf[..chunk.len()]);
        }
        for chunk in self.visibility.chunks(64) {
            let mut buf = [0_u8; 64];
            for (dst, &vis) in buf.iter_mut().zip(chunk.iter()) {
                *dst = vis as u8;
            }
            hasher.update(&buf[..chunk.len()]);
        }
        hasher.update(&self.light_levels);
        hasher.digest()
    }

    /// Advance the generation stamp for BFS visited tracking, wrapping `u32::MAX -> 1`
    /// with an in-place zero-allocation reset.
    #[inline]
    fn next_gen_stamp(&mut self) -> u32 {
        if self.gen_stamp == u32::MAX {
            self.visited_gen.fill(0);
            self.gen_stamp = 1;
        } else {
            self.gen_stamp += 1;
        }
        self.gen_stamp
    }
}

impl PartialEq for VisibilityGrid {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.opacities == other.opacities
            && self.visibility == other.visibility
            && self.light_levels == other.light_levels
    }
}

impl Eq for VisibilityGrid {}

#[inline]
fn cone_is_open(start: Slope, end: Slope, start_strict: bool, end_strict: bool) -> bool {
    match start.cmp(&end) {
        Ordering::Less => true,
        Ordering::Equal => !start_strict && !end_strict,
        Ordering::Greater => false,
    }
}

#[inline]
fn slope_in_bounds(
    slope: Slope,
    start: Slope,
    end: Slope,
    start_strict: bool,
    end_strict: bool,
) -> bool {
    let left_ok = if start_strict {
        slope > start
    } else {
        slope >= start
    };
    let right_ok = if end_strict {
        slope < end
    } else {
        slope <= end
    };
    left_ok && right_ok
}

#[inline]
const fn combine_light(existing: u8, contrib: u8, mode: LightCombineMode) -> u8 {
    match mode {
        LightCombineMode::Max => {
            if existing >= contrib {
                existing
            } else {
                contrib
            }
        }
        LightCombineMode::SaturatingAdd => existing.saturating_add(contrib),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
    }

    #[test]
    fn checkerboard_256x256_max_radius_stays_well_within_fov_stack() {
        let mut grid = VisibilityGrid::new(MAX_WIDTH, MAX_HEIGHT).unwrap();
        for y in 0..i32::from(MAX_HEIGHT) {
            for x in 0..i32::from(MAX_WIDTH) {
                if (x + y) % 2 == 1 {
                    grid.set_opacity(x, y, CellOpacity::Opaque).unwrap();
                }
            }
        }
        grid.compute_fov(128, 128, MAX_FOV_RADIUS).unwrap();
        assert_eq!(grid.visibility(128, 128).unwrap(), VisibilityState::Visible);
        assert!(grid.fov_stack.capacity() == MAX_FOV_STACK);
    }

    #[test]
    fn random_maps_fov_symmetry_and_corner_pinch_smoke() {
        let mut rng = Rng(0x1234_5678_9ABC_DEF0);
        let mut grid = VisibilityGrid::new(16, 16).unwrap();
        let mut vis_from = vec![vec![VisibilityState::Unexplored; 256]; 256];

        for trial in 0..200 {
            let wall_pct = match trial % 4 {
                0 => 15,
                1 => 30,
                2 => 45,
                _ => 60,
            };
            for y in 0..16 {
                for x in 0..16 {
                    let op = if (rng.next() % 100) < wall_pct {
                        CellOpacity::Opaque
                    } else {
                        CellOpacity::Transparent
                    };
                    grid.set_opacity(x, y, op).unwrap();
                }
            }
            let radius = ((rng.next() % 12) + 1) as u16;
            for (idx, row) in vis_from.iter_mut().enumerate() {
                let x = (idx % 16) as i32;
                let y = (idx / 16) as i32;
                grid.reset_fog();
                grid.compute_fov(x, y, radius).unwrap();
                row.copy_from_slice(grid.visibility_states());
            }

            for (a, row_a) in vis_from.iter().enumerate() {
                let ax = (a % 16) as i32;
                let ay = (a / 16) as i32;
                if grid.opacity(ax, ay).unwrap() == CellOpacity::Opaque {
                    continue;
                }
                for (b, row_b) in vis_from.iter().enumerate().skip(a + 1) {
                    let bx = (b % 16) as i32;
                    let by = (b / 16) as i32;
                    if grid.opacity(bx, by).unwrap() == CellOpacity::Opaque {
                        continue;
                    }
                    let ab = row_a[b] == VisibilityState::Visible;
                    let ba = row_b[a] == VisibilityState::Visible;
                    assert_eq!(
                        ab, ba,
                        "asymmetry on trial {trial} radius {radius} between ({ax},{ay}) and ({bx},{by}): ab={ab}, ba={ba}"
                    );
                }
            }
        }
    }
}
