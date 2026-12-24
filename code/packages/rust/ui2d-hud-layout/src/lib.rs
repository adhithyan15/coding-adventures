//! # Pure-Integer Deterministic 2D HUD & Panel Layout (`ui2d-hud-layout`, `ITEM-40`)
//!
//! Pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`,
//! 100% pure-integer (zero `f32`/`f64`/`libm`), zero-heap-allocation-hot-loop
//! 2D HUD, menu, progress-bar, bitmap-text, and panel layout brick that emits
//! directly into [`game_render_list::RenderList`].
//!
//! ## Architecture
//!
//! ```text
//!   [ 9-Point Anchor + LayoutBox ]
//!     TopLeft ─── TopCenter ─── TopRight
//!        │            │            │
//!   MiddleLeft ─── Center ──── MiddleRight
//!        │            │            │
//!   BottomLeft ─ BottomCenter ─ BottomRight
//!                 │
//!                 ▼  resolve_rect(viewport_w, viewport_h)  [i64 -> checked i32]
//!   [ IntRect + Widget Primitive ]
//!     ├── Panel      -> FillRect bg + optional 1px border + optional PushClip/PopClip
//!     ├── MeterBar   -> FillRect bg + u64-scaled fill + optional segment ticks
//!     ├── BitmapText -> Sprite glyph per printable ASCII byte (0x20..=0x7E)
//!     └── MenuList   -> deterministic d-pad state machine + highlight + labels
//!                 │
//!                 ▼  emit_to_render_list(&mut RenderList)  [0 B heap alloc]
//!   [ game-render-list::RenderList ]
//! ```
//!
//! ## Security & Determinism Guarantees
//!
//! * **Zero Ambient Authority (`CAP001`):** Declares `"capabilities": []` in
//!   `required_capabilities.json`; zero filesystem, network, process, clock,
//!   environment, or thread access.
//! * **Zero Unsafe (`CAP002`):** Enforces `#![forbid(unsafe_code)]` and
//!   `#![deny(missing_docs)]` crate-wide.
//! * **Zero-Allocation Hot Path (`VER07`):** `HudLayout::emit_to_render_list`,
//!   `HudLayout::layout_digest`, and `MenuList::{move_up, move_down, activate}`
//!   perform **0 B** of heap allocation.
//! * **Hostile-Input Hardening (`CWE-20` / `CWE-117` / `CWE-190` / `CWE-400`):**
//!   - All coordinates use widened `i64` intermediate math with checked `i32`
//!     bounds, eliminating signed wraparound.
//!   - `MeterBar` fill width uses `u64` multiplication and handles `max == 0`
//!     without division by zero, clamping `value > max` to 100%.
//!   - `FixedText` sanitizes or strictly rejects non-printable / non-ASCII bytes
//!     outside `0x20..=0x7E` (`CWE-117`).

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use core::fmt;

use coding_adventures_sha256::Sha256Hasher;
use game_render_list::{DrawCommand, IntRect, RenderError, RenderList};

/// Generated capability verification witness module (`VER08a`).
pub mod capabilities;

pub use capabilities::PureCapabilities;

/// Maximum viewport width or height in pixels (`16_384`, `CWE-20` / `CWE-400`).
pub const MAX_VIEWPORT_DIM: u16 = game_render_list::MAX_VIEWPORT_DIM;

/// Maximum number of widgets permitted in a [`HudLayout`] (`256`, `CWE-400`).
pub const MAX_WIDGETS: usize = 256;

/// Maximum number of items permitted in a [`MenuList`] (`64`, `CWE-400`).
pub const MAX_MENU_ITEMS: usize = 64;

/// Maximum ASCII byte length permitted in [`FixedText`] (`128`, `CWE-400`).
pub const MAX_TEXT_LEN: usize = 128;

/// Maximum number of segment dividers permitted in a [`MeterBar`] (`64`, `CWE-400`).
pub const MAX_METER_SEGMENTS: u16 = 64;

/// Domain separation prefix hashed into every [`HudLayout::layout_digest`].
const LAYOUT_DIGEST_DOMAIN: &[u8] = b"UI2D-HUD-LAYOUT-V1\0";

/// Errors returned by `ui2d-hud-layout` constructors, validators, and emitters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HudError {
    /// Viewport width or height was `0` or exceeded [`MAX_VIEWPORT_DIM`].
    InvalidViewport,
    /// Widget count or capacity was `0`.
    EmptyLayout,
    /// Widget count or capacity exceeded [`MAX_WIDGETS`].
    TooManyWidgets,
    /// Menu item count or capacity exceeded [`MAX_MENU_ITEMS`].
    TooManyMenuItems,
    /// Text byte slice exceeded [`MAX_TEXT_LEN`].
    TextTooLong,
    /// Text contained non-printable or non-ASCII bytes outside `0x20..=0x7E` (`CWE-117`).
    InvalidText,
    /// Bitmap font glyph width or height was `0`.
    InvalidGlyphDimensions,
    /// Menu `visible_rows` was `0` or exceeded [`MAX_MENU_ITEMS`].
    InvalidVisibleRows,
    /// Meter segment count exceeded [`MAX_METER_SEGMENTS`].
    TooManyMeterSegments,
    /// Pure-integer coordinate or dimension arithmetic exceeded `i32`/`u16` bounds (`CWE-190`).
    ArithmeticOverflow,
    /// Underlying [`RenderList`] rejected a draw command (e.g. capacity exhaustion).
    RenderListError(RenderError),
}

