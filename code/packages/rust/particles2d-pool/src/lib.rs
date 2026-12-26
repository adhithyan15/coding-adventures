//! # Pure-Integer / `Q24.8` Fixed-Point 2D Particle Emitter & Pre-Allocated Pool (`particles2d-pool`, `ITEM-38`)
//!
//! Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`,
//! 100% pure integer / `Q24.8` fixed-point (zero `f32`, zero `f64`, zero `libm`),
//! zero-heap-allocation hot-path 2D particle emitter and bounded pre-allocated pool.
//!
//! ## Architectural Overview
//!
//! ```text
//!   ParticlePool::new(capacity in 1..=4096, policy)
//!     ├── slots:      Vec<PoolSlot>   (fixed length `capacity`, allocated once)
//!     ├── free_stack: Vec<u16>        (pre-allocated free indices `0..capacity`)
//!     └── active list: head <-> ... <-> tail (intrusive FIFO birth-order list)
//!
//!   Hot Paths (0 B heap allocation):
//!     ├── emit_burst(&EmitterSpec, seed: u64)
//!     │     ├── validates spec atomically (CWE-20)
//!     │     ├── local SplitMix64 PRNG (zero global state)
//!     │     └── DropNew (discard on full) | OverwriteOldest (evict `head` in O(1))
//!     ├── step(gravity_y_q8, drag_shift)
//!     │     ├── validates drag_shift <= 8 atomically
//!     │     ├── saturating gravity + symmetric integer drag + saturating Euler pos
//!     │     ├── decrements ttl_ticks & recycles expired (`ttl == 0`) to free_stack
//!     │     └── computes integer RGBA32 lerp: (t * end + (max - t) * start) / max
//!     ├── clear()              -> resets active list & free_stack in 0 B alloc
//!     ├── snapshot_particles() -> copies live snapshots in canonical birth order
//!     └── state_digest()       -> SHA-256 over config + live particles via Sha256Hasher
//! ```
//!
//! ## `Q24.8` Fixed-Point & Integer Drag Semantics
//!
//! One logical pixel equals [`Q8_ONE`] (`256 = 1 << 8`) fixed-point units:
//! * Position `pos_x_q8 = 2560` corresponds to `10.0` pixels (`pos_x_q8 >> 8 == 10`).
//! * Velocity `vel_y_q8 = -384` moves `-1.5` pixels per tick.
//! * `drag_shift` in `0..=MAX_DRAG_SHIFT` (`8`) applies symmetric integer damping:
//!
//! | `drag_shift` | Divisor (`2^shift`) | Per-Tick Velocity Update | Effect |
//! |---:|---:|---|---|
//! | `0` | none | `v` (unchanged) | Zero drag (pure ballistic motion) |
//! | `1` | `2` | `v - (v / 2)` | 50% damping per tick |
//! | `2` | `4` | `v - (v / 4)` | 25% damping per tick |
//! | `4` | `16` | `v - (v / 16)` | 6.25% damping per tick |
//! | `8` | `256` | `v - (v / 256)` | ~0.39% gentle air drag |
//!
//! Using signed division toward zero (`v / (1 << drag_shift)`) for `drag_shift >= 1`
//! guarantees exact symmetry between positive and negative velocities (`+v` and `-v`)
//! and never overflows or divides by zero (`CWE-190` / `CWE-369`).
//!
//! ## Overflow Policy Truth Table
//!
//! | Pool State | `OverflowPolicy::DropNew` | `OverflowPolicy::OverwriteOldest` |
//! |---|---|---|
//! | `live < capacity` | Allocates from `free_stack`, appends at `tail` | Allocates from `free_stack`, appends at `tail` |
//! | `live == capacity` | Drops new particle, increments `dropped` | Evicts `head` (oldest), reuses slot at `tail`, increments `overwritten` |
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** `"capabilities": []` in
//!   `required_capabilities.json`; zero filesystem, network, clock, process,
//!   environment, or threading access.
//! * **Zero Unsafe & Zero Floats (`CAP002`):** `#![forbid(unsafe_code)]`,
//!   `#![deny(missing_docs)]`, zero `f32`/`f64`/`libm`.
//! * **Zero-Allocation Hot Path (`VER07`):** Only [`ParticlePool::new`] allocates.
//!   `emit_burst`, `step`, `clear`, `snapshot_particles`, and `state_digest` perform
//!   **0 B** of heap allocation.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::fmt;

use coding_adventures_sha256::Sha256Hasher;

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;

pub use capabilities::PureCapabilities;

// ---------------------------------------------------------------------------
// Public Constants
// ---------------------------------------------------------------------------

/// Maximum particle capacity permitted for a [`ParticlePool`] (`4_096`, `CWE-400`).
pub const MAX_PARTICLES: usize = 4_096;

/// Maximum particles emitted by a single [`ParticlePool::emit_burst`] call (`256`, `CWE-400`).
pub const MAX_BURST: u16 = 256;

/// Maximum permitted `drag_shift` exponent (`8`, corresponding to `1 / 256` damping).
pub const MAX_DRAG_SHIFT: u8 = 8;

/// Bit shift for `Q24.8` fixed-point representation (`8` fractional bits).
pub const Q8_SHIFT: u32 = 8;

/// Fixed-point unit `1.0` in `Q24.8` (`256`).
pub const Q8_ONE: i32 = 1 << Q8_SHIFT;

