//! # Pure-Integer Deterministic 2D Broadphase & BVH Spatial Index (`spatial2d-bvh`, `ITEM-47`)
//!
//! Pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`,
//! 100% pure-integer (zero floating-point types or math libraries), zero-heap-allocation-hot-loop
//! 2D broadphase BVH spatial index, integer slab raycaster, and canonical
//! `GSP1` binary snapshot codec with FIPS 180-4 SHA-256 digests.
//!
//! ## Architecture
//!
//! ```text
//!   [ BodyEntry { id, layer_mask, query_mask, aabb: Aabb2I } ]
//!                 │
//!                 ▼  insert_or_update / remove  (bodies sorted by id, <= 256)
//!   [ Top-Down Median-Split Binary BVH (<= 511 nodes, inline arrays) ]
//!        ├── query_aabb / query_point      -> sorted body ids (0 B alloc)
//!        ├── pair_overlaps                 -> canonical (min_id, max_id) (0 B alloc)
//!        ├── raycast_aabb_slab / bodies    -> exact i64/i128 slab hits (0 B alloc)
//!        ├── encode_snapshot / decode      -> GSP1 LE + SHA-256 checksum
//!        └── spatial_digest                -> canonical SHA-256 state hash
//! ```
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** Declares `"capabilities": []` in
//!   `required_capabilities.json`; zero filesystem, network, process, clock,
//!   environment, or thread access.
//! * **Zero Unsafe (`CAP002`):** Enforces `#![forbid(unsafe_code)]` and
//!   `#![deny(missing_docs)]` crate-wide.
//! * **Zero-Allocation Hot Path (`VER07`):** All queries, broadphase pair
//!   generation, raycasts, snapshot encoding/decoding, and SHA-256 state
//!   digests operate strictly on stack/inline buffers with **0 B** heap
//!   allocation.
//! * **Hostile-Input Hardening (`CWE-20` / `CWE-190` / `CWE-369` / `CWE-400`):**
//!   - `Aabb2I` validates `min_x <= max_x` and `min_y <= max_y`.
//!   - `raycast_aabb_slab` handles `dir_x == 0` / `dir_y == 0` via parallel
//!     slab checks (never divides by zero, `CWE-369`) and uses `i64` / `i128`
//!     cross-products so `i32::MIN..=i32::MAX` never overflows (`CWE-190`).
//!   - `decode_snapshot` validates magic, version, length, trailing SHA-256
//!     checksum, AABB invariants, and duplicate IDs into a staging buffer
//!     before mutating `self` (atomic destination preservation).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::cmp::Ordering;
use core::fmt;

use coding_adventures_sha256::Sha256Hasher;

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;

pub use capabilities::PureCapabilities;

/// Maximum number of bodies stored in a [`SpatialIndex2D`] (`256`, `CWE-400`).
pub const MAX_BODIES: usize = 256;

/// Maximum number of hits returned by a single spatial query (`64`, `CWE-400`).
pub const MAX_QUERY_HITS: usize = 64;

/// Maximum number of overlap pairs returned by [`SpatialIndex2D::pair_overlaps`] (`512`, `CWE-400`).
pub const MAX_OVERLAP_PAIRS: usize = 512;

/// Maximum number of nodes in a binary BVH over [`MAX_BODIES`] leaves (`2 * 256 - 1 = 511`).
pub const MAX_BVH_NODES: usize = 2 * MAX_BODIES - 1;

/// Magic header bytes for canonical little-endian spatial snapshots (`GSP1`).
pub const SNAPSHOT_MAGIC: [u8; 4] = *b"GSP1";

/// Binary snapshot format version (`1`).
pub const SNAPSHOT_VERSION: u16 = 1;

/// Byte size of the `GSP1` snapshot header (`magic[4] + version[2] + count[2]`).
pub const SNAPSHOT_HEADER_BYTES: usize = 8;

/// Byte size of each serialized [`BodyEntry`] record (`7 * 4 = 28` bytes).
pub const SNAPSHOT_RECORD_BYTES: usize = 28;

/// Byte size of the trailing FIPS 180-4 SHA-256 checksum (`32` bytes).
pub const SNAPSHOT_CHECKSUM_BYTES: usize = 32;

/// Minimum valid `GSP1` snapshot byte length (`0` bodies + header + checksum = `40` bytes).
pub const MIN_SNAPSHOT_BYTES: usize = SNAPSHOT_HEADER_BYTES + SNAPSHOT_CHECKSUM_BYTES;

/// Maximum valid `GSP1` snapshot byte length (`256` bodies + header + checksum = `7208` bytes).
pub const MAX_SNAPSHOT_BYTES: usize =
    SNAPSHOT_HEADER_BYTES + MAX_BODIES * SNAPSHOT_RECORD_BYTES + SNAPSHOT_CHECKSUM_BYTES;

/// Domain separation prefix hashed into [`SpatialIndex2D::spatial_digest`].
const SPATIAL_DIGEST_DOMAIN: &[u8] = b"SPATIAL2D-BVH-V1\0";