impl fmt::Display for HudError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidViewport => write!(
                f,
                "viewport width and height must be within 1..={MAX_VIEWPORT_DIM}"
            ),
            Self::EmptyLayout => write!(f, "widget count must be at least 1"),
            Self::TooManyWidgets => write!(f, "widget count exceeded MAX_WIDGETS ({MAX_WIDGETS})"),
            Self::TooManyMenuItems => {
                write!(
                    f,
                    "menu item count exceeded MAX_MENU_ITEMS ({MAX_MENU_ITEMS})"
                )
            }
            Self::TextTooLong => write!(f, "text length exceeded MAX_TEXT_LEN ({MAX_TEXT_LEN})"),
            Self::InvalidText => {
                write!(
                    f,
                    "text contains non-printable or non-ASCII byte (outside 0x20..=0x7E)"
                )
            }
            Self::InvalidGlyphDimensions => write!(f, "glyph width and height must be >= 1"),
            Self::InvalidVisibleRows => {
                write!(f, "visible_rows must be within 1..={MAX_MENU_ITEMS}")
            }
            Self::TooManyMeterSegments => {
                write!(
                    f,
                    "meter segments exceeded MAX_METER_SEGMENTS ({MAX_METER_SEGMENTS})"
                )
            }
            Self::ArithmeticOverflow => write!(f, "pure-integer layout arithmetic overflow"),
            Self::RenderListError(err) => write!(f, "render list error: {err}"),
        }
    }
}

impl std::error::Error for HudError {}

impl From<RenderError> for HudError {
    #[inline]
    fn from(err: RenderError) -> Self {
        Self::RenderListError(err)
    }
}

// ---------------------------------------------------------------------------
// Warrant Contract Validators (matching code/specs/ui2d-hud-layout.warrant)
// ---------------------------------------------------------------------------

/// Validate a viewport width or height (`1..=MAX_VIEWPORT_DIM`) per the Warrant contract.
#[inline]
pub const fn validate_viewport_dim(dim: u16) -> Result<bool, HudError> {
    if dim >= 1 && dim <= MAX_VIEWPORT_DIM {
        Ok(true)
    } else {
        Err(HudError::InvalidViewport)
    }
}

/// Validate a widget count (`1..=MAX_WIDGETS`) per the Warrant contract.
#[inline]
pub const fn validate_widget_count(count: usize) -> Result<bool, HudError> {
    if count == 0 {
        Err(HudError::EmptyLayout)
    } else if count > MAX_WIDGETS {
        Err(HudError::TooManyWidgets)
    } else {
        Ok(true)
    }
}

/// Validate a menu item count (`0..=MAX_MENU_ITEMS`) per the Warrant contract.
#[inline]
pub const fn validate_menu_item_count(count: usize) -> Result<bool, HudError> {
    if count <= MAX_MENU_ITEMS {
        Ok(true)
    } else {
        Err(HudError::TooManyMenuItems)
    }
}

/// Validate an ASCII text length (`0..=MAX_TEXT_LEN`) per the Warrant contract.
#[inline]
pub const fn validate_text_len(len: usize) -> Result<bool, HudError> {
    if len <= MAX_TEXT_LEN {
        Ok(true)
    } else {
        Err(HudError::TextTooLong)
    }
}

/// Validate a meter segment count (`0..=MAX_METER_SEGMENTS`) per the Warrant contract.
#[inline]
pub const fn validate_meter_segments(segments: u16) -> Result<bool, HudError> {
    if segments <= MAX_METER_SEGMENTS {
        Ok(true)
    } else {
        Err(HudError::TooManyMeterSegments)
    }
}

// ---------------------------------------------------------------------------
// 9-Point Anchor & Pure-Integer Layout Box
// ---------------------------------------------------------------------------

/// Nine-point viewport anchor for deterministic HUD widget placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Anchor {
    /// Top-left corner `(0, 0)`.
    TopLeft = 0,
    /// Horizontally centered along the top edge.
    TopCenter = 1,
    /// Top-right corner.
    TopRight = 2,
    /// Vertically centered along the left edge.
    MiddleLeft = 3,
    /// Centered both horizontally and vertically.
    Center = 4,
    /// Vertically centered along the right edge.
    MiddleRight = 5,
    /// Bottom-left corner.
    BottomLeft = 6,
    /// Horizontally centered along the bottom edge.
    BottomCenter = 7,
    /// Bottom-right corner.
    BottomRight = 8,
}

impl Anchor {
    /// Canonical byte tag (`0..=8`) for deterministic layout hashing.
    #[inline]
    #[must_use]
    pub const fn tag(self) -> u8 {
        self as u8
    }
}

/// Pure-integer anchored bounding box and draw layer for a HUD widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LayoutBox {
    /// Anchor point relative to the viewport.
    pub anchor: Anchor,
    /// Signed X offset from the anchor position in pixels.
    pub offset_x: i32,
    /// Signed Y offset from the anchor position in pixels.
    pub offset_y: i32,
    /// Outer widget width in pixels.
    pub width: u16,
    /// Outer widget height in pixels.
    pub height: u16,
    /// Inner padding in pixels applied on all four sides.
    pub padding: u16,
    /// Render layer passed to [`RenderList::submit`].
    pub layer: i16,
}

impl LayoutBox {
    /// Construct a [`LayoutBox`] from pure-integer anchor, offsets, dimensions, padding, and layer.
    #[inline]
    #[must_use]
    pub const fn new(
        anchor: Anchor,
        offset_x: i32,
        offset_y: i32,
        width: u16,
        height: u16,
        padding: u16,
        layer: i16,
    ) -> Self {
        Self {
            anchor,
            offset_x,
            offset_y,
            width,
            height,
            padding,
            layer,
        }
    }