/// Sentinel slot index representing an empty intrusive link (`u16::MAX > MAX_PARTICLES`).
const NONE_SLOT: u16 = u16::MAX;

/// Domain separation prefix hashed into [`ParticlePool::state_digest`].
const STATE_DIGEST_DOMAIN: &[u8] = b"P2D-STATE-V1\0";

/// Exact `Q14` (`16_384 = 1.0`) 256-entry integer unit-circle table `(cos_q14, sin_q14)`.
///
/// Cardinal axes (`0`, `64`, `128`, `192`) are exact (`±16_384`, `0`), and every entry
/// fits cleanly in `i16` without overflow. Zero floating-point arithmetic occurs at runtime.
const UNIT_CIRCLE_Q14: [(i16, i16); 256] = [
    (16384, 0),
    (16379, 402),
    (16364, 804),
    (16340, 1205),
    (16305, 1606),
    (16261, 2006),
    (16207, 2404),
    (16143, 2801),
    (16069, 3196),
    (15986, 3590),
    (15893, 3981),
    (15791, 4370),
    (15679, 4756),
    (15557, 5139),
    (15426, 5520),
    (15286, 5897),
    (15137, 6270),
    (14978, 6639),
    (14811, 7005),
    (14635, 7366),
    (14449, 7723),
    (14256, 8076),
    (14053, 8423),
    (13842, 8765),
    (13623, 9102),
    (13395, 9434),
    (13160, 9760),
    (12916, 10080),
    (12665, 10394),
    (12406, 10702),
    (12140, 11003),
    (11866, 11297),
    (11585, 11585),
    (11297, 11866),
    (11003, 12140),
    (10702, 12406),
    (10394, 12665),
    (10080, 12916),
    (9760, 13160),
    (9434, 13395),
    (9102, 13623),
    (8765, 13842),
    (8423, 14053),
    (8076, 14256),
    (7723, 14449),
    (7366, 14635),
    (7005, 14811),
    (6639, 14978),
    (6270, 15137),
    (5897, 15286),
    (5520, 15426),
    (5139, 15557),
    (4756, 15679),
    (4370, 15791),
    (3981, 15893),
    (3590, 15986),
    (3196, 16069),
    (2801, 16143),
    (2404, 16207),
    (2006, 16261),
    (1606, 16305),
    (1205, 16340),
    (804, 16364),
    (402, 16379),
    (0, 16384),
    (-402, 16379),
    (-804, 16364),
    (-1205, 16340),
    (-1606, 16305),
    (-2006, 16261),
    (-2404, 16207),
    (-2801, 16143),
    (-3196, 16069),
    (-3590, 15986),
    (-3981, 15893),
    (-4370, 15791),
    (-4756, 15679),
    (-5139, 15557),
    (-5520, 15426),
    (-5897, 15286),
    (-6270, 15137),
    (-6639, 14978),
    (-7005, 14811),
    (-7366, 14635),
    (-7723, 14449),
    (-8076, 14256),
    (-8423, 14053),
    (-8765, 13842),
    (-9102, 13623),
    (-9434, 13395),
    (-9760, 13160),
    (-10080, 12916),
    (-10394, 12665),
    (-10702, 12406),
    (-11003, 12140),
    (-11297, 11866),
    (-11585, 11585),
    (-11866, 11297),
    (-12140, 11003),
    (-12406, 10702),
    (-12665, 10394),
    (-12916, 10080),
    (-13160, 9760),
    (-13395, 9434),
    (-13623, 9102),
    (-13842, 8765),
    (-14053, 8423),
    (-14256, 8076),
    (-14449, 7723),
    (-14635, 7366),
    (-14811, 7005),
    (-14978, 6639),
    (-15137, 6270),
    (-15286, 5897),
    (-15426, 5520),
    (-15557, 5139),
    (-15679, 4756),
    (-15791, 4370),
    (-15893, 3981),
    (-15986, 3590),
    (-16069, 3196),
    (-16143, 2801),
    (-16207, 2404),
    (-16261, 2006),
    (-16305, 1606),
    (-16340, 1205),
    (-16364, 804),
    (-16379, 402),
    (-16384, 0),
    (-16379, -402),
    (-16364, -804),
    (-16340, -1205),
    (-16305, -1606),
    (-16261, -2006),
    (-16207, -2404),
    (-16143, -2801),
    (-16069, -3196),
    (-15986, -3590),
    (-15893, -3981),
    (-15791, -4370),
    (-15679, -4756),
    (-15557, -5139),
    (-15426, -5520),
    (-15286, -5897),
    (-15137, -6270),
    (-14978, -6639),
    (-14811, -7005),
    (-14635, -7366),
    (-14449, -7723),
    (-14256, -8076),
    (-14053, -8423),
    (-13842, -8765),
    (-13623, -9102),
    (-13395, -9434),
    (-13160, -9760),
    (-12916, -10080),
    (-12665, -10394),
    (-12406, -10702),
    (-12140, -11003),
    (-11866, -11297),
    (-11585, -11585),
    (-11297, -11866),
    (-11003, -12140),
    (-10702, -12406),
    (-10394, -12665),
    (-10080, -12916),
    (-9760, -13160),
    (-9434, -13395),
    (-9102, -13623),
    (-8765, -13842),
    (-8423, -14053),
    (-8076, -14256),
    (-7723, -14449),
    (-7366, -14635),
    (-7005, -14811),
    (-6639, -14978),
    (-6270, -15137),
    (-5897, -15286),
    (-5520, -15426),
    (-5139, -15557),
    (-4756, -15679),
    (-4370, -15791),
    (-3981, -15893),
    (-3590, -15986),
    (-3196, -16069),
    (-2801, -16143),
    (-2404, -16207),
    (-2006, -16261),
    (-1606, -16305),
    (-1205, -16340),
    (-804, -16364),
    (-402, -16379),
    (0, -16384),
    (402, -16379),
    (804, -16364),
    (1205, -16340),
    (1606, -16305),
    (2006, -16261),
    (2404, -16207),
    (2801, -16143),
    (3196, -16069),
    (3590, -15986),
    (3981, -15893),
    (4370, -15791),
    (4756, -15679),
    (5139, -15557),
    (5520, -15426),
    (5897, -15286),
    (6270, -15137),
    (6639, -14978),
    (7005, -14811),
    (7366, -14635),
    (7723, -14449),
    (8076, -14256),
    (8423, -14053),
    (8765, -13842),
    (9102, -13623),
    (9434, -13395),
    (9760, -13160),
    (10080, -12916),
    (10394, -12665),
    (10702, -12406),
    (11003, -12140),
    (11297, -11866),
    (11585, -11585),
    (11866, -11297),
    (12140, -11003),
    (12406, -10702),
    (12665, -10394),
    (12916, -10080),
    (13160, -9760),
    (13395, -9434),
    (13623, -9102),
    (13842, -8765),
    (14053, -8423),
    (14256, -8076),
    (14449, -7723),
    (14635, -7366),
    (14811, -7005),
    (14978, -6639),
    (15137, -6270),
    (15286, -5897),
    (15426, -5520),
    (15557, -5139),
    (15679, -4756),
    (15791, -4370),
    (15893, -3981),
    (15986, -3590),
    (16069, -3196),
    (16143, -2801),
    (16207, -2404),
    (16261, -2006),
    (16305, -1606),
    (16340, -1205),
    (16364, -804),
    (16379, -402),
];

