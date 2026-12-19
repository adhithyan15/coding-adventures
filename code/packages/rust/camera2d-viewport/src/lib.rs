//! # Camera2D & Viewport (`ITEM-29a`)
//!
//! Pure, zero-ambient-authority (`"capabilities": []`), `#![forbid(unsafe_code)]`,
//! 100% pure integer `Q24.8` fixed-point (`SUBPX_PER_PX = 256`, zero `f32`/`f64`/`libm`),
//! zero-heap-allocation deterministic 2D camera, viewport culling, screen shake,
//! and multi-layer parallax scrolling crate.
//!
//! ## Coordinate System (`Q24.8`)
//!
//! ```text
//!   World space (Q24.8 subpixels, 256 subpx == 1 px)
//!   ┌────────────────────────────────────────────────────────────┐
//!   │  WorldBounds [min_x..max_x, min_y..max_y]                  │
//!   │    ┌──────────────────────────────────────┐                │
//!   │    │ Viewport (w_px x h_px)               │                │
//!   │    │   ┌──────────────┐                   │                │
//!   │    │   │   Deadzone   │◄── target + lookahead              │
//!   │    │   │  (centered)  │                   │                │
//!   │    │   └──────────────┘                   │                │
//!   │    └──────────────────────────────────────┘                │
//!   └────────────────────────────────────────────────────────────┘
//!         │
//!         ▼  div_euclid(SUBPX_PER_PX) + deterministic trauma shake
//!   pixel_origin() -> (origin_x_px, origin_y_px)
//!     ├──► tilemap2d / paint-batch-tiles: visible_tile_range(...)
//!     ├──► parallax layers: parallax_scroll_px(&ParallaxLayer)
//!     └──► sprite-oam: world_to_screen_px(wx, wy)
//! ```
//!
//! ## Subpixel Shimmer Prevention
//!
//! Both the camera viewport origin and sprite world coordinates snap to integer
//! pixels via Euclidean division (`div_euclid(SUBPX_PER_PX)`) before subtracting
//! `world_px - cam_origin_px`. That keeps foreground sprites and background tiles
//! pixel-locked during smooth fractional subpixel camera motion.
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** Declares `"capabilities": []` with
//!   zero OS, clock, filesystem, network, process, or threading access.
//! * **Zero Unsafe (`CAP002`):** Enforces `#![forbid(unsafe_code)]` and
//!   `#![deny(missing_docs)]` crate-wide.
//! * **Zero Floats / Zero `libm`:** Every coordinate, smoothing step, quadratic
//!   trauma curve, `SplitMix64` PRNG sample, tile cull, and parallax scroll uses
//!   checked or widening integer (`i64` / `u64`) arithmetic.
//! * **Bounded & Hostile-Input Hardened:** Rejects `0` or `> 4096` viewports,
//!   inverted/empty world bounds (`min >= max`), invalid smoothing fractions
//!   (`den == 0`, `den > 1024`, `num == 0`, `num > den`), negative deadzones or
//!   lookahead, zero tile sizes (`CWE-369`), zero parallax denominators, and
//!   inverted AABBs, with atomic rollback on every fallible mutator.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;

pub use capabilities::PureCapabilities;

use core::fmt;

/// Number of `Q24.8` fixed-point subpixels per pixel (`2^8 = 256`).
pub const SUBPX_PER_PX: i32 = 256;

/// Half of one pixel in `Q24.8` subpixels (`128`), used for exact half-viewport math.
const HALF_SUBPX_PER_PX: i64 = 128;

/// Maximum supported viewport width or height in pixels (`4096`, `CWE-400`).
pub const MAX_VIEWPORT_DIM: u16 = 4096;

/// Maximum supported smoothing fraction denominator (`1024`, `CWE-400`).
pub const MAX_SMOOTH_DEN: u16 = 1024;

/// Maximum screen-shake trauma value (`65_535`).
pub const MAX_TRAUMA: u16 = u16::MAX;

/// Maximum `Camera2D` struct footprint in bytes (`256`).
pub const MAX_CAMERA_BYTES: usize = 256;

/// SplitMix64 Weyl increment constant.
const SPLITMIX_GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;

/// Trauma normalization denominator (`65_535^2`) for quadratic intensity curve.
const TRAUMA_MAX_SQ: u64 = (MAX_TRAUMA as u64) * (MAX_TRAUMA as u64);

/// Failure modes for camera, viewport, tile culling, and parallax operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraError {
    /// Viewport width or height is `0` or exceeds [`MAX_VIEWPORT_DIM`].
    InvalidViewport,
    /// World bounds violate `min_x < max_x` or `min_y < max_y`.
    InvalidWorldBounds,
    /// Smoothing fraction violates `0 < smooth_den <= 1024` or `1 <= smooth_num <= smooth_den`.
    InvalidSmoothing,
    /// Deadzone subpixel dimension is negative.
    InvalidDeadzone,
    /// Lookahead subpixel magnitude is negative.
    InvalidLookahead,
    /// Tile width or height is `0`.
    InvalidTileSize,
    /// Parallax scroll denominator is `0`.
    InvalidParallaxDenominator,
    /// Query AABB violates `min_x <= max_x` or `min_y <= max_y`.
    InvalidAabb,
    /// Coordinate conversion exceeded `i32` `Q24.8` subpixel range.
    ArithmeticOverflow,
}

