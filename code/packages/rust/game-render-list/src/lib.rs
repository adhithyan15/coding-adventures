//! # Deterministic 2D Render-Command List (`game-render-list`, `GBL-057` / `ITEM-32`)
//!
//! Pure, zero-ambient-authority (`"capabilities": []`), `#![forbid(unsafe_code)]`,
//! `#![deny(missing_docs)]`, 100% pure integer (zero `f32`/`f64`/`libm`),
//! zero-heap-allocation-hot-loop deterministic 2D render-command list, canonical
//! frame digest, and `GRL1` binary wire codec.
//!
//! ## Architectural Separation: Simulation vs. Host Rendering
//!
//! ```text
//!   [ Deterministic Game Simulation ]
//!        │
//!        │  begin_frame(frame_id, w, h)
//!        │  submit(layer, y_sort, DrawCommand::...)   <-- auto-assigns monotonic order: u32
//!        ▼
//!   [ RenderList ]  (pre-allocated capacity <= 16_384, clip depth <= 32)
//!        │
//!        │  finalize() -> in-place sort_unstable + clip balance + SHA-256
//!        ▼
//!   [ FinalizedFrame<'_> ]  (read-only sorted command slice + 32-byte golden digest)
//!        ├──► Headless Golden Tests : frame.digest() == expected_sha256
//!        ├──► Wire Transport (GRL1) : encode(&frame, buf) / decode(wire, &mut list)
//!        └──► Host Renderer Backend : iterates frame.items() sequentially
//! ```
//!
//! ## Why Ties Never Depend on Unstable Sort or Hash Order
//!
//! Every [`DrawItem`] carries [`SortKey`] `{ layer: i16, y_sort: i32, order: u32 }`.
//! When [`RenderList::submit`] accepts a command, it assigns `order = self.next_order`
//! and increments `self.next_order` monotonically (`0, 1, 2, ...`). Because `order` is
//! strictly unique within every frame, `(layer, y_sort, order)` defines a **strict
//! total order** over all submitted commands. Therefore `slice::sort_unstable_by_key`
//! runs **strictly in-place with 0 B heap allocation** while producing a 100%
//! deterministic, insertion-order-preserving result on equal `(layer, y_sort)`.
//!
//! ## GRL1 Canonical Little-Endian Wire Layout
//!
//! ```text
//!   Offset   Size   Field
//!   ──────   ────   ──────────────────────────────────────────────────
//!   0        4      magic          = b"GRL1"
//!   4        2      version        = 1u16 (little-endian)
//!   6        2      flags          = 0u16 (reserved, must be 0)
//!   8        8      frame_id       = u64  (little-endian)
//!   16       2      viewport_w     = u16  (1..=16_384)
//!   18       2      viewport_h     = u16  (1..=16_384)
//!   20       4      command_count  = u32  (0..=16_384)
//!   24       var    records[0..command_count] (each: SortKey 10B + tag 1B + body)
//!   end-32   32     sha256_trailer = SHA-256(wire[0..end-32])
//! ```
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** Declares `"capabilities": []` in
//!   `required_capabilities.json`; zero filesystem, network, process, clock,
//!   environment, or thread access.
//! * **Zero Unsafe (`CAP002`):** Enforces `#![forbid(unsafe_code)]` and
//!   `#![deny(missing_docs)]` crate-wide.
//! * **Zero-Allocation Hot Path (`VER07`):** Only [`RenderList::new`] allocates
//!   the fixed-capacity backing `Vec`. `begin_frame`, `submit`, `finalize`,
//!   `encode`, and `decode` perform **0 B** of heap allocation.
//! * **Atomic Error Preservation (`CWE-20` / `CWE-345`):** Both [`RenderList`]
//!   mutators and [`decode`] validate all headers, trailing SHA-256 integrity,
//!   bounds, sort canonicalization, and clip-stack balance before committing any
//!   state, leaving the destination completely untouched on any `Err`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::fmt;

use coding_adventures_sha256::{sha256, Sha256Hasher};

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;

pub use capabilities::PureCapabilities;

/// Maximum number of commands permitted in a [`RenderList`] (`16_384`, `CWE-400`).
pub const MAX_COMMANDS: usize = 16_384;

/// Maximum nested `PushClip` depth permitted in a [`RenderList`] (`32`, `CWE-400`).
pub const MAX_CLIP_DEPTH: usize = 32;

/// Maximum viewport width or height in pixels (`16_384`, `CWE-400` / `CWE-20`).
pub const MAX_VIEWPORT_DIM: u16 = 16_384;

/// Four-byte magic prefix for the canonical `GRL1` wire format.
pub const WIRE_MAGIC: [u8; 4] = *b"GRL1";

/// Canonical `GRL1` wire format version (`1`).
pub const WIRE_VERSION: u16 = 1;

/// Fixed byte size of the `GRL1` wire header (`24` bytes).
pub const WIRE_HEADER_BYTES: usize = 24;

/// Fixed byte size of the trailing SHA-256 wire integrity digest (`32` bytes).
pub const WIRE_TRAILER_BYTES: usize = 32;

/// Minimum valid `GRL1` wire size (empty frame: header + trailer = `56` bytes).
pub const MIN_WIRE_BYTES: usize = WIRE_HEADER_BYTES + WIRE_TRAILER_BYTES;

/// Byte size of a serialized [`SortKey`] (`layer: i16` + `y_sort: i32` + `order: u32` = `10` bytes).
const SORT_KEY_WIRE_BYTES: usize = 10;

/// Maximum byte size of a single encoded [`DrawItem`] (`SortKey` 10B + tag 1B + `Sprite` 22B = `33` bytes).
pub const MAX_RECORD_WIRE_BYTES: usize = 33;

/// Minimum byte size of a single encoded [`DrawItem`] (`SortKey` 10B + tag 1B + `PopClip` 0B = `11` bytes).
pub const MIN_RECORD_WIRE_BYTES: usize = 11;

/// Maximum valid `GRL1` wire size (`24 + 16_384 * 33 + 32 = 540_728` bytes, `CWE-400`).
pub const MAX_WIRE_BYTES: usize =
    WIRE_HEADER_BYTES + MAX_COMMANDS * MAX_RECORD_WIRE_BYTES + WIRE_TRAILER_BYTES;

/// Domain separation prefix hashed into every canonical [`FinalizedFrame`] digest.
const FRAME_DIGEST_DOMAIN: &[u8] = b"GRL1-FRAME-V1\0";

/// Discriminant tag values for [`DrawCommand`] in `GRL1` wire encoding and frame hashing.
const TAG_CLEAR: u8 = 0;
const TAG_PUSH_CLIP: u8 = 1;
const TAG_POP_CLIP: u8 = 2;
const TAG_FILL_RECT: u8 = 3;
const TAG_TILE_SPAN: u8 = 4;
const TAG_SPRITE: u8 = 5;
const TAG_LINE: u8 = 6;