// ---------------------------------------------------------------------------
// Error Type
// ---------------------------------------------------------------------------

/// Errors returned by `particles2d-pool` constructors, validators, emitters, and steppers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParticleError {
    /// Pool capacity was `0` or exceeded [`MAX_PARTICLES`] (`4_096`).
    InvalidCapacity,
    /// Burst emission `count` exceeded [`MAX_BURST`] (`256`).
    InvalidBurstCount,
    /// Lifetime range violated `ttl_min >= 1 && ttl_min <= ttl_max`.
    InvalidTtlRange,
    /// Speed range violated `speed_min_q8 <= speed_max_q8`.
    InvalidSpeedRange,
    /// Drag shift exceeded [`MAX_DRAG_SHIFT`] (`8`).
    InvalidDragShift,
}

impl fmt::Display for ParticleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCapacity => {
                write!(f, "pool capacity must be within 1..={MAX_PARTICLES}")
            }
            Self::InvalidBurstCount => {
                write!(f, "burst count must be within 0..={MAX_BURST}")
            }
            Self::InvalidTtlRange => {
                write!(f, "TTL range must satisfy 1 <= ttl_min <= ttl_max")
            }
            Self::InvalidSpeedRange => {
                write!(f, "speed range must satisfy speed_min_q8 <= speed_max_q8")
            }
            Self::InvalidDragShift => {
                write!(f, "drag_shift must be within 0..={MAX_DRAG_SHIFT}")
            }
        }
    }
}

impl std::error::Error for ParticleError {}

// ---------------------------------------------------------------------------
// Warrant Contract Scalar Validators (VER04m)
// ---------------------------------------------------------------------------

/// Validate pool capacity against `1..=MAX_PARTICLES` (`4_096`).
#[inline]
pub const fn validate_capacity(capacity: usize) -> Result<bool, ParticleError> {
    if capacity == 0 || capacity > MAX_PARTICLES {
        Err(ParticleError::InvalidCapacity)
    } else {
        Ok(true)
    }
}

/// Validate burst emission count against `0..=MAX_BURST` (`256`).
#[inline]
pub const fn validate_burst_count(count: u16) -> Result<bool, ParticleError> {
    if count > MAX_BURST {
        Err(ParticleError::InvalidBurstCount)
    } else {
        Ok(true)
    }
}

/// Validate particle lifetime bounds (`ttl_min >= 1 && ttl_min <= ttl_max`).
#[inline]
pub const fn validate_ttl_range(ttl_min: u16, ttl_max: u16) -> Result<bool, ParticleError> {
    if ttl_min == 0 || ttl_min > ttl_max {
        Err(ParticleError::InvalidTtlRange)
    } else {
        Ok(true)
    }
}

/// Validate signed `Q24.8` speed bounds (`speed_min_q8 <= speed_max_q8`).
#[inline]
pub const fn validate_speed_range(
    speed_min_q8: i32,
    speed_max_q8: i32,
) -> Result<bool, ParticleError> {
    if speed_min_q8 > speed_max_q8 {
        Err(ParticleError::InvalidSpeedRange)
    } else {
        Ok(true)
    }
}

/// Validate velocity drag shift against `0..=MAX_DRAG_SHIFT` (`8`).
#[inline]
pub const fn validate_drag_shift(drag_shift: u8) -> Result<bool, ParticleError> {
    if drag_shift > MAX_DRAG_SHIFT {
        Err(ParticleError::InvalidDragShift)
    } else {
        Ok(true)
    }
}

