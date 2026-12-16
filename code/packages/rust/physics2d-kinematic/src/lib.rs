//! # Pure Fixed-Point 2D Kinematic Tilemap Physics (`ITEM-28`)
//!
//! Zero-ambient-authority (`"capabilities": []`), `#![forbid(unsafe_code)]`,
//! `#![deny(missing_docs)]`, 100% pure integer fixed-point (zero floating-point
//! types or `libm`), zero-hot-loop-allocation deterministic 2D tilemap
//! swept-AABB character controller for both 2D platformers and 2D top-down
//! action games.
//!
//! ## Coordinate & Fixed-Point Model
//!
//! ```text
//!   +------------------------------------------------------> +X (right)
//!   |  Tile (tx, ty) covers:
//!   |    [tx * tile_size_subpx, (tx + 1) * tile_size_subpx)
//!   |  x [ty * tile_size_subpx, (ty + 1) * tile_size_subpx)
//!   |
//!   |  Body AABB covers half-open rectangle:
//!   |    [body.x, body.x + body.w) x [body.y, body.y + body.h)
//!   v
//!  +Y (down, gravity > 0)
//! ```
//!
//! * **Subpixel Fixed-Point (`SUBPX_PER_PX = 256`):** 8 fractional bits per pixel
//!   (`Q24.8` in `i32`, widened to `i64` for all intermediate geometry and
//!   velocity math so hostile `i32::MIN` / `i32::MAX` inputs never overflow).
//! * **Bounded Swept-AABB Substepping (`CWE-835`):** High velocities are split
//!   into at most `config.max_substeps <= MAX_SUBSTEPS (16)` substeps, and each
//!   substep performs an exact axis-separated swept tile-range scan (`X` then `Y`)
//!   clamped to grid bounds so fast bodies **never tunnel** through 1-tile walls
//!   or floors even at `i32::MAX` speed.
//! * **Atomic Rollback on `Err`:** Every mutating step validates grid, body,
//!   config, input, world bounds, and non-overlapping start invariants on a
//!   stack-allocated candidate before writing back to `body`, leaving `body`
//!   byte-for-byte untouched on any error.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;

pub use capabilities::PureCapabilities;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Subpixels per logical pixel (`256` = 8 fractional bits, `Q24.8` fixed-point).
pub const SUBPX_PER_PX: i32 = 256;

/// Default tile side length in subpixels (`16` pixels = `4096` subpixels).
pub const DEFAULT_TILE_SUBPX: i32 = 16 * SUBPX_PER_PX;

/// Maximum grid width or height in tiles (`256`, `CWE-400`).
pub const MAX_GRID_DIM: u16 = 256;

/// Maximum total tile count (`256 * 256 = 65_536`, `CWE-400`).
pub const MAX_GRID_CELLS: usize = 65_536;

/// Maximum tile size in subpixels (`65_536 = 256 px * 256 subpx/px`, `CWE-190`).
///
/// With `MAX_GRID_DIM = 256` and `MAX_TILE_SUBPX = 65_536`, maximum world
/// extent is `16_777_216` subpixels, which always fits comfortably in `i32`.
pub const MAX_TILE_SUBPX: i32 = 65_536;

/// Hard upper bound on substeps per simulation tick (`16`, `CWE-835`).
pub const MAX_SUBSTEPS: u8 = 16;

// ---------------------------------------------------------------------------
// Error & Solidity Types
// ---------------------------------------------------------------------------

/// Errors raised by `physics2d-kinematic` validation and simulation routines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhysicsError {
    /// Grid dimensions are zero, exceed `MAX_GRID_DIM`, or `width * height > MAX_GRID_CELLS`.
    InvalidGridDimensions,
    /// Tile size in subpixels is outside `1..=MAX_TILE_SUBPX`.
    InvalidTileSize,
    /// Tile coordinates `(tx, ty)` or rectangle exceed grid bounds.
    TileOutOfBounds,
    /// Body width or height is `<= 0` (or exceeds world bounds when clamping is enabled).
    InvalidBodyDimensions,
    /// Kinematic configuration contains negative scalars or an invalid `jump_cut` ratio.
    InvalidConfig,
    /// `max_substeps` is `0` or exceeds `MAX_SUBSTEPS` (`16`).
    InvalidMaxSubsteps,
    /// Input directional components `move_x` / `move_y` are outside `-1..=1`.
    InvalidInput,
    /// Body starts outside `[0, world_w] x [0, world_h]` while `clamp_to_world` is enabled.
    OutOfWorldBounds,
    /// Body already overlaps a `Solid` tile at the start of a step.
    InitialOverlap,
    /// Resolved coordinate or velocity fell outside `[i32::MIN, i32::MAX]`.
    ArithmeticOverflow,
}

impl core::fmt::Display for PhysicsError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidGridDimensions => {
                write!(f, "grid dimensions must be in 1..=256 with <= 65536 cells")
            }
            Self::InvalidTileSize => {
                write!(f, "tile size in subpixels must be in 1..=65536")
            }
            Self::TileOutOfBounds => write!(f, "tile coordinates exceed collider grid bounds"),
            Self::InvalidBodyDimensions => {
                write!(
                    f,
                    "body width and height must be positive and fit world bounds"
                )
            }
            Self::InvalidConfig => {
                write!(
                    f,
                    "kinematic config contains negative values or invalid jump_cut ratio"
                )
            }
            Self::InvalidMaxSubsteps => {
                write!(f, "max_substeps must be in 1..=16")
            }
            Self::InvalidInput => {
                write!(f, "directional input components must be in -1..=1")
            }
            Self::OutOfWorldBounds => {
                write!(
                    f,
                    "body lies outside world bounds with clamp_to_world enabled"
                )
            }
            Self::InitialOverlap => {
                write!(f, "body overlaps a solid tile before stepping")
            }
            Self::ArithmeticOverflow => {
                write!(
                    f,
                    "resolved fixed-point coordinate or velocity overflowed i32"
                )
            }
        }
    }
}

impl std::error::Error for PhysicsError {}

/// Solidity classification for a single cell in [`TileColliderGrid`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TileSolidity {
    /// Passable open space.
    #[default]
    Empty,
    /// Full 4-sided solid blocker on both X and Y axes.
    Solid,
    /// Passable from below or when `drop_through` is true; blocks downward landing from above.
    OneWayPlatform,
    /// Passable hazard trigger that sets `touching_hazard` on AABB overlap.
    Hazard,
}