    /// Resolve the outer [`IntRect`] within a bounded viewport `(viewport_w, viewport_h)`.
    ///
    /// Uses widened `i64` arithmetic so large positive or negative offsets cannot wrap
    /// silently (`CWE-190`), returning [`HudError::ArithmeticOverflow`] if the resulting
    /// origin or right/bottom edge exceeds `i32` bounds.
    pub const fn resolve_rect(self, viewport_w: u16, viewport_h: u16) -> Result<IntRect, HudError> {
        if let Err(e) = validate_viewport_dim(viewport_w) {
            return Err(e);
        }
        if let Err(e) = validate_viewport_dim(viewport_h) {
            return Err(e);
        }

        let vw = viewport_w as i64;
        let vh = viewport_h as i64;
        let w = self.width as i64;
        let h = self.height as i64;

        let base_x = match self.anchor {
            Anchor::TopLeft | Anchor::MiddleLeft | Anchor::BottomLeft => 0,
            Anchor::TopCenter | Anchor::Center | Anchor::BottomCenter => (vw - w) / 2,
            Anchor::TopRight | Anchor::MiddleRight | Anchor::BottomRight => vw - w,
        };

        let base_y = match self.anchor {
            Anchor::TopLeft | Anchor::TopCenter | Anchor::TopRight => 0,
            Anchor::MiddleLeft | Anchor::Center | Anchor::MiddleRight => (vh - h) / 2,
            Anchor::BottomLeft | Anchor::BottomCenter | Anchor::BottomRight => vh - h,
        };

        let x64 = base_x + (self.offset_x as i64);
        let y64 = base_y + (self.offset_y as i64);

        if x64 < (i32::MIN as i64) || x64 > (i32::MAX as i64) {
            return Err(HudError::ArithmeticOverflow);
        }
        if y64 < (i32::MIN as i64) || y64 > (i32::MAX as i64) {
            return Err(HudError::ArithmeticOverflow);
        }

        let rect = IntRect::new(x64 as i32, y64 as i32, self.width, self.height);
        if rect.checked_right().is_err() || rect.checked_bottom().is_err() {
            return Err(HudError::ArithmeticOverflow);
        }
        Ok(rect)
    }

    /// Compute the padded inner [`IntRect`] from an already-resolved outer rectangle.
    ///
    /// If `2 * padding` meets or exceeds `width` or `height`, the inner dimension
    /// saturates safely to `0`.
    #[inline]
    pub const fn inner_rect(self, outer: IntRect) -> Result<IntRect, HudError> {
        let pad_i32 = self.padding as i32;
        let x = match outer.x.checked_add(pad_i32) {
            Some(v) => v,
            None => return Err(HudError::ArithmeticOverflow),
        };
        let y = match outer.y.checked_add(pad_i32) {
            Some(v) => v,
            None => return Err(HudError::ArithmeticOverflow),
        };
        let double_pad = self.padding.saturating_mul(2);
        let width = outer.width.saturating_sub(double_pad);
        let height = outer.height.saturating_sub(double_pad);
        let rect = IntRect::new(x, y, width, height);
        if rect.checked_right().is_err() || rect.checked_bottom().is_err() {
            return Err(HudError::ArithmeticOverflow);
        }
        Ok(rect)
    }

    fn hash_into(&self, hasher: &mut Sha256Hasher) {
        hasher.update(&[self.anchor.tag()]);
        hasher.update(&self.offset_x.to_le_bytes());
        hasher.update(&self.offset_y.to_le_bytes());
        hasher.update(&self.width.to_le_bytes());
        hasher.update(&self.height.to_le_bytes());
        hasher.update(&self.padding.to_le_bytes());
        hasher.update(&self.layer.to_le_bytes());
    }
}

// ---------------------------------------------------------------------------
// FixedText (Stack-Allocated Printable ASCII Buffer, CWE-117 Safe)
// ---------------------------------------------------------------------------

/// Stack-allocated bounded ASCII text buffer (`<= MAX_TEXT_LEN = 128` bytes).
///
/// Guarantees **0 B** heap allocation and ensures every stored byte is printable
/// ASCII (`0x20..=0x7E`, `CWE-117` safe).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FixedText {
    bytes: [u8; MAX_TEXT_LEN],
    len: u8,
}

impl FixedText {
    /// Construct an empty [`FixedText`].
    #[inline]
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            bytes: [0u8; MAX_TEXT_LEN],
            len: 0,
        }
    }

    /// Construct from a byte slice, replacing any non-printable or non-ASCII byte
    /// outside `0x20..=0x7E` with `b'?'` (`CWE-117` safe).
    ///
    /// Rejects slices longer than [`MAX_TEXT_LEN`] with [`HudError::TextTooLong`].
    pub fn from_bytes_sanitized(input: &[u8]) -> Result<Self, HudError> {
        validate_text_len(input.len())?;
        let mut out = Self::empty();
        for (idx, &b) in input.iter().enumerate() {
            out.bytes[idx] = if (0x20..=0x7E).contains(&b) { b } else { b'?' };
        }
        out.len = input.len() as u8;
        Ok(out)
    }

    /// Construct from a byte slice, strictly rejecting any non-printable or non-ASCII
    /// byte outside `0x20..=0x7E` (`CWE-20` / `CWE-117`).
    pub fn from_bytes_strict(input: &[u8]) -> Result<Self, HudError> {
        validate_text_len(input.len())?;
        let mut out = Self::empty();
        for (idx, &b) in input.iter().enumerate() {
            if !(0x20..=0x7E).contains(&b) {
                return Err(HudError::InvalidText);
            }
            out.bytes[idx] = b;
        }
        out.len = input.len() as u8;
        Ok(out)
    }

    /// Return the active ASCII byte slice.
    #[inline]
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len as usize]
    }

    /// Number of bytes in this text buffer (`0..=MAX_TEXT_LEN`).
    #[inline]
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    /// Return `true` if the text buffer has length `0`.
    #[inline]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn hash_into(&self, hasher: &mut Sha256Hasher) {
        hasher.update(&[self.len]);
        hasher.update(self.as_bytes());
    }
}