// ---------------------------------------------------------------------------
// Pure Integer Color Lerp & Fixed-Point Helpers
// ---------------------------------------------------------------------------

/// Compute pure-integer per-channel RGBA32 linear interpolation:
/// `(t * end + (max - t) * start) / max` for each of `R`, `G`, `B`, `A`.
///
/// * When `elapsed == 0`, returns `start_rgba` identically.
/// * When `elapsed >= max_ttl` or `max_ttl == 0`, returns `end_rgba` cleanly
///   with zero division-by-zero (`CWE-369`).
/// * Intermediate sums never exceed `65_535 * 255 = 16_711_425`, fitting in `u32`
///   without overflow (`CWE-190`).
#[inline]
pub const fn lerp_rgba32(start_rgba: u32, end_rgba: u32, elapsed: u16, max_ttl: u16) -> u32 {
    if max_ttl == 0 || elapsed >= max_ttl {
        return end_rgba;
    }
    let t = elapsed as u32;
    let max = max_ttl as u32;
    let inv = max - t;

    let sr = (start_rgba >> 24) & 0xFF;
    let sg = (start_rgba >> 16) & 0xFF;
    let sb = (start_rgba >> 8) & 0xFF;
    let sa = start_rgba & 0xFF;

    let er = (end_rgba >> 24) & 0xFF;
    let eg = (end_rgba >> 16) & 0xFF;
    let eb = (end_rgba >> 8) & 0xFF;
    let ea = end_rgba & 0xFF;

    let r = (t * er + inv * sr) / max;
    let g = (t * eg + inv * sg) / max;
    let b = (t * eb + inv * sb) / max;
    let a = (t * ea + inv * sa) / max;

    (r << 24) | (g << 16) | (b << 8) | a
}

/// Scale a `Q24.8` integer value by a `Q14` unit-circle component (`-16_384..=16_384`),
/// saturating cleanly to `i32::MIN..=i32::MAX` (`CWE-190` safe).
#[inline]
const fn scale_q14(value_q8: i32, trig_q14: i16) -> i32 {
    let prod = (value_q8 as i64) * (trig_q14 as i64);
    let scaled = prod / 16_384;
    if scaled > i32::MAX as i64 {
        i32::MAX
    } else if scaled < i32::MIN as i64 {
        i32::MIN
    } else {
        scaled as i32
    }
}

/// Deterministic local SplitMix64 PRNG (zero global state).
#[derive(Debug, Clone, Copy)]
struct SplitMix64(u64);

impl SplitMix64 {
    #[inline]
    const fn new(seed: u64) -> Self {
        Self(seed)
    }

    #[inline]
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    #[inline]
    fn next_u8(&mut self) -> u8 {
        (self.next_u64() >> 56) as u8
    }

    #[inline]
    fn sample_i32_range(&mut self, min_val: i32, max_val: i32) -> i32 {
        let span = ((max_val as i64) - (min_val as i64)) as u64;
        let r = self.next_u64();
        let offset = match span.checked_add(1) {
            Some(width) => r % width,
            None => r,
        };
        ((min_val as i64) + (offset as i64)) as i32
    }

    #[inline]
    fn sample_u16_range(&mut self, min_val: u16, max_val: u16) -> u16 {
        let span = (max_val - min_val) as u64;
        let width = span + 1;
        let offset = self.next_u64() % width;
        min_val + (offset as u16)
    }
}

// ---------------------------------------------------------------------------
// Public Domain Types
// ---------------------------------------------------------------------------

/// Pool saturation policy when [`ParticlePool::emit_burst`] reaches `capacity`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverflowPolicy {
    /// Discard newly emitted particles once the pool is full.
    DropNew,
    /// Evict the oldest live particle in O(1) to admit each new particle.
    OverwriteOldest,
}

/// Pure-integer / `Q24.8` fixed-point particle record stored in [`ParticlePool`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Particle {
    /// Horizontal position in `Q24.8` fixed-point pixels.
    pub pos_x_q8: i32,
    /// Vertical position in `Q24.8` fixed-point pixels.
    pub pos_y_q8: i32,
    /// Horizontal velocity in `Q24.8` fixed-point pixels per tick.
    pub vel_x_q8: i32,
    /// Vertical velocity in `Q24.8` fixed-point pixels per tick.
    pub vel_y_q8: i32,
    /// Remaining lifetime in simulation ticks.
    pub ttl_ticks: u16,
    /// Initial lifetime assigned at spawn (used for RGBA32 interpolation).
    pub max_ttl_ticks: u16,
    /// Nominal particle render size in whole pixels.
    pub size_px: u8,
    /// Initial RGBA32 color at spawn (`0xRR_GG_BB_AA`).
    pub color_start_rgba: u32,
    /// Final RGBA32 color at end of life (`0xRR_GG_BB_AA`).
    pub color_end_rgba: u32,
    /// Caller-defined particle kind tag.
    pub kind: u8,
    /// Deterministic per-particle tag derived from the burst PRNG stream.
    pub seed_tag: u16,
}

impl Particle {
    /// Return the particle's current integer-truncated X coordinate in whole pixels (`pos_x_q8 >> 8`).
    #[inline]
    pub const fn pos_x_px(&self) -> i32 {
        self.pos_x_q8 >> Q8_SHIFT
    }