/// Errors returned by `game-render-list` constructors, validators, builders, and wire codecs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RenderError {
    /// Configured `max_commands` was `0`.
    InvalidCommandCapacity,
    /// Configured `max_clip_depth` was `0`.
    InvalidClipDepthCapacity,
    /// Viewport width or height was `0` or exceeded [`MAX_VIEWPORT_DIM`].
    InvalidViewport,
    /// Attempted to submit or finalize while no frame was active (`begin_frame` not called).
    FrameNotActive,
    /// Attempted to submit into a frame that has already been finalized.
    FrameAlreadyFinalized,
    /// Command count or wire length exceeded capacity or [`MAX_COMMANDS`] / [`MAX_WIRE_BYTES`].
    CommandCapacityExceeded,
    /// Clip stack nesting depth exceeded `max_clip_depth` or [`MAX_CLIP_DEPTH`].
    ClipStackOverflow,
    /// Clip stack had an unmatched `PopClip` or an unclosed `PushClip` at `finalize`.
    UnbalancedClipStack,
    /// Monotonic command `order` counter reached `u32::MAX` overflow boundary (`CWE-190`).
    OrderOverflow,
    /// Pure-integer coordinate or dimension arithmetic exceeded `i32` bounds (`CWE-190`).
    ArithmeticOverflow,
    /// Caller-supplied output slice was smaller than required by [`encode`].
    BufferTooSmall,
    /// Wire payload did not begin with [`WIRE_MAGIC`] (`GRL1`).
    InvalidMagic,
    /// Wire payload carried an unsupported version (`!= 1`).
    UnsupportedVersion,
    /// Wire header carried non-zero reserved flags or malformed metadata.
    InvalidWireHeader,
    /// Wire buffer ended before the header, declared records, or trailing digest completed.
    TruncatedWire,
    /// Wire payload contained unconsumed trailing bytes before the SHA-256 trailer.
    TrailingBytes,
    /// Trailing SHA-256 digest did not match the wire header and payload bytes (`CWE-345`).
    IntegrityCheckFailed,
    /// Wire command record carried an unknown [`DrawCommand`] discriminant tag (`> 6`).
    InvalidCommandTag,
    /// Wire command records were not in strictly increasing canonical [`SortKey`] order.
    NonCanonicalOrder,
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCommandCapacity => {
                write!(f, "max_commands must be within 1..={MAX_COMMANDS}")
            }
            Self::InvalidClipDepthCapacity => {
                write!(f, "max_clip_depth must be within 1..={MAX_CLIP_DEPTH}")
            }
            Self::InvalidViewport => write!(
                f,
                "viewport width and height must be within 1..={MAX_VIEWPORT_DIM}"
            ),
            Self::FrameNotActive => write!(f, "no active frame; call begin_frame first"),
            Self::FrameAlreadyFinalized => {
                write!(
                    f,
                    "frame already finalized; call begin_frame for next frame"
                )
            }
            Self::CommandCapacityExceeded => write!(f, "render command capacity exceeded"),
            Self::ClipStackOverflow => write!(f, "clip stack depth exceeded configured limit"),
            Self::UnbalancedClipStack => write!(f, "clip stack PushClip/PopClip is unbalanced"),
            Self::OrderOverflow => write!(f, "monotonic draw order counter overflow"),
            Self::ArithmeticOverflow => write!(f, "integer coordinate arithmetic overflow"),
            Self::BufferTooSmall => write!(f, "output encode buffer is too small"),
            Self::InvalidMagic => write!(f, "invalid GRL1 wire magic"),
            Self::UnsupportedVersion => write!(f, "unsupported GRL1 wire version"),
            Self::InvalidWireHeader => write!(f, "invalid GRL1 wire header flags"),
            Self::TruncatedWire => write!(f, "truncated GRL1 wire buffer"),
            Self::TrailingBytes => write!(f, "unexpected trailing bytes in GRL1 payload"),
            Self::IntegrityCheckFailed => write!(f, "GRL1 trailing SHA-256 integrity check failed"),
            Self::InvalidCommandTag => write!(f, "unknown GRL1 draw command tag"),
            Self::NonCanonicalOrder => {
                write!(f, "GRL1 records are not strictly sorted by SortKey")
            }
        }
    }
}

impl std::error::Error for RenderError {}

// ---------------------------------------------------------------------------
// Warrant Contract Validators (matching code/specs/game-render-list.warrant)
// ---------------------------------------------------------------------------

/// Validate `max_commands` (`1..=MAX_COMMANDS`) per the Warrant contract.
#[inline]
pub const fn validate_max_commands(max_commands: usize) -> Result<bool, RenderError> {
    if max_commands == 0 {
        Err(RenderError::InvalidCommandCapacity)
    } else if max_commands > MAX_COMMANDS {
        Err(RenderError::CommandCapacityExceeded)
    } else {
        Ok(true)
    }
}

/// Validate `max_clip_depth` (`1..=MAX_CLIP_DEPTH`) per the Warrant contract.
#[inline]
pub const fn validate_max_clip_depth(max_clip_depth: usize) -> Result<bool, RenderError> {
    if max_clip_depth == 0 {
        Err(RenderError::InvalidClipDepthCapacity)
    } else if max_clip_depth > MAX_CLIP_DEPTH {
        Err(RenderError::ClipStackOverflow)
    } else {
        Ok(true)
    }
}

/// Validate a viewport width or height (`1..=MAX_VIEWPORT_DIM`) per the Warrant contract.
#[inline]
pub const fn validate_viewport_dim(dim: u16) -> Result<bool, RenderError> {
    if dim >= 1 && dim <= MAX_VIEWPORT_DIM {
        Ok(true)
    } else {
        Err(RenderError::InvalidViewport)
    }
}

/// Validate a `GRL1` wire version (`== WIRE_VERSION`) per the Warrant contract.
#[inline]
pub const fn validate_wire_version(version: u16) -> Result<bool, RenderError> {
    if version == WIRE_VERSION {
        Ok(true)
    } else {
        Err(RenderError::UnsupportedVersion)
    }
}

/// Validate a serialized [`DrawCommand`] tag (`0..=6`) per the Warrant contract.
#[inline]
pub const fn validate_command_tag(tag: u8) -> Result<bool, RenderError> {
    if tag <= TAG_LINE {
        Ok(true)
    } else {
        Err(RenderError::InvalidCommandTag)
    }
}