// ---------------------------------------------------------------------------
// Widget Primitives
// ---------------------------------------------------------------------------

/// Rectangular HUD panel with background fill, optional 1px border, and optional clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Panel {
    /// Background fill color in packed RGBA8888.
    pub bg_color_rgba: u32,
    /// Optional 1px border color in packed RGBA8888.
    pub border_color_rgba: Option<u32>,
    /// When `true`, emits a balanced `PushClip`/`PopClip` pair around the inner rect.
    pub clip_content: bool,
}

impl Panel {
    /// Construct a [`Panel`] descriptor.
    #[inline]
    #[must_use]
    pub const fn new(
        bg_color_rgba: u32,
        border_color_rgba: Option<u32>,
        clip_content: bool,
    ) -> Self {
        Self {
            bg_color_rgba,
            border_color_rgba,
            clip_content,
        }
    }

    /// Emit this panel into `list` at `layout` for `(viewport_w, viewport_h)` with **0 B** alloc.
    pub fn emit(
        &self,
        layout: LayoutBox,
        viewport_w: u16,
        viewport_h: u16,
        list: &mut RenderList,
    ) -> Result<usize, HudError> {
        let outer = layout.resolve_rect(viewport_w, viewport_h)?;
        if outer.is_empty() {
            return Ok(0);
        }
        let mut emitted = 0usize;
        list.fill_rect(layout.layer, 0, outer, self.bg_color_rgba)?;
        emitted += 1;

        if let Some(border_color) = self.border_color_rgba {
            let right = outer
                .checked_right()
                .map_err(|_| HudError::ArithmeticOverflow)?;
            let bottom = outer
                .checked_bottom()
                .map_err(|_| HudError::ArithmeticOverflow)?;
            // Top edge
            list.fill_rect(
                layout.layer,
                1,
                IntRect::new(outer.x, outer.y, outer.width, 1),
                border_color,
            )?;
            emitted += 1;
            if outer.height > 1 {
                // Bottom edge
                list.fill_rect(
                    layout.layer,
                    1,
                    IntRect::new(outer.x, bottom - 1, outer.width, 1),
                    border_color,
                )?;
                emitted += 1;
            }
            if outer.height > 2 {
                // Left edge
                list.fill_rect(
                    layout.layer,
                    1,
                    IntRect::new(outer.x, outer.y + 1, 1, outer.height - 2),
                    border_color,
                )?;
                emitted += 1;
                if outer.width > 1 {
                    // Right edge
                    list.fill_rect(
                        layout.layer,
                        1,
                        IntRect::new(right - 1, outer.y + 1, 1, outer.height - 2),
                        border_color,
                    )?;
                    emitted += 1;
                }
            }
        }

        if self.clip_content {
            let inner = layout.inner_rect(outer)?;
            list.push_clip(layout.layer, 2, inner)?;
            list.pop_clip(layout.layer, 3)?;
            emitted += 2;
        }

        Ok(emitted)
    }

    fn hash_into(&self, hasher: &mut Sha256Hasher) {
        hasher.update(&self.bg_color_rgba.to_le_bytes());
        match self.border_color_rgba {
            Some(c) => {
                hasher.update(&[1]);
                hasher.update(&c.to_le_bytes());
            }
            None => hasher.update(&[0]),
        }
        hasher.update(&[u8::from(self.clip_content)]);
    }
}

/// Pure-integer progress/status meter bar (HP, stamina, XP, loading).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MeterBar {
    /// Current meter value.
    pub value: u32,
    /// Maximum meter value (`0` is handled safely without divide-by-zero).
    pub max: u32,
    /// Track background color in packed RGBA8888.
    pub bg_color_rgba: u32,
    /// Filled bar color in packed RGBA8888.
    pub fill_color_rgba: u32,
    /// Optional 1px border / tick divider color in packed RGBA8888.
    pub border_color_rgba: Option<u32>,
    /// Optional segment count (`0` or `1` = solid bar; `2..=MAX_METER_SEGMENTS` = ticks).
    pub segments: u16,
}

impl MeterBar {
    /// Construct a [`MeterBar`], validating `segments <= MAX_METER_SEGMENTS`.
    pub const fn new(
        value: u32,
        max: u32,
        bg_color_rgba: u32,
        fill_color_rgba: u32,
        border_color_rgba: Option<u32>,
        segments: u16,
    ) -> Result<Self, HudError> {
        if let Err(e) = validate_meter_segments(segments) {
            return Err(e);
        }
        Ok(Self {
            value,
            max,
            bg_color_rgba,
            fill_color_rgba,
            border_color_rgba,
            segments,
        })
    }