/// Errors returned by `spatial2d-bvh` constructors, validators, queries, and codecs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpatialError {
    /// Body count exceeded [`MAX_BODIES`] (`256`).
    CapacityExceeded,
    /// Query hit limit was `0` or exceeded [`MAX_QUERY_HITS`] (`64`).
    InvalidQueryLimit,
    /// Overlap pair limit was `0` or exceeded [`MAX_OVERLAP_PAIRS`] (`512`).
    InvalidPairLimit,
    /// Axis-aligned bounding box had `min_x > max_x` or `min_y > max_y`.
    InvalidAabb,
    /// Ray direction was `(0, 0)`.
    ZeroRayDirection,
    /// Requested body ID was not present in the index.
    BodyNotFound,
    /// Snapshot or batch contained a duplicate body ID.
    DuplicateBodyId,
    /// Snapshot bytes had invalid magic, version, length, or body record.
    InvalidSnapshot,
    /// Snapshot trailing SHA-256 checksum did not match payload bytes.
    ChecksumMismatch,
    /// Caller-supplied output slice was smaller than required.
    BufferTooSmall,
    /// Broadphase overlap pair count exceeded [`MAX_OVERLAP_PAIRS`] (`512`).
    OverlapLimitExceeded,
    /// Query hit count exceeded [`MAX_QUERY_HITS`] (`64`).
    QueryLimitExceeded,
}

impl fmt::Display for SpatialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CapacityExceeded => {
                write!(f, "body count exceeded MAX_BODIES ({MAX_BODIES})")
            }
            Self::InvalidQueryLimit => {
                write!(f, "query limit must be within 1..={MAX_QUERY_HITS}")
            }
            Self::InvalidPairLimit => {
                write!(f, "pair limit must be within 1..={MAX_OVERLAP_PAIRS}")
            }
            Self::InvalidAabb => write!(f, "AABB requires min_x <= max_x and min_y <= max_y"),
            Self::ZeroRayDirection => write!(f, "ray direction (dir_x, dir_y) must be non-zero"),
            Self::BodyNotFound => write!(f, "body ID not found in spatial index"),
            Self::DuplicateBodyId => write!(f, "duplicate body ID in snapshot"),
            Self::InvalidSnapshot => write!(f, "invalid GSP1 spatial snapshot"),
            Self::ChecksumMismatch => write!(f, "GSP1 snapshot SHA-256 checksum mismatch"),
            Self::BufferTooSmall => write!(f, "output buffer is too small"),
            Self::OverlapLimitExceeded => {
                write!(
                    f,
                    "overlap pair count exceeded MAX_OVERLAP_PAIRS ({MAX_OVERLAP_PAIRS})"
                )
            }
            Self::QueryLimitExceeded => {
                write!(
                    f,
                    "query hit count exceeded MAX_QUERY_HITS ({MAX_QUERY_HITS})"
                )
            }
        }
    }
}

impl std::error::Error for SpatialError {}

/// Validates a body count against `0..=MAX_BODIES` (`256`).
#[inline]
pub const fn validate_body_count(count: usize) -> Result<bool, SpatialError> {
    if count <= MAX_BODIES {
        Ok(true)
    } else {
        Err(SpatialError::CapacityExceeded)
    }
}

/// Validates a query hit limit against `1..=MAX_QUERY_HITS` (`64`).
#[inline]
pub const fn validate_query_limit(limit: usize) -> Result<bool, SpatialError> {
    if limit >= 1 && limit <= MAX_QUERY_HITS {
        Ok(true)
    } else {
        Err(SpatialError::InvalidQueryLimit)
    }
}

/// Validates an overlap pair limit against `1..=MAX_OVERLAP_PAIRS` (`512`).
#[inline]
pub const fn validate_pair_limit(limit: usize) -> Result<bool, SpatialError> {
    if limit >= 1 && limit <= MAX_OVERLAP_PAIRS {
        Ok(true)
    } else {
        Err(SpatialError::InvalidPairLimit)
    }
}

/// Validates an AABB axis pair `min_val <= max_val`.
#[inline]
pub const fn validate_aabb_axis(min_val: i32, max_val: i32) -> Result<bool, SpatialError> {
    if min_val <= max_val {
        Ok(true)
    } else {
        Err(SpatialError::InvalidAabb)
    }
}

/// Validates that a 2D ray direction `(dir_x, dir_y)` is non-zero.
#[inline]
pub const fn validate_ray_dir(dir_x: i32, dir_y: i32) -> Result<bool, SpatialError> {
    if dir_x != 0 || dir_y != 0 {
        Ok(true)
    } else {
        Err(SpatialError::ZeroRayDirection)
    }
}

/// Pure-integer 2D axis-aligned bounding box with inclusive integer bounds.
///
/// Invariant: `min_x <= max_x` and `min_y <= max_y`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Aabb2I {
    /// Inclusive minimum X coordinate.
    pub min_x: i32,
    /// Inclusive minimum Y coordinate.
    pub min_y: i32,
    /// Inclusive maximum X coordinate.
    pub max_x: i32,
    /// Inclusive maximum Y coordinate.
    pub max_y: i32,
}

impl Aabb2I {
    /// A zero-area point AABB at the origin `(0, 0, 0, 0)`.
    pub const ZERO: Self = Self {
        min_x: 0,
        min_y: 0,
        max_x: 0,
        max_y: 0,
    };

    /// Constructs a validated [`Aabb2I`], rejecting inverted axes.
    #[inline]
    pub const fn new(min_x: i32, min_y: i32, max_x: i32, max_y: i32) -> Result<Self, SpatialError> {
        if min_x > max_x || min_y > max_y {
            return Err(SpatialError::InvalidAabb);
        }
        Ok(Self {
            min_x,
            min_y,
            max_x,
            max_y,
        })
    }

    /// Validates that `min_x <= max_x` and `min_y <= max_y`.
    #[inline]
    pub const fn validate(self) -> Result<(), SpatialError> {
        if self.min_x > self.max_x || self.min_y > self.max_y {
            Err(SpatialError::InvalidAabb)
        } else {
            Ok(())
        }
    }