// ---------------------------------------------------------------------------
// Warrant-Aligned Pure Scalar Validators
// ---------------------------------------------------------------------------

/// Validate grid dimensions against `1..=MAX_GRID_DIM` and `width * height <= MAX_GRID_CELLS`.
pub const fn validate_grid_dims(width: u16, height: u16) -> Result<bool, PhysicsError> {
    if width == 0 || height == 0 || width > MAX_GRID_DIM || height > MAX_GRID_DIM {
        return Err(PhysicsError::InvalidGridDimensions);
    }
    let cells = (width as usize) * (height as usize);
    if cells > MAX_GRID_CELLS {
        return Err(PhysicsError::InvalidGridDimensions);
    }
    Ok(true)
}

/// Validate tile size in subpixels against `1..=MAX_TILE_SUBPX`.
pub const fn validate_tile_size(tile_size_subpx: i32) -> Result<bool, PhysicsError> {
    if tile_size_subpx < 1 || tile_size_subpx > MAX_TILE_SUBPX {
        return Err(PhysicsError::InvalidTileSize);
    }
    Ok(true)
}

/// Validate body AABB width and height (`w > 0 && h > 0`).
pub const fn validate_body_dims(w: i32, h: i32) -> Result<bool, PhysicsError> {
    if w <= 0 || h <= 0 {
        return Err(PhysicsError::InvalidBodyDimensions);
    }
    Ok(true)
}

/// Validate substep cap (`1..=MAX_SUBSTEPS`).
pub const fn validate_max_substeps(max_substeps: u8) -> Result<bool, PhysicsError> {
    if max_substeps == 0 || max_substeps > MAX_SUBSTEPS {
        return Err(PhysicsError::InvalidMaxSubsteps);
    }
    Ok(true)
}

/// Validate rational jump-cut ratio `num / den` (`den > 0 && 0 <= num <= den`).
pub const fn validate_jump_cut(num: i32, den: i32) -> Result<bool, PhysicsError> {
    if den <= 0 || num < 0 || num > den {
        return Err(PhysicsError::InvalidConfig);
    }
    Ok(true)
}

/// Validate 8-way directional input components (`-1..=1`).
pub const fn validate_move_dir(move_x: i8, move_y: i8) -> Result<bool, PhysicsError> {
    if move_x < -1 || move_x > 1 || move_y < -1 || move_y > 1 {
        return Err(PhysicsError::InvalidInput);
    }
    Ok(true)
}

/// Compute the bounded substep count (`1..=max_substeps`) for velocity `(vx, vy)`.
///
/// Targets at most `max(tile_size_subpx / 2, 1)` subpixels per substep, clamped
/// strictly to `[1, max_substeps]` (`CWE-835`). Each substep still performs a
/// full swept tile-range scan, preventing tunneling even if velocity exceeds
/// `max_substeps * (tile_size_subpx / 2)`.
pub const fn compute_substep_count(
    vx: i32,
    vy: i32,
    tile_size_subpx: i32,
    max_substeps: u8,
) -> Result<u8, PhysicsError> {
    if let Err(e) = validate_tile_size(tile_size_subpx) {
        return Err(e);
    }
    if let Err(e) = validate_max_substeps(max_substeps) {
        return Err(e);
    }
    let ax = (vx as i64).abs();
    let ay = (vy as i64).abs();
    let max_disp = if ax > ay { ax } else { ay };
    if max_disp == 0 {
        return Ok(1);
    }
    let half_tile = (tile_size_subpx as i64) / 2;
    let stride = if half_tile > 0 { half_tile } else { 1 };
    let needed = (max_disp + stride - 1) / stride;
    let cap = max_substeps as i64;
    if needed >= cap {
        Ok(max_substeps)
    } else if needed <= 1 {
        Ok(1)
    } else {
        Ok(needed as u8)
    }
}

// ---------------------------------------------------------------------------
// Bounded Tile Collider Grid
// ---------------------------------------------------------------------------

/// Bounded, pre-allocated 2D tile solidity map (`<= 256 x 256` tiles).
///
/// After construction via [`TileColliderGrid::new`], all tile reads, writes,
/// fills, and kinematic step queries allocate **zero** heap memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileColliderGrid {
    width: u16,
    height: u16,
    tile_size_subpx: i32,
    tiles: Vec<TileSolidity>,
}

impl TileColliderGrid {
    /// Construct a new pre-allocated grid filled with [`TileSolidity::Empty`].
    pub fn new(width: u16, height: u16, tile_size_subpx: i32) -> Result<Self, PhysicsError> {
        let _ = validate_grid_dims(width, height)?;
        let _ = validate_tile_size(tile_size_subpx)?;
        let len = (width as usize) * (height as usize);
        Ok(Self {
            width,
            height,
            tile_size_subpx,
            tiles: vec![TileSolidity::Empty; len],
        })
    }

    /// Validate grid dimensions, tile size, and internal backing buffer length.
    pub fn validate(&self) -> Result<(), PhysicsError> {
        let _ = validate_grid_dims(self.width, self.height)?;
        let _ = validate_tile_size(self.tile_size_subpx)?;
        let expected_len = (self.width as usize) * (self.height as usize);
        if self.tiles.len() != expected_len {
            return Err(PhysicsError::InvalidGridDimensions);
        }
        Ok(())
    }

    /// Grid width in tiles (`1..=MAX_GRID_DIM`).
    #[must_use]
    pub const fn width(&self) -> u16 {
        self.width
    }

    /// Grid height in tiles (`1..=MAX_GRID_DIM`).
    #[must_use]
    pub const fn height(&self) -> u16 {
        self.height
    }

    /// Tile side length in subpixels (`1..=MAX_TILE_SUBPX`).
    #[must_use]
    pub const fn tile_size_subpx(&self) -> i32 {
        self.tile_size_subpx
    }

    /// Total world width in subpixels (`width * tile_size_subpx`).
    #[must_use]
    pub const fn world_width_subpx(&self) -> i32 {
        (self.width as i32) * self.tile_size_subpx
    }

    /// Total world height in subpixels (`height * tile_size_subpx`).
    #[must_use]
    pub const fn world_height_subpx(&self) -> i32 {
        (self.height as i32) * self.tile_size_subpx
    }