/// Validate total `GRL1` wire byte length (`MIN_WIRE_BYTES..=MAX_WIRE_BYTES`) per the Warrant contract.
#[inline]
pub const fn validate_wire_len(wire_len: usize) -> Result<bool, RenderError> {
    if wire_len < MIN_WIRE_BYTES {
        Err(RenderError::TruncatedWire)
    } else if wire_len > MAX_WIRE_BYTES {
        Err(RenderError::CommandCapacityExceeded)
    } else {
        Ok(true)
    }
}

// ---------------------------------------------------------------------------
// Core Pure-Integer Geometry & Draw Command Types
// ---------------------------------------------------------------------------

/// Axis-aligned integer pixel rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct IntRect {
    /// Left X coordinate in pixels (may be negative when partially offscreen).
    pub x: i32,
    /// Top Y coordinate in pixels (may be negative when partially offscreen).
    pub y: i32,
    /// Width in pixels (`0..=u16::MAX`).
    pub width: u16,
    /// Height in pixels (`0..=u16::MAX`).
    pub height: u16,
}

impl IntRect {
    /// Construct an [`IntRect`] from pure-integer origin and dimensions.
    #[inline]
    #[must_use]
    pub const fn new(x: i32, y: i32, width: u16, height: u16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Return `true` if either dimension is zero.
    #[inline]
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Exact right edge `x + width` widened to `i64` (never overflows).
    #[inline]
    #[must_use]
    pub const fn right_i64(self) -> i64 {
        (self.x as i64) + (self.width as i64)
    }

    /// Exact bottom edge `y + height` widened to `i64` (never overflows).
    #[inline]
    #[must_use]
    pub const fn bottom_i64(self) -> i64 {
        (self.y as i64) + (self.height as i64)
    }

    /// Checked right edge `x + width` in `i32`, returning [`RenderError::ArithmeticOverflow`] on wrap.
    #[inline]
    pub const fn checked_right(self) -> Result<i32, RenderError> {
        match self.x.checked_add(self.width as i32) {
            Some(v) => Ok(v),
            None => Err(RenderError::ArithmeticOverflow),
        }
    }

    /// Checked bottom edge `y + height` in `i32`, returning [`RenderError::ArithmeticOverflow`] on wrap.
    #[inline]
    pub const fn checked_bottom(self) -> Result<i32, RenderError> {
        match self.y.checked_add(self.height as i32) {
            Some(v) => Ok(v),
            None => Err(RenderError::ArithmeticOverflow),
        }
    }

    /// Compute the exact intersection of two rectangles without integer overflow.
    ///
    /// Returns `None` if the rectangles do not overlap (empty area).
    /// Because the intersection width cannot exceed `min(self.width, other.width) <= u16::MAX`,
    /// the resulting dimensions always fit in `u16`.
    #[inline]
    #[must_use]
    pub const fn intersect(self, other: Self) -> Option<Self> {
        if self.is_empty() || other.is_empty() {
            return None;
        }
        let left = if self.x >= other.x { self.x } else { other.x };
        let top = if self.y >= other.y { self.y } else { other.y };
        let r1 = self.right_i64();
        let r2 = other.right_i64();
        let right = if r1 <= r2 { r1 } else { r2 };
        let b1 = self.bottom_i64();
        let b2 = other.bottom_i64();
        let bottom = if b1 <= b2 { b1 } else { b2 };

        let w = right - (left as i64);
        let h = bottom - (top as i64);
        if w <= 0 || h <= 0 {
            return None;
        }
        Some(Self {
            x: left,
            y: top,
            width: w as u16,
            height: h as u16,
        })
    }

    /// Clip this rectangle to a bounded viewport `[0..viewport_w, 0..viewport_h]`.
    #[inline]
    pub const fn clip_to_viewport(
        self,
        viewport_w: u16,
        viewport_h: u16,
    ) -> Result<Option<Self>, RenderError> {
        if let Err(e) = validate_viewport_dim(viewport_w) {
            return Err(e);
        }
        if let Err(e) = validate_viewport_dim(viewport_h) {
            return Err(e);
        }
        Ok(self.intersect(Self::new(0, 0, viewport_w, viewport_h)))
    }
}

/// Strictly pure-integer 2D render command emitted by simulation logic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DrawCommand {
    /// Clear the active render target (or clip region) to an RGBA8888 color.
    Clear {
        /// Packed RGBA8888 color value.
        color_rgba: u32,
    },
    /// Push a rectangular scissor/clip region onto the host clip stack.
    PushClip {
        /// Clip rectangle in integer pixel coordinates.
        rect: IntRect,
    },
    /// Pop the most recently pushed clip rectangle.
    PopClip,
    /// Fill an axis-aligned rectangle with a solid RGBA8888 color.
    FillRect {
        /// Target rectangle in integer pixel coordinates.
        rect: IntRect,
        /// Packed RGBA8888 fill color.
        color_rgba: u32,
    },
    /// Draw a tile from a tileset bank.
    TileSpan {
        /// Tileset resource identifier.
        tileset_id: u16,
        /// Tile index within the tileset.
        tile_index: u16,
        /// Destination X coordinate in pixels.
        dst_x: i32,
        /// Destination Y coordinate in pixels.
        dst_y: i32,
        /// Span width in pixels.
        width: u16,
        /// Span height in pixels.
        height: u16,
        /// Flip/rotation bitflags (caller-defined integer mask).
        flip_flags: u8,
        /// Indexed palette bank selector.
        palette_bank: u8,
    },
    /// Draw a sprite frame from a sprite sheet.
    Sprite {
        /// Sprite sheet resource identifier.
        sheet_id: u16,
        /// Frame index within the sprite sheet.
        frame_index: u16,
        /// Destination X coordinate in pixels.
        dst_x: i32,
        /// Destination Y coordinate in pixels.
        dst_y: i32,
        /// Draw width in pixels.
        width: u16,
        /// Draw height in pixels.
        height: u16,
        /// Flip/rotation bitflags.
        flip_flags: u8,
        /// Indexed palette bank selector.
        palette_bank: u8,
        /// Packed RGBA8888 multiplicative tint color.
        tint_rgba: u32,
    },
    /// Draw an integer-endpoint 2D line segment.
    Line {
        /// Start X coordinate in pixels.
        x0: i32,
        /// Start Y coordinate in pixels.
        y0: i32,
        /// End X coordinate in pixels.
        x1: i32,
        /// End Y coordinate in pixels.
        y1: i32,
        /// Packed RGBA8888 line color.
        color_rgba: u32,
    },
}

impl DrawCommand {
    /// Return the canonical `GRL1` wire tag (`0..=6`) for this command variant.
    #[inline]
    #[must_use]
    pub const fn wire_tag(&self) -> u8 {
        match self {
            Self::Clear { .. } => TAG_CLEAR,
            Self::PushClip { .. } => TAG_PUSH_CLIP,
            Self::PopClip => TAG_POP_CLIP,
            Self::FillRect { .. } => TAG_FILL_RECT,
            Self::TileSpan { .. } => TAG_TILE_SPAN,
            Self::Sprite { .. } => TAG_SPRITE,
            Self::Line { .. } => TAG_LINE,
        }
    }