    /// Return the particle's current integer-truncated Y coordinate in whole pixels (`pos_y_q8 >> 8`).
    #[inline]
    pub const fn pos_y_px(&self) -> i32 {
        self.pos_y_q8 >> Q8_SHIFT
    }

    /// Compute the pure-integer interpolated RGBA32 color for the particle's current age.
    #[inline]
    pub const fn interpolated_color_rgba(&self) -> u32 {
        let elapsed = self.max_ttl_ticks.saturating_sub(self.ttl_ticks);
        lerp_rgba32(
            self.color_start_rgba,
            self.color_end_rgba,
            elapsed,
            self.max_ttl_ticks,
        )
    }
}

/// Deterministic emitter configuration for [`ParticlePool::emit_burst`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EmitterSpec {
    /// Emission origin X in `Q24.8` fixed-point pixels.
    pub origin_x_q8: i32,
    /// Emission origin Y in `Q24.8` fixed-point pixels.
    pub origin_y_q8: i32,
    /// Number of particles to emit in this burst (`0..=MAX_BURST`).
    pub count: u16,
    /// Minimum initial speed in `Q24.8` fixed-point pixels per tick.
    pub speed_min_q8: i32,
    /// Maximum initial speed in `Q24.8` fixed-point pixels per tick.
    pub speed_max_q8: i32,
    /// Default vertical acceleration (gravity) in `Q24.8` per tick (`+Y` downward).
    pub gravity_y_q8: i32,
    /// Default velocity damping right-shift (`0..=MAX_DRAG_SHIFT`, `0` = no drag).
    pub drag_shift: u8,
    /// Minimum particle lifetime in ticks (`>= 1`).
    pub ttl_min: u16,
    /// Maximum particle lifetime in ticks (`>= ttl_min`).
    pub ttl_max: u16,
    /// Particle render size in pixels.
    pub size_px: u8,
    /// Initial RGBA32 color (`0xRR_GG_BB_AA`).
    pub color_start_rgba: u32,
    /// Final RGBA32 color (`0xRR_GG_BB_AA`).
    pub color_end_rgba: u32,
    /// Caller-defined particle kind tag.
    pub kind: u8,
    /// Angle bitmask applied to the 256-entry unit-circle table (`0xFF` = full 360°, `0x00` = +X ray).
    pub spread_mask: u8,
}

impl EmitterSpec {
    /// Validate all fields of this emitter specification without side effects.
    #[inline]
    pub const fn validate(&self) -> Result<(), ParticleError> {
        if let Err(err) = validate_burst_count(self.count) {
            return Err(err);
        }
        if let Err(err) = validate_ttl_range(self.ttl_min, self.ttl_max) {
            return Err(err);
        }
        if let Err(err) = validate_speed_range(self.speed_min_q8, self.speed_max_q8) {
            return Err(err);
        }
        if let Err(err) = validate_drag_shift(self.drag_shift) {
            return Err(err);
        }
        Ok(())
    }
}

/// Zero-allocation snapshot record copied out by [`ParticlePool::snapshot_particles`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ParticleSnapshot {
    /// Horizontal position in `Q24.8` fixed-point pixels.
    pub pos_x_q8: i32,
    /// Vertical position in `Q24.8` fixed-point pixels.
    pub pos_y_q8: i32,
    /// Horizontal velocity in `Q24.8` fixed-point pixels per tick.
    pub vel_x_q8: i32,
    /// Vertical velocity in `Q24.8` fixed-point pixels per tick.
    pub vel_y_q8: i32,
    /// Remaining lifetime in ticks.
    pub ttl_ticks: u16,
    /// Initial lifetime in ticks.
    pub max_ttl_ticks: u16,
    /// Particle size in whole pixels.
    pub size_px: u8,
    /// Pure-integer interpolated RGBA32 color for the current tick.
    pub color_rgba: u32,
    /// Caller-defined particle kind tag.
    pub kind: u8,
    /// Deterministic per-particle tag.
    pub seed_tag: u16,
}

/// Outcome summary returned by [`ParticlePool::emit_burst`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BurstReport {
    /// Number of new particles placed into the pool (including overwrites).
    pub spawned: u16,
    /// Number of particles discarded because the pool was full under [`OverflowPolicy::DropNew`].
    pub dropped: u16,
    /// Number of oldest particles evicted because the pool was full under [`OverflowPolicy::OverwriteOldest`].
    pub overwritten: u16,
}

/// Outcome summary returned by [`ParticlePool::step`] and [`ParticlePool::step_with_spec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StepReport {
    /// Number of live particles remaining after this tick.
    pub surviving: usize,
    /// Number of particles whose `ttl_ticks` reached `0` and were recycled this tick.
    pub expired: usize,
}

// ---------------------------------------------------------------------------
// Internal Pool Slot Storage
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct PoolSlot {
    particle: Particle,
    color_rgba: u32,
    prev: u16,
    next: u16,
    alive: bool,
}