    /// Immutable slice view of all tiles in row-major order (`ty * width + tx`).
    #[must_use]
    pub fn tiles(&self) -> &[TileSolidity] {
        &self.tiles
    }

    /// Read tile solidity at `(tx, ty)` with bounds validation.
    pub fn get_tile(&self, tx: u16, ty: u16) -> Result<TileSolidity, PhysicsError> {
        if tx >= self.width || ty >= self.height {
            return Err(PhysicsError::TileOutOfBounds);
        }
        let idx = (ty as usize) * (self.width as usize) + (tx as usize);
        self.tiles
            .get(idx)
            .copied()
            .ok_or(PhysicsError::TileOutOfBounds)
    }

    /// Set tile solidity at `(tx, ty)` without heap allocation.
    pub fn set_tile(
        &mut self,
        tx: u16,
        ty: u16,
        solidity: TileSolidity,
    ) -> Result<(), PhysicsError> {
        if tx >= self.width || ty >= self.height {
            return Err(PhysicsError::TileOutOfBounds);
        }
        let idx = (ty as usize) * (self.width as usize) + (tx as usize);
        let slot = self
            .tiles
            .get_mut(idx)
            .ok_or(PhysicsError::TileOutOfBounds)?;
        *slot = solidity;
        Ok(())
    }

    /// Fill every tile in the grid with `solidity` without heap allocation.
    pub fn fill(&mut self, solidity: TileSolidity) {
        self.tiles.fill(solidity);
    }

    /// Fill a rectangular tile region `[tx..tx+w, ty..ty+h)` atomically.
    pub fn fill_rect(
        &mut self,
        tx: u16,
        ty: u16,
        w: u16,
        h: u16,
        solidity: TileSolidity,
    ) -> Result<(), PhysicsError> {
        let end_x = tx.checked_add(w).ok_or(PhysicsError::TileOutOfBounds)?;
        let end_y = ty.checked_add(h).ok_or(PhysicsError::TileOutOfBounds)?;
        if end_x > self.width || end_y > self.height {
            return Err(PhysicsError::TileOutOfBounds);
        }
        let stride = self.width as usize;
        for row in self
            .tiles
            .chunks_exact_mut(stride)
            .take(end_y as usize)
            .skip(ty as usize)
        {
            if let Some(span) = row.get_mut((tx as usize)..(end_x as usize)) {
                span.fill(solidity);
            }
        }
        Ok(())
    }

    /// Return `true` if `body` overlaps any [`TileSolidity::Solid`] tile in the grid.
    pub fn body_overlaps_solid(&self, body: &KinematicBody2D) -> Result<bool, PhysicsError> {
        self.validate()?;
        body.validate()?;
        Ok(self.aabb_overlaps_kind(
            i64::from(body.x),
            i64::from(body.y),
            i64::from(body.w),
            i64::from(body.h),
            TileSolidity::Solid,
        ))
    }

    /// Return `true` if `body` overlaps any [`TileSolidity::Hazard`] tile in the grid.
    pub fn body_overlaps_hazard(&self, body: &KinematicBody2D) -> Result<bool, PhysicsError> {
        self.validate()?;
        body.validate()?;
        Ok(self.aabb_overlaps_kind(
            i64::from(body.x),
            i64::from(body.y),
            i64::from(body.w),
            i64::from(body.h),
            TileSolidity::Hazard,
        ))
    }

    /// Advance a 2D platformer kinematic body by one simulation tick.
    ///
    /// Atomic on error: if any validation or arithmetic check fails, `body` is
    /// left byte-for-byte unchanged.
    pub fn step_body(
        &self,
        body: &mut KinematicBody2D,
        config: &KinematicConfig,
        input: KinematicInput,
    ) -> Result<StepContacts, PhysicsError> {
        step_body(self, body, config, input)
    }

    /// Advance a 2D top-down kinematic body by one simulation tick (zero gravity).
    ///
    /// Atomic on error: if any validation or arithmetic check fails, `body` is
    /// left byte-for-byte unchanged.
    pub fn step_topdown_body(
        &self,
        body: &mut KinematicBody2D,
        config: &KinematicConfig,
        input: KinematicInput,
    ) -> Result<StepContacts, PhysicsError> {
        step_topdown_body(self, body, config, input)
    }

    #[inline]
    fn tile_unchecked_bounds(&self, tx: i64, ty: i64) -> TileSolidity {
        if tx < 0 || ty < 0 || tx >= i64::from(self.width) || ty >= i64::from(self.height) {
            return TileSolidity::Empty;
        }
        let idx = (ty as usize) * (self.width as usize) + (tx as usize);
        self.tiles.get(idx).copied().unwrap_or(TileSolidity::Empty)
    }

    fn tile_span_for_interval(&self, pos: i64, len: i64, max_tiles: u16) -> Option<(i64, i64)> {
        let s = i64::from(self.tile_size_subpx);
        let min_t = pos.div_euclid(s).max(0);
        let max_t = (pos + len - 1).div_euclid(s).min(i64::from(max_tiles) - 1);
        if min_t <= max_t {
            Some((min_t, max_t))
        } else {
            None
        }
    }

    fn aabb_overlaps_kind(&self, bx: i64, by: i64, bw: i64, bh: i64, target: TileSolidity) -> bool {
        let Some((min_tx, max_tx)) = self.tile_span_for_interval(bx, bw, self.width) else {
            return false;
        };
        let Some((min_ty, max_ty)) = self.tile_span_for_interval(by, bh, self.height) else {
            return false;
        };
        for ty in min_ty..=max_ty {
            for tx in min_tx..=max_tx {
                if self.tile_unchecked_bounds(tx, ty) == target {
                    return true;
                }
            }
        }
        false
    }

    fn touching_solid_left(&self, bx: i64, by: i64, bh: i64) -> bool {
        let s = i64::from(self.tile_size_subpx);
        if bx.rem_euclid(s) != 0 {
            return false;
        }
        let tx = bx.div_euclid(s) - 1;
        if tx < 0 || tx >= i64::from(self.width) {
            return false;
        }
        let Some((min_ty, max_ty)) = self.tile_span_for_interval(by, bh, self.height) else {
            return false;
        };
        for ty in min_ty..=max_ty {
            if self.tile_unchecked_bounds(tx, ty) == TileSolidity::Solid {
                return true;
            }
        }
        false
    }