    /// Returns `true` if `(x, y)` lies inside or on the boundary of `self`.
    #[inline]
    pub const fn contains_point(self, x: i32, y: i32) -> bool {
        x >= self.min_x && x <= self.max_x && y >= self.min_y && y <= self.max_y
    }

    /// Returns `true` if `self` and `other` share at least one integer point.
    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        self.min_x <= other.max_x
            && self.max_x >= other.min_x
            && self.min_y <= other.max_y
            && self.max_y >= other.min_y
    }

    /// Returns the smallest [`Aabb2I`] enclosing both `self` and `other`.
    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self {
            min_x: if self.min_x < other.min_x {
                self.min_x
            } else {
                other.min_x
            },
            min_y: if self.min_y < other.min_y {
                self.min_y
            } else {
                other.min_y
            },
            max_x: if self.max_x > other.max_x {
                self.max_x
            } else {
                other.max_x
            },
            max_y: if self.max_y > other.max_y {
                self.max_y
            } else {
                other.max_y
            },
        }
    }

    /// Returns `max_x - min_x` widened to `u64` (never overflows `i32`).
    #[inline]
    pub const fn width_u64(self) -> u64 {
        (self.max_x as i64 - self.min_x as i64) as u64
    }

    /// Returns `max_y - min_y` widened to `u64` (never overflows `i32`).
    #[inline]
    pub const fn height_u64(self) -> u64 {
        (self.max_y as i64 - self.min_y as i64) as u64
    }

    /// Returns the half-perimeter `width + height` in `u64`.
    #[inline]
    pub const fn half_perimeter_u64(self) -> u64 {
        self.width_u64().saturating_add(self.height_u64())
    }

    /// Returns `width * height` widened to `u128` (never overflows).
    #[inline]
    pub const fn area_u128(self) -> u128 {
        (self.width_u64() as u128) * (self.height_u64() as u128)
    }

    /// Twice the X centroid (`min_x + max_x`) widened to `i64` (exact, no division).
    #[inline]
    const fn centroid2_x(self) -> i64 {
        self.min_x as i64 + self.max_x as i64
    }

    /// Twice the Y centroid (`min_y + max_y`) widened to `i64` (exact, no division).
    #[inline]
    const fn centroid2_y(self) -> i64 {
        self.min_y as i64 + self.max_y as i64
    }
}

/// A body stored in [`SpatialIndex2D`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BodyEntry {
    /// Unique stable caller-assigned body identifier.
    pub id: u32,
    /// Bitmask of layers this body belongs to.
    pub layer_mask: u32,
    /// Bitmask of layers this body queries against during broadphase pair checks.
    pub query_mask: u32,
    /// Axis-aligned bounding box of the body.
    pub aabb: Aabb2I,
}

impl BodyEntry {
    /// Blank sentinel entry used for fixed-array initialization.
    const EMPTY: Self = Self {
        id: 0,
        layer_mask: 0,
        query_mask: 0,
        aabb: Aabb2I::ZERO,
    };

    /// Constructs a validated [`BodyEntry`].
    #[inline]
    pub const fn new(
        id: u32,
        layer_mask: u32,
        query_mask: u32,
        aabb: Aabb2I,
    ) -> Result<Self, SpatialError> {
        if let Err(err) = aabb.validate() {
            return Err(err);
        }
        Ok(Self {
            id,
            layer_mask,
            query_mask,
            aabb,
        })
    }

    /// Returns `true` if `self` and `other` can interact via layer/query masks.
    #[inline]
    const fn mask_compatible(self, other: Self) -> bool {
        (self.query_mask & other.layer_mask) != 0 || (other.query_mask & self.layer_mask) != 0
    }
}

/// Pure-integer 2D ray `R(t) = (origin_x + t * dir_x, origin_y + t * dir_y)` for `t >= 0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ray2I {
    /// Ray origin X coordinate.
    pub origin_x: i32,
    /// Ray origin Y coordinate.
    pub origin_y: i32,
    /// Ray direction X component.
    pub dir_x: i32,
    /// Ray direction Y component.
    pub dir_y: i32,
}

impl Ray2I {
    /// Constructs a validated [`Ray2I`], rejecting `(0, 0)` direction (`CWE-369`).
    #[inline]
    pub const fn new(
        origin_x: i32,
        origin_y: i32,
        dir_x: i32,
        dir_y: i32,
    ) -> Result<Self, SpatialError> {
        if dir_x == 0 && dir_y == 0 {
            return Err(SpatialError::ZeroRayDirection);
        }
        Ok(Self {
            origin_x,
            origin_y,
            dir_x,
            dir_y,
        })
    }

    /// Validates that `(dir_x, dir_y) != (0, 0)`.
    #[inline]
    pub const fn validate(self) -> Result<(), SpatialError> {
        if self.dir_x == 0 && self.dir_y == 0 {
            Err(SpatialError::ZeroRayDirection)
        } else {
            Ok(())
        }
    }
}

/// Exact rational hit result from [`raycast_aabb_slab`] or [`SpatialIndex2D::raycast_bodies`].
///
/// The hit parameter is `t = t_num / t_den` with `t_num >= 0` and `t_den > 0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RayHit {
    /// Hit body ID (`0` when returned from standalone [`raycast_aabb_slab`]).
    pub body_id: u32,
    /// Non-negative rational hit parameter numerator (`t_num >= 0`).
    pub t_num: i64,
    /// Strictly positive rational hit parameter denominator (`t_den > 0`).
    pub t_den: i64,
    /// Outward hit normal X component in `{-1, 0, +1}`.
    pub normal_x: i8,
    /// Outward hit normal Y component in `{-1, 0, +1}`.
    pub normal_y: i8,
}