    /// Return the canonical byte length of this command's serialized body (excluding `SortKey` and tag).
    #[inline]
    #[must_use]
    const fn body_wire_len(&self) -> usize {
        match self {
            Self::Clear { .. } => 4,
            Self::PushClip { .. } => 12,
            Self::PopClip => 0,
            Self::FillRect { .. } => 16,
            Self::TileSpan { .. } => 18,
            Self::Sprite { .. } => 22,
            Self::Line { .. } => 20,
        }
    }

    /// Checked bounding rectangle for rectangular commands, rejecting `i32` edge overflow (`CWE-190`).
    ///
    /// Returns `Ok(None)` for `Clear`, `PopClip`, and `Line` (or `Ok(Some(rect))` when
    /// `rect.checked_right()` and `rect.checked_bottom()` succeed without `i32` overflow).
    #[inline]
    pub const fn checked_bounds(&self) -> Result<Option<IntRect>, RenderError> {
        let rect = match *self {
            Self::PushClip { rect } | Self::FillRect { rect, .. } => rect,
            Self::TileSpan {
                dst_x,
                dst_y,
                width,
                height,
                ..
            }
            | Self::Sprite {
                dst_x,
                dst_y,
                width,
                height,
                ..
            } => IntRect::new(dst_x, dst_y, width, height),
            Self::Clear { .. } | Self::PopClip | Self::Line { .. } => return Ok(None),
        };
        if let Err(e) = rect.checked_right() {
            return Err(e);
        }
        if let Err(e) = rect.checked_bottom() {
            return Err(e);
        }
        Ok(Some(rect))
    }

    /// Checked absolute span `(dx, dy)` in `u32` for [`DrawCommand::Line`] without signed overflow (`CWE-190`).
    #[inline]
    #[must_use]
    pub const fn line_abs_span(&self) -> Option<(u32, u32)> {
        match *self {
            Self::Line { x0, y0, x1, y1, .. } => Some((x1.abs_diff(x0), y1.abs_diff(y0))),
            _ => None,
        }
    }
}

/// Deterministic total-order sort key attached to every submitted draw item.
///
/// Field declaration order (`layer`, `y_sort`, `order`) matches the lexicographic
/// `Ord` implementation: primary sort by signed `layer`, secondary sort by signed
/// `y_sort`, and final deterministic tie-break by monotonic submission `order`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SortKey {
    /// Coarse render layer (signed so background layers can use negative indices).
    pub layer: i16,
    /// Painter's-algorithm Y coordinate within a layer.
    pub y_sort: i32,
    /// Auto-assigned monotonic submission counter within the frame.
    pub order: u32,
}

impl SortKey {
    /// Checked increment of a monotonic `order` counter (`CWE-190`).
    #[inline]
    pub const fn checked_next_order(current_order: u32) -> Result<u32, RenderError> {
        match current_order.checked_add(1) {
            Some(next) => Ok(next),
            None => Err(RenderError::OrderOverflow),
        }
    }
}

/// A draw command paired with its deterministic [`SortKey`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DrawItem {
    /// Total-order sort key.
    pub key: SortKey,
    /// Pure-integer draw command payload.
    pub command: DrawCommand,
}

impl DrawItem {
    /// Exact serialized byte length of this item in `GRL1` format.
    #[inline]
    #[must_use]
    const fn wire_len(&self) -> usize {
        SORT_KEY_WIRE_BYTES + 1 + self.command.body_wire_len()
    }
}

// ---------------------------------------------------------------------------
// RenderList & FinalizedFrame
// ---------------------------------------------------------------------------

/// Fixed-capacity deterministic 2D render-command list.
///
/// Allocates its command backing buffer once in [`RenderList::new`] and performs
/// **zero heap allocations** across [`RenderList::begin_frame`], [`RenderList::submit`],
/// [`RenderList::finalize`], [`encode`], and [`decode`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderList {
    items: Vec<DrawItem>,
    max_commands: usize,
    max_clip_depth: usize,
    frame_id: u64,
    viewport_w: u16,
    viewport_h: u16,
    next_order: u32,
    open_clips: usize,
    max_depth_seen: u16,
    in_frame: bool,
    finalized: bool,
    digest: [u8; 32],
}

impl RenderList {
    /// Construct a new [`RenderList`] with pre-allocated fixed capacity.
    ///
    /// Rejects `max_commands` outside `1..=MAX_COMMANDS` and `max_clip_depth`
    /// outside `1..=MAX_CLIP_DEPTH` (`CWE-400`).
    pub fn new(max_commands: usize, max_clip_depth: usize) -> Result<Self, RenderError> {
        validate_max_commands(max_commands)?;
        validate_max_clip_depth(max_clip_depth)?;
        Ok(Self {
            items: Vec::with_capacity(max_commands),
            max_commands,
            max_clip_depth,
            frame_id: 0,
            viewport_w: 1,
            viewport_h: 1,
            next_order: 0,
            open_clips: 0,
            max_depth_seen: 0,
            in_frame: false,
            finalized: false,
            digest: [0u8; 32],
        })
    }

    /// Configured maximum number of commands for this list.
    #[inline]
    #[must_use]
    pub const fn max_commands(&self) -> usize {
        self.max_commands
    }

    /// Configured maximum clip-stack nesting depth for this list.
    #[inline]
    #[must_use]
    pub const fn max_clip_depth(&self) -> usize {
        self.max_clip_depth
    }

    /// Current number of submitted (or decoded) commands in the active frame.
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Return `true` if the active frame currently has zero commands.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Current frame identifier.
    #[inline]
    #[must_use]
    pub const fn frame_id(&self) -> u64 {
        self.frame_id
    }

    /// Current bounded viewport dimensions `(viewport_w, viewport_h)`.
    #[inline]
    #[must_use]
    pub const fn viewport(&self) -> (u16, u16) {
        (self.viewport_w, self.viewport_h)
    }

    /// Return `true` if [`RenderList::finalize`] (or [`decode`]) has sealed the current frame.
    #[inline]
    #[must_use]
    pub const fn is_finalized(&self) -> bool {
        self.finalized
    }

    /// Current unclosed `PushClip` nesting depth during submission.
    #[inline]
    #[must_use]
    pub const fn open_clip_depth(&self) -> usize {
        self.open_clips
    }