    fn touching_solid_right(&self, bx: i64, by: i64, bw: i64, bh: i64) -> bool {
        let s = i64::from(self.tile_size_subpx);
        let right = bx + bw;
        if right.rem_euclid(s) != 0 {
            return false;
        }
        let tx = right.div_euclid(s);
        if tx < 0 || tx >= i64::from(self.width) {
            return false;
        }
        let Some((min_ty, max_ty)) = self.tile_span_for_interval(by, bh, self.height) else {
            return false;
        };
        for ty in min_ty..=max_ty {
            if self.tile_unchecked_bounds(tx, ty) == TileSolidity::Solid {
                return true;
            }
        }
        false
    }

    fn check_grounded_at(
        &self,
        bx: i64,
        by: i64,
        bw: i64,
        bh: i64,
        vy: i64,
        allow_one_way: bool,
    ) -> (bool, bool) {
        let s = i64::from(self.tile_size_subpx);
        let bottom = by + bh;
        if bottom.rem_euclid(s) != 0 {
            return (false, false);
        }
        let ty = bottom.div_euclid(s);
        if ty < 0 || ty >= i64::from(self.height) {
            return (false, false);
        }
        let Some((min_tx, max_tx)) = self.tile_span_for_interval(bx, bw, self.width) else {
            return (false, false);
        };
        let mut on_solid = false;
        let mut on_one_way = false;
        for tx in min_tx..=max_tx {
            match self.tile_unchecked_bounds(tx, ty) {
                TileSolidity::Solid => {
                    on_solid = true;
                }
                TileSolidity::OneWayPlatform if allow_one_way && vy >= 0 => {
                    on_one_way = true;
                }
                _ => {}
            }
        }
        (on_solid || on_one_way, !on_solid && on_one_way)
    }
}

// ---------------------------------------------------------------------------
// Kinematic Body, Configuration, Input, and Contact Report
// ---------------------------------------------------------------------------

/// Compact `Copy` kinematic AABB body state in subpixel fixed-point units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KinematicBody2D {
    /// Top-left X coordinate in subpixels.
    pub x: i32,
    /// Top-left Y coordinate in subpixels.
    pub y: i32,
    /// AABB width in subpixels (`> 0`).
    pub w: i32,
    /// AABB height in subpixels (`> 0`).
    pub h: i32,
    /// Horizontal velocity in subpixels per tick.
    pub vx: i32,
    /// Vertical velocity in subpixels per tick.
    pub vy: i32,
    /// Remaining coyote-time ticks after leaving a ledge.
    pub coyote_ticks: u8,
    /// Remaining buffered jump-input ticks while airborne.
    pub jump_buffer_ticks: u8,
    /// Whether the body is supported from below at the end of the tick.
    pub grounded: bool,
    /// Whether the body is touching a `Solid` tile on its left edge.
    pub on_wall_left: bool,
    /// Whether the body is touching a `Solid` tile on its right edge.
    pub on_wall_right: bool,
    /// Whether upward motion collided with a `Solid` ceiling during the tick.
    pub hit_ceiling: bool,
    /// Whether the body overlapped any `Hazard` tile during the tick.
    pub touching_hazard: bool,
}

impl KinematicBody2D {
    /// Construct a stationary kinematic body at `(x, y)` with positive size `(w, h)`.
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Result<Self, PhysicsError> {
        if let Err(e) = validate_body_dims(w, h) {
            return Err(e);
        }
        Ok(Self {
            x,
            y,
            w,
            h,
            vx: 0,
            vy: 0,
            coyote_ticks: 0,
            jump_buffer_ticks: 0,
            grounded: false,
            on_wall_left: false,
            on_wall_right: false,
            hit_ceiling: false,
            touching_hazard: false,
        })
    }