    /// Compute the exact filled pixel width using widened `u64` integer math.
    ///
    /// - When `max == 0` or `inner_w == 0`, returns `0` without division by zero.
    /// - When `value > max`, clamps `value` to `max` (100% fill).
    #[inline]
    #[must_use]
    pub const fn compute_fill_width(inner_w: u16, value: u32, max: u32) -> u16 {
        if max == 0 || inner_w == 0 {
            return 0;
        }
        let clamped = if value > max { max } else { value };
        let scaled = ((inner_w as u64) * (clamped as u64)) / (max as u64);
        scaled as u16
    }

    /// Emit this meter bar into `list` at `layout` with **0 B** heap allocation.
    pub fn emit(
        &self,
        layout: LayoutBox,
        viewport_w: u16,
        viewport_h: u16,
        list: &mut RenderList,
    ) -> Result<usize, HudError> {
        let outer = layout.resolve_rect(viewport_w, viewport_h)?;
        if outer.is_empty() {
            return Ok(0);
        }
        let mut emitted = 0usize;
        list.fill_rect(layout.layer, 0, outer, self.bg_color_rgba)?;
        emitted += 1;

        let inner = layout.inner_rect(outer)?;
        let fill_w = Self::compute_fill_width(inner.width, self.value, self.max);
        if fill_w > 0 && inner.height > 0 {
            list.fill_rect(
                layout.layer,
                1,
                IntRect::new(inner.x, inner.y, fill_w, inner.height),
                self.fill_color_rgba,
            )?;
            emitted += 1;
        }

        if let Some(tick_color) = self.border_color_rgba {
            if self.segments >= 2 && inner.width >= 2 && inner.height > 0 {
                let mut seg = 1u16;
                while seg < self.segments {
                    let offset =
                        (((inner.width as u64) * (seg as u64)) / (self.segments as u64)) as i32;
                    let tick_x = inner
                        .x
                        .checked_add(offset)
                        .ok_or(HudError::ArithmeticOverflow)?;
                    list.fill_rect(
                        layout.layer,
                        2,
                        IntRect::new(tick_x, inner.y, 1, inner.height),
                        tick_color,
                    )?;
                    emitted += 1;
                    seg += 1;
                }
            }
        }

        Ok(emitted)
    }

    fn hash_into(&self, hasher: &mut Sha256Hasher) {
        hasher.update(&self.value.to_le_bytes());
        hasher.update(&self.max.to_le_bytes());
        hasher.update(&self.bg_color_rgba.to_le_bytes());
        hasher.update(&self.fill_color_rgba.to_le_bytes());
        match self.border_color_rgba {
            Some(c) => {
                hasher.update(&[1]);
                hasher.update(&c.to_le_bytes());
            }
            None => hasher.update(&[0]),
        }
        hasher.update(&self.segments.to_le_bytes());
    }
}

/// Fixed-width monospace ASCII bitmap text widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BitmapText {
    /// Sanitized printable ASCII text (`0x20..=0x7E`, `<= MAX_TEXT_LEN`).
    pub text: FixedText,
    /// Sprite sheet identifier containing the monospace bitmap font.
    pub font_sheet_id: u16,
    /// Width of each glyph cell in pixels (`>= 1`).
    pub glyph_w: u8,
    /// Height of each glyph cell in pixels (`>= 1`).
    pub glyph_h: u8,
    /// Base frame index corresponding to ASCII `0x20` (space).
    pub base_glyph_index: u16,
    /// Indexed palette bank selector.
    pub palette_bank: u8,
    /// Packed RGBA8888 multiplicative tint color.
    pub tint_rgba: u32,
}

impl BitmapText {
    /// Construct a [`BitmapText`] widget, sanitizing non-printable ASCII bytes to `b'?'`.
    pub fn new(
        text: &[u8],
        font_sheet_id: u16,
        glyph_w: u8,
        glyph_h: u8,
        base_glyph_index: u16,
        palette_bank: u8,
        tint_rgba: u32,
    ) -> Result<Self, HudError> {
        if glyph_w == 0 || glyph_h == 0 {
            return Err(HudError::InvalidGlyphDimensions);
        }
        let fixed = FixedText::from_bytes_sanitized(text)?;
        Ok(Self {
            text: fixed,
            font_sheet_id,
            glyph_w,
            glyph_h,
            base_glyph_index,
            palette_bank,
            tint_rgba,
        })
    }

    /// Construct a [`BitmapText`] widget, strictly rejecting non-printable / non-ASCII bytes.
    pub fn new_strict(
        text: &[u8],
        font_sheet_id: u16,
        glyph_w: u8,
        glyph_h: u8,
        base_glyph_index: u16,
        palette_bank: u8,
        tint_rgba: u32,
    ) -> Result<Self, HudError> {
        if glyph_w == 0 || glyph_h == 0 {
            return Err(HudError::InvalidGlyphDimensions);
        }
        let fixed = FixedText::from_bytes_strict(text)?;
        Ok(Self {
            text: fixed,
            font_sheet_id,
            glyph_w,
            glyph_h,
            base_glyph_index,
            palette_bank,
            tint_rgba,
        })
    }

    /// Emit one `DrawCommand::Sprite` per glyph into `list` with **0 B** heap allocation.
    pub fn emit(
        &self,
        layout: LayoutBox,
        viewport_w: u16,
        viewport_h: u16,
        list: &mut RenderList,
    ) -> Result<usize, HudError> {
        let outer = layout.resolve_rect(viewport_w, viewport_h)?;
        let inner = layout.inner_rect(outer)?;
        emit_ascii_glyphs(
            self.text.as_bytes(),
            inner.x,
            inner.y,
            layout.layer,
            0,
            self.font_sheet_id,
            self.glyph_w,
            self.glyph_h,
            self.base_glyph_index,
            self.palette_bank,
            self.tint_rgba,
            list,
        )
    }