    /// Reset the list for a new frame with **0 B heap allocation**.
    ///
    /// Validates `viewport_w` and `viewport_h` in `1..=MAX_VIEWPORT_DIM` before
    /// modifying any field, preserving previous state atomically on error.
    pub fn begin_frame(
        &mut self,
        frame_id: u64,
        viewport_w: u16,
        viewport_h: u16,
    ) -> Result<(), RenderError> {
        validate_viewport_dim(viewport_w)?;
        validate_viewport_dim(viewport_h)?;

        self.items.clear();
        self.frame_id = frame_id;
        self.viewport_w = viewport_w;
        self.viewport_h = viewport_h;
        self.next_order = 0;
        self.open_clips = 0;
        self.max_depth_seen = 0;
        self.in_frame = true;
        self.finalized = false;
        self.digest = [0u8; 32];
        Ok(())
    }

    /// Submit one draw command with `(layer, y_sort)` and an auto-assigned monotonic `order`.
    ///
    /// Performs **0 B heap allocation** and leaves `self` unchanged on any error
    /// (frame not active, already finalized, capacity exceeded, clip stack overflow/underflow,
    /// or order counter overflow).
    pub fn submit(
        &mut self,
        layer: i16,
        y_sort: i32,
        command: DrawCommand,
    ) -> Result<SortKey, RenderError> {
        if !self.in_frame {
            return Err(RenderError::FrameNotActive);
        }
        if self.finalized {
            return Err(RenderError::FrameAlreadyFinalized);
        }
        if self.items.len() >= self.max_commands {
            return Err(RenderError::CommandCapacityExceeded);
        }

        let next_order = SortKey::checked_next_order(self.next_order)?;

        let next_clip_depth = match command {
            DrawCommand::PushClip { .. } => {
                if self.open_clips >= self.max_clip_depth {
                    return Err(RenderError::ClipStackOverflow);
                }
                self.open_clips + 1
            }
            DrawCommand::PopClip => {
                if self.open_clips == 0 {
                    return Err(RenderError::UnbalancedClipStack);
                }
                self.open_clips - 1
            }
            _ => self.open_clips,
        };

        let key = SortKey {
            layer,
            y_sort,
            order: self.next_order,
        };
        self.items.push(DrawItem { key, command });
        self.next_order = next_order;
        self.open_clips = next_clip_depth;
        Ok(key)
    }

    /// Convenience wrapper to submit [`DrawCommand::Clear`].
    #[inline]
    pub fn submit_clear(
        &mut self,
        layer: i16,
        y_sort: i32,
        color_rgba: u32,
    ) -> Result<SortKey, RenderError> {
        self.submit(layer, y_sort, DrawCommand::Clear { color_rgba })
    }

    /// Convenience wrapper to submit [`DrawCommand::PushClip`].
    #[inline]
    pub fn push_clip(
        &mut self,
        layer: i16,
        y_sort: i32,
        rect: IntRect,
    ) -> Result<SortKey, RenderError> {
        self.submit(layer, y_sort, DrawCommand::PushClip { rect })
    }

    /// Convenience wrapper to submit [`DrawCommand::PopClip`].
    #[inline]
    pub fn pop_clip(&mut self, layer: i16, y_sort: i32) -> Result<SortKey, RenderError> {
        self.submit(layer, y_sort, DrawCommand::PopClip)
    }

    /// Convenience wrapper to submit [`DrawCommand::FillRect`].
    #[inline]
    pub fn fill_rect(
        &mut self,
        layer: i16,
        y_sort: i32,
        rect: IntRect,
        color_rgba: u32,
    ) -> Result<SortKey, RenderError> {
        self.submit(layer, y_sort, DrawCommand::FillRect { rect, color_rgba })
    }

    /// Convenience wrapper to submit [`DrawCommand::Line`].
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn line(
        &mut self,
        layer: i16,
        y_sort: i32,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color_rgba: u32,
    ) -> Result<SortKey, RenderError> {
        self.submit(
            layer,
            y_sort,
            DrawCommand::Line {
                x0,
                y0,
                x1,
                y1,
                color_rgba,
            },
        )
    }

    /// Finalize the active frame with **0 B heap allocation**.
    ///
    /// 1. Verifies an active frame and balanced clip stack (`open_clips == 0`).
    /// 2. Sorts all submitted items in-place by total [`SortKey`] (`sort_unstable_by_key`).
    /// 3. Validates clip-stack balance and depth limit across the sorted stream
    ///    (catching cases where mismatched `(layer, y_sort)` reordered `PopClip` before `PushClip`).
    /// 4. Computes the canonical `SHA-256` frame digest for headless golden-frame testing.
    /// 5. Returns a read-only [`FinalizedFrame`] view.
    pub fn finalize(&mut self) -> Result<FinalizedFrame<'_>, RenderError> {
        if !self.in_frame {
            return Err(RenderError::FrameNotActive);
        }
        if self.finalized {
            return Ok(self.finalized_view());
        }
        if self.open_clips != 0 {
            return Err(RenderError::UnbalancedClipStack);
        }

        self.items.sort_unstable_by_key(|item| item.key);

        let max_depth_seen = validate_sorted_clip_balance(&self.items, self.max_clip_depth)?;
        let digest =
            compute_frame_digest(self.frame_id, self.viewport_w, self.viewport_h, &self.items)?;

        self.max_depth_seen = max_depth_seen;
        self.digest = digest;
        self.finalized = true;
        Ok(self.finalized_view())
    }

    /// Obtain a read-only [`FinalizedFrame`] view if the current frame is finalized.
    pub fn finalized_frame(&self) -> Result<FinalizedFrame<'_>, RenderError> {
        if !self.in_frame {
            return Err(RenderError::FrameNotActive);
        }
        if !self.finalized {
            return Err(RenderError::UnbalancedClipStack);
        }
        Ok(self.finalized_view())
    }

    #[inline]
    fn finalized_view(&self) -> FinalizedFrame<'_> {
        FinalizedFrame {
            frame_id: self.frame_id,
            viewport_w: self.viewport_w,
            viewport_h: self.viewport_h,
            max_clip_depth_seen: self.max_depth_seen,
            digest: self.digest,
            items: &self.items,
        }
    }
}

/// Read-only view of a sorted, clip-validated, SHA-256-sealed render frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FinalizedFrame<'a> {
    frame_id: u64,
    viewport_w: u16,
    viewport_h: u16,
    max_clip_depth_seen: u16,
    digest: [u8; 32],
    items: &'a [DrawItem],
}

impl<'a> FinalizedFrame<'a> {
    /// Frame identifier passed to [`RenderList::begin_frame`].
    #[inline]
    #[must_use]
    pub const fn frame_id(&self) -> u64 {
        self.frame_id
    }

    /// Bounded viewport width in pixels (`1..=MAX_VIEWPORT_DIM`).
    #[inline]
    #[must_use]
    pub const fn viewport_w(&self) -> u16 {
        self.viewport_w
    }

    /// Bounded viewport height in pixels (`1..=MAX_VIEWPORT_DIM`).
    #[inline]
    #[must_use]
    pub const fn viewport_h(&self) -> u16 {
        self.viewport_h
    }