    /// Validate that body dimensions `(w, h)` are strictly positive.
    pub const fn validate(&self) -> Result<(), PhysicsError> {
        match validate_body_dims(self.w, self.h) {
            Ok(_) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

/// Pure integer fixed-point parameters for kinematic simulation ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KinematicConfig {
    /// Downward gravitational acceleration in subpixels/tick^2 (`>= 0`).
    pub gravity_subpx: i32,
    /// Maximum downward fall speed from gravity in subpixels/tick (`>= 0`).
    pub max_fall_speed_subpx: i32,
    /// Maximum horizontal (and top-down) target speed in subpixels/tick (`>= 0`).
    pub max_move_speed_subpx: i32,
    /// Ground horizontal acceleration (and top-down acceleration) in subpixels/tick^2 (`>= 0`).
    pub accel_ground_subpx: i32,
    /// Airborne horizontal acceleration in subpixels/tick^2 (`>= 0`).
    pub accel_air_subpx: i32,
    /// Ground horizontal deceleration (and top-down friction) in subpixels/tick^2 (`>= 0`).
    pub friction_ground_subpx: i32,
    /// Upward jump impulse magnitude in subpixels/tick (`>= 0`).
    pub jump_speed_subpx: i32,
    /// Variable jump-cut numerator (`0 <= jump_cut_num <= jump_cut_den`).
    pub jump_cut_num: i32,
    /// Variable jump-cut denominator (`> 0`).
    pub jump_cut_den: i32,
    /// Number of ticks after walking off a ledge during which jumping stays allowed.
    pub coyote_window_ticks: u8,
    /// Number of ticks a jump press remains buffered before landing.
    pub jump_buffer_window_ticks: u8,
    /// Maximum fall speed while pressing into a solid wall (`>= 0`).
    pub wall_slide_max_fall_subpx: i32,
    /// Maximum swept substeps per tick (`1..=MAX_SUBSTEPS`).
    pub max_substeps: u8,
    /// When `true`, clamp body AABB to `[0, world_width) x [0, world_height)`.
    pub clamp_to_world: bool,
}

impl Default for KinematicConfig {
    fn default() -> Self {
        Self {
            gravity_subpx: 64,
            max_fall_speed_subpx: 1536,
            max_move_speed_subpx: 768,
            accel_ground_subpx: 128,
            accel_air_subpx: 64,
            friction_ground_subpx: 128,
            jump_speed_subpx: 1536,
            jump_cut_num: 1,
            jump_cut_den: 2,
            coyote_window_ticks: 4,
            jump_buffer_window_ticks: 4,
            wall_slide_max_fall_subpx: 512,
            max_substeps: 8,
            clamp_to_world: true,
        }
    }
}

impl KinematicConfig {
    /// Validate all configuration parameters against domain and safety bounds.
    pub const fn validate(&self) -> Result<(), PhysicsError> {
        if self.gravity_subpx < 0
            || self.max_fall_speed_subpx < 0
            || self.max_move_speed_subpx < 0
            || self.accel_ground_subpx < 0
            || self.accel_air_subpx < 0
            || self.friction_ground_subpx < 0
            || self.jump_speed_subpx < 0
            || self.wall_slide_max_fall_subpx < 0
        {
            return Err(PhysicsError::InvalidConfig);
        }
        if let Err(e) = validate_jump_cut(self.jump_cut_num, self.jump_cut_den) {
            return Err(e);
        }
        if let Err(e) = validate_max_substeps(self.max_substeps) {
            return Err(e);
        }
        Ok(())
    }
}

/// Per-tick player/controller input for platformer and top-down modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KinematicInput {
    /// Horizontal move intent: `-1` (left), `0` (neutral), or `+1` (right).
    pub move_x: i8,
    /// Vertical move intent in top-down mode: `-1` (up), `0` (neutral), or `+1` (down).
    pub move_y: i8,
    /// Rising-edge jump press on this tick.
    pub jump_pressed: bool,
    /// Whether the jump control is currently held down (controls jump cut).
    pub jump_held: bool,
    /// Whether to drop through `OneWayPlatform` tiles on this tick.
    pub drop_through: bool,
}

impl KinematicInput {
    /// Validate directional inputs (`move_x`, `move_y` in `-1..=1`).
    pub const fn validate(&self) -> Result<(), PhysicsError> {
        match validate_move_dir(self.move_x, self.move_y) {
            Ok(_) => Ok(()),
            Err(e) => Err(e),
        }
    }
}

/// Deterministic contact and event summary produced by a simulation tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StepContacts {
    /// Body is supported from below at tick end.
    pub grounded: bool,
    /// Body transitioned from airborne to grounded during this tick.
    pub landed: bool,
    /// Body executed a ground, coyote, or buffered jump during this tick.
    pub jumped: bool,
    /// Body touches a `Solid` tile on its left edge.
    pub on_wall_left: bool,
    /// Body touches a `Solid` tile on its right edge.
    pub on_wall_right: bool,
    /// Upward movement struck a `Solid` ceiling during this tick.
    pub hit_ceiling: bool,
    /// Support beneath the body is a `OneWayPlatform` (with no `Solid` overlap).
    pub landed_on_one_way: bool,
    /// Body overlapped a `Hazard` tile at any point during the tick.
    pub touching_hazard: bool,
    /// Body was clamped by a world boundary (`clamp_to_world == true`).
    pub clamped_to_world: bool,
    /// Number of swept substeps executed in this tick (`1..=max_substeps`).
    pub substeps_used: u8,
}

// ---------------------------------------------------------------------------
// Internal Pure Fixed-Point Helpers
// ---------------------------------------------------------------------------

#[inline]
const fn ceil_div_euclid(a: i64, d: i64) -> i64 {
    (a + d - 1).div_euclid(d)
}

#[inline]
fn apply_axis_accel_friction(vel: i64, dir: i8, accel: i64, friction: i64, max_spd: i64) -> i64 {
    if dir != 0 {
        let d = i64::from(dir);
        if d > 0 {
            if vel < max_spd {
                (vel + accel).min(max_spd)
            } else {
                vel
            }
        } else if vel > -max_spd {
            (vel - accel).max(-max_spd)
        } else {
            vel
        }
    } else if vel > 0 {
        (vel - friction).max(0)
    } else if vel < 0 {
        (vel + friction).min(0)
    } else {
        0
    }
}

#[inline]
fn substep_delta(total: i64, step_idx: u8, total_steps: u8) -> i64 {
    let n = i64::from(total_steps);
    let base = total / n;
    let rem = total % n;
    let idx = i64::from(step_idx);
    if rem > 0 && idx < rem {
        base + 1
    } else if rem < 0 && idx < -rem {
        base - 1
    } else {
        base
    }
}

fn validate_common_preconditions(
    grid: &TileColliderGrid,
    body: &KinematicBody2D,
    config: &KinematicConfig,
    input: KinematicInput,
) -> Result<(), PhysicsError> {
    grid.validate()?;
    body.validate()?;
    config.validate()?;
    input.validate()?;

    if config.clamp_to_world {
        let gw = i64::from(grid.world_width_subpx());
        let gh = i64::from(grid.world_height_subpx());
        let bx = i64::from(body.x);
        let by = i64::from(body.y);
        let bw = i64::from(body.w);
        let bh = i64::from(body.h);
        if bw > gw || bh > gh {
            return Err(PhysicsError::InvalidBodyDimensions);
        }
        if bx < 0 || by < 0 || bx + bw > gw || by + bh > gh {
            return Err(PhysicsError::OutOfWorldBounds);
        }
    }

    if grid.body_overlaps_solid(body)? {
        return Err(PhysicsError::InitialOverlap);
    }
    Ok(())
}

struct SweepState {
    bx: i64,
    by: i64,
    bw: i64,
    bh: i64,
    vx: i64,
    vy: i64,
    x_stopped: bool,
    y_stopped: bool,
    hit_wall_left: bool,
    hit_wall_right: bool,
    hit_ceiling: bool,
    grounded: bool,
    landed_on_one_way: bool,
    touching_hazard: bool,
    clamped_to_world: bool,
}