/// Compares two rational numbers `a_num / a_den` and `b_num / b_den` where `a_den > 0` and `b_den > 0`.
///
/// Uses `i128` cross-multiplication so `i64` extremes can never overflow (`CWE-190`).
#[inline]
const fn cmp_rat(a_num: i64, a_den: i64, b_num: i64, b_den: i64) -> Ordering {
    let lhs = (a_num as i128) * (b_den as i128);
    let rhs = (b_num as i128) * (a_den as i128);
    if lhs < rhs {
        Ordering::Less
    } else if lhs > rhs {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// Computes the 1D slab entry and exit rational intervals for a single axis.
///
/// Returns `Ok(None)` if the ray is parallel (`dir == 0`) and outside `[min_b, max_b]`,
/// `Ok(Some(None))` if parallel and inside `[min_b, max_b]`, or `Ok(Some(Some(...)))`
/// with `(enter_num, exit_num, den, enter_normal)` where `den > 0`.
#[inline]
const fn axis_slab(
    origin: i32,
    dir: i32,
    min_b: i32,
    max_b: i32,
) -> Option<Option<(i64, i64, i64, i8)>> {
    if dir == 0 {
        if origin < min_b || origin > max_b {
            None
        } else {
            Some(None)
        }
    } else if dir > 0 {
        let den = dir as i64;
        let enter_num = (min_b as i64) - (origin as i64);
        let exit_num = (max_b as i64) - (origin as i64);
        Some(Some((enter_num, exit_num, den, -1)))
    } else {
        let den = -(dir as i64);
        let enter_num = (origin as i64) - (max_b as i64);
        let exit_num = (origin as i64) - (min_b as i64);
        Some(Some((enter_num, exit_num, den, 1)))
    }
}

/// Pure-integer ray-AABB slab intersection (`t >= 0`) using `i64`/`i128` cross-products.
///
/// - Rejects zero direction rays (`CWE-369`) and invalid AABBs (`CWE-20`).
/// - Handles parallel rays (`dir_x == 0` or `dir_y == 0`) without division.
/// - Never overflows across the full `i32::MIN..=i32::MAX` coordinate domain (`CWE-190`).
pub const fn raycast_aabb_slab(ray: Ray2I, aabb: Aabb2I) -> Result<Option<RayHit>, SpatialError> {
    if let Err(err) = ray.validate() {
        return Err(err);
    }
    if let Err(err) = aabb.validate() {
        return Err(err);
    }

    let x_slab = match axis_slab(ray.origin_x, ray.dir_x, aabb.min_x, aabb.max_x) {
        Some(s) => s,
        None => return Ok(None),
    };
    let y_slab = match axis_slab(ray.origin_y, ray.dir_y, aabb.min_y, aabb.max_y) {
        Some(s) => s,
        None => return Ok(None),
    };

    let mut t_min_num: i64 = 0;
    let mut t_min_den: i64 = 1;
    let mut norm_x: i8 = 0;
    let mut norm_y: i8 = 0;

    let mut has_max = false;
    let mut t_max_num: i64 = 0;
    let mut t_max_den: i64 = 1;

    if let Some((enter_num, exit_num, den, nx)) = x_slab {
        if matches!(
            cmp_rat(enter_num, den, t_min_num, t_min_den),
            Ordering::Greater
        ) {
            t_min_num = enter_num;
            t_min_den = den;
            norm_x = nx;
            norm_y = 0;
        }
        t_max_num = exit_num;
        t_max_den = den;
        has_max = true;
    }

    if let Some((enter_num, exit_num, den, ny)) = y_slab {
        match cmp_rat(enter_num, den, t_min_num, t_min_den) {
            Ordering::Greater => {
                t_min_num = enter_num;
                t_min_den = den;
                norm_x = 0;
                norm_y = ny;
            }
            Ordering::Equal => {
                // Corner hit when both axes enter at the exact same t > 0.
                if t_min_num > 0 {
                    norm_y = ny;
                }
            }
            Ordering::Less => {}
        }
        if !has_max || matches!(cmp_rat(exit_num, den, t_max_num, t_max_den), Ordering::Less) {
            t_max_num = exit_num;
            t_max_den = den;
        }
    }

    if t_max_num < 0 {
        return Ok(None);
    }
    if matches!(
        cmp_rat(t_min_num, t_min_den, t_max_num, t_max_den),
        Ordering::Greater
    ) {
        return Ok(None);
    }

    Ok(Some(RayHit {
        body_id: 0,
        t_num: t_min_num,
        t_den: t_min_den,
        normal_x: norm_x,
        normal_y: norm_y,
    }))
}

/// Internal node of the fixed-capacity binary BVH.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BvhNode {
    bounds: Aabb2I,
    /// For leaves (`count > 0`): start offset in `bvh_order`.
    /// For internal nodes (`count == 0`): left child index in `bvh_nodes`.
    left_or_start: u16,
    /// For leaves (`count > 0`): number of bodies (1).
    /// For internal nodes (`count == 0`): right child index in `bvh_nodes`.
    right_or_count: u16,
    is_leaf: bool,
}

impl BvhNode {
    const EMPTY: Self = Self {
        bounds: Aabb2I::ZERO,
        left_or_start: 0,
        right_or_count: 0,
        is_leaf: false,
    };
}

/// Fixed-capacity deterministic 2D broadphase BVH spatial index.
///
/// Stores up to [`MAX_BODIES`] (`256`) bodies in canonical ID-sorted order with
/// a balanced top-down median-split binary BVH (`<= 511` nodes) stored inline.
/// Zero heap allocations occur in any constructor, mutation, query, raycast,
/// snapshot codec, or digest method.
#[derive(Clone)]
pub struct SpatialIndex2D {
    bodies: [BodyEntry; MAX_BODIES],
    len: usize,
    bvh_nodes: [BvhNode; MAX_BVH_NODES],
    bvh_len: usize,
    bvh_order: [u16; MAX_BODIES],
}

impl PartialEq for SpatialIndex2D {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.bodies() == other.bodies()
    }
}