impl fmt::Display for CameraError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidViewport => write!(
                f,
                "viewport dimensions must be within 1..={MAX_VIEWPORT_DIM} pixels"
            ),
            Self::InvalidWorldBounds => {
                write!(f, "world bounds must satisfy min < max on both axes")
            }
            Self::InvalidSmoothing => write!(
                f,
                "smoothing fraction must satisfy 0 < den <= {MAX_SMOOTH_DEN} and 1 <= num <= den"
            ),
            Self::InvalidDeadzone => write!(f, "deadzone dimensions must be non-negative"),
            Self::InvalidLookahead => write!(f, "lookahead offsets must be non-negative"),
            Self::InvalidTileSize => write!(f, "tile width and height must be non-zero"),
            Self::InvalidParallaxDenominator => write!(f, "parallax denominator must be non-zero"),
            Self::InvalidAabb => write!(f, "AABB bounds must satisfy min <= max on both axes"),
            Self::ArithmeticOverflow => write!(f, "Q24.8 coordinate arithmetic overflow"),
        }
    }
}

impl std::error::Error for CameraError {}

// ---------------------------------------------------------------------------
// Warrant Contract Validators (matching code/specs/camera2d-viewport.warrant)
// ---------------------------------------------------------------------------

/// Validate a viewport dimension (`1..=MAX_VIEWPORT_DIM`) per the Warrant contract.
#[inline]
pub const fn validate_viewport_dim(dim: u16) -> Result<bool, CameraError> {
    if dim >= 1 && dim <= MAX_VIEWPORT_DIM {
        Ok(true)
    } else {
        Err(CameraError::InvalidViewport)
    }
}

/// Validate one world-bounds axis (`min_val < max_val`) per the Warrant contract.
#[inline]
pub const fn validate_world_bounds_axis(min_val: i32, max_val: i32) -> Result<bool, CameraError> {
    if min_val < max_val {
        Ok(true)
    } else {
        Err(CameraError::InvalidWorldBounds)
    }
}

/// Validate a smoothing fraction (`1 <= num <= den` and `1 <= den <= MAX_SMOOTH_DEN`).
#[inline]
pub const fn validate_smooth_fraction(num: u16, den: u16) -> Result<bool, CameraError> {
    if den >= 1 && den <= MAX_SMOOTH_DEN && num >= 1 && num <= den {
        Ok(true)
    } else {
        Err(CameraError::InvalidSmoothing)
    }
}

/// Validate a non-negative `Q24.8` subpixel dimension (`val >= 0`).
#[inline]
pub const fn validate_nonneg_subpx(val: i32) -> Result<bool, CameraError> {
    if val >= 0 {
        Ok(true)
    } else {
        Err(CameraError::InvalidDeadzone)
    }
}

/// Validate a non-zero tile dimension in pixels (`1..=u16::MAX`).
#[inline]
pub const fn validate_tile_size(size: u16) -> Result<bool, CameraError> {
    if size >= 1 {
        Ok(true)
    } else {
        Err(CameraError::InvalidTileSize)
    }
}

/// Validate a non-zero parallax denominator (`1..=u16::MAX`).
#[inline]
pub const fn validate_parallax_den(den: u16) -> Result<bool, CameraError> {
    if den >= 1 {
        Ok(true)
    } else {
        Err(CameraError::InvalidParallaxDenominator)
    }
}

// ---------------------------------------------------------------------------
// Q24.8 Fixed-Point Conversion Helpers
// ---------------------------------------------------------------------------

/// Convert whole pixels to `Q24.8` subpixels (`px * 256`), returning
/// [`CameraError::ArithmeticOverflow`] if outside `i32` range.
#[inline]
pub const fn px_to_subpx(px: i32) -> Result<i32, CameraError> {
    match px.checked_mul(SUBPX_PER_PX) {
        Some(v) => Ok(v),
        None => Err(CameraError::ArithmeticOverflow),
    }
}

/// Snap `Q24.8` subpixels to floor integer pixels via `div_euclid(SUBPX_PER_PX)`.
#[inline]
pub const fn subpx_to_px_floor(subpx: i32) -> i32 {
    subpx.div_euclid(SUBPX_PER_PX)
}

// ---------------------------------------------------------------------------
// Core Geometry & Configuration Types
// ---------------------------------------------------------------------------