fn sweep_x(grid: &TileColliderGrid, st: &mut SweepState, dx: i64, clamp_to_world: bool) {
    if dx == 0 || st.x_stopped {
        return;
    }
    let old_bx = st.bx;
    let s = i64::from(grid.tile_size_subpx);
    let gw = i64::from(grid.world_width_subpx());
    let Some((min_ty, max_ty)) = grid.tile_span_for_interval(st.by, st.bh, grid.height) else {
        let mut target_x = st.bx + dx;
        if clamp_to_world {
            if target_x < 0 {
                target_x = 0;
                st.vx = 0;
                st.x_stopped = true;
                st.clamped_to_world = true;
            } else if target_x + st.bw > gw {
                target_x = gw - st.bw;
                st.vx = 0;
                st.x_stopped = true;
                st.clamped_to_world = true;
            }
        }
        st.bx = target_x;
        return;
    };

    if dx > 0 {
        let mut target_x = st.bx + dx;
        let mut clamped_edge = false;
        if clamp_to_world && target_x + st.bw > gw {
            target_x = gw - st.bw;
            clamped_edge = true;
        }
        let start_tx = ceil_div_euclid(st.bx + st.bw, s).max(0);
        let end_tx = (target_x + st.bw - 1)
            .div_euclid(s)
            .min(i64::from(grid.width) - 1);
        let mut hit_tx: Option<i64> = None;
        if start_tx <= end_tx {
            'scan_right: for tx in start_tx..=end_tx {
                for ty in min_ty..=max_ty {
                    if grid.tile_unchecked_bounds(tx, ty) == TileSolidity::Solid {
                        hit_tx = Some(tx);
                        break 'scan_right;
                    }
                }
            }
        }
        if let Some(tx) = hit_tx {
            st.bx = tx * s - st.bw;
            st.vx = 0;
            st.x_stopped = true;
            st.hit_wall_right = true;
        } else {
            st.bx = target_x;
            if clamped_edge {
                st.vx = 0;
                st.x_stopped = true;
                st.clamped_to_world = true;
            }
        }
        let hull_w = (st.bx + st.bw) - old_bx;
        if hull_w > 0 && grid.aabb_overlaps_kind(old_bx, st.by, hull_w, st.bh, TileSolidity::Hazard)
        {
            st.touching_hazard = true;
        }
    } else {
        let mut target_x = st.bx + dx;
        let mut clamped_edge = false;
        if clamp_to_world && target_x < 0 {
            target_x = 0;
            clamped_edge = true;
        }
        let end_tx = (st.bx.div_euclid(s) - 1).min(i64::from(grid.width) - 1);
        let start_tx = target_x.div_euclid(s).max(0);
        let mut hit_tx: Option<i64> = None;
        if start_tx <= end_tx {
            'scan_left: for tx in (start_tx..=end_tx).rev() {
                for ty in min_ty..=max_ty {
                    if grid.tile_unchecked_bounds(tx, ty) == TileSolidity::Solid {
                        hit_tx = Some(tx);
                        break 'scan_left;
                    }
                }
            }
        }
        if let Some(tx) = hit_tx {
            st.bx = (tx + 1) * s;
            st.vx = 0;
            st.x_stopped = true;
            st.hit_wall_left = true;
        } else {
            st.bx = target_x;
            if clamped_edge {
                st.vx = 0;
                st.x_stopped = true;
                st.clamped_to_world = true;
            }
        }
        let hull_w = (old_bx + st.bw) - st.bx;
        if hull_w > 0 && grid.aabb_overlaps_kind(st.bx, st.by, hull_w, st.bh, TileSolidity::Hazard)
        {
            st.touching_hazard = true;
        }
    }
}

fn sweep_y(
    grid: &TileColliderGrid,
    st: &mut SweepState,
    dy: i64,
    clamp_to_world: bool,
    allow_one_way: bool,
) {
    if dy == 0 || st.y_stopped {
        return;
    }
    let old_by = st.by;
    let s = i64::from(grid.tile_size_subpx);
    let gh = i64::from(grid.world_height_subpx());
    let Some((min_tx, max_tx)) = grid.tile_span_for_interval(st.bx, st.bw, grid.width) else {
        let mut target_y = st.by + dy;
        if clamp_to_world {
            if target_y < 0 {
                target_y = 0;
                st.vy = 0;
                st.y_stopped = true;
                st.clamped_to_world = true;
            } else if target_y + st.bh > gh {
                target_y = gh - st.bh;
                st.vy = 0;
                st.y_stopped = true;
                st.clamped_to_world = true;
            }
        }
        st.by = target_y;
        return;
    };

    if dy > 0 {
        let mut target_y = st.by + dy;
        let mut clamped_edge = false;
        if clamp_to_world && target_y + st.bh > gh {
            target_y = gh - st.bh;
            clamped_edge = true;
        }
        let start_ty = ceil_div_euclid(st.by + st.bh, s).max(0);
        let end_ty = (target_y + st.bh - 1)
            .div_euclid(s)
            .min(i64::from(grid.height) - 1);
        let mut hit: Option<(i64, bool)> = None;
        if start_ty <= end_ty {
            for ty in start_ty..=end_ty {
                let mut row_solid = false;
                let mut row_one_way = false;
                for tx in min_tx..=max_tx {
                    match grid.tile_unchecked_bounds(tx, ty) {
                        TileSolidity::Solid => row_solid = true,
                        TileSolidity::OneWayPlatform if allow_one_way => row_one_way = true,
                        _ => {}
                    }
                }
                if row_solid || row_one_way {
                    hit = Some((ty, !row_solid && row_one_way));
                    break;
                }
            }
        }
        if let Some((ty, is_one_way)) = hit {
            st.by = ty * s - st.bh;
            st.vy = 0;
            st.y_stopped = true;
            st.grounded = true;
            if is_one_way {
                st.landed_on_one_way = true;
            }
        } else {
            st.by = target_y;
            if clamped_edge {
                st.vy = 0;
                st.y_stopped = true;
                st.clamped_to_world = true;
            }
        }
        let hull_h = (st.by + st.bh) - old_by;
        if hull_h > 0 && grid.aabb_overlaps_kind(st.bx, old_by, st.bw, hull_h, TileSolidity::Hazard)
        {
            st.touching_hazard = true;
        }
    } else {
        let mut target_y = st.by + dy;
        let mut clamped_edge = false;
        if clamp_to_world && target_y < 0 {
            target_y = 0;
            clamped_edge = true;
        }
        let end_ty = (st.by.div_euclid(s) - 1).min(i64::from(grid.height) - 1);
        let start_ty = target_y.div_euclid(s).max(0);
        let mut hit_ty: Option<i64> = None;
        if start_ty <= end_ty {
            'scan_up: for ty in (start_ty..=end_ty).rev() {
                for tx in min_tx..=max_tx {
                    if grid.tile_unchecked_bounds(tx, ty) == TileSolidity::Solid {
                        hit_ty = Some(ty);
                        break 'scan_up;
                    }
                }
            }
        }
        if let Some(ty) = hit_ty {
            st.by = (ty + 1) * s;
            st.vy = 0;
            st.y_stopped = true;
            st.hit_ceiling = true;
        } else {
            st.by = target_y;
            if clamped_edge {
                st.vy = 0;
                st.y_stopped = true;
                st.clamped_to_world = true;
            }
        }
        let hull_h = (old_by + st.bh) - st.by;
        if hull_h > 0 && grid.aabb_overlaps_kind(st.bx, st.by, st.bw, hull_h, TileSolidity::Hazard)
        {
            st.touching_hazard = true;
        }
    }
}

