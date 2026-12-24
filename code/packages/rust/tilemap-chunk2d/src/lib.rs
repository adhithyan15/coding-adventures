//! # Deterministic 2D Chunked Tilemap (`tilemap-chunk2d`, `ITEM-44`)
//!
//! Pure, zero-ambient-authority (`"capabilities": []`), `#![forbid(unsafe_code)]`,
//! `#![deny(missing_docs)]`, 100% pure integer (zero `f32`/`f64`/`libm`),
//! zero-heap-allocation-hot-loop deterministic 2D chunked tilemap arena,
//! cross-chunk 4-bit/8-bit Wang autotiling, viewport-clipped `DrawCommand`
//! emission into [`game_render_list::RenderList`], canonical `GTM1` binary chunk
//! codec, and deterministic `SHA-256` map digest.
//!
//! ## Architecture Overview
//!
//! ```text
//!   World Tile (wx, wy) ──► div_euclid(16), rem_euclid(16)
//!                                │
//!                                ▼
//!   [ ChunkedTilemap ]  (1..=64 pre-allocated 16x16 ChunkSlots + u64 dirty_mask)
//!        │
//!        ├──► autotile_mask4 / autotile_mask8  (cross-chunk checked_add/sub)
//!        ├──► emit_visible_tiles(&RenderList)  (i64 viewport clip -> TileSpan, 0 B alloc)
//!        ├──► encode_chunk / decode_chunk      (GTM1 LE raw/RLE + SHA-256 trailer)
//!        └──► map_digest()                     (canonical (y, x) sorted SHA-256)
//! ```
//!
//! ## `GTM1` Canonical Little-Endian Wire Layout
//!
//! ```text
//!   Offset   Size   Field
//!   ──────   ────   ──────────────────────────────────────────────────
//!   0        4      magic        = b"GTM1"
//!   4        2      version      = 1u16 (little-endian)
//!   6        1      encoding     = 0 (raw 1024B) | 1 (canonical RLE, 6B runs)
//!   7        1      flags        = bit 0: dirty (0 = clean, 1 = dirty)
//!   8        4      chunk_x      = i32 (little-endian)
//!   12       4      chunk_y      = i32 (little-endian)
//!   16       2      payload_len  = u16 (6..=1024, little-endian)
//!   18       var    payload      = raw 256*4B or RLE (count: u16 LE, cell: 4B)*
//!   end-32   32     sha256       = SHA-256(wire[0..end-32])
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::fmt;

use coding_adventures_sha256::{sha256, Sha256Hasher};
use game_render_list::{DrawCommand, RenderError, RenderList};

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;

pub use capabilities::PureCapabilities;

/// Width and height of a single square chunk in tiles (`16`).
pub const CHUNK_DIM: usize = 16;

/// Signed `i32` width/height of a single square chunk (`16`).
pub const CHUNK_DIM_I32: i32 = 16;

/// Total number of [`TileCell`] entries in a single chunk (`16 * 16 = 256`).
pub const CHUNK_AREA: usize = CHUNK_DIM * CHUNK_DIM;

/// Maximum number of loaded chunks supported by a [`ChunkedTilemap`] (`64`, `CWE-400`).
pub const MAX_CHUNKS: usize = 64;

/// Maximum tile width/height in pixels for [`emit_visible_tiles`](ChunkedTilemap::emit_visible_tiles) (`256`).
pub const MAX_TILE_SIZE: u16 = 256;

/// Maximum viewport width/height in pixels (`16_384`, matching `game-render-list`).
pub const MAX_VIEWPORT_DIM: u16 = game_render_list::MAX_VIEWPORT_DIM;

/// Four-byte magic prefix for the canonical `GTM1` chunk wire format.
pub const WIRE_MAGIC: [u8; 4] = *b"GTM1";

/// Canonical `GTM1` chunk wire format version (`1`).
pub const WIRE_VERSION: u16 = 1;

/// Fixed byte size of the `GTM1` wire header (`18` bytes).
pub const WIRE_HEADER_BYTES: usize = 18;

/// Fixed byte size of the trailing `SHA-256` wire integrity digest (`32` bytes).
pub const WIRE_TRAILER_BYTES: usize = 32;

/// Raw uncompressed payload byte size (`256 * 4 = 1024` bytes).
pub const RAW_PAYLOAD_BYTES: usize = CHUNK_AREA * 4;

/// Minimum RLE payload byte size (one run of 256 identical cells = `6` bytes).
pub const MIN_RLE_PAYLOAD_BYTES: usize = 6;

/// Maximum payload byte size (`1024` bytes).
pub const MAX_PAYLOAD_BYTES: usize = RAW_PAYLOAD_BYTES;

/// Minimum valid `GTM1` wire size (`18 + 6 + 32 = 56` bytes).
pub const MIN_WIRE_BYTES: usize = WIRE_HEADER_BYTES + MIN_RLE_PAYLOAD_BYTES + WIRE_TRAILER_BYTES;

/// Maximum valid `GTM1` wire size (`18 + 1024 + 32 = 1074` bytes).
pub const MAX_WIRE_BYTES: usize = WIRE_HEADER_BYTES + MAX_PAYLOAD_BYTES + WIRE_TRAILER_BYTES;

/// `GTM1` wire encoding tag: raw 256-cell little-endian array.
pub const ENCODING_RAW: u8 = 0;

/// `GTM1` wire encoding tag: canonical run-length encoded `(count: u16 LE, cell: 4B)` stream.
pub const ENCODING_RLE: u8 = 1;