    fn hash_into(&self, hasher: &mut Sha256Hasher) {
        self.text.hash_into(hasher);
        hasher.update(&self.font_sheet_id.to_le_bytes());
        hasher.update(&[self.glyph_w, self.glyph_h]);
        hasher.update(&self.base_glyph_index.to_le_bytes());
        hasher.update(&[self.palette_bank]);
        hasher.update(&self.tint_rgba.to_le_bytes());
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_ascii_glyphs(
    bytes: &[u8],
    start_x: i32,
    start_y: i32,
    layer: i16,
    y_sort: i32,
    font_sheet_id: u16,
    glyph_w: u8,
    glyph_h: u8,
    base_glyph_index: u16,
    palette_bank: u8,
    tint_rgba: u32,
    list: &mut RenderList,
) -> Result<usize, HudError> {
    let mut emitted = 0usize;
    let gw = glyph_w as i32;
    for (idx, &raw) in bytes.iter().enumerate() {
        let ch = if (0x20..=0x7E).contains(&raw) {
            raw
        } else {
            b'?'
        };
        let glyph_offset = (ch - 0x20) as u16;
        let frame_index = base_glyph_index
            .checked_add(glyph_offset)
            .ok_or(HudError::ArithmeticOverflow)?;
        let dx = (idx as i32)
            .checked_mul(gw)
            .ok_or(HudError::ArithmeticOverflow)?;
        let dst_x = start_x
            .checked_add(dx)
            .ok_or(HudError::ArithmeticOverflow)?;
        let rect = IntRect::new(dst_x, start_y, glyph_w as u16, glyph_h as u16);
        if rect.checked_right().is_err() || rect.checked_bottom().is_err() {
            return Err(HudError::ArithmeticOverflow);
        }
        list.submit(
            layer,
            y_sort,
            DrawCommand::Sprite {
                sheet_id: font_sheet_id,
                frame_index,
                dst_x,
                dst_y: start_y,
                width: glyph_w as u16,
                height: glyph_h as u16,
                flip_flags: 0,
                palette_bank,
                tint_rgba,
            },
        )?;
        emitted += 1;
    }
    Ok(emitted)
}

// ---------------------------------------------------------------------------
// MenuList (Deterministic Keyboard/D-Pad Navigation State Machine)
// ---------------------------------------------------------------------------

/// Visual style configuration for a [`MenuList`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MenuStyle {
    /// Row height in pixels (`>= 1`).
    pub row_height: u16,
    /// Optional menu panel background color (`0` = transparent/skip).
    pub bg_color_rgba: u32,
    /// Highlight bar fill color for the selected row.
    pub highlight_color_rgba: u32,
    /// Unselected label tint color.
    pub text_color_rgba: u32,
    /// Selected label tint color.
    pub selected_text_color_rgba: u32,
    /// Bitmap font sprite sheet ID.
    pub font_sheet_id: u16,
    /// Glyph width in pixels (`>= 1`).
    pub glyph_w: u8,
    /// Glyph height in pixels (`>= 1`).
    pub glyph_h: u8,
    /// Base glyph index for ASCII `0x20`.
    pub base_glyph_index: u16,
    /// Indexed palette bank selector.
    pub palette_bank: u8,
}

/// Deterministic keyboard/d-pad menu navigation state machine (`<= MAX_MENU_ITEMS = 64`).
///
/// Pre-allocates its `Vec<FixedText>` once in [`MenuList::new`]; `add_item`,
/// `move_up`, `move_down`, `activate`, and `emit` perform **0 B** heap allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuList {
    items: Vec<FixedText>,
    selected_index: usize,
    scroll_offset: usize,
    visible_rows: usize,
    wrap: bool,
    style: MenuStyle,
}

impl MenuList {
    /// Construct a new [`MenuList`] with pre-allocated capacity [`MAX_MENU_ITEMS`].
    pub fn new(visible_rows: usize, wrap: bool, style: MenuStyle) -> Result<Self, HudError> {
        if visible_rows == 0 || visible_rows > MAX_MENU_ITEMS {
            return Err(HudError::InvalidVisibleRows);
        }
        if style.glyph_w == 0 || style.glyph_h == 0 {
            return Err(HudError::InvalidGlyphDimensions);
        }
        Ok(Self {
            items: Vec::with_capacity(MAX_MENU_ITEMS),
            selected_index: 0,
            scroll_offset: 0,
            visible_rows,
            wrap,
            style,
        })
    }

    /// Add a menu item label, sanitizing non-printable ASCII bytes to `b'?'` (0 B alloc).
    pub fn add_item(&mut self, label: &[u8]) -> Result<usize, HudError> {
        validate_menu_item_count(self.items.len() + 1)?;
        let fixed = FixedText::from_bytes_sanitized(label)?;
        let idx = self.items.len();
        self.items.push(fixed);
        Ok(idx)
    }

    /// Add a menu item label, strictly rejecting non-printable / non-ASCII bytes (0 B alloc).
    pub fn add_item_strict(&mut self, label: &[u8]) -> Result<usize, HudError> {
        validate_menu_item_count(self.items.len() + 1)?;
        let fixed = FixedText::from_bytes_strict(label)?;
        let idx = self.items.len();
        self.items.push(fixed);
        Ok(idx)
    }

    /// Current number of menu items.
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Return `true` if the menu has zero items.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Currently selected item index (`0` when empty).
    #[inline]
    #[must_use]
    pub const fn selected_index(&self) -> usize {
        self.selected_index
    }