// ---------------------------------------------------------------------------
// Public Simulation Entry Points
// ---------------------------------------------------------------------------

/// Advance a 2D platformer kinematic body by one deterministic tick.
///
/// Resolves horizontal acceleration/friction, coyote time, jump buffering,
/// variable jump-cut, gravity, wall-slide clamping, and bounded-substep
/// axis-separated swept-AABB collisions (`X` then `Y`).
///
/// Atomic on error: if any validation or `i32` bounds check fails, `body` is
/// left byte-for-byte untouched.
pub fn step_body(
    grid: &TileColliderGrid,
    body: &mut KinematicBody2D,
    config: &KinematicConfig,
    input: KinematicInput,
) -> Result<StepContacts, PhysicsError> {
    validate_common_preconditions(grid, body, config, input)?;

    let was_grounded = body.grounded;
    let mut coyote = body.coyote_ticks;
    let mut jump_buf = body.jump_buffer_ticks;
    let mut jumped = false;

    let mut vx = i64::from(body.vx);
    let mut vy = i64::from(body.vy);

    // 1. Horizontal acceleration / ground friction.
    let accel = if was_grounded {
        i64::from(config.accel_ground_subpx)
    } else {
        i64::from(config.accel_air_subpx)
    };
    let friction = if was_grounded {
        i64::from(config.friction_ground_subpx)
    } else {
        0
    };
    vx = apply_axis_accel_friction(
        vx,
        input.move_x,
        accel,
        friction,
        i64::from(config.max_move_speed_subpx),
    );

    // 2. Jump initiation (ground, coyote window, or buffered press).
    let jump_pressed_or_buffered = input.jump_pressed || jump_buf > 0;
    let can_jump_now = was_grounded || coyote > 0;
    let mut jumped_this_tick_start = false;
    let mut just_buffered = false;
    if jump_pressed_or_buffered && can_jump_now {
        vy = -i64::from(config.jump_speed_subpx);
        coyote = 0;
        jump_buf = 0;
        jumped = true;
        jumped_this_tick_start = true;
    } else if input.jump_pressed {
        jump_buf = config.jump_buffer_window_ticks;
        just_buffered = true;
    }

    // 3. Variable jump cut when jump button is released during ascent.
    if !jumped_this_tick_start && !input.jump_held && vy < 0 {
        vy = (vy * i64::from(config.jump_cut_num)) / i64::from(config.jump_cut_den);
    }

    // 4. Gravity & terminal fall speed.
    if config.gravity_subpx > 0 {
        let max_fall = i64::from(config.max_fall_speed_subpx);
        if vy <= max_fall {
            vy = (vy + i64::from(config.gravity_subpx)).min(max_fall);
        }
    }

    // 5. Compute bounded substeps using candidate velocity.
    let cand_vx = i32::try_from(vx).map_err(|_| PhysicsError::ArithmeticOverflow)?;
    let cand_vy = i32::try_from(vy).map_err(|_| PhysicsError::ArithmeticOverflow)?;
    let substeps =
        compute_substep_count(cand_vx, cand_vy, grid.tile_size_subpx, config.max_substeps)?;

    let mut st = SweepState {
        bx: i64::from(body.x),
        by: i64::from(body.y),
        bw: i64::from(body.w),
        bh: i64::from(body.h),
        vx,
        vy,
        x_stopped: false,
        y_stopped: false,
        hit_wall_left: false,
        hit_wall_right: false,
        hit_ceiling: false,
        grounded: false,
        landed_on_one_way: false,
        touching_hazard: grid.aabb_overlaps_kind(
            i64::from(body.x),
            i64::from(body.y),
            i64::from(body.w),
            i64::from(body.h),
            TileSolidity::Hazard,
        ),
        clamped_to_world: false,
    };

    let allow_one_way = !input.drop_through;
    let total_dx = vx;
    let mut total_dy = vy;
    let mut wall_slide_clamped = false;

    for step_idx in 0..substeps {
        let dx = substep_delta(total_dx, step_idx, substeps);
        sweep_x(grid, &mut st, dx, config.clamp_to_world);

        // Apply wall-slide clamp once wall contact is known (only when pressing
        // into the wall while falling and airborne).
        if !wall_slide_clamped
            && !was_grounded
            && st.vy > i64::from(config.wall_slide_max_fall_subpx)
        {
            let on_left = st.hit_wall_left || grid.touching_solid_left(st.bx, st.by, st.bh);
            let on_right =
                st.hit_wall_right || grid.touching_solid_right(st.bx, st.by, st.bw, st.bh);
            if (on_left && input.move_x < 0) || (on_right && input.move_x > 0) {
                let ws_cap = i64::from(config.wall_slide_max_fall_subpx);
                st.vy = ws_cap;
                total_dy = ws_cap;
                wall_slide_clamped = true;
            }
        }

        let dy = substep_delta(total_dy, step_idx, substeps);
        sweep_y(grid, &mut st, dy, config.clamp_to_world, allow_one_way);

        if grid.aabb_overlaps_kind(st.bx, st.by, st.bw, st.bh, TileSolidity::Hazard) {
            st.touching_hazard = true;
        }
    }

    // 6. Final flush geometric contact checks.
    let on_wall_left = st.hit_wall_left || grid.touching_solid_left(st.bx, st.by, st.bh);
    let on_wall_right = st.hit_wall_right || grid.touching_solid_right(st.bx, st.by, st.bw, st.bh);
    let (flush_grounded, flush_one_way) =
        grid.check_grounded_at(st.bx, st.by, st.bw, st.bh, st.vy, allow_one_way);
    let grounded_after_sweep = st.grounded || flush_grounded;
    let landed = !was_grounded && grounded_after_sweep;
    let landed_on_one_way = st.landed_on_one_way || (!st.grounded && flush_one_way);

    // 7. Execute buffered jump immediately upon landing if jump_buffer_ticks > 0,
    //    otherwise update coyote_ticks and age unused jump_buffer_ticks.
    let mut final_grounded = grounded_after_sweep;
    if landed && jump_buf > 0 {
        st.vy = -i64::from(config.jump_speed_subpx);
        final_grounded = false;
        coyote = 0;
        jump_buf = 0;
        jumped = true;
    } else {
        if final_grounded || (was_grounded && !jumped) {
            coyote = config.coyote_window_ticks;
        } else {
            coyote = coyote.saturating_sub(1);
        }
        if !just_buffered && !jumped {
            jump_buf = jump_buf.saturating_sub(1);
        }
    }

    // 8. Checked i32 conversion BEFORE committing to `body` (atomic rollback).
    let next_x = i32::try_from(st.bx).map_err(|_| PhysicsError::ArithmeticOverflow)?;
    let next_y = i32::try_from(st.by).map_err(|_| PhysicsError::ArithmeticOverflow)?;
    let next_vx = i32::try_from(st.vx).map_err(|_| PhysicsError::ArithmeticOverflow)?;
    let next_vy = i32::try_from(st.vy).map_err(|_| PhysicsError::ArithmeticOverflow)?;

    body.x = next_x;
    body.y = next_y;
    body.vx = next_vx;
    body.vy = next_vy;
    body.coyote_ticks = coyote;
    body.jump_buffer_ticks = jump_buf;
    body.grounded = final_grounded;
    body.on_wall_left = on_wall_left;
    body.on_wall_right = on_wall_right;
    body.hit_ceiling = st.hit_ceiling;
    body.touching_hazard = st.touching_hazard;

    Ok(StepContacts {
        grounded: final_grounded,
        landed,
        jumped,
        on_wall_left,
        on_wall_right,
        hit_ceiling: st.hit_ceiling,
        landed_on_one_way,
        touching_hazard: st.touching_hazard,
        clamped_to_world: st.clamped_to_world,
        substeps_used: substeps,
    })
}