/// Autotile 4-bit / 8-bit North bit (`1 << 0`).
pub const MASK4_N: u8 = 1 << 0;
/// Autotile 4-bit East bit (`1 << 1`).
pub const MASK4_E: u8 = 1 << 1;
/// Autotile 4-bit South bit (`1 << 2`).
pub const MASK4_S: u8 = 1 << 2;
/// Autotile 4-bit West bit (`1 << 3`).
pub const MASK4_W: u8 = 1 << 3;

/// Autotile 8-bit Wang/blob North bit (`1 << 0`).
pub const MASK8_N: u8 = 1 << 0;
/// Autotile 8-bit Wang/blob North-East bit (`1 << 1`).
pub const MASK8_NE: u8 = 1 << 1;
/// Autotile 8-bit Wang/blob East bit (`1 << 2`).
pub const MASK8_E: u8 = 1 << 2;
/// Autotile 8-bit Wang/blob South-East bit (`1 << 3`).
pub const MASK8_SE: u8 = 1 << 3;
/// Autotile 8-bit Wang/blob South bit (`1 << 4`).
pub const MASK8_S: u8 = 1 << 4;
/// Autotile 8-bit Wang/blob South-West bit (`1 << 5`).
pub const MASK8_SW: u8 = 1 << 5;
/// Autotile 8-bit Wang/blob West bit (`1 << 6`).
pub const MASK8_W: u8 = 1 << 6;
/// Autotile 8-bit Wang/blob North-West bit (`1 << 7`).
pub const MASK8_NW: u8 = 1 << 7;

/// Domain separation prefix hashed into every canonical [`ChunkedTilemap::map_digest`].
const MAP_DIGEST_DOMAIN: &[u8] = b"GTM1-MAP-V1\0";

/// Errors returned by `tilemap-chunk2d` constructors, validators, mutators, and codecs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TilemapError {
    /// Configured `max_chunks` was `0` or exceeded [`MAX_CHUNKS`].
    InvalidChunkCapacity,
    /// Chunk arena is full (`occupied_count == max_chunks`).
    ChunkCapacityExceeded,
    /// Requested `(chunk_x, chunk_y)` is not currently loaded.
    ChunkNotLoaded,
    /// Requested `(chunk_x, chunk_y)` is already loaded in the arena.
    ChunkAlreadyLoaded,
    /// Chunk-local `(lx, ly)` coordinate was `>= CHUNK_DIM` (`16`).
    LocalOutOfBounds,
    /// Tile pixel size was `0` or exceeded [`MAX_TILE_SIZE`] (`256`).
    InvalidTileSize,
    /// Viewport width or height was `0` or exceeded [`MAX_VIEWPORT_DIM`] (`16_384`).
    InvalidViewport,
    /// Pure-integer coordinate or `y_sort` arithmetic overflowed `i32` (`CWE-190`).
    ArithmeticOverflow,
    /// Caller-supplied output buffer was smaller than required.
    BufferTooSmall,
    /// Wire buffer did not begin with [`WIRE_MAGIC`] (`GTM1`).
    InvalidMagic,
    /// Wire buffer carried an unsupported `GTM1` version (`!= 1`).
    UnsupportedVersion,
    /// Wire header carried an invalid encoding, flag bit, or wire length.
    InvalidWireHeader,
    /// Wire buffer was shorter than [`MIN_WIRE_BYTES`] or declared payload length.
    TruncatedWire,
    /// Wire buffer contained unconsumed trailing bytes before the SHA-256 trailer.
    TrailingBytes,
    /// Trailing `SHA-256` digest did not match the `GTM1` header and payload (`CWE-345`).
    IntegrityCheckFailed,
    /// Wire payload failed RLE/raw structural bounds (`count == 0` or total `!= 256`).
    InvalidPayload,
    /// Submitting a `TileSpan` command into [`RenderList`] failed.
    RenderSubmitFailed(RenderError),
}

impl fmt::Display for TilemapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidChunkCapacity => {
                write!(f, "max_chunks must be within 1..={MAX_CHUNKS}")
            }
            Self::ChunkCapacityExceeded => write!(f, "chunk arena capacity exceeded"),
            Self::ChunkNotLoaded => write!(f, "requested chunk is not loaded"),
            Self::ChunkAlreadyLoaded => write!(f, "chunk is already loaded"),
            Self::LocalOutOfBounds => {
                write!(f, "chunk-local coordinate must be < {CHUNK_DIM}")
            }
            Self::InvalidTileSize => {
                write!(f, "tile_size must be within 1..={MAX_TILE_SIZE}")
            }
            Self::InvalidViewport => {
                write!(
                    f,
                    "viewport width and height must be within 1..={MAX_VIEWPORT_DIM}"
                )
            }
            Self::ArithmeticOverflow => write!(f, "integer coordinate arithmetic overflow"),
            Self::BufferTooSmall => write!(f, "output encode buffer is too small"),
            Self::InvalidMagic => write!(f, "invalid GTM1 wire magic"),
            Self::UnsupportedVersion => write!(f, "unsupported GTM1 wire version"),
            Self::InvalidWireHeader => write!(f, "invalid GTM1 wire header"),
            Self::TruncatedWire => write!(f, "truncated GTM1 wire buffer"),
            Self::TrailingBytes => write!(f, "unexpected trailing bytes in GTM1 payload"),
            Self::IntegrityCheckFailed => {
                write!(f, "GTM1 trailing SHA-256 integrity check failed")
            }
            Self::InvalidPayload => write!(f, "invalid GTM1 chunk payload"),
            Self::RenderSubmitFailed(err) => write!(f, "render list submit failed: {err}"),
        }
    }
}

impl std::error::Error for TilemapError {}

// ---------------------------------------------------------------------------
// Warrant Contract Validators (matching code/specs/tilemap-chunk2d.warrant)
// ---------------------------------------------------------------------------