/// Pixel dimensions of the camera's visible viewport.
///
/// Both `width_px` and `height_px` are bounded to `1..=MAX_VIEWPORT_DIM` (`4096`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewportRect {
    /// Viewport width in integer pixels (`1..=4096`).
    pub width_px: u16,
    /// Viewport height in integer pixels (`1..=4096`).
    pub height_px: u16,
}

impl ViewportRect {
    /// Construct and validate a [`ViewportRect`].
    #[inline]
    pub const fn new(width_px: u16, height_px: u16) -> Result<Self, CameraError> {
        let rect = Self {
            width_px,
            height_px,
        };
        match rect.validate() {
            Ok(()) => Ok(rect),
            Err(e) => Err(e),
        }
    }

    /// Re-validate viewport dimensions.
    #[inline]
    pub const fn validate(&self) -> Result<(), CameraError> {
        if let Err(e) = validate_viewport_dim(self.width_px) {
            return Err(e);
        }
        if let Err(e) = validate_viewport_dim(self.height_px) {
            return Err(e);
        }
        Ok(())
    }

    /// Viewport width in `Q24.8` subpixels.
    #[inline]
    pub const fn width_subpx(&self) -> Result<i32, CameraError> {
        if let Err(e) = self.validate() {
            return Err(e);
        }
        Ok((self.width_px as i32) * SUBPX_PER_PX)
    }

    /// Viewport height in `Q24.8` subpixels.
    #[inline]
    pub const fn height_subpx(&self) -> Result<i32, CameraError> {
        if let Err(e) = self.validate() {
            return Err(e);
        }
        Ok((self.height_px as i32) * SUBPX_PER_PX)
    }
}

/// Axis-aligned world bounds in `Q24.8` subpixels (`min < max` on both axes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldBounds {
    /// Minimum X coordinate in `Q24.8` subpixels.
    pub min_x: i32,
    /// Minimum Y coordinate in `Q24.8` subpixels.
    pub min_y: i32,
    /// Maximum X coordinate in `Q24.8` subpixels (`> min_x`).
    pub max_x: i32,
    /// Maximum Y coordinate in `Q24.8` subpixels (`> min_y`).
    pub max_y: i32,
}

impl WorldBounds {
    /// Construct and validate [`WorldBounds`] in `Q24.8` subpixels.
    #[inline]
    pub const fn new(min_x: i32, min_y: i32, max_x: i32, max_y: i32) -> Result<Self, CameraError> {
        let bounds = Self {
            min_x,
            min_y,
            max_x,
            max_y,
        };
        match bounds.validate() {
            Ok(()) => Ok(bounds),
            Err(e) => Err(e),
        }
    }

    /// Construct and validate [`WorldBounds`] from integer pixel limits.
    #[inline]
    pub const fn from_pixels(
        min_x_px: i32,
        min_y_px: i32,
        max_x_px: i32,
        max_y_px: i32,
    ) -> Result<Self, CameraError> {
        let min_x = match px_to_subpx(min_x_px) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        let min_y = match px_to_subpx(min_y_px) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        let max_x = match px_to_subpx(max_x_px) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        let max_y = match px_to_subpx(max_y_px) {
            Ok(v) => v,
            Err(e) => return Err(e),
        };
        Self::new(min_x, min_y, max_x, max_y)
    }

    /// Re-validate `min_x < max_x` and `min_y < max_y`.
    #[inline]
    pub const fn validate(&self) -> Result<(), CameraError> {
        if let Err(e) = validate_world_bounds_axis(self.min_x, self.max_x) {
            return Err(e);
        }
        if let Err(e) = validate_world_bounds_axis(self.min_y, self.max_y) {
            return Err(e);
        }
        Ok(())
    }

    /// Total horizontal span in `Q24.8` subpixels (widened to `i64` so `i32::MAX - i32::MIN` never overflows).
    #[inline]
    pub const fn width_subpx(&self) -> i64 {
        (self.max_x as i64) - (self.min_x as i64)
    }

    /// Total vertical span in `Q24.8` subpixels (widened to `i64` so `i32::MAX - i32::MIN` never overflows).
    #[inline]
    pub const fn height_subpx(&self) -> i64 {
        (self.max_y as i64) - (self.min_y as i64)
    }
}

/// Complete configuration for [`Camera2D`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CameraConfig {
    /// Viewport pixel dimensions.
    pub viewport: ViewportRect,
    /// Clamping bounds in `Q24.8` world subpixels.
    pub bounds: WorldBounds,
    /// Horizontal deadzone width in `Q24.8` subpixels (`>= 0`).
    pub deadzone_w_subpx: i32,
    /// Vertical deadzone height in `Q24.8` subpixels (`>= 0`).
    pub deadzone_h_subpx: i32,
    /// Horizontal lookahead lead distance in `Q24.8` subpixels (`>= 0`).
    pub lookahead_x_subpx: i32,
    /// Vertical lookahead lead distance in `Q24.8` subpixels (`>= 0`).
    pub lookahead_y_subpx: i32,
    /// Smoothing numerator (`1 <= smooth_num <= smooth_den`).
    pub smooth_num: u16,
    /// Smoothing denominator (`0 < smooth_den <= 1024`).
    pub smooth_den: u16,
    /// Maximum screen shake displacement in pixels at full trauma (`u16::MAX`).
    pub shake_max_px: u16,
    /// Trauma subtracted per [`Camera2D::step`] tick (`0..=65_535`).
    pub trauma_decay_per_tick: u16,
}