/// Advance a 2D top-down kinematic body by one deterministic tick.
///
/// Applies 8-way acceleration and ground friction on both X and Y axes with
/// zero gravity, followed by bounded-substep axis-separated swept-AABB wall
/// sliding against [`TileSolidity::Solid`] tiles (`OneWayPlatform` tiles are
/// passable).
///
/// Atomic on error: if any validation or `i32` bounds check fails, `body` is
/// left byte-for-byte untouched.
pub fn step_topdown_body(
    grid: &TileColliderGrid,
    body: &mut KinematicBody2D,
    config: &KinematicConfig,
    input: KinematicInput,
) -> Result<StepContacts, PhysicsError> {
    validate_common_preconditions(grid, body, config, input)?;

    let accel = i64::from(config.accel_ground_subpx);
    let friction = i64::from(config.friction_ground_subpx);
    let max_spd = i64::from(config.max_move_speed_subpx);

    let vx = apply_axis_accel_friction(i64::from(body.vx), input.move_x, accel, friction, max_spd);
    let vy = apply_axis_accel_friction(i64::from(body.vy), input.move_y, accel, friction, max_spd);

    let cand_vx = i32::try_from(vx).map_err(|_| PhysicsError::ArithmeticOverflow)?;
    let cand_vy = i32::try_from(vy).map_err(|_| PhysicsError::ArithmeticOverflow)?;
    let substeps =
        compute_substep_count(cand_vx, cand_vy, grid.tile_size_subpx, config.max_substeps)?;

    let mut st = SweepState {
        bx: i64::from(body.x),
        by: i64::from(body.y),
        bw: i64::from(body.w),
        bh: i64::from(body.h),
        vx,
        vy,
        x_stopped: false,
        y_stopped: false,
        hit_wall_left: false,
        hit_wall_right: false,
        hit_ceiling: false,
        grounded: false,
        landed_on_one_way: false,
        touching_hazard: grid.aabb_overlaps_kind(
            i64::from(body.x),
            i64::from(body.y),
            i64::from(body.w),
            i64::from(body.h),
            TileSolidity::Hazard,
        ),
        clamped_to_world: false,
    };

    for step_idx in 0..substeps {
        let dx = substep_delta(vx, step_idx, substeps);
        let dy = substep_delta(vy, step_idx, substeps);
        sweep_x(grid, &mut st, dx, config.clamp_to_world);
        sweep_y(grid, &mut st, dy, config.clamp_to_world, false);
        if grid.aabb_overlaps_kind(st.bx, st.by, st.bw, st.bh, TileSolidity::Hazard) {
            st.touching_hazard = true;
        }
    }

    let on_wall_left = st.hit_wall_left || grid.touching_solid_left(st.bx, st.by, st.bh);
    let on_wall_right = st.hit_wall_right || grid.touching_solid_right(st.bx, st.by, st.bw, st.bh);

    let next_x = i32::try_from(st.bx).map_err(|_| PhysicsError::ArithmeticOverflow)?;
    let next_y = i32::try_from(st.by).map_err(|_| PhysicsError::ArithmeticOverflow)?;
    let next_vx = i32::try_from(st.vx).map_err(|_| PhysicsError::ArithmeticOverflow)?;
    let next_vy = i32::try_from(st.vy).map_err(|_| PhysicsError::ArithmeticOverflow)?;

    body.x = next_x;
    body.y = next_y;
    body.vx = next_vx;
    body.vy = next_vy;
    body.coyote_ticks = 0;
    body.jump_buffer_ticks = 0;
    body.grounded = false;
    body.on_wall_left = on_wall_left;
    body.on_wall_right = on_wall_right;
    body.hit_ceiling = st.hit_ceiling;
    body.touching_hazard = st.touching_hazard;

    Ok(StepContacts {
        grounded: false,
        landed: false,
        jumped: false,
        on_wall_left,
        on_wall_right,
        hit_ceiling: st.hit_ceiling,
        landed_on_one_way: false,
        touching_hazard: st.touching_hazard,
        clamped_to_world: st.clamped_to_world,
        substeps_used: substeps,
    })
}