    /// Maximum nested `PushClip` depth observed across the finalized stream.
    #[inline]
    #[must_use]
    pub const fn max_clip_depth_seen(&self) -> u16 {
        self.max_clip_depth_seen
    }

    /// Canonical `SHA-256` digest of `(frame_id, viewport, sorted DrawItems)`.
    #[inline]
    #[must_use]
    pub const fn digest(&self) -> [u8; 32] {
        self.digest
    }

    /// Sorted read-only slice of finalized [`DrawItem`]s.
    #[inline]
    #[must_use]
    pub const fn items(&self) -> &'a [DrawItem] {
        self.items
    }

    /// Number of commands in this finalized frame.
    #[inline]
    #[must_use]
    pub const fn len(&self) -> usize {
        self.items.len()
    }

    /// Return `true` if this finalized frame contains zero commands.
    #[inline]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Exact number of bytes required by [`encode`] to serialize this frame as `GRL1`.
    #[must_use]
    pub fn wire_len(&self) -> usize {
        let mut payload_bytes = 0usize;
        for item in self.items {
            payload_bytes += item.wire_len();
        }
        WIRE_HEADER_BYTES + payload_bytes + WIRE_TRAILER_BYTES
    }
}

// ---------------------------------------------------------------------------
// Canonical Wire Codec (GRL1, Little-Endian + Trailing SHA-256)
// ---------------------------------------------------------------------------

/// Encode a [`FinalizedFrame`] into caller-provided `out` in canonical `GRL1` format.
///
/// Layout: `GRL1` magic (4B) + version (2B) + flags (2B) + frame_id (8B) +
/// viewport_w (2B) + viewport_h (2B) + command_count (4B) + payload records +
/// trailing SHA-256 over all preceding bytes (32B).
///
/// Performs **0 B heap allocation** and leaves `out` untouched if `out.len() < frame.wire_len()`.
pub fn encode(frame: &FinalizedFrame<'_>, out: &mut [u8]) -> Result<usize, RenderError> {
    if frame.items.len() > MAX_COMMANDS {
        return Err(RenderError::CommandCapacityExceeded);
    }
    let total_len = frame.wire_len();
    if out.len() < total_len {
        return Err(RenderError::BufferTooSmall);
    }
    let cmd_count_u32 =
        u32::try_from(frame.items.len()).map_err(|_| RenderError::CommandCapacityExceeded)?;

    let mut cursor = 0usize;
    write_bytes(out, &mut cursor, &WIRE_MAGIC)?;
    write_u16(out, &mut cursor, WIRE_VERSION)?;
    write_u16(out, &mut cursor, 0)?;
    write_u64(out, &mut cursor, frame.frame_id)?;
    write_u16(out, &mut cursor, frame.viewport_w)?;
    write_u16(out, &mut cursor, frame.viewport_h)?;
    write_u32(out, &mut cursor, cmd_count_u32)?;

    for item in frame.items {
        write_item(out, &mut cursor, item)?;
    }

    let trailer_digest = sha256(&out[..cursor]);
    write_bytes(out, &mut cursor, &trailer_digest)?;
    Ok(cursor)
}

/// Decode and authenticate a `GRL1` wire buffer into `dst`, returning a [`FinalizedFrame`].
///
/// Guarantees **0 B heap allocation** and **atomic preservation**: if `wire` fails
/// any structural, capacity, SHA-256 integrity, canonical sort-order, or clip-balance
/// check, `dst` is left completely untouched.
pub fn decode<'a>(wire: &[u8], dst: &'a mut RenderList) -> Result<FinalizedFrame<'a>, RenderError> {
    validate_wire_len(wire.len())?;

    if wire[0..4] != WIRE_MAGIC {
        return Err(RenderError::InvalidMagic);
    }
    let version = read_u16_at(wire, 4)?;
    validate_wire_version(version)?;
    let flags = read_u16_at(wire, 6)?;
    if flags != 0 {
        return Err(RenderError::InvalidWireHeader);
    }
    let frame_id = read_u64_at(wire, 8)?;
    let viewport_w = read_u16_at(wire, 16)?;
    let viewport_h = read_u16_at(wire, 18)?;
    validate_viewport_dim(viewport_w)?;
    validate_viewport_dim(viewport_h)?;

    let cmd_count_u32 = read_u32_at(wire, 20)?;
    let cmd_count =
        usize::try_from(cmd_count_u32).map_err(|_| RenderError::CommandCapacityExceeded)?;
    if cmd_count > MAX_COMMANDS || cmd_count > dst.max_commands {
        return Err(RenderError::CommandCapacityExceeded);
    }

    let min_needed = WIRE_HEADER_BYTES
        .checked_add(
            cmd_count
                .checked_mul(MIN_RECORD_WIRE_BYTES)
                .ok_or(RenderError::CommandCapacityExceeded)?,
        )
        .and_then(|v| v.checked_add(WIRE_TRAILER_BYTES))
        .ok_or(RenderError::CommandCapacityExceeded)?;
    if wire.len() < min_needed {
        return Err(RenderError::TruncatedWire);
    }

    // Verify trailing SHA-256 integrity digest in constant time before parsing records.
    let payload_end = wire.len() - WIRE_TRAILER_BYTES;
    let computed_wire_sha = sha256(&wire[..payload_end]);
    let expected_wire_sha = &wire[payload_end..];
    if !ct_eq_32(&computed_wire_sha, expected_wire_sha) {
        return Err(RenderError::IntegrityCheckFailed);
    }

    // Pass 1 (read-only): validate every record, strict canonical sort order, clip balance,
    // exact payload consumption, and compute the canonical frame digest before touching `dst`.
    let mut cursor = WIRE_HEADER_BYTES;
    let mut prev_key: Option<SortKey> = None;
    let mut clip_depth = 0usize;
    let mut max_depth_seen = 0usize;

    let mut hasher = Sha256Hasher::new();
    hash_frame_header(&mut hasher, frame_id, viewport_w, viewport_h, cmd_count_u32)?;

    for _ in 0..cmd_count {
        let item = read_item(&wire[..payload_end], &mut cursor)?;
        if let Some(prev) = prev_key {
            if prev >= item.key {
                return Err(RenderError::NonCanonicalOrder);
            }
        }
        prev_key = Some(item.key);

        match item.command {
            DrawCommand::PushClip { .. } => {
                if clip_depth >= dst.max_clip_depth {
                    return Err(RenderError::ClipStackOverflow);
                }
                clip_depth += 1;
                if clip_depth > max_depth_seen {
                    max_depth_seen = clip_depth;
                }
            }
            DrawCommand::PopClip => {
                if clip_depth == 0 {
                    return Err(RenderError::UnbalancedClipStack);
                }
                clip_depth -= 1;
            }
            _ => {}
        }

        hash_draw_item(&mut hasher, &item)?;
    }

    if cursor != payload_end {
        return Err(RenderError::TrailingBytes);
    }
    if clip_depth != 0 {
        return Err(RenderError::UnbalancedClipStack);
    }

    let frame_digest = hasher.digest();

    // Pass 2 (infallible commit): all checks succeeded, so mutate `dst` cleanly with 0 B alloc.
    dst.items.clear();
    dst.frame_id = frame_id;
    dst.viewport_w = viewport_w;
    dst.viewport_h = viewport_h;
    dst.next_order = cmd_count_u32;
    dst.open_clips = 0;
    dst.max_depth_seen = max_depth_seen as u16;
    dst.in_frame = true;
    dst.finalized = true;
    dst.digest = frame_digest;

    let mut commit_cursor = WIRE_HEADER_BYTES;
    for _ in 0..cmd_count {
        let item = read_item(&wire[..payload_end], &mut commit_cursor)?;
        dst.items.push(item);
    }

    Ok(dst.finalized_view())
}