impl CameraConfig {
    /// Construct and validate a [`CameraConfig`].
    #[allow(clippy::too_many_arguments)]
    pub const fn new(
        viewport: ViewportRect,
        bounds: WorldBounds,
        deadzone_w_subpx: i32,
        deadzone_h_subpx: i32,
        lookahead_x_subpx: i32,
        lookahead_y_subpx: i32,
        smooth_num: u16,
        smooth_den: u16,
        shake_max_px: u16,
        trauma_decay_per_tick: u16,
    ) -> Result<Self, CameraError> {
        let cfg = Self {
            viewport,
            bounds,
            deadzone_w_subpx,
            deadzone_h_subpx,
            lookahead_x_subpx,
            lookahead_y_subpx,
            smooth_num,
            smooth_den,
            shake_max_px,
            trauma_decay_per_tick,
        };
        match cfg.validate() {
            Ok(()) => Ok(cfg),
            Err(e) => Err(e),
        }
    }

    /// Validate all fields of this [`CameraConfig`].
    pub const fn validate(&self) -> Result<(), CameraError> {
        if let Err(e) = self.viewport.validate() {
            return Err(e);
        }
        if let Err(e) = self.bounds.validate() {
            return Err(e);
        }
        if self.deadzone_w_subpx < 0 || self.deadzone_h_subpx < 0 {
            return Err(CameraError::InvalidDeadzone);
        }
        if self.lookahead_x_subpx < 0 || self.lookahead_y_subpx < 0 {
            return Err(CameraError::InvalidLookahead);
        }
        if let Err(e) = validate_smooth_fraction(self.smooth_num, self.smooth_den) {
            return Err(e);
        }
        Ok(())
    }
}

/// Clamped half-open visible tile index range `[min_tx..max_tx, min_ty..max_ty]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TileRange {
    /// First visible column (inclusive).
    pub min_tx: u32,
    /// Last visible column (exclusive, `>= min_tx`).
    pub max_tx: u32,
    /// First visible row (inclusive).
    pub min_ty: u32,
    /// Last visible row (exclusive, `>= min_ty`).
    pub max_ty: u32,
}

impl TileRange {
    /// Returns `true` when zero tiles intersect the visible viewport.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.min_tx >= self.max_tx || self.min_ty >= self.max_ty
    }

    /// Number of visible columns (`max_tx - min_tx`).
    #[inline]
    pub const fn cols(&self) -> u32 {
        self.max_tx.saturating_sub(self.min_tx)
    }

    /// Number of visible rows (`max_ty - min_ty`).
    #[inline]
    pub const fn rows(&self) -> u32 {
        self.max_ty.saturating_sub(self.min_ty)
    }

    /// Total visible tile count (`cols * rows`) in `u64` without overflow.
    #[inline]
    pub const fn tile_count(&self) -> u64 {
        (self.cols() as u64) * (self.rows() as u64)
    }
}

/// Rational parallax scroll specification with optional integer tile-wrap modulo.
///
/// Effective scroll on an axis is:
/// `scroll = (cam_origin_px * scroll_num) .div_euclid(scroll_den)`
/// optionally wrapped via `.rem_euclid(wrap_px)` when `wrap_px > 0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParallaxLayer {
    /// Horizontal parallax factor numerator.
    pub scroll_num_x: i32,
    /// Horizontal parallax factor denominator (`> 0`).
    pub scroll_den_x: u16,
    /// Vertical parallax factor numerator.
    pub scroll_num_y: i32,
    /// Vertical parallax factor denominator (`> 0`).
    pub scroll_den_y: u16,
    /// Optional horizontal wrap period in pixels (`0` disables wrapping).
    pub wrap_w_px: u32,
    /// Optional vertical wrap period in pixels (`0` disables wrapping).
    pub wrap_h_px: u32,
}

impl ParallaxLayer {
    /// Construct and validate a [`ParallaxLayer`].
    #[inline]
    pub const fn new(
        scroll_num_x: i32,
        scroll_den_x: u16,
        scroll_num_y: i32,
        scroll_den_y: u16,
        wrap_w_px: u32,
        wrap_h_px: u32,
    ) -> Result<Self, CameraError> {
        let layer = Self {
            scroll_num_x,
            scroll_den_x,
            scroll_num_y,
            scroll_den_y,
            wrap_w_px,
            wrap_h_px,
        };
        match layer.validate() {
            Ok(()) => Ok(layer),
            Err(e) => Err(e),
        }
    }