/// Validate `max_chunks` (`1..=MAX_CHUNKS`) per the Warrant contract.
#[inline]
pub const fn validate_chunk_capacity(max_chunks: usize) -> Result<bool, TilemapError> {
    if max_chunks >= 1 && max_chunks <= MAX_CHUNKS {
        Ok(true)
    } else {
        Err(TilemapError::InvalidChunkCapacity)
    }
}

/// Validate chunk-local `(lx, ly)` coordinates (`0..CHUNK_DIM`) per the Warrant contract.
#[inline]
pub const fn validate_local_coord(lx: usize, ly: usize) -> Result<bool, TilemapError> {
    if lx < CHUNK_DIM && ly < CHUNK_DIM {
        Ok(true)
    } else {
        Err(TilemapError::LocalOutOfBounds)
    }
}

/// Validate `tile_size` (`1..=MAX_TILE_SIZE`) per the Warrant contract.
#[inline]
pub const fn validate_tile_size(tile_size: u16) -> Result<bool, TilemapError> {
    if tile_size >= 1 && tile_size <= MAX_TILE_SIZE {
        Ok(true)
    } else {
        Err(TilemapError::InvalidTileSize)
    }
}

/// Validate viewport width or height (`1..=MAX_VIEWPORT_DIM`) per the Warrant contract.
#[inline]
pub const fn validate_viewport_dim(dim: u16) -> Result<bool, TilemapError> {
    if dim >= 1 && dim <= MAX_VIEWPORT_DIM {
        Ok(true)
    } else {
        Err(TilemapError::InvalidViewport)
    }
}

/// Validate `GTM1` wire version (`== WIRE_VERSION`) per the Warrant contract.
#[inline]
pub const fn validate_wire_version(version: u16) -> Result<bool, TilemapError> {
    if version == WIRE_VERSION {
        Ok(true)
    } else {
        Err(TilemapError::UnsupportedVersion)
    }
}

/// Validate `GTM1` wire byte length (`MIN_WIRE_BYTES..=MAX_WIRE_BYTES`) per the Warrant contract.
#[inline]
pub const fn validate_wire_len(wire_len: usize) -> Result<bool, TilemapError> {
    if wire_len < MIN_WIRE_BYTES {
        Err(TilemapError::TruncatedWire)
    } else if wire_len > MAX_WIRE_BYTES {
        Err(TilemapError::InvalidWireHeader)
    } else {
        Ok(true)
    }
}

// ---------------------------------------------------------------------------
// Core Pure-Integer Tile, Chunk, and Coordinate Types
// ---------------------------------------------------------------------------

/// A single compact tile cell (`4` bytes).
///
/// `tile_id == 0` represents an empty/transparent tile that is skipped during
/// [`ChunkedTilemap::emit_visible_tiles`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TileCell {
    /// Tile index (`0` = empty, `1..=u16::MAX` = tileset tile).
    pub tile_id: u16,
    /// Flip/rotation/attribute bitflags forwarded to [`DrawCommand::TileSpan`].
    pub flags: u8,
    /// Autotile or visual variant selector (`0..=255`).
    pub variant: u8,
}

impl TileCell {
    /// Construct a new [`TileCell`].
    #[inline]
    #[must_use]
    pub const fn new(tile_id: u16, flags: u8, variant: u8) -> Self {
        Self {
            tile_id,
            flags,
            variant,
        }
    }

    /// Return `true` if `tile_id == 0` (empty cell).
    #[inline]
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.tile_id == 0
    }
}

/// A `16x16` (`256`-cell) deterministic tilemap chunk with `(chunk_x, chunk_y)` coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunk {
    /// Chunk X coordinate in chunk units.
    pub chunk_x: i32,
    /// Chunk Y coordinate in chunk units.
    pub chunk_y: i32,
    /// Dirty flag indicating whether this chunk has uncommitted edits.
    pub dirty: bool,
    /// Row-major `16x16` cell grid (`index = ly * 16 + lx`).
    pub cells: [TileCell; CHUNK_AREA],
}

impl Chunk {
    /// Create a zero-filled clean chunk at `(chunk_x, chunk_y)`.
    #[inline]
    #[must_use]
    pub const fn new(chunk_x: i32, chunk_y: i32) -> Self {
        Self {
            chunk_x,
            chunk_y,
            dirty: false,
            cells: [TileCell {
                tile_id: 0,
                flags: 0,
                variant: 0,
            }; CHUNK_AREA],
        }
    }

    /// Read cell at chunk-local `(lx, ly)` (`0..16`).
    #[inline]
    pub const fn get_cell(&self, lx: usize, ly: usize) -> Result<TileCell, TilemapError> {
        if let Err(e) = validate_local_coord(lx, ly) {
            return Err(e);
        }
        Ok(self.cells[ly * CHUNK_DIM + lx])
    }

    /// Write cell at chunk-local `(lx, ly)` (`0..16`) and mark the chunk dirty.
    #[inline]
    pub fn set_cell(&mut self, lx: usize, ly: usize, cell: TileCell) -> Result<(), TilemapError> {
        validate_local_coord(lx, ly)?;
        self.cells[ly * CHUNK_DIM + lx] = cell;
        self.dirty = true;
        Ok(())
    }
}

/// Map world tile coordinates `(wx, wy)` to `((chunk_x, chunk_y), (lx, ly))` using Euclidean division.
///
/// Negative world coordinates map cleanly without signed-division truncation artifacts:
/// for example `(-1, -1)` maps to chunk `(-1, -1)` and local `(15, 15)`.
#[inline]
#[must_use]
pub const fn world_to_chunk_local(wx: i32, wy: i32) -> ((i32, i32), (usize, usize)) {
    let cx = wx.div_euclid(CHUNK_DIM_I32);
    let cy = wy.div_euclid(CHUNK_DIM_I32);
    let lx = wx.rem_euclid(CHUNK_DIM_I32) as usize;
    let ly = wy.rem_euclid(CHUNK_DIM_I32) as usize;
    ((cx, cy), (lx, ly))
}