impl Eq for SpatialIndex2D {}

impl fmt::Debug for SpatialIndex2D {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpatialIndex2D")
            .field("len", &self.len)
            .field("bvh_len", &self.bvh_len)
            .finish()
    }
}

impl Default for SpatialIndex2D {
    fn default() -> Self {
        Self::new()
    }
}

impl SpatialIndex2D {
    /// Creates an empty [`SpatialIndex2D`] with zero heap allocation.
    pub const fn new() -> Self {
        Self {
            bodies: [BodyEntry::EMPTY; MAX_BODIES],
            len: 0,
            bvh_nodes: [BvhNode::EMPTY; MAX_BVH_NODES],
            bvh_len: 0,
            bvh_order: [0; MAX_BODIES],
        }
    }

    /// Returns the number of bodies currently stored.
    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` if no bodies are stored.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Removes all bodies and resets the BVH.
    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
        self.bvh_len = 0;
    }

    /// Returns the active bodies slice in canonical ascending `id` order.
    #[inline]
    pub fn bodies(&self) -> &[BodyEntry] {
        &self.bodies[..self.len]
    }

    /// Looks up a body by `id` via binary search.
    #[inline]
    pub fn get(&self, id: u32) -> Option<BodyEntry> {
        match self.bodies[..self.len].binary_search_by_key(&id, |b| b.id) {
            Ok(idx) => Some(self.bodies[idx]),
            Err(_) => None,
        }
    }

    /// Inserts a new body or updates an existing body with the same `id`.
    ///
    /// Returns `Ok(true)` if inserted, `Ok(false)` if an existing body was updated.
    /// Rejects invalid AABBs and capacities exceeding [`MAX_BODIES`].
    pub fn insert_or_update(&mut self, entry: BodyEntry) -> Result<bool, SpatialError> {
        entry.aabb.validate()?;
        match self.bodies[..self.len].binary_search_by_key(&entry.id, |b| b.id) {
            Ok(idx) => {
                self.bodies[idx] = entry;
                self.rebuild_bvh();
                Ok(false)
            }
            Err(idx) => {
                if self.len >= MAX_BODIES {
                    return Err(SpatialError::CapacityExceeded);
                }
                let mut i = self.len;
                while i > idx {
                    self.bodies[i] = self.bodies[i - 1];
                    i -= 1;
                }
                self.bodies[idx] = entry;
                self.len += 1;
                self.rebuild_bvh();
                Ok(true)
            }
        }
    }

    /// Removes a body by `id`, returning its entry or [`SpatialError::BodyNotFound`].
    pub fn remove(&mut self, id: u32) -> Result<BodyEntry, SpatialError> {
        let idx = match self.bodies[..self.len].binary_search_by_key(&id, |b| b.id) {
            Ok(idx) => idx,
            Err(_) => return Err(SpatialError::BodyNotFound),
        };
        let removed = self.bodies[idx];
        let mut i = idx;
        while i + 1 < self.len {
            self.bodies[i] = self.bodies[i + 1];
            i += 1;
        }
        self.len -= 1;
        self.rebuild_bvh();
        Ok(removed)
    }

    /// Rebuilds the balanced top-down median-split BVH in-place with 0 B heap allocation.
    fn rebuild_bvh(&mut self) {
        if self.len == 0 {
            self.bvh_len = 0;
            return;
        }
        let mut i = 0;
        while i < self.len {
            self.bvh_order[i] = i as u16;
            i += 1;
        }
        self.bvh_len = 0;
        let _ = self.build_node(0, self.len);
    }

    fn build_node(&mut self, start: usize, end: usize) -> u16 {
        let node_idx = self.bvh_len;
        self.bvh_len += 1;

        let first = self.bodies[self.bvh_order[start] as usize];
        let mut bounds = first.aabb;
        let mut min_cx = first.aabb.centroid2_x();
        let mut max_cx = min_cx;
        let mut min_cy = first.aabb.centroid2_y();
        let mut max_cy = min_cy;

        let mut i = start + 1;
        while i < end {
            let b = self.bodies[self.bvh_order[i] as usize];
            bounds = bounds.union(b.aabb);
            let cx = b.aabb.centroid2_x();
            let cy = b.aabb.centroid2_y();
            if cx < min_cx {
                min_cx = cx;
            }
            if cx > max_cx {
                max_cx = cx;
            }
            if cy < min_cy {
                min_cy = cy;
            }
            if cy > max_cy {
                max_cy = cy;
            }
            i += 1;
        }

        if end - start == 1 {
            self.bvh_nodes[node_idx] = BvhNode {
                bounds,
                left_or_start: start as u16,
                right_or_count: 1,
                is_leaf: true,
            };
            return node_idx as u16;
        }

        let span_x = (max_cx - min_cx) as u64;
        let span_y = (max_cy - min_cy) as u64;
        let split_x = span_x >= span_y;

        let bodies = &self.bodies;
        self.bvh_order[start..end].sort_unstable_by(|&ia, &ib| {
            let a = bodies[ia as usize];
            let b = bodies[ib as usize];
            let cmp = if split_x {
                a.aabb.centroid2_x().cmp(&b.aabb.centroid2_x())
            } else {
                a.aabb.centroid2_y().cmp(&b.aabb.centroid2_y())
            };
            cmp.then_with(|| a.id.cmp(&b.id))
        });

        let mid = start + (end - start) / 2;
        let left = self.build_node(start, mid);
        let right = self.build_node(mid, end);

        self.bvh_nodes[node_idx] = BvhNode {
            bounds,
            left_or_start: left,
            right_or_count: right,
            is_leaf: false,
        };
        node_idx as u16
    }

    /// Queries all bodies whose AABB intersects `aabb` and `(layer_mask & query_mask) != 0`.
    ///
    /// Writes matching body IDs in ascending order into `out` and returns the count.
    /// Rejects invalid AABBs (`CWE-20`), > [`MAX_QUERY_HITS`] matches (`CWE-400`), or
    /// undersized `out` slices. Performs **0 B** heap allocation.
    pub fn query_aabb(
        &self,
        aabb: Aabb2I,
        query_mask: u32,
        out: &mut [u32],
    ) -> Result<usize, SpatialError> {
        aabb.validate()?;
        if self.bvh_len == 0 {
            return Ok(0);
        }

        let mut tmp = [0u32; MAX_QUERY_HITS];
        let mut count: usize = 0;

        let mut stack = [0u16; 64];
        let mut sp: usize = 1;
        stack[0] = 0;

        while sp > 0 {
            sp -= 1;
            let node = self.bvh_nodes[stack[sp] as usize];
            if !node.bounds.intersects(aabb) {
                continue;
            }
            if node.is_leaf {
                let body = self.bodies[self.bvh_order[node.left_or_start as usize] as usize];
                if (body.layer_mask & query_mask) != 0 && body.aabb.intersects(aabb) {
                    if count >= MAX_QUERY_HITS {
                        return Err(SpatialError::QueryLimitExceeded);
                    }
                    tmp[count] = body.id;
                    count += 1;
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.right_or_count;
                stack[sp + 1] = node.left_or_start;
                sp += 2;
            }
        }

        if count > out.len() {
            return Err(SpatialError::BufferTooSmall);
        }
        tmp[..count].sort_unstable();
        out[..count].copy_from_slice(&tmp[..count]);
        Ok(count)
    }

    /// Queries all bodies containing `(x, y)` with `(layer_mask & query_mask) != 0`.
    ///
    /// Writes matching body IDs in ascending order into `out` and returns the count.
    /// Performs **0 B** heap allocation.
    #[inline]
    pub fn query_point(
        &self,
        x: i32,
        y: i32,
        query_mask: u32,
        out: &mut [u32],
    ) -> Result<usize, SpatialError> {
        let point_box = Aabb2I {
            min_x: x,
            min_y: y,
            max_x: x,
            max_y: y,
        };
        self.query_aabb(point_box, query_mask, out)
    }

    /// Computes all broadphase overlapping body pairs in canonical `(min_id, max_id)` order.
    ///
    /// Pairs are filtered by mask compatibility (`(a.query_mask & b.layer_mask) != 0 ||
    /// (b.query_mask & a.layer_mask) != 0`), sorted lexicographically, and written into `out`.
    /// Returns [`SpatialError::OverlapLimitExceeded`] if more than [`MAX_OVERLAP_PAIRS`]
    /// (`512`) pairs overlap, or [`SpatialError::BufferTooSmall`] if `out` is too small.
    /// Performs **0 B** heap allocation.
    pub fn pair_overlaps(&self, out: &mut [(u32, u32)]) -> Result<usize, SpatialError> {
        if self.len < 2 || self.bvh_len == 0 {
            return Ok(0);
        }

        let mut tmp = [(0u32, 0u32); MAX_OVERLAP_PAIRS];
        let mut count: usize = 0;

        let mut stack = [0u16; 64];
        let mut i = 0;
        while i < self.len {
            let a = self.bodies[i];
            let mut sp: usize = 1;
            stack[0] = 0;

            while sp > 0 {
                sp -= 1;
                let node = self.bvh_nodes[stack[sp] as usize];
                if !node.bounds.intersects(a.aabb) {
                    continue;
                }
                if node.is_leaf {
                    let b = self.bodies[self.bvh_order[node.left_or_start as usize] as usize];
                    if b.id > a.id && a.mask_compatible(b) && a.aabb.intersects(b.aabb) {
                        if count >= MAX_OVERLAP_PAIRS {
                            return Err(SpatialError::OverlapLimitExceeded);
                        }
                        tmp[count] = (a.id, b.id);
                        count += 1;
                    }
                } else if sp + 2 <= stack.len() {
                    stack[sp] = node.right_or_count;
                    stack[sp + 1] = node.left_or_start;
                    sp += 2;
                }
            }
            i += 1;
        }

        if count > out.len() {
            return Err(SpatialError::BufferTooSmall);
        }
        tmp[..count].sort_unstable();
        out[..count].copy_from_slice(&tmp[..count]);
        Ok(count)
    }