    /// Validate that both parallax denominators are non-zero.
    #[inline]
    pub const fn validate(&self) -> Result<(), CameraError> {
        if let Err(e) = validate_parallax_den(self.scroll_den_x) {
            return Err(e);
        }
        if let Err(e) = validate_parallax_den(self.scroll_den_y) {
            return Err(e);
        }
        Ok(())
    }

    /// Compute parallax scroll pixels from an arbitrary camera pixel origin `(cam_x_px, cam_y_px)`.
    ///
    /// Uses `i64` intermediate multiplication (`i32 * i32` is at most `2^62 < i64::MAX`)
    /// so even `(i32::MIN, i32::MAX)` coordinates never overflow.
    #[inline]
    pub const fn scroll_from_origin_px(
        &self,
        cam_origin_x_px: i32,
        cam_origin_y_px: i32,
    ) -> Result<(i64, i64), CameraError> {
        if let Err(e) = self.validate() {
            return Err(e);
        }
        let sx = scroll_axis(
            cam_origin_x_px,
            self.scroll_num_x,
            self.scroll_den_x,
            self.wrap_w_px,
        );
        let sy = scroll_axis(
            cam_origin_y_px,
            self.scroll_num_y,
            self.scroll_den_y,
            self.wrap_h_px,
        );
        Ok((sx, sy))
    }
}

/// Compute one parallax axis in `i64` without overflow.
#[inline]
const fn scroll_axis(cam_px: i32, num: i32, den: u16, wrap_px: u32) -> i64 {
    let prod = (cam_px as i64) * (num as i64);
    let scaled = prod.div_euclid(den as i64);
    if wrap_px > 0 {
        scaled.rem_euclid(wrap_px as i64)
    } else {
        scaled
    }
}

/// Clamp a camera center coordinate on one axis into `[world_min, world_max]`
/// accounting for the viewport half-extent.
///
/// When `world_span <= viewport_span`, returns the exact world midpoint
/// `(world_min + world_max).div_euclid(2)` so small rooms center cleanly.
#[inline]
const fn clamp_center_axis(
    candidate_center: i64,
    world_min: i32,
    world_max: i32,
    viewport_px: u16,
) -> i32 {
    let wmin = world_min as i64;
    let wmax = world_max as i64;
    let vp_subpx = (viewport_px as i64) * (SUBPX_PER_PX as i64);
    let world_span = wmax - wmin;
    if world_span <= vp_subpx {
        (wmin + wmax).div_euclid(2) as i32
    } else {
        let half_vp = (viewport_px as i64) * HALF_SUBPX_PER_PX;
        let min_c = wmin + half_vp;
        let max_c = wmax - half_vp;
        if candidate_center < min_c {
            min_c as i32
        } else if candidate_center > max_c {
            max_c as i32
        } else {
            candidate_center as i32
        }
    }
}

/// Apply symmetric/bounded deadzone around `cur_center` for `focus`.
#[inline]
const fn apply_deadzone_axis(cur_center: i64, focus: i64, deadzone_span: i32) -> i64 {
    let dz = deadzone_span as i64;
    let left_half = dz / 2;
    let right_half = dz - left_half;
    if focus < cur_center - left_half {
        focus + left_half
    } else if focus > cur_center + right_half {
        focus - right_half
    } else {
        cur_center
    }
}

/// Advance `cur` toward `desired` by rational fraction `num / den` (`1 <= num <= den`),
/// guaranteeing strict monotonic convergence of at least 1 subpixel when `cur != desired`.
#[inline]
const fn smooth_step_axis(cur: i64, desired: i64, num: u16, den: u16) -> i64 {
    let diff = desired - cur;
    if diff == 0 {
        return cur;
    }
    if num == den {
        return desired;
    }
    let mag = diff.abs();
    let scaled = (mag * (num as i64)) / (den as i64);
    let step = if scaled == 0 { 1 } else { scaled };
    if diff > 0 {
        cur + step
    } else {
        cur - step
    }
}

/// Advance internal SplitMix64 state and return a deterministic 64-bit output.
#[inline]
const fn splitmix64_next(state: &mut u64) -> u64 {
    *state = state.wrapping_add(SPLITMIX_GAMMA);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Deterministic `Q24.8` fixed-point 2D camera with deadzone, lookahead, smoothing,
/// world-bounds clamping, quadratic trauma screen shake, culling, and parallax.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Camera2D {
    config: CameraConfig,
    center_x_subpx: i32,
    center_y_subpx: i32,
    shake_x_subpx: i32,
    shake_y_subpx: i32,
    trauma: u16,
    rng_state: u64,
}

const _: () = assert!(core::mem::size_of::<Camera2D>() <= MAX_CAMERA_BYTES);