/// Parameters controlling viewport-clipped tile emission into [`RenderList`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EmitParams {
    /// Viewport left edge in world pixels.
    pub viewport_x: i32,
    /// Viewport top edge in world pixels.
    pub viewport_y: i32,
    /// Viewport width in pixels (`1..=16_384`).
    pub viewport_w: u16,
    /// Viewport height in pixels (`1..=16_384`).
    pub viewport_h: u16,
    /// Square tile width/height in pixels (`1..=256`).
    pub tile_size: u16,
    /// Tileset resource ID forwarded to [`DrawCommand::TileSpan`].
    pub tileset_id: u16,
    /// Render layer forwarded to [`RenderList::submit`].
    pub layer: i16,
    /// Palette bank selector forwarded to [`DrawCommand::TileSpan`].
    pub palette_bank: u8,
    /// Base `y_sort` offset added to each tile's `dst_y` (`checked_add`).
    pub base_y_sort: i32,
}

/// Summary report returned by [`ChunkedTilemap::emit_visible_tiles`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EmitReport {
    /// Number of loaded chunks whose bounding box intersected the viewport.
    pub chunks_visited: usize,
    /// Number of non-empty [`DrawCommand::TileSpan`] commands submitted.
    pub tiles_emitted: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ChunkSlot {
    occupied: bool,
    chunk: Chunk,
}

impl ChunkSlot {
    const fn empty() -> Self {
        Self {
            occupied: false,
            chunk: Chunk::new(0, 0),
        }
    }
}

/// Fixed-capacity deterministic 2D chunked tilemap arena (`1..=64` chunks).
///
/// Only [`ChunkedTilemap::new`] allocates the fixed-capacity backing `Vec`; all
/// lookup, load/unload, autotiling, dirty tracking, viewport emission, codec,
/// and digest operations perform **0 B** of heap allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkedTilemap {
    slots: Vec<ChunkSlot>,
    max_chunks: usize,
    occupied_count: usize,
    dirty_mask: u64,
}

impl ChunkedTilemap {
    /// Construct a new [`ChunkedTilemap`] with fixed capacity `max_chunks` (`1..=64`).
    pub fn new(max_chunks: usize) -> Result<Self, TilemapError> {
        validate_chunk_capacity(max_chunks)?;
        Ok(Self {
            slots: vec![ChunkSlot::empty(); max_chunks],
            max_chunks,
            occupied_count: 0,
            dirty_mask: 0,
        })
    }

    /// Configured maximum chunk capacity (`1..=64`).
    #[inline]
    #[must_use]
    pub const fn max_chunks(&self) -> usize {
        self.max_chunks
    }

    /// Number of currently loaded chunks (`0..=max_chunks`).
    #[inline]
    #[must_use]
    pub const fn occupied_count(&self) -> usize {
        self.occupied_count
    }

    /// Bitmask of occupied dirty slots (bit `i` is `1` iff slot `i` is occupied and dirty).
    #[inline]
    #[must_use]
    pub const fn dirty_mask(&self) -> u64 {
        self.dirty_mask
    }