    /// Casts `ray` against all bodies matching `query_mask`, writing hits into `out`
    /// sorted by ascending `(t_num / t_den, body_id)`.
    ///
    /// Performs **0 B** heap allocation.
    pub fn raycast_bodies(
        &self,
        ray: Ray2I,
        query_mask: u32,
        out: &mut [RayHit],
    ) -> Result<usize, SpatialError> {
        ray.validate()?;
        if self.bvh_len == 0 {
            return Ok(0);
        }

        let empty_hit = RayHit {
            body_id: 0,
            t_num: 0,
            t_den: 1,
            normal_x: 0,
            normal_y: 0,
        };
        let mut tmp = [empty_hit; MAX_QUERY_HITS];
        let mut count: usize = 0;

        let mut stack = [0u16; 64];
        let mut sp: usize = 1;
        stack[0] = 0;

        while sp > 0 {
            sp -= 1;
            let node = self.bvh_nodes[stack[sp] as usize];
            if raycast_aabb_slab(ray, node.bounds)?.is_none() {
                continue;
            }
            if node.is_leaf {
                let body = self.bodies[self.bvh_order[node.left_or_start as usize] as usize];
                if (body.layer_mask & query_mask) != 0 {
                    if let Some(mut hit) = raycast_aabb_slab(ray, body.aabb)? {
                        if count >= MAX_QUERY_HITS {
                            return Err(SpatialError::QueryLimitExceeded);
                        }
                        hit.body_id = body.id;
                        tmp[count] = hit;
                        count += 1;
                    }
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.right_or_count;
                stack[sp + 1] = node.left_or_start;
                sp += 2;
            }
        }

        if count > out.len() {
            return Err(SpatialError::BufferTooSmall);
        }
        tmp[..count].sort_unstable_by(|a, b| {
            cmp_rat(a.t_num, a.t_den, b.t_num, b.t_den).then_with(|| a.body_id.cmp(&b.body_id))
        });
        out[..count].copy_from_slice(&tmp[..count]);
        Ok(count)
    }

    /// Returns the closest ray hit (smallest `t`, ties broken by smallest `body_id`)
    /// matching `query_mask`, without requiring a caller hit buffer.
    ///
    /// Performs **0 B** heap allocation.
    pub fn raycast_closest(
        &self,
        ray: Ray2I,
        query_mask: u32,
    ) -> Result<Option<RayHit>, SpatialError> {
        ray.validate()?;
        if self.bvh_len == 0 {
            return Ok(None);
        }

        let mut best: Option<RayHit> = None;
        let mut stack = [0u16; 64];
        let mut sp: usize = 1;
        stack[0] = 0;

        while sp > 0 {
            sp -= 1;
            let node = self.bvh_nodes[stack[sp] as usize];
            let node_hit = match raycast_aabb_slab(ray, node.bounds)? {
                Some(h) => h,
                None => continue,
            };
            if let Some(cur_best) = best {
                if matches!(
                    cmp_rat(
                        node_hit.t_num,
                        node_hit.t_den,
                        cur_best.t_num,
                        cur_best.t_den
                    ),
                    Ordering::Greater
                ) {
                    continue;
                }
            }
            if node.is_leaf {
                let body = self.bodies[self.bvh_order[node.left_or_start as usize] as usize];
                if (body.layer_mask & query_mask) != 0 {
                    if let Some(mut hit) = raycast_aabb_slab(ray, body.aabb)? {
                        hit.body_id = body.id;
                        let replace = match best {
                            None => true,
                            Some(cur_best) => {
                                match cmp_rat(hit.t_num, hit.t_den, cur_best.t_num, cur_best.t_den)
                                {
                                    Ordering::Less => true,
                                    Ordering::Equal => hit.body_id < cur_best.body_id,
                                    Ordering::Greater => false,
                                }
                            }
                        };
                        if replace {
                            best = Some(hit);
                        }
                    }
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.right_or_count;
                stack[sp + 1] = node.left_or_start;
                sp += 2;
            }
        }

        Ok(best)
    }

    /// Encodes the index into a canonical little-endian `GSP1` binary snapshot
    /// with trailing FIPS 180-4 SHA-256 checksum.
    ///
    /// Performs **0 B** heap allocation.
    pub fn encode_snapshot(&self, out: &mut [u8]) -> Result<usize, SpatialError> {
        let payload_len = SNAPSHOT_HEADER_BYTES + self.len * SNAPSHOT_RECORD_BYTES;
        let total_len = payload_len + SNAPSHOT_CHECKSUM_BYTES;
        if out.len() < total_len {
            return Err(SpatialError::BufferTooSmall);
        }

        out[0..4].copy_from_slice(&SNAPSHOT_MAGIC);
        out[4..6].copy_from_slice(&SNAPSHOT_VERSION.to_le_bytes());
        out[6..8].copy_from_slice(&(self.len as u16).to_le_bytes());

        let mut offset = SNAPSHOT_HEADER_BYTES;
        let mut i = 0;
        while i < self.len {
            let b = self.bodies[i];
            out[offset..offset + 4].copy_from_slice(&b.id.to_le_bytes());
            out[offset + 4..offset + 8].copy_from_slice(&b.layer_mask.to_le_bytes());
            out[offset + 8..offset + 12].copy_from_slice(&b.query_mask.to_le_bytes());
            out[offset + 12..offset + 16].copy_from_slice(&b.aabb.min_x.to_le_bytes());
            out[offset + 16..offset + 20].copy_from_slice(&b.aabb.min_y.to_le_bytes());
            out[offset + 20..offset + 24].copy_from_slice(&b.aabb.max_x.to_le_bytes());
            out[offset + 24..offset + 28].copy_from_slice(&b.aabb.max_y.to_le_bytes());
            offset += SNAPSHOT_RECORD_BYTES;
            i += 1;
        }

        let mut hasher = Sha256Hasher::new();
        hasher.update(&out[..payload_len]);
        let digest = hasher.digest();
        out[payload_len..total_len].copy_from_slice(&digest);

        Ok(total_len)
    }

    /// Decodes a `GSP1` binary snapshot into `self` with atomic destination preservation.
    ///
    /// If any validation check fails (magic, version, bounded length, SHA-256 checksum,
    /// invalid AABB, or duplicate body ID), `self` remains completely unchanged.
    /// Performs **0 B** heap allocation.
    pub fn decode_snapshot(&mut self, bytes: &[u8]) -> Result<(), SpatialError> {
        if bytes.len() < MIN_SNAPSHOT_BYTES || bytes.len() > MAX_SNAPSHOT_BYTES {
            return Err(SpatialError::InvalidSnapshot);
        }
        if bytes[0..4] != SNAPSHOT_MAGIC {
            return Err(SpatialError::InvalidSnapshot);
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != SNAPSHOT_VERSION {
            return Err(SpatialError::InvalidSnapshot);
        }
        let count = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
        if count > MAX_BODIES {
            return Err(SpatialError::InvalidSnapshot);
        }
        let payload_len = SNAPSHOT_HEADER_BYTES + count * SNAPSHOT_RECORD_BYTES;
        let expected_len = payload_len + SNAPSHOT_CHECKSUM_BYTES;
        if bytes.len() != expected_len {
            return Err(SpatialError::InvalidSnapshot);
        }

        let mut hasher = Sha256Hasher::new();
        hasher.update(&bytes[..payload_len]);
        let expected_digest = hasher.digest();
        let mut diff = 0u8;
        let mut k = 0;
        while k < SNAPSHOT_CHECKSUM_BYTES {
            diff |= expected_digest[k] ^ bytes[payload_len + k];
            k += 1;
        }
        if diff != 0 {
            return Err(SpatialError::ChecksumMismatch);
        }

        let mut staging = [BodyEntry::EMPTY; MAX_BODIES];
        let mut offset = SNAPSHOT_HEADER_BYTES;
        let mut i = 0;
        while i < count {
            let id = u32::from_le_bytes([
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ]);
            let layer_mask = u32::from_le_bytes([
                bytes[offset + 4],
                bytes[offset + 5],
                bytes[offset + 6],
                bytes[offset + 7],
            ]);
            let query_mask = u32::from_le_bytes([
                bytes[offset + 8],
                bytes[offset + 9],
                bytes[offset + 10],
                bytes[offset + 11],
            ]);
            let min_x = i32::from_le_bytes([
                bytes[offset + 12],
                bytes[offset + 13],
                bytes[offset + 14],
                bytes[offset + 15],
            ]);
            let min_y = i32::from_le_bytes([
                bytes[offset + 16],
                bytes[offset + 17],
                bytes[offset + 18],
                bytes[offset + 19],
            ]);
            let max_x = i32::from_le_bytes([
                bytes[offset + 20],
                bytes[offset + 21],
                bytes[offset + 22],
                bytes[offset + 23],
            ]);
            let max_y = i32::from_le_bytes([
                bytes[offset + 24],
                bytes[offset + 25],
                bytes[offset + 26],
                bytes[offset + 27],
            ]);
            let aabb = Aabb2I::new(min_x, min_y, max_x, max_y)?;
            staging[i] = BodyEntry {
                id,
                layer_mask,
                query_mask,
                aabb,
            };
            offset += SNAPSHOT_RECORD_BYTES;
            i += 1;
        }

        staging[..count].sort_unstable_by_key(|b| b.id);
        let mut j = 1;
        while j < count {
            if staging[j].id == staging[j - 1].id {
                return Err(SpatialError::DuplicateBodyId);
            }
            j += 1;
        }

        self.bodies[..count].copy_from_slice(&staging[..count]);
        self.len = count;
        self.rebuild_bvh();
        Ok(())
    }

    /// Constructs a new [`SpatialIndex2D`] from a `GSP1` binary snapshot.
    pub fn from_snapshot(bytes: &[u8]) -> Result<Self, SpatialError> {
        let mut idx = Self::new();
        idx.decode_snapshot(bytes)?;
        Ok(idx)
    }

    /// Computes the canonical FIPS 180-4 SHA-256 digest of the spatial index state.
    ///
    /// Performs **0 B** heap allocation.
    pub fn spatial_digest(&self) -> [u8; 32] {
        let mut hasher = Sha256Hasher::new();
        hasher.update(SPATIAL_DIGEST_DOMAIN);
        hasher.update(&(self.len as u32).to_le_bytes());
        let mut i = 0;
        while i < self.len {
            let b = self.bodies[i];
            hasher.update(&b.id.to_le_bytes());
            hasher.update(&b.layer_mask.to_le_bytes());
            hasher.update(&b.query_mask.to_le_bytes());
            hasher.update(&b.aabb.min_x.to_le_bytes());
            hasher.update(&b.aabb.min_y.to_le_bytes());
            hasher.update(&b.aabb.max_x.to_le_bytes());
            hasher.update(&b.aabb.max_y.to_le_bytes());
            i += 1;
        }
        hasher.digest()
    }
}