// ---------------------------------------------------------------------------
// Internal Helpers (Zero Allocation, Zero Panics)
// ---------------------------------------------------------------------------

fn validate_sorted_clip_balance(
    items: &[DrawItem],
    max_clip_depth: usize,
) -> Result<u16, RenderError> {
    let mut depth = 0usize;
    let mut max_depth_seen = 0usize;
    for item in items {
        match item.command {
            DrawCommand::PushClip { .. } => {
                if depth >= max_clip_depth {
                    return Err(RenderError::ClipStackOverflow);
                }
                depth += 1;
                if depth > max_depth_seen {
                    max_depth_seen = depth;
                }
            }
            DrawCommand::PopClip => {
                if depth == 0 {
                    return Err(RenderError::UnbalancedClipStack);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(RenderError::UnbalancedClipStack);
    }
    Ok(max_depth_seen as u16)
}

fn compute_frame_digest(
    frame_id: u64,
    viewport_w: u16,
    viewport_h: u16,
    items: &[DrawItem],
) -> Result<[u8; 32], RenderError> {
    let count_u32 = u32::try_from(items.len()).map_err(|_| RenderError::CommandCapacityExceeded)?;
    let mut hasher = Sha256Hasher::new();
    hash_frame_header(&mut hasher, frame_id, viewport_w, viewport_h, count_u32)?;
    for item in items {
        hash_draw_item(&mut hasher, item)?;
    }
    Ok(hasher.digest())
}

fn hash_frame_header(
    hasher: &mut Sha256Hasher,
    frame_id: u64,
    viewport_w: u16,
    viewport_h: u16,
    command_count: u32,
) -> Result<(), RenderError> {
    hash_update(hasher, FRAME_DIGEST_DOMAIN)?;
    hash_update(hasher, &frame_id.to_le_bytes())?;
    hash_update(hasher, &viewport_w.to_le_bytes())?;
    hash_update(hasher, &viewport_h.to_le_bytes())?;
    hash_update(hasher, &command_count.to_le_bytes())
}

fn hash_draw_item(hasher: &mut Sha256Hasher, item: &DrawItem) -> Result<(), RenderError> {
    let mut buf = [0u8; MAX_RECORD_WIRE_BYTES];
    let mut cursor = 0usize;
    write_item(&mut buf, &mut cursor, item)?;
    hash_update(hasher, &buf[..cursor])
}

#[inline]
fn hash_update(hasher: &mut Sha256Hasher, data: &[u8]) -> Result<(), RenderError> {
    hasher
        .try_update(data)
        .map_err(|_| RenderError::ArithmeticOverflow)
}

#[inline]
fn ct_eq_32(a: &[u8; 32], b: &[u8]) -> bool {
    if b.len() != 32 {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn write_item(out: &mut [u8], cursor: &mut usize, item: &DrawItem) -> Result<(), RenderError> {
    write_i16(out, cursor, item.key.layer)?;
    write_i32(out, cursor, item.key.y_sort)?;
    write_u32(out, cursor, item.key.order)?;
    write_u8(out, cursor, item.command.wire_tag())?;
    match item.command {
        DrawCommand::Clear { color_rgba } => write_u32(out, cursor, color_rgba),
        DrawCommand::PushClip { rect } => write_rect(out, cursor, rect),
        DrawCommand::PopClip => Ok(()),
        DrawCommand::FillRect { rect, color_rgba } => {
            write_rect(out, cursor, rect)?;
            write_u32(out, cursor, color_rgba)
        }
        DrawCommand::TileSpan {
            tileset_id,
            tile_index,
            dst_x,
            dst_y,
            width,
            height,
            flip_flags,
            palette_bank,
        } => {
            write_u16(out, cursor, tileset_id)?;
            write_u16(out, cursor, tile_index)?;
            write_i32(out, cursor, dst_x)?;
            write_i32(out, cursor, dst_y)?;
            write_u16(out, cursor, width)?;
            write_u16(out, cursor, height)?;
            write_u8(out, cursor, flip_flags)?;
            write_u8(out, cursor, palette_bank)
        }
        DrawCommand::Sprite {
            sheet_id,
            frame_index,
            dst_x,
            dst_y,
            width,
            height,
            flip_flags,
            palette_bank,
            tint_rgba,
        } => {
            write_u16(out, cursor, sheet_id)?;
            write_u16(out, cursor, frame_index)?;
            write_i32(out, cursor, dst_x)?;
            write_i32(out, cursor, dst_y)?;
            write_u16(out, cursor, width)?;
            write_u16(out, cursor, height)?;
            write_u8(out, cursor, flip_flags)?;
            write_u8(out, cursor, palette_bank)?;
            write_u32(out, cursor, tint_rgba)
        }
        DrawCommand::Line {
            x0,
            y0,
            x1,
            y1,
            color_rgba,
        } => {
            write_i32(out, cursor, x0)?;
            write_i32(out, cursor, y0)?;
            write_i32(out, cursor, x1)?;
            write_i32(out, cursor, y1)?;
            write_u32(out, cursor, color_rgba)
        }
    }
}

fn read_item(buf: &[u8], cursor: &mut usize) -> Result<DrawItem, RenderError> {
    let layer = read_i16(buf, cursor)?;
    let y_sort = read_i32(buf, cursor)?;
    let order = read_u32(buf, cursor)?;
    let tag = read_u8(buf, cursor)?;
    validate_command_tag(tag)?;

    let command = match tag {
        TAG_CLEAR => {
            let color_rgba = read_u32(buf, cursor)?;
            DrawCommand::Clear { color_rgba }
        }
        TAG_PUSH_CLIP => {
            let rect = read_rect(buf, cursor)?;
            DrawCommand::PushClip { rect }
        }
        TAG_POP_CLIP => DrawCommand::PopClip,
        TAG_FILL_RECT => {
            let rect = read_rect(buf, cursor)?;
            let color_rgba = read_u32(buf, cursor)?;
            DrawCommand::FillRect { rect, color_rgba }
        }
        TAG_TILE_SPAN => {
            let tileset_id = read_u16(buf, cursor)?;
            let tile_index = read_u16(buf, cursor)?;
            let dst_x = read_i32(buf, cursor)?;
            let dst_y = read_i32(buf, cursor)?;
            let width = read_u16(buf, cursor)?;
            let height = read_u16(buf, cursor)?;
            let flip_flags = read_u8(buf, cursor)?;
            let palette_bank = read_u8(buf, cursor)?;
            DrawCommand::TileSpan {
                tileset_id,
                tile_index,
                dst_x,
                dst_y,
                width,
                height,
                flip_flags,
                palette_bank,
            }
        }
        TAG_SPRITE => {
            let sheet_id = read_u16(buf, cursor)?;
            let frame_index = read_u16(buf, cursor)?;
            let dst_x = read_i32(buf, cursor)?;
            let dst_y = read_i32(buf, cursor)?;
            let width = read_u16(buf, cursor)?;
            let height = read_u16(buf, cursor)?;
            let flip_flags = read_u8(buf, cursor)?;
            let palette_bank = read_u8(buf, cursor)?;
            let tint_rgba = read_u32(buf, cursor)?;
            DrawCommand::Sprite {
                sheet_id,
                frame_index,
                dst_x,
                dst_y,
                width,
                height,
                flip_flags,
                palette_bank,
                tint_rgba,
            }
        }
        TAG_LINE => {
            let x0 = read_i32(buf, cursor)?;
            let y0 = read_i32(buf, cursor)?;
            let x1 = read_i32(buf, cursor)?;
            let y1 = read_i32(buf, cursor)?;
            let color_rgba = read_u32(buf, cursor)?;
            DrawCommand::Line {
                x0,
                y0,
                x1,
                y1,
                color_rgba,
            }
        }
        _ => return Err(RenderError::InvalidCommandTag),
    };

    Ok(DrawItem {
        key: SortKey {
            layer,
            y_sort,
            order,
        },
        command,
    })
}

#[inline]
fn write_rect(out: &mut [u8], cursor: &mut usize, rect: IntRect) -> Result<(), RenderError> {
    write_i32(out, cursor, rect.x)?;
    write_i32(out, cursor, rect.y)?;
    write_u16(out, cursor, rect.width)?;
    write_u16(out, cursor, rect.height)
}

#[inline]
fn read_rect(buf: &[u8], cursor: &mut usize) -> Result<IntRect, RenderError> {
    let x = read_i32(buf, cursor)?;
    let y = read_i32(buf, cursor)?;
    let width = read_u16(buf, cursor)?;
    let height = read_u16(buf, cursor)?;
    Ok(IntRect::new(x, y, width, height))
}

#[inline]
fn write_bytes(out: &mut [u8], cursor: &mut usize, bytes: &[u8]) -> Result<(), RenderError> {
    let end = cursor
        .checked_add(bytes.len())
        .ok_or(RenderError::BufferTooSmall)?;
    let dst = out
        .get_mut(*cursor..end)
        .ok_or(RenderError::BufferTooSmall)?;
    dst.copy_from_slice(bytes);
    *cursor = end;
    Ok(())
}

#[inline]
fn write_u8(out: &mut [u8], cursor: &mut usize, v: u8) -> Result<(), RenderError> {
    write_bytes(out, cursor, &[v])
}

#[inline]
fn write_u16(out: &mut [u8], cursor: &mut usize, v: u16) -> Result<(), RenderError> {
    write_bytes(out, cursor, &v.to_le_bytes())
}

#[inline]
fn write_i16(out: &mut [u8], cursor: &mut usize, v: i16) -> Result<(), RenderError> {
    write_bytes(out, cursor, &v.to_le_bytes())
}

#[inline]
fn write_u32(out: &mut [u8], cursor: &mut usize, v: u32) -> Result<(), RenderError> {
    write_bytes(out, cursor, &v.to_le_bytes())
}

#[inline]
fn write_i32(out: &mut [u8], cursor: &mut usize, v: i32) -> Result<(), RenderError> {
    write_bytes(out, cursor, &v.to_le_bytes())
}

#[inline]
fn write_u64(out: &mut [u8], cursor: &mut usize, v: u64) -> Result<(), RenderError> {
    write_bytes(out, cursor, &v.to_le_bytes())
}

#[inline]
fn read_bytes<const N: usize>(buf: &[u8], cursor: &mut usize) -> Result<[u8; N], RenderError> {
    let end = cursor.checked_add(N).ok_or(RenderError::TruncatedWire)?;
    let slice = buf.get(*cursor..end).ok_or(RenderError::TruncatedWire)?;
    let mut out = [0u8; N];
    out.copy_from_slice(slice);
    *cursor = end;
    Ok(out)
}

#[inline]
fn read_u8(buf: &[u8], cursor: &mut usize) -> Result<u8, RenderError> {
    Ok(read_bytes::<1>(buf, cursor)?[0])
}

#[inline]
fn read_u16(buf: &[u8], cursor: &mut usize) -> Result<u16, RenderError> {
    Ok(u16::from_le_bytes(read_bytes::<2>(buf, cursor)?))
}

#[inline]
fn read_i16(buf: &[u8], cursor: &mut usize) -> Result<i16, RenderError> {
    Ok(i16::from_le_bytes(read_bytes::<2>(buf, cursor)?))
}

#[inline]
fn read_u32(buf: &[u8], cursor: &mut usize) -> Result<u32, RenderError> {
    Ok(u32::from_le_bytes(read_bytes::<4>(buf, cursor)?))
}

#[inline]
fn read_i32(buf: &[u8], cursor: &mut usize) -> Result<i32, RenderError> {
    Ok(i32::from_le_bytes(read_bytes::<4>(buf, cursor)?))
}

#[inline]
fn read_u16_at(buf: &[u8], offset: usize) -> Result<u16, RenderError> {
    let slice = buf
        .get(offset..offset + 2)
        .ok_or(RenderError::TruncatedWire)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

#[inline]
fn read_u32_at(buf: &[u8], offset: usize) -> Result<u32, RenderError> {
    let slice = buf
        .get(offset..offset + 4)
        .ok_or(RenderError::TruncatedWire)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[inline]
fn read_u64_at(buf: &[u8], offset: usize) -> Result<u64, RenderError> {
    let slice = buf
        .get(offset..offset + 8)
        .ok_or(RenderError::TruncatedWire)?;
    Ok(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}