    /// Current first visible row index.
    #[inline]
    #[must_use]
    pub const fn scroll_offset(&self) -> usize {
        self.scroll_offset
    }

    /// Configured number of visible rows.
    #[inline]
    #[must_use]
    pub const fn visible_rows(&self) -> usize {
        self.visible_rows
    }

    /// Retrieve an item's [`FixedText`] by index.
    #[inline]
    #[must_use]
    pub fn item(&self, index: usize) -> Option<&FixedText> {
        self.items.get(index)
    }

    /// Move selection up by one row (0 B alloc).
    ///
    /// Wraps to the last item if `wrap == true`, otherwise clamps at `0`.
    pub fn move_up(&mut self) {
        if self.items.is_empty() {
            return;
        }
        if self.selected_index == 0 {
            if self.wrap {
                self.selected_index = self.items.len() - 1;
            }
        } else {
            self.selected_index -= 1;
        }
        self.sync_scroll();
    }

    /// Move selection down by one row (0 B alloc).
    ///
    /// Wraps to `0` if `wrap == true`, otherwise clamps at `len - 1`.
    pub fn move_down(&mut self) {
        if self.items.is_empty() {
            return;
        }
        if self.selected_index + 1 >= self.items.len() {
            if self.wrap {
                self.selected_index = 0;
            }
        } else {
            self.selected_index += 1;
        }
        self.sync_scroll();
    }

    /// Return the currently selected item index if the menu is non-empty (0 B alloc).
    #[inline]
    #[must_use]
    pub fn activate(&self) -> Option<usize> {
        if self.items.is_empty() {
            None
        } else {
            Some(self.selected_index)
        }
    }

    fn sync_scroll(&mut self) {
        if self.selected_index < self.scroll_offset {
            self.scroll_offset = self.selected_index;
        } else if self.selected_index >= self.scroll_offset + self.visible_rows {
            self.scroll_offset = self.selected_index + 1 - self.visible_rows;
        }
    }

    /// Emit visible menu rows, highlight bar, and item labels into `list` (0 B alloc).
    pub fn emit(
        &self,
        layout: LayoutBox,
        viewport_w: u16,
        viewport_h: u16,
        list: &mut RenderList,
    ) -> Result<usize, HudError> {
        let outer = layout.resolve_rect(viewport_w, viewport_h)?;
        if outer.is_empty() {
            return Ok(0);
        }
        let mut emitted = 0usize;
        if self.style.bg_color_rgba != 0 {
            list.fill_rect(layout.layer, 0, outer, self.style.bg_color_rgba)?;
            emitted += 1;
        }
        if self.items.is_empty() {
            return Ok(emitted);
        }

        let inner = layout.inner_rect(outer)?;
        let row_h = self.style.row_height as i32;
        let end = (self.scroll_offset + self.visible_rows).min(self.items.len());
        for (row_idx, item) in self.items[self.scroll_offset..end].iter().enumerate() {
            let item_idx = self.scroll_offset + row_idx;
            let row_dy = (row_idx as i32)
                .checked_mul(row_h)
                .ok_or(HudError::ArithmeticOverflow)?;
            let row_y = inner
                .y
                .checked_add(row_dy)
                .ok_or(HudError::ArithmeticOverflow)?;

            let is_selected = item_idx == self.selected_index;
            if is_selected && inner.width > 0 && self.style.row_height > 0 {
                let bar = IntRect::new(inner.x, row_y, inner.width, self.style.row_height);
                if bar.checked_right().is_err() || bar.checked_bottom().is_err() {
                    return Err(HudError::ArithmeticOverflow);
                }
                list.fill_rect(layout.layer, 1, bar, self.style.highlight_color_rgba)?;
                emitted += 1;
            }

            let tint = if is_selected {
                self.style.selected_text_color_rgba
            } else {
                self.style.text_color_rgba
            };
            emitted += emit_ascii_glyphs(
                item.as_bytes(),
                inner.x,
                row_y,
                layout.layer,
                2,
                self.style.font_sheet_id,
                self.style.glyph_w,
                self.style.glyph_h,
                self.style.base_glyph_index,
                self.style.palette_bank,
                tint,
                list,
            )?;
        }

        Ok(emitted)
    }

    fn hash_into(&self, hasher: &mut Sha256Hasher) {
        hasher.update(&(self.items.len() as u32).to_le_bytes());
        hasher.update(&(self.selected_index as u32).to_le_bytes());
        hasher.update(&(self.scroll_offset as u32).to_le_bytes());
        hasher.update(&(self.visible_rows as u32).to_le_bytes());
        hasher.update(&[u8::from(self.wrap)]);
        hasher.update(&self.style.row_height.to_le_bytes());
        hasher.update(&self.style.bg_color_rgba.to_le_bytes());
        hasher.update(&self.style.highlight_color_rgba.to_le_bytes());
        hasher.update(&self.style.text_color_rgba.to_le_bytes());
        hasher.update(&self.style.selected_text_color_rgba.to_le_bytes());
        hasher.update(&self.style.font_sheet_id.to_le_bytes());
        hasher.update(&[self.style.glyph_w, self.style.glyph_h]);
        hasher.update(&self.style.base_glyph_index.to_le_bytes());
        hasher.update(&[self.style.palette_bank]);
        for item in &self.items {
            item.hash_into(hasher);
        }
    }
}

// ---------------------------------------------------------------------------
// HudWidget & HudLayout
// ---------------------------------------------------------------------------