impl Camera2D {
    /// Create a new [`Camera2D`] centered within `config.bounds` and seeded for
    /// deterministic screen shake.
    pub const fn new(config: CameraConfig, seed: u64) -> Result<Self, CameraError> {
        if let Err(e) = config.validate() {
            return Err(e);
        }
        let cx = ((config.bounds.min_x as i64) + (config.bounds.max_x as i64)).div_euclid(2);
        let cy = ((config.bounds.min_y as i64) + (config.bounds.max_y as i64)).div_euclid(2);
        let center_x_subpx = clamp_center_axis(
            cx,
            config.bounds.min_x,
            config.bounds.max_x,
            config.viewport.width_px,
        );
        let center_y_subpx = clamp_center_axis(
            cy,
            config.bounds.min_y,
            config.bounds.max_y,
            config.viewport.height_px,
        );
        Ok(Self {
            config,
            center_x_subpx,
            center_y_subpx,
            shake_x_subpx: 0,
            shake_y_subpx: 0,
            trauma: 0,
            rng_state: seed,
        })
    }

    /// Borrow the active [`CameraConfig`].
    #[inline]
    pub const fn config(&self) -> &CameraConfig {
        &self.config
    }

    /// Atomically validate and replace the active [`CameraConfig`], re-clamping
    /// the camera center into the new world bounds.
    pub fn set_config(&mut self, config: CameraConfig) -> Result<(), CameraError> {
        config.validate()?;
        let next_x = clamp_center_axis(
            i64::from(self.center_x_subpx),
            config.bounds.min_x,
            config.bounds.max_x,
            config.viewport.width_px,
        );
        let next_y = clamp_center_axis(
            i64::from(self.center_y_subpx),
            config.bounds.min_y,
            config.bounds.max_y,
            config.viewport.height_px,
        );
        self.config = config;
        self.center_x_subpx = next_x;
        self.center_y_subpx = next_y;
        Ok(())
    }

    /// Current clamped logical camera center in `Q24.8` subpixels.
    #[inline]
    pub const fn center_subpx(&self) -> (i32, i32) {
        (self.center_x_subpx, self.center_y_subpx)
    }

    /// Current screen-shake trauma level (`0..=65_535`).
    #[inline]
    pub const fn trauma(&self) -> u16 {
        self.trauma
    }

    /// Current transient shake displacement in `Q24.8` subpixels.
    #[inline]
    pub const fn shake_offset_subpx(&self) -> (i32, i32) {
        (self.shake_x_subpx, self.shake_y_subpx)
    }

    /// Immediately snap the camera center to `(target_x_subpx, target_y_subpx)`
    /// (subject to world-bounds clamping) and clear any active screen shake.
    pub fn snap_to_target(&mut self, target_x_subpx: i32, target_y_subpx: i32) {
        self.center_x_subpx = clamp_center_axis(
            i64::from(target_x_subpx),
            self.config.bounds.min_x,
            self.config.bounds.max_x,
            self.config.viewport.width_px,
        );
        self.center_y_subpx = clamp_center_axis(
            i64::from(target_y_subpx),
            self.config.bounds.min_y,
            self.config.bounds.max_y,
            self.config.viewport.height_px,
        );
        self.shake_x_subpx = 0;
        self.shake_y_subpx = 0;
        self.trauma = 0;
    }

    /// Add screen-shake trauma saturating at [`MAX_TRAUMA`] (`65_535`).
    #[inline]
    pub fn add_trauma(&mut self, delta: u16) {
        self.trauma = self.trauma.saturating_add(delta);
    }