impl PoolSlot {
    const fn empty() -> Self {
        Self {
            particle: Particle {
                pos_x_q8: 0,
                pos_y_q8: 0,
                vel_x_q8: 0,
                vel_y_q8: 0,
                ttl_ticks: 0,
                max_ttl_ticks: 0,
                size_px: 0,
                color_start_rgba: 0,
                color_end_rgba: 0,
                kind: 0,
                seed_tag: 0,
            },
            color_rgba: 0,
            prev: NONE_SLOT,
            next: NONE_SLOT,
            alive: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Bounded Pre-Allocated ParticlePool
// ---------------------------------------------------------------------------

/// Fixed-capacity pre-allocated 2D particle pool with **0 B** hot-path heap allocations.
///
/// Live particles are chained through an intrusive doubly-linked birth-order list
/// (`head` = oldest, `tail` = newest) over a fixed `Vec<PoolSlot>`, paired with an
/// explicit `free_stack` of recycled slot indices. This guarantees:
/// * O(1) spawn, O(1) oldest-particle eviction, O(1) expiration recycling.
/// * Exact deterministic iteration, snapshot, and digest order (oldest to newest).
/// * Zero heap allocations after [`ParticlePool::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParticlePool {
    slots: Vec<PoolSlot>,
    free_stack: Vec<u16>,
    head: u16,
    tail: u16,
    len: usize,
    capacity: usize,
    policy: OverflowPolicy,
    total_emitted: u64,
    total_dropped: u64,
    total_overwritten: u64,
    total_expired: u64,
}

impl ParticlePool {
    /// Allocate a bounded particle pool with `capacity` slots (`1..=MAX_PARTICLES`).
    ///
    /// This is the **only** method on [`ParticlePool`] that allocates heap memory.
    pub fn new(capacity: usize, policy: OverflowPolicy) -> Result<Self, ParticleError> {
        let _ = validate_capacity(capacity)?;
        let slots = vec![PoolSlot::empty(); capacity];
        let mut free_stack = Vec::with_capacity(capacity);
        for idx in (0..capacity).rev() {
            free_stack.push(idx as u16);
        }
        Ok(Self {
            slots,
            free_stack,
            head: NONE_SLOT,
            tail: NONE_SLOT,
            len: 0,
            capacity,
            policy,
            total_emitted: 0,
            total_dropped: 0,
            total_overwritten: 0,
            total_expired: 0,
        })
    }

    /// Configured maximum number of live particles in this pool.
    #[inline]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Saturation policy used when emitting into a full pool.
    #[inline]
    pub const fn policy(&self) -> OverflowPolicy {
        self.policy
    }

    /// Number of currently live particles in the pool (`0..=self.capacity()`).
    #[inline]
    pub const fn live_count(&self) -> usize {
        self.len
    }

    /// Returns `true` if no live particles are present.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns `true` if `live_count() == capacity()`.
    #[inline]
    pub const fn is_full(&self) -> bool {
        self.len == self.capacity
    }

    /// Cumulative number of particles admitted since construction.
    #[inline]
    pub const fn total_emitted(&self) -> u64 {
        self.total_emitted
    }

    /// Cumulative number of particles dropped under [`OverflowPolicy::DropNew`].
    #[inline]
    pub const fn total_dropped(&self) -> u64 {
        self.total_dropped
    }

    /// Cumulative number of particles evicted under [`OverflowPolicy::OverwriteOldest`].
    #[inline]
    pub const fn total_overwritten(&self) -> u64 {
        self.total_overwritten
    }

    /// Cumulative number of particles recycled due to `ttl_ticks` reaching `0`.
    #[inline]
    pub const fn total_expired(&self) -> u64 {
        self.total_expired
    }

    /// Clear all live particles and recycle every slot in **0 B** heap allocation.
    pub fn clear(&mut self) {
        self.head = NONE_SLOT;
        self.tail = NONE_SLOT;
        self.len = 0;
        self.free_stack.clear();
        for (idx, slot) in self.slots.iter_mut().enumerate().rev() {
            slot.alive = false;
            slot.prev = NONE_SLOT;
            slot.next = NONE_SLOT;
            self.free_stack.push(idx as u16);
        }
    }

    /// Emit a deterministic burst of particles from `spec` using a local `SplitMix64`
    /// seeded solely by `seed` (**0 B** heap allocation, zero global PRNG state).
    ///
    /// Invalid specifications (`count > MAX_BURST`, `ttl_min == 0`, `ttl_min > ttl_max`,
    /// `speed_min_q8 > speed_max_q8`, `drag_shift > MAX_DRAG_SHIFT`) are rejected
    /// atomically before any pool state is mutated (`CWE-20`).
    pub fn emit_burst(
        &mut self,
        spec: &EmitterSpec,
        seed: u64,
    ) -> Result<BurstReport, ParticleError> {
        spec.validate()?;

        let mut prng = SplitMix64::new(seed);
        let mut spawned: u16 = 0;
        let mut dropped: u16 = 0;
        let mut overwritten: u16 = 0;

        for _ in 0..spec.count {
            let slot_idx = if self.len < self.capacity {
                let idx = match self.free_stack.pop() {
                    Some(idx) => idx,
                    None => break,
                };
                self.len += 1;
                idx
            } else {
                match self.policy {
                    OverflowPolicy::DropNew => {
                        dropped += 1;
                        self.total_dropped = self.total_dropped.saturating_add(1);
                        continue;
                    }
                    OverflowPolicy::OverwriteOldest => {
                        let oldest = self.head;
                        if oldest == NONE_SLOT {
                            break;
                        }
                        self.unlink_slot(oldest);
                        overwritten += 1;
                        self.total_overwritten = self.total_overwritten.saturating_add(1);
                        oldest
                    }
                }
            };

            let angle_idx = (prng.next_u8() & spec.spread_mask) as usize;
            let speed_q8 = prng.sample_i32_range(spec.speed_min_q8, spec.speed_max_q8);
            let (cos_q14, sin_q14) = UNIT_CIRCLE_Q14[angle_idx];
            let vel_x_q8 = scale_q14(speed_q8, cos_q14);
            let vel_y_q8 = scale_q14(speed_q8, sin_q14);
            let ttl = prng.sample_u16_range(spec.ttl_min, spec.ttl_max);
            let seed_tag = (prng.next_u64() & 0xFFFF) as u16;

            let particle = Particle {
                pos_x_q8: spec.origin_x_q8,
                pos_y_q8: spec.origin_y_q8,
                vel_x_q8,
                vel_y_q8,
                ttl_ticks: ttl,
                max_ttl_ticks: ttl,
                size_px: spec.size_px,
                color_start_rgba: spec.color_start_rgba,
                color_end_rgba: spec.color_end_rgba,
                kind: spec.kind,
                seed_tag,
            };
            let color_rgba = particle.interpolated_color_rgba();

            let slot = &mut self.slots[slot_idx as usize];
            slot.particle = particle;
            slot.color_rgba = color_rgba;
            slot.alive = true;
            self.append_tail(slot_idx);

            spawned += 1;
            self.total_emitted = self.total_emitted.saturating_add(1);
        }

        Ok(BurstReport {
            spawned,
            dropped,
            overwritten,
        })
    }

    /// Advance all live particles by one deterministic simulation tick (**0 B** heap allocation).
    ///
    /// Rejects `drag_shift > MAX_DRAG_SHIFT` (`8`) atomically before mutating any particle.
    /// For each live particle:
    /// 1. Applies `gravity_y_q8` with `saturating_add`.
    /// 2. Applies symmetric integer drag (`v - v / (1 << drag_shift)` when `drag_shift >= 1`).
    /// 3. Integrates `pos_x_q8` and `pos_y_q8` with `saturating_add`.
    /// 4. Decrements `ttl_ticks`; if `ttl_ticks == 0`, recycles the slot to `free_stack`.
    /// 5. Otherwise recomputes the interpolated RGBA32 color `(t * end + (max - t) * start) / max`.
    pub fn step(&mut self, gravity_y_q8: i32, drag_shift: u8) -> Result<StepReport, ParticleError> {
        let _ = validate_drag_shift(drag_shift)?;

        let mut cursor = self.head;
        let mut guard = 0usize;
        let mut expired = 0usize;

        while cursor != NONE_SLOT && guard < self.capacity {
            guard += 1;
            let next_cursor = self.slots[cursor as usize].next;

            let is_dead = {
                let slot = &mut self.slots[cursor as usize];
                let mut vx = slot.particle.vel_x_q8;
                let mut vy = slot.particle.vel_y_q8.saturating_add(gravity_y_q8);

                if drag_shift >= 1 {
                    let divisor = 1_i32 << drag_shift;
                    vx = vx.saturating_sub(vx / divisor);
                    vy = vy.saturating_sub(vy / divisor);
                }

                slot.particle.vel_x_q8 = vx;
                slot.particle.vel_y_q8 = vy;
                slot.particle.pos_x_q8 = slot.particle.pos_x_q8.saturating_add(vx);
                slot.particle.pos_y_q8 = slot.particle.pos_y_q8.saturating_add(vy);
                slot.particle.ttl_ticks = slot.particle.ttl_ticks.saturating_sub(1);

                if slot.particle.ttl_ticks == 0 {
                    slot.alive = false;
                    true
                } else {
                    slot.color_rgba = slot.particle.interpolated_color_rgba();
                    false
                }
            };

            if is_dead {
                self.unlink_slot(cursor);
                self.free_stack.push(cursor);
                self.len -= 1;
                expired += 1;
                self.total_expired = self.total_expired.saturating_add(1);
            }

            cursor = next_cursor;
        }

        Ok(StepReport {
            surviving: self.len,
            expired,
        })
    }

    /// Convenience wrapper calling [`ParticlePool::step`] with `spec.gravity_y_q8` and `spec.drag_shift`.
    #[inline]
    pub fn step_with_spec(&mut self, spec: &EmitterSpec) -> Result<StepReport, ParticleError> {
        self.step(spec.gravity_y_q8, spec.drag_shift)
    }

    /// Visit every live particle in deterministic birth order (oldest to newest) with **0 B** allocation.
    pub fn visit_live(&self, mut visitor: impl FnMut(&Particle, u32)) {
        let mut cursor = self.head;
        let mut guard = 0usize;
        while cursor != NONE_SLOT && guard < self.capacity {
            guard += 1;
            let slot = &self.slots[cursor as usize];
            if slot.alive {
                visitor(&slot.particle, slot.color_rgba);
            }
            cursor = slot.next;
        }
    }

    /// Copy live particle snapshots into caller-provided `out` slice in deterministic birth order
    /// (oldest to newest), performing **0 B** heap allocation.
    ///
    /// Returns the number of snapshots written (`self.live_count().min(out.len())`).
    pub fn snapshot_particles(&self, out: &mut [ParticleSnapshot]) -> usize {
        let mut written = 0usize;
        let mut cursor = self.head;
        let mut guard = 0usize;

        while cursor != NONE_SLOT && guard < self.capacity && written < out.len() {
            guard += 1;
            let slot = &self.slots[cursor as usize];
            if slot.alive {
                out[written] = ParticleSnapshot {
                    pos_x_q8: slot.particle.pos_x_q8,
                    pos_y_q8: slot.particle.pos_y_q8,
                    vel_x_q8: slot.particle.vel_x_q8,
                    vel_y_q8: slot.particle.vel_y_q8,
                    ttl_ticks: slot.particle.ttl_ticks,
                    max_ttl_ticks: slot.particle.max_ttl_ticks,
                    size_px: slot.particle.size_px,
                    color_rgba: slot.color_rgba,
                    kind: slot.particle.kind,
                    seed_tag: slot.particle.seed_tag,
                };
                written += 1;
            }
            cursor = slot.next;
        }

        written
    }

    /// Compute the deterministic FIPS 180-4 SHA-256 digest over pool configuration and
    /// all live particle state in canonical birth order (**0 B** heap allocation).
    pub fn state_digest(&self) -> [u8; 32] {
        let mut hasher = Sha256Hasher::new();
        hasher.update(STATE_DIGEST_DOMAIN);
        hasher.update(&(self.capacity as u32).to_le_bytes());
        let policy_byte = match self.policy {
            OverflowPolicy::DropNew => 0_u8,
            OverflowPolicy::OverwriteOldest => 1_u8,
        };
        hasher.update(&[policy_byte]);
        hasher.update(&(self.len as u32).to_le_bytes());

        self.visit_live(|p, color_rgba| {
            hasher.update(&p.pos_x_q8.to_le_bytes());
            hasher.update(&p.pos_y_q8.to_le_bytes());
            hasher.update(&p.vel_x_q8.to_le_bytes());
            hasher.update(&p.vel_y_q8.to_le_bytes());
            hasher.update(&p.ttl_ticks.to_le_bytes());
            hasher.update(&p.max_ttl_ticks.to_le_bytes());
            hasher.update(&[p.size_px, p.kind]);
            hasher.update(&p.color_start_rgba.to_le_bytes());
            hasher.update(&p.color_end_rgba.to_le_bytes());
            hasher.update(&color_rgba.to_le_bytes());
            hasher.update(&p.seed_tag.to_le_bytes());
        });

        hasher.digest()
    }

    /// Append an unlinked slot to the tail of the intrusive active list.
    #[inline]
    fn append_tail(&mut self, idx: u16) {
        let old_tail = self.tail;
        let slot = &mut self.slots[idx as usize];
        slot.prev = old_tail;
        slot.next = NONE_SLOT;
        if old_tail == NONE_SLOT {
            self.head = idx;
        } else {
            self.slots[old_tail as usize].next = idx;
        }
        self.tail = idx;
    }

    /// Unlink an active slot from the intrusive doubly-linked list without freeing it.
    #[inline]
    fn unlink_slot(&mut self, idx: u16) {
        let prev = self.slots[idx as usize].prev;
        let next = self.slots[idx as usize].next;

        if prev == NONE_SLOT {
            self.head = next;
        } else {
            self.slots[prev as usize].next = next;
        }

        if next == NONE_SLOT {
            self.tail = prev;
        } else {
            self.slots[next as usize].prev = prev;
        }

        self.slots[idx as usize].prev = NONE_SLOT;
        self.slots[idx as usize].next = NONE_SLOT;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_circle_cardinals_and_symmetry_are_exact() {
        assert_eq!(UNIT_CIRCLE_Q14[0], (16_384, 0));
        assert_eq!(UNIT_CIRCLE_Q14[64], (0, 16_384));
        assert_eq!(UNIT_CIRCLE_Q14[128], (-16_384, 0));
        assert_eq!(UNIT_CIRCLE_Q14[192], (0, -16_384));
        for (i, &(c0, s0)) in UNIT_CIRCLE_Q14[..64].iter().enumerate() {
            let (c90, s90) = UNIT_CIRCLE_Q14[i + 64];
            let (c180, s180) = UNIT_CIRCLE_Q14[i + 128];
            let (c270, s270) = UNIT_CIRCLE_Q14[i + 192];
            assert_eq!((c90, s90), (-s0, c0));
            assert_eq!((c180, s180), (-c0, -s0));
            assert_eq!((c270, s270), (s0, -c0));
        }
    }

    #[test]
    fn free_stack_invariant_holds_across_eviction_and_clear() {
        let mut pool = ParticlePool::new(4, OverflowPolicy::OverwriteOldest).unwrap();
        let spec = EmitterSpec {
            origin_x_q8: 0,
            origin_y_q8: 0,
            count: 6,
            speed_min_q8: Q8_ONE,
            speed_max_q8: Q8_ONE,
            gravity_y_q8: 0,
            drag_shift: 0,
            ttl_min: 3,
            ttl_max: 3,
            size_px: 2,
            color_start_rgba: 0xFFFF_FFFF,
            color_end_rgba: 0x0000_0000,
            kind: 1,
            spread_mask: 0,
        };
        let report = pool.emit_burst(&spec, 42).unwrap();
        assert_eq!(report.spawned, 6);
        assert_eq!(report.overwritten, 2);
        assert_eq!(pool.live_count(), 4);
        assert!(pool.free_stack.is_empty());

        pool.clear();
        assert_eq!(pool.live_count(), 0);
        assert_eq!(pool.free_stack.len(), 4);
    }
}