/// Tagged union of deterministic 2D HUD widget primitives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HudWidget {
    /// Background/border/clip panel.
    Panel(LayoutBox, Panel),
    /// Progress/status meter bar.
    MeterBar(LayoutBox, MeterBar),
    /// Fixed-width monospace ASCII bitmap text.
    BitmapText(LayoutBox, BitmapText),
    /// Interactive keyboard/d-pad menu list.
    MenuList(LayoutBox, MenuList),
}

impl HudWidget {
    fn emit(
        &self,
        viewport_w: u16,
        viewport_h: u16,
        list: &mut RenderList,
    ) -> Result<usize, HudError> {
        match self {
            Self::Panel(layout, panel) => panel.emit(*layout, viewport_w, viewport_h, list),
            Self::MeterBar(layout, meter) => meter.emit(*layout, viewport_w, viewport_h, list),
            Self::BitmapText(layout, text) => text.emit(*layout, viewport_w, viewport_h, list),
            Self::MenuList(layout, menu) => menu.emit(*layout, viewport_w, viewport_h, list),
        }
    }

    fn hash_into(&self, hasher: &mut Sha256Hasher) {
        match self {
            Self::Panel(layout, panel) => {
                hasher.update(&[0]);
                layout.hash_into(hasher);
                panel.hash_into(hasher);
            }
            Self::MeterBar(layout, meter) => {
                hasher.update(&[1]);
                layout.hash_into(hasher);
                meter.hash_into(hasher);
            }
            Self::BitmapText(layout, text) => {
                hasher.update(&[2]);
                layout.hash_into(hasher);
                text.hash_into(hasher);
            }
            Self::MenuList(layout, menu) => {
                hasher.update(&[3]);
                layout.hash_into(hasher);
                menu.hash_into(hasher);
            }
        }
    }
}

/// Bounded, pure-integer 2D HUD layout container.
///
/// Pre-allocates its widget array once in [`HudLayout::new`]. Calling
/// [`HudLayout::emit_to_render_list`], [`HudLayout::layout_digest`], or
/// [`HudLayout::clear`] performs **0 B** heap allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HudLayout {
    viewport_w: u16,
    viewport_h: u16,
    max_widgets: usize,
    widgets: Vec<HudWidget>,
}

impl HudLayout {
    /// Construct a new [`HudLayout`] with bounded viewport and widget capacity.
    pub fn new(viewport_w: u16, viewport_h: u16, max_widgets: usize) -> Result<Self, HudError> {
        validate_viewport_dim(viewport_w)?;
        validate_viewport_dim(viewport_h)?;
        validate_widget_count(max_widgets)?;
        Ok(Self {
            viewport_w,
            viewport_h,
            max_widgets,
            widgets: Vec::with_capacity(max_widgets),
        })
    }

    /// Current viewport dimensions `(viewport_w, viewport_h)`.
    #[inline]
    #[must_use]
    pub const fn viewport(&self) -> (u16, u16) {
        (self.viewport_w, self.viewport_h)
    }

    /// Configured maximum widget capacity.
    #[inline]
    #[must_use]
    pub const fn max_widgets(&self) -> usize {
        self.max_widgets
    }

    /// Number of widgets currently registered in this layout.
    #[inline]
    #[must_use]
    pub fn len(&self) -> usize {
        self.widgets.len()
    }

    /// Return `true` if no widgets are currently registered.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.widgets.is_empty()
    }

    /// Update the viewport dimensions atomically after validating `1..=MAX_VIEWPORT_DIM`.
    pub fn set_viewport(&mut self, viewport_w: u16, viewport_h: u16) -> Result<(), HudError> {
        validate_viewport_dim(viewport_w)?;
        validate_viewport_dim(viewport_h)?;
        self.viewport_w = viewport_w;
        self.viewport_h = viewport_h;
        Ok(())
    }

    /// Append a [`HudWidget`] without reallocating (0 B alloc within `max_widgets`).
    pub fn push_widget(&mut self, widget: HudWidget) -> Result<usize, HudError> {
        if self.widgets.len() >= self.max_widgets {
            return Err(HudError::TooManyWidgets);
        }
        let idx = self.widgets.len();
        self.widgets.push(widget);
        Ok(idx)
    }

    /// Mutable access to a registered widget by index (e.g. to drive [`MenuList`] input).
    #[inline]
    #[must_use]
    pub fn widget_mut(&mut self, index: usize) -> Option<&mut HudWidget> {
        self.widgets.get_mut(index)
    }

    /// Clear all registered widgets while retaining backing capacity (0 B alloc).
    #[inline]
    pub fn clear(&mut self) {
        self.widgets.clear();
    }

    /// Emit all registered widgets into `list` with **0 B** heap allocation.
    ///
    /// Returns the total number of [`DrawCommand`]s submitted to `list`.
    pub fn emit_to_render_list(&self, list: &mut RenderList) -> Result<usize, HudError> {
        let mut total = 0usize;
        for widget in &self.widgets {
            total += widget.emit(self.viewport_w, self.viewport_h, list)?;
        }
        Ok(total)
    }

    /// Compute a bit-exact `SHA-256` digest of the layout viewport and widget state (0 B alloc).
    #[must_use]
    pub fn layout_digest(&self) -> [u8; 32] {
        let mut hasher = Sha256Hasher::new();
        hasher.update(LAYOUT_DIGEST_DOMAIN);
        hasher.update(&self.viewport_w.to_le_bytes());
        hasher.update(&self.viewport_h.to_le_bytes());
        hasher.update(&(self.widgets.len() as u32).to_le_bytes());
        for widget in &self.widgets {
            widget.hash_into(&mut hasher);
        }
        hasher.digest()
    }
}