    /// Deterministically find the slot index of `(chunk_x, chunk_y)`, if loaded.
    #[inline]
    #[must_use]
    pub fn find_slot(&self, chunk_x: i32, chunk_y: i32) -> Option<usize> {
        let mut i = 0;
        while i < self.max_chunks {
            let slot = &self.slots[i];
            if slot.occupied && slot.chunk.chunk_x == chunk_x && slot.chunk.chunk_y == chunk_y {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// Return an immutable reference to a loaded chunk at `(chunk_x, chunk_y)`.
    #[inline]
    pub fn get_chunk(&self, chunk_x: i32, chunk_y: i32) -> Result<&Chunk, TilemapError> {
        match self.find_slot(chunk_x, chunk_y) {
            Some(idx) => Ok(&self.slots[idx].chunk),
            None => Err(TilemapError::ChunkNotLoaded),
        }
    }

    /// Return a mutable reference to a loaded chunk at `(chunk_x, chunk_y)`.
    ///
    /// Note: callers mutating `dirty` directly on [`Chunk`] should prefer
    /// [`set_cell`](Self::set_cell), [`mark_dirty`](Self::mark_dirty), or
    /// [`mark_clean`](Self::mark_clean) to keep [`dirty_mask`](Self::dirty_mask) synchronized.
    #[inline]
    pub fn get_chunk_mut(
        &mut self,
        chunk_x: i32,
        chunk_y: i32,
    ) -> Result<&mut Chunk, TilemapError> {
        match self.find_slot(chunk_x, chunk_y) {
            Some(idx) => Ok(&mut self.slots[idx].chunk),
            None => Err(TilemapError::ChunkNotLoaded),
        }
    }

    /// Load a fresh empty clean chunk at `(chunk_x, chunk_y)` into the lowest free slot.
    pub fn load_chunk(&mut self, chunk_x: i32, chunk_y: i32) -> Result<usize, TilemapError> {
        if self.find_slot(chunk_x, chunk_y).is_some() {
            return Err(TilemapError::ChunkAlreadyLoaded);
        }
        let mut free_idx = None;
        let mut i = 0;
        while i < self.max_chunks {
            if !self.slots[i].occupied {
                free_idx = Some(i);
                break;
            }
            i += 1;
        }
        let idx = match free_idx {
            Some(idx) => idx,
            None => return Err(TilemapError::ChunkCapacityExceeded),
        };
        self.slots[idx] = ChunkSlot {
            occupied: true,
            chunk: Chunk::new(chunk_x, chunk_y),
        };
        self.dirty_mask &= !(1_u64 << idx);
        self.occupied_count += 1;
        Ok(idx)
    }

    /// Load or replace a pre-populated [`Chunk`] into the arena, synchronizing `dirty_mask`.
    pub fn insert_chunk(&mut self, chunk: Chunk) -> Result<usize, TilemapError> {
        if let Some(idx) = self.find_slot(chunk.chunk_x, chunk.chunk_y) {
            self.slots[idx].chunk = chunk;
            if chunk.dirty {
                self.dirty_mask |= 1_u64 << idx;
            } else {
                self.dirty_mask &= !(1_u64 << idx);
            }
            return Ok(idx);
        }
        let mut free_idx = None;
        let mut i = 0;
        while i < self.max_chunks {
            if !self.slots[i].occupied {
                free_idx = Some(i);
                break;
            }
            i += 1;
        }
        let idx = match free_idx {
            Some(idx) => idx,
            None => return Err(TilemapError::ChunkCapacityExceeded),
        };
        self.slots[idx] = ChunkSlot {
            occupied: true,
            chunk,
        };
        if chunk.dirty {
            self.dirty_mask |= 1_u64 << idx;
        } else {
            self.dirty_mask &= !(1_u64 << idx);
        }
        self.occupied_count += 1;
        Ok(idx)
    }

    /// Unload `(chunk_x, chunk_y)` and clear its slot and dirty bit.
    pub fn unload_chunk(&mut self, chunk_x: i32, chunk_y: i32) -> Result<Chunk, TilemapError> {
        let idx = match self.find_slot(chunk_x, chunk_y) {
            Some(idx) => idx,
            None => return Err(TilemapError::ChunkNotLoaded),
        };
        let removed = self.slots[idx].chunk;
        self.slots[idx] = ChunkSlot::empty();
        self.dirty_mask &= !(1_u64 << idx);
        self.occupied_count -= 1;
        Ok(removed)
    }

    /// Read a cell at chunk `(chunk_x, chunk_y)` and local `(lx, ly)` (`0..16`).
    #[inline]
    pub fn get_cell(
        &self,
        chunk_x: i32,
        chunk_y: i32,
        lx: usize,
        ly: usize,
    ) -> Result<TileCell, TilemapError> {
        validate_local_coord(lx, ly)?;
        let chunk = self.get_chunk(chunk_x, chunk_y)?;
        chunk.get_cell(lx, ly)
    }

    /// Write a cell at chunk `(chunk_x, chunk_y)` and local `(lx, ly)` (`0..16`), marking the chunk dirty.
    #[inline]
    pub fn set_cell(
        &mut self,
        chunk_x: i32,
        chunk_y: i32,
        lx: usize,
        ly: usize,
        cell: TileCell,
    ) -> Result<(), TilemapError> {
        validate_local_coord(lx, ly)?;
        let idx = match self.find_slot(chunk_x, chunk_y) {
            Some(idx) => idx,
            None => return Err(TilemapError::ChunkNotLoaded),
        };
        self.slots[idx].chunk.set_cell(lx, ly, cell)?;
        self.dirty_mask |= 1_u64 << idx;
        Ok(())
    }

    /// Read a cell at world tile `(wx, wy)` across chunk boundaries (`None` if chunk not loaded).
    #[inline]
    #[must_use]
    pub fn get_world_cell(&self, wx: i32, wy: i32) -> Option<TileCell> {
        let ((cx, cy), (lx, ly)) = world_to_chunk_local(wx, wy);
        self.find_slot(cx, cy)
            .map(|idx| self.slots[idx].chunk.cells[ly * CHUNK_DIM + lx])
    }

    /// Write a cell at world tile `(wx, wy)`, marking the owning chunk dirty.
    #[inline]
    pub fn set_world_cell(&mut self, wx: i32, wy: i32, cell: TileCell) -> Result<(), TilemapError> {
        let ((cx, cy), (lx, ly)) = world_to_chunk_local(wx, wy);
        self.set_cell(cx, cy, lx, ly, cell)
    }

    /// Return whether `(chunk_x, chunk_y)` is loaded and marked dirty.
    #[inline]
    #[must_use]
    pub fn is_dirty(&self, chunk_x: i32, chunk_y: i32) -> bool {
        match self.find_slot(chunk_x, chunk_y) {
            Some(idx) => (self.dirty_mask & (1_u64 << idx)) != 0,
            None => false,
        }
    }

    /// Mark a loaded chunk `(chunk_x, chunk_y)` as dirty.
    #[inline]
    pub fn mark_dirty(&mut self, chunk_x: i32, chunk_y: i32) -> Result<(), TilemapError> {
        let idx = match self.find_slot(chunk_x, chunk_y) {
            Some(idx) => idx,
            None => return Err(TilemapError::ChunkNotLoaded),
        };
        self.slots[idx].chunk.dirty = true;
        self.dirty_mask |= 1_u64 << idx;
        Ok(())
    }

    /// Mark a loaded chunk `(chunk_x, chunk_y)` as clean.
    #[inline]
    pub fn mark_clean(&mut self, chunk_x: i32, chunk_y: i32) -> Result<(), TilemapError> {
        let idx = match self.find_slot(chunk_x, chunk_y) {
            Some(idx) => idx,
            None => return Err(TilemapError::ChunkNotLoaded),
        };
        self.slots[idx].chunk.dirty = false;
        self.dirty_mask &= !(1_u64 << idx);
        Ok(())
    }

    /// Mark all loaded chunks clean and reset [`dirty_mask`](Self::dirty_mask) to `0`.
    pub fn clear_dirty(&mut self) {
        let mut i = 0;
        while i < self.max_chunks {
            if self.slots[i].occupied {
                self.slots[i].chunk.dirty = false;
            }
            i += 1;
        }
        self.dirty_mask = 0;
    }

    /// Copy coordinates of all dirty chunks into `out` in deterministic slot order.
    ///
    /// Returns the number of coordinates written (`<= out.len()`). Performs **0 B** allocation.
    pub fn dirty_chunks(&self, out: &mut [(i32, i32)]) -> usize {
        let mut written = 0;
        let mut i = 0;
        while i < self.max_chunks && written < out.len() {
            if (self.dirty_mask & (1_u64 << i)) != 0 && self.slots[i].occupied {
                let c = &self.slots[i].chunk;
                out[written] = (c.chunk_x, c.chunk_y);
                written += 1;
            }
            i += 1;
        }
        written
    }

    #[inline]
    fn matches_neighbor(&self, wx: Option<i32>, wy: Option<i32>, match_tile_id: u16) -> bool {
        let (Some(x), Some(y)) = (wx, wy) else {
            return false;
        };
        match self.get_world_cell(x, y) {
            Some(cell) => cell.tile_id == match_tile_id,
            None => false,
        }
    }

    /// Compute the 4-bit cardinal (`N=1, E=2, S=4, W=8`) autotile neighbor mask at `(wx, wy)`.
    ///
    /// Uses `checked_add`/`checked_sub` across chunk boundaries (`CWE-190`); out-of-range
    /// or unloaded neighbors are treated as non-matching (`0`). Performs **0 B** allocation.
    #[must_use]
    pub fn autotile_mask4(&self, wx: i32, wy: i32, match_tile_id: u16) -> u8 {
        let mut mask = 0_u8;
        if self.matches_neighbor(Some(wx), wy.checked_sub(1), match_tile_id) {
            mask |= MASK4_N;
        }
        if self.matches_neighbor(wx.checked_add(1), Some(wy), match_tile_id) {
            mask |= MASK4_E;
        }
        if self.matches_neighbor(Some(wx), wy.checked_add(1), match_tile_id) {
            mask |= MASK4_S;
        }
        if self.matches_neighbor(wx.checked_sub(1), Some(wy), match_tile_id) {
            mask |= MASK4_W;
        }
        mask
    }

    /// Compute the 8-bit Wang/blob neighbor mask at `(wx, wy)` across chunk boundaries.
    ///
    /// Bits: `N=1, NE=2, E=4, SE=8, S=16, SW=32, W=64, NW=128`.
    /// Diagonal corner bits (`NE`, `SE`, `SW`, `NW`) are set **only** when both adjacent
    /// cardinal neighbors also match, yielding the standard 47-state Wang/blob mask.
    /// Performs **0 B** allocation and never overflows `i32`.
    #[must_use]
    pub fn autotile_mask8(&self, wx: i32, wy: i32, match_tile_id: u16) -> u8 {
        let n = self.matches_neighbor(Some(wx), wy.checked_sub(1), match_tile_id);
        let e = self.matches_neighbor(wx.checked_add(1), Some(wy), match_tile_id);
        let s = self.matches_neighbor(Some(wx), wy.checked_add(1), match_tile_id);
        let w = self.matches_neighbor(wx.checked_sub(1), Some(wy), match_tile_id);

        let mut mask = 0_u8;
        if n {
            mask |= MASK8_N;
        }
        if e {
            mask |= MASK8_E;
        }
        if s {
            mask |= MASK8_S;
        }
        if w {
            mask |= MASK8_W;
        }
        if n && e && self.matches_neighbor(wx.checked_add(1), wy.checked_sub(1), match_tile_id) {
            mask |= MASK8_NE;
        }
        if s && e && self.matches_neighbor(wx.checked_add(1), wy.checked_add(1), match_tile_id) {
            mask |= MASK8_SE;
        }
        if s && w && self.matches_neighbor(wx.checked_sub(1), wy.checked_add(1), match_tile_id) {
            mask |= MASK8_SW;
        }
        if n && w && self.matches_neighbor(wx.checked_sub(1), wy.checked_sub(1), match_tile_id) {
            mask |= MASK8_NW;
        }
        mask
    }

    /// Collect occupied slot indices sorted canonically by `(chunk_y, chunk_x)` on the stack.
    fn sorted_occupied_slots(&self) -> ([(i32, i32, usize); MAX_CHUNKS], usize) {
        let mut order = [(0_i32, 0_i32, 0_usize); MAX_CHUNKS];
        let mut count = 0_usize;
        let mut i = 0;
        while i < self.max_chunks {
            if self.slots[i].occupied {
                let c = &self.slots[i].chunk;
                order[count] = (c.chunk_y, c.chunk_x, i);
                count += 1;
            }
            i += 1;
        }
        order[..count].sort_unstable_by_key(|&(cy, cx, _)| (cy, cx));
        (order, count)
    }

    /// Emit viewport-clipped [`DrawCommand::TileSpan`] commands into `render_list` (`0 B` alloc).
    ///
    /// Chunks are visited in canonical `(chunk_y, chunk_x)` order so output is independent
    /// of slot insertion history. Empty cells (`tile_id == 0`) are skipped.
    pub fn emit_visible_tiles(
        &self,
        render_list: &mut RenderList,
        params: &EmitParams,
    ) -> Result<EmitReport, TilemapError> {
        validate_tile_size(params.tile_size)?;
        validate_viewport_dim(params.viewport_w)?;
        validate_viewport_dim(params.viewport_h)?;

        let vp_left = i64::from(params.viewport_x);
        let vp_top = i64::from(params.viewport_y);
        let vp_right = vp_left + i64::from(params.viewport_w);
        let vp_bottom = vp_top + i64::from(params.viewport_h);

        let tile_px = i64::from(params.tile_size);
        let chunk_px = (CHUNK_DIM as i64) * tile_px;

        let (order, count) = self.sorted_occupied_slots();
        let mut report = EmitReport::default();

        let mut idx = 0;
        while idx < count {
            let (cy, cx, slot_idx) = order[idx];
            idx += 1;

            let chunk_left = i64::from(cx) * chunk_px;
            let chunk_top = i64::from(cy) * chunk_px;
            let chunk_right = chunk_left + chunk_px;
            let chunk_bottom = chunk_top + chunk_px;

            if chunk_right <= vp_left
                || chunk_left >= vp_right
                || chunk_bottom <= vp_top
                || chunk_top >= vp_bottom
            {
                continue;
            }

            report.chunks_visited += 1;

            let overlap_left = if vp_left > chunk_left {
                vp_left
            } else {
                chunk_left
            };
            let overlap_right_inc = (if vp_right < chunk_right {
                vp_right
            } else {
                chunk_right
            }) - 1;
            let overlap_top = if vp_top > chunk_top {
                vp_top
            } else {
                chunk_top
            };
            let overlap_bottom_inc = (if vp_bottom < chunk_bottom {
                vp_bottom
            } else {
                chunk_bottom
            }) - 1;

            let lx_start = ((overlap_left - chunk_left) / tile_px) as usize;
            let lx_end = ((overlap_right_inc - chunk_left) / tile_px) as usize;
            let ly_start = ((overlap_top - chunk_top) / tile_px) as usize;
            let ly_end = ((overlap_bottom_inc - chunk_top) / tile_px) as usize;

            let chunk = &self.slots[slot_idx].chunk;
            let mut ly = ly_start;
            while ly <= ly_end {
                let dst_y_i64 = chunk_top + (ly as i64) * tile_px;
                let dst_y =
                    i32::try_from(dst_y_i64).map_err(|_| TilemapError::ArithmeticOverflow)?;
                let y_sort = params
                    .base_y_sort
                    .checked_add(dst_y)
                    .ok_or(TilemapError::ArithmeticOverflow)?;

                let mut lx = lx_start;
                while lx <= lx_end {
                    let cell = chunk.cells[ly * CHUNK_DIM + lx];
                    if !cell.is_empty() {
                        let dst_x_i64 = chunk_left + (lx as i64) * tile_px;
                        let dst_x = i32::try_from(dst_x_i64)
                            .map_err(|_| TilemapError::ArithmeticOverflow)?;

                        let cmd = DrawCommand::TileSpan {
                            tileset_id: params.tileset_id,
                            tile_index: cell.tile_id,
                            dst_x,
                            dst_y,
                            width: params.tile_size,
                            height: params.tile_size,
                            flip_flags: cell.flags,
                            palette_bank: params.palette_bank,
                        };
                        render_list
                            .submit(params.layer, y_sort, cmd)
                            .map_err(TilemapError::RenderSubmitFailed)?;
                        report.tiles_emitted += 1;
                    }
                    lx += 1;
                }
                ly += 1;
            }
        }

        Ok(report)
    }

    /// Compute the deterministic `SHA-256` digest of the entire loaded tilemap state (`0 B` alloc).
    ///
    /// Chunks are hashed in canonical `(chunk_y, chunk_x)` order so the digest is
    /// independent of arena slot placement.
    #[must_use]
    pub fn map_digest(&self) -> [u8; 32] {
        let mut hasher = Sha256Hasher::new();
        hasher.update(MAP_DIGEST_DOMAIN);
        hasher.update(&(self.max_chunks as u32).to_le_bytes());
        hasher.update(&(self.occupied_count as u32).to_le_bytes());

        let (order, count) = self.sorted_occupied_slots();
        let mut idx = 0;
        while idx < count {
            let (_, _, slot_idx) = order[idx];
            let c = &self.slots[slot_idx].chunk;
            hasher.update(&c.chunk_x.to_le_bytes());
            hasher.update(&c.chunk_y.to_le_bytes());
            hasher.update(&[u8::from(c.dirty)]);
            let mut cell_idx = 0;
            while cell_idx < CHUNK_AREA {
                let cell = c.cells[cell_idx];
                hasher.update(&cell.tile_id.to_le_bytes());
                hasher.update(&[cell.flags, cell.variant]);
                cell_idx += 1;
            }
            idx += 1;
        }
        hasher.digest()
    }
}

// ---------------------------------------------------------------------------
// GTM1 Canonical Little-Endian Binary Chunk Codec
// ---------------------------------------------------------------------------

#[inline]
fn write_cell_le(dst: &mut [u8], cell: TileCell) {
    let tid = cell.tile_id.to_le_bytes();
    dst[0] = tid[0];
    dst[1] = tid[1];
    dst[2] = cell.flags;
    dst[3] = cell.variant;
}

#[inline]
fn read_cell_le(src: &[u8]) -> TileCell {
    TileCell {
        tile_id: u16::from_le_bytes([src[0], src[1]]),
        flags: src[2],
        variant: src[3],
    }
}

/// Encode a [`Chunk`] into `out` using the canonical `GTM1` little-endian format (`0 B` alloc).
///
/// Automatically selects canonical RLE (`ENCODING_RLE`) when strictly smaller than raw
/// (`1024` bytes), otherwise writes raw (`ENCODING_RAW`), and appends a 32-byte `SHA-256`
/// integrity trailer.
pub fn encode_chunk(chunk: &Chunk, out: &mut [u8]) -> Result<usize, TilemapError> {
    let mut rle_buf = [0_u8; RAW_PAYLOAD_BYTES];
    let mut rle_len = 0_usize;
    let mut rle_fits = true;

    let mut idx = 0_usize;
    while idx < CHUNK_AREA {
        let current = chunk.cells[idx];
        let mut run = 1_u16;
        while idx + (run as usize) < CHUNK_AREA && chunk.cells[idx + (run as usize)] == current {
            run += 1;
        }
        if rle_len + 6 >= RAW_PAYLOAD_BYTES {
            rle_fits = false;
            break;
        }
        let run_bytes = run.to_le_bytes();
        rle_buf[rle_len] = run_bytes[0];
        rle_buf[rle_len + 1] = run_bytes[1];
        write_cell_le(&mut rle_buf[rle_len + 2..rle_len + 6], current);
        rle_len += 6;
        idx += run as usize;
    }

    let (encoding, payload_len) = if rle_fits {
        (ENCODING_RLE, rle_len)
    } else {
        (ENCODING_RAW, RAW_PAYLOAD_BYTES)
    };

    let total_len = WIRE_HEADER_BYTES + payload_len + WIRE_TRAILER_BYTES;
    if out.len() < total_len {
        return Err(TilemapError::BufferTooSmall);
    }

    out[0..4].copy_from_slice(&WIRE_MAGIC);
    out[4..6].copy_from_slice(&WIRE_VERSION.to_le_bytes());
    out[6] = encoding;
    out[7] = u8::from(chunk.dirty);
    out[8..12].copy_from_slice(&chunk.chunk_x.to_le_bytes());
    out[12..16].copy_from_slice(&chunk.chunk_y.to_le_bytes());
    out[16..18].copy_from_slice(&(payload_len as u16).to_le_bytes());

    let payload_end = WIRE_HEADER_BYTES + payload_len;
    if encoding == ENCODING_RLE {
        out[WIRE_HEADER_BYTES..payload_end].copy_from_slice(&rle_buf[..payload_len]);
    } else {
        let mut c = 0_usize;
        while c < CHUNK_AREA {
            let off = WIRE_HEADER_BYTES + c * 4;
            write_cell_le(&mut out[off..off + 4], chunk.cells[c]);
            c += 1;
        }
    }

    let digest = sha256(&out[..payload_end]);
    out[payload_end..total_len].copy_from_slice(&digest);
    Ok(total_len)
}

/// Decode a `GTM1` wire frame into `out` with **atomic destination preservation** (`0 B` alloc).
///
/// Validates length, magic, version, header flags, trailing `SHA-256`, and payload
/// bounds into a stack-allocated cell buffer before mutating `out`. On any `Err`,
/// `out` is left completely untouched.
pub fn decode_chunk(wire: &[u8], out: &mut Chunk) -> Result<(), TilemapError> {
    validate_wire_len(wire.len())?;

    if wire[0..4] != WIRE_MAGIC {
        return Err(TilemapError::InvalidMagic);
    }
    let version = u16::from_le_bytes([wire[4], wire[5]]);
    validate_wire_version(version)?;

    let encoding = wire[6];
    let flags = wire[7];
    if (encoding != ENCODING_RAW && encoding != ENCODING_RLE) || flags > 1 {
        return Err(TilemapError::InvalidWireHeader);
    }

    let chunk_x = i32::from_le_bytes([wire[8], wire[9], wire[10], wire[11]]);
    let chunk_y = i32::from_le_bytes([wire[12], wire[13], wire[14], wire[15]]);
    let payload_len = usize::from(u16::from_le_bytes([wire[16], wire[17]]));

    if payload_len > MAX_PAYLOAD_BYTES {
        return Err(TilemapError::InvalidWireHeader);
    }

    let expected_wire_len = WIRE_HEADER_BYTES + payload_len + WIRE_TRAILER_BYTES;
    if wire.len() < expected_wire_len {
        return Err(TilemapError::TruncatedWire);
    }
    if wire.len() > expected_wire_len {
        return Err(TilemapError::TrailingBytes);
    }

    let payload_end = WIRE_HEADER_BYTES + payload_len;
    let computed_digest = sha256(&wire[..payload_end]);
    if wire[payload_end..] != computed_digest {
        return Err(TilemapError::IntegrityCheckFailed);
    }

    let payload = &wire[WIRE_HEADER_BYTES..payload_end];
    let mut decoded = [TileCell::new(0, 0, 0); CHUNK_AREA];

    if encoding == ENCODING_RAW {
        if payload_len != RAW_PAYLOAD_BYTES {
            return Err(TilemapError::InvalidPayload);
        }
        let mut c = 0_usize;
        while c < CHUNK_AREA {
            let off = c * 4;
            decoded[c] = read_cell_le(&payload[off..off + 4]);
            c += 1;
        }
    } else {
        if payload_len < MIN_RLE_PAYLOAD_BYTES || !payload_len.is_multiple_of(6) {
            return Err(TilemapError::InvalidPayload);
        }
        let mut off = 0_usize;
        let mut written = 0_usize;
        while off < payload_len {
            let run = usize::from(u16::from_le_bytes([payload[off], payload[off + 1]]));
            if run == 0 || written + run > CHUNK_AREA {
                return Err(TilemapError::InvalidPayload);
            }
            let cell = read_cell_le(&payload[off + 2..off + 6]);
            let mut k = 0_usize;
            while k < run {
                decoded[written + k] = cell;
                k += 1;
            }
            written += run;
            off += 6;
        }
        if written != CHUNK_AREA {
            return Err(TilemapError::InvalidPayload);
        }
    }

    out.chunk_x = chunk_x;
    out.chunk_y = chunk_y;
    out.dirty = flags == 1;
    out.cells = decoded;
    Ok(())
}