    /// Advance the camera by one deterministic simulation tick toward
    /// `(target_x_subpx, target_y_subpx)` with facing direction `(lookahead_dir_x, lookahead_dir_y)`.
    ///
    /// Order of operations:
    /// 1. Compute lookahead focus `target + dir.signum() * lookahead_subpx`.
    /// 2. Apply deadzone around the current camera center.
    /// 3. Clamp desired center to [`WorldBounds`] (centering if world < viewport).
    /// 4. Smoothly step toward clamped desired center by `smooth_num / smooth_den`.
    /// 5. Sample deterministic quadratic trauma shake via `SplitMix64` and decay trauma.
    pub fn step(
        &mut self,
        target_x_subpx: i32,
        target_y_subpx: i32,
        lookahead_dir_x: i8,
        lookahead_dir_y: i8,
    ) {
        let dir_x = i64::from(lookahead_dir_x.signum());
        let dir_y = i64::from(lookahead_dir_y.signum());
        let focus_x = i64::from(target_x_subpx) + dir_x * i64::from(self.config.lookahead_x_subpx);
        let focus_y = i64::from(target_y_subpx) + dir_y * i64::from(self.config.lookahead_y_subpx);

        let cur_x = i64::from(self.center_x_subpx);
        let cur_y = i64::from(self.center_y_subpx);

        let dz_x = apply_deadzone_axis(cur_x, focus_x, self.config.deadzone_w_subpx);
        let dz_y = apply_deadzone_axis(cur_y, focus_y, self.config.deadzone_h_subpx);

        let desired_x = i64::from(clamp_center_axis(
            dz_x,
            self.config.bounds.min_x,
            self.config.bounds.max_x,
            self.config.viewport.width_px,
        ));
        let desired_y = i64::from(clamp_center_axis(
            dz_y,
            self.config.bounds.min_y,
            self.config.bounds.max_y,
            self.config.viewport.height_px,
        ));

        let smoothed_x = smooth_step_axis(
            cur_x,
            desired_x,
            self.config.smooth_num,
            self.config.smooth_den,
        );
        let smoothed_y = smooth_step_axis(
            cur_y,
            desired_y,
            self.config.smooth_num,
            self.config.smooth_den,
        );

        self.center_x_subpx = clamp_center_axis(
            smoothed_x,
            self.config.bounds.min_x,
            self.config.bounds.max_x,
            self.config.viewport.width_px,
        );
        self.center_y_subpx = clamp_center_axis(
            smoothed_y,
            self.config.bounds.min_y,
            self.config.bounds.max_y,
            self.config.viewport.height_px,
        );

        // Quadratic trauma shake: amp_subpx = shake_max_px * 256 * (trauma^2 / 65535^2).
        if self.trauma > 0 && self.config.shake_max_px > 0 {
            let t = u64::from(self.trauma);
            let t_sq = t * t;
            let max_amp_subpx = u64::from(self.config.shake_max_px) * (SUBPX_PER_PX as u64);
            let amp_subpx = (max_amp_subpx * t_sq) / TRAUMA_MAX_SQ;
            if amp_subpx > 0 {
                let span = 2 * amp_subpx + 1;
                let rx = (splitmix64_next(&mut self.rng_state) % span) as i64 - amp_subpx as i64;
                let ry = (splitmix64_next(&mut self.rng_state) % span) as i64 - amp_subpx as i64;
                self.shake_x_subpx = rx as i32;
                self.shake_y_subpx = ry as i32;
            } else {
                self.shake_x_subpx = 0;
                self.shake_y_subpx = 0;
            }
        } else {
            self.shake_x_subpx = 0;
            self.shake_y_subpx = 0;
        }

        self.trauma = self
            .trauma
            .saturating_sub(self.config.trauma_decay_per_tick);
    }

    /// Unshaken snapped integer pixel top-left origin of the viewport.
    #[inline]
    pub const fn unshaken_pixel_origin(&self) -> (i32, i32) {
        let ox = (self.center_x_subpx as i64)
            - (self.config.viewport.width_px as i64) * HALF_SUBPX_PER_PX;
        let oy = (self.center_y_subpx as i64)
            - (self.config.viewport.height_px as i64) * HALF_SUBPX_PER_PX;
        (
            ox.div_euclid(SUBPX_PER_PX as i64) as i32,
            oy.div_euclid(SUBPX_PER_PX as i64) as i32,
        )
    }

    /// Snapped integer pixel top-left origin of the viewport, including active screen shake.
    #[inline]
    pub const fn pixel_origin(&self) -> (i32, i32) {
        let ox = (self.center_x_subpx as i64)
            - (self.config.viewport.width_px as i64) * HALF_SUBPX_PER_PX
            + (self.shake_x_subpx as i64);
        let oy = (self.center_y_subpx as i64)
            - (self.config.viewport.height_px as i64) * HALF_SUBPX_PER_PX
            + (self.shake_y_subpx as i64);
        (
            ox.div_euclid(SUBPX_PER_PX as i64) as i32,
            oy.div_euclid(SUBPX_PER_PX as i64) as i32,
        )
    }

    /// Convert world `Q24.8` subpixels to snapped screen pixel coordinates.
    ///
    /// Snaps the world coordinate via `div_euclid(SUBPX_PER_PX)` before subtracting
    /// [`Self::pixel_origin`] so sprites and tiles never suffer relative subpixel shimmer.
    #[inline]
    pub const fn world_to_screen_px(&self, world_x_subpx: i32, world_y_subpx: i32) -> (i32, i32) {
        let (ox_px, oy_px) = self.pixel_origin();
        let wx_px = (world_x_subpx as i64).div_euclid(SUBPX_PER_PX as i64);
        let wy_px = (world_y_subpx as i64).div_euclid(SUBPX_PER_PX as i64);
        ((wx_px - ox_px as i64) as i32, (wy_px - oy_px as i64) as i32)
    }

    /// Convert screen pixel coordinates back into pixel-aligned world `Q24.8` subpixels.
    ///
    /// Returns [`CameraError::ArithmeticOverflow`] if the resulting `Q24.8` coordinate
    /// lies outside `[i32::MIN, i32::MAX]`.
    #[inline]
    pub const fn screen_to_world_subpx(
        &self,
        screen_x_px: i32,
        screen_y_px: i32,
    ) -> Result<(i32, i32), CameraError> {
        let (ox_px, oy_px) = self.pixel_origin();
        let wx_subpx = ((ox_px as i64) + (screen_x_px as i64)) * (SUBPX_PER_PX as i64);
        let wy_subpx = ((oy_px as i64) + (screen_y_px as i64)) * (SUBPX_PER_PX as i64);
        if wx_subpx < (i32::MIN as i64)
            || wx_subpx > (i32::MAX as i64)
            || wy_subpx < (i32::MIN as i64)
            || wy_subpx > (i32::MAX as i64)
        {
            return Err(CameraError::ArithmeticOverflow);
        }
        Ok((wx_subpx as i32, wy_subpx as i32))
    }

    /// Compute the clamped half-open visible tile index range `[min_tx..max_tx, min_ty..max_ty]`
    /// for a tilemap with tile size `tile_w_px x tile_h_px` and grid size `grid_w x grid_h`,
    /// expanded by `pad_tiles` on all four sides before clamping to `[0..grid_w, 0..grid_h]`.
    pub const fn visible_tile_range(
        &self,
        tile_w_px: u16,
        tile_h_px: u16,
        grid_w: u32,
        grid_h: u32,
        pad_tiles: u16,
    ) -> Result<TileRange, CameraError> {
        if let Err(e) = validate_tile_size(tile_w_px) {
            return Err(e);
        }
        if let Err(e) = validate_tile_size(tile_h_px) {
            return Err(e);
        }
        let (ox_px, oy_px) = self.pixel_origin();
        let (min_tx, max_tx) = cull_axis_range(
            ox_px,
            self.config.viewport.width_px,
            tile_w_px,
            grid_w,
            pad_tiles,
        );
        let (min_ty, max_ty) = cull_axis_range(
            oy_px,
            self.config.viewport.height_px,
            tile_h_px,
            grid_h,
            pad_tiles,
        );
        Ok(TileRange {
            min_tx,
            max_tx,
            min_ty,
            max_ty,
        })
    }

    /// Compute parallax scroll offset in pixels for `layer` at the current camera origin.
    #[inline]
    pub const fn parallax_scroll_px(
        &self,
        layer: &ParallaxLayer,
    ) -> Result<(i64, i64), CameraError> {
        let (ox_px, oy_px) = self.pixel_origin();
        layer.scroll_from_origin_px(ox_px, oy_px)
    }

    /// Return `true` if the half-open `Q24.8` AABB `[min_x..max_x, min_y..max_y)`
    /// intersects the current snapped viewport rectangle.
    ///
    /// Returns [`CameraError::InvalidAabb`] if `min_x > max_x` or `min_y > max_y`.
    #[inline]
    pub const fn is_aabb_visible(
        &self,
        min_x_subpx: i32,
        min_y_subpx: i32,
        max_x_subpx: i32,
        max_y_subpx: i32,
    ) -> Result<bool, CameraError> {
        if min_x_subpx > max_x_subpx || min_y_subpx > max_y_subpx {
            return Err(CameraError::InvalidAabb);
        }
        let (ox_px, oy_px) = self.pixel_origin();
        let vp_min_x = (ox_px as i64) * (SUBPX_PER_PX as i64);
        let vp_min_y = (oy_px as i64) * (SUBPX_PER_PX as i64);
        let vp_max_x = vp_min_x + (self.config.viewport.width_px as i64) * (SUBPX_PER_PX as i64);
        let vp_max_y = vp_min_y + (self.config.viewport.height_px as i64) * (SUBPX_PER_PX as i64);

        let vis = (max_x_subpx as i64) > vp_min_x
            && (min_x_subpx as i64) < vp_max_x
            && (max_y_subpx as i64) > vp_min_y
            && (min_y_subpx as i64) < vp_max_y;
        Ok(vis)
    }
}

/// Compute clamped half-open tile range `[min_t..max_t]` on one axis.
#[inline]
const fn cull_axis_range(
    origin_px: i32,
    viewport_px: u16,
    tile_px: u16,
    grid_dim: u32,
    pad_tiles: u16,
) -> (u32, u32) {
    if grid_dim == 0 {
        return (0, 0);
    }
    let ox = origin_px as i64;
    let vw = viewport_px as i64;
    let tw = tile_px as i64;
    let pad = pad_tiles as i64;
    let limit = grid_dim as i64;

    let first_t = ox.div_euclid(tw) - pad;
    let last_inclusive_px = ox + vw - 1;
    let end_t = last_inclusive_px.div_euclid(tw) + 1 + pad;

    let min_t = clamp_i64_to_u32(first_t, limit);
    let max_t = clamp_i64_to_u32(end_t, limit);
    if min_t > max_t {
        (max_t, max_t)
    } else {
        (min_t, max_t)
    }
}

#[inline]
const fn clamp_i64_to_u32(val: i64, max_limit: i64) -> u32 {
    if val <= 0 {
        0
    } else if val >= max_limit {
        max_limit as u32
    } else {
        val as u32
    }
}
