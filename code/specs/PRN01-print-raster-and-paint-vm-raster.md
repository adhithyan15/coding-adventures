# PRN01 — print-raster and paint-vm-raster

Parent: [PRN00](PRN00-composable-print-stack.md). Builds on P2D00, FNT06.
Default budgets, the verification bar and the property API are in PRN00.

## Part A — `print-raster`

### Purpose and layer

The one pixel type between content and printer languages, in two forms: a whole
page in memory (`Raster`) and a page delivered one row at a time (`RowSource`).
It knows pixels and resolution, nothing about text, media or devices. Layer L5.

`no_std + alloc`, `#![forbid(unsafe_code)]`. No dependencies, except
`fault-plan` under the `testing` feature. Capabilities:
none. Status: **build**, milestone 1 (`Mono1`). `Gray8` and `Rgb8` operations are
built with image input, after the barcode and reliability work. `Cmyk8` and
`Planes1` are **specified**. A layout that is not yet built returns
`UnsupportedLayout`.

### Layouts

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelLayout {
    Mono1,                  // 1 bit per pixel, 1 = mark
    Gray8,                  // 0 = black, 255 = white
    Rgb8,                   // r, g, b; 0,0,0 = black
    Cmyk8,                  // c, m, y, k; 0 = no ink (opposite polarity to Gray8)
    Planes1 { count: u8 },  // 1..=8 one-bit planes per row, e.g. black + red
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolution { pub x_dpi: u16, pub y_dpi: u16 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RasterSpec { pub width: u32, pub height: u32, pub layout: PixelLayout, pub resolution: Resolution }
impl RasterSpec { pub fn row_bytes(&self) -> Result<usize, RasterError>; }
```

| Layout | Bytes in one row | Within a row |
|---|---|---|
| `Mono1` | `ceil(width / 8)` | bit 7 is the leftmost pixel; padding bits after `width - 1` are 0 |
| `Gray8` | `width` | one byte per pixel |
| `Rgb8` | `3 * width` | interleaved |
| `Cmyk8` | `4 * width` | interleaved |
| `Planes1 {count}` | `count * ceil(width / 8)` | plane 0's row, then plane 1's row; each as `Mono1` |

Rows run top to bottom. Planes are stored per row, not per page, so a two-colour
head can be fed while streaming.

### API

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RasterLimits { pub max_width: u32, pub max_height: u32, pub max_bytes: usize }
impl RasterLimits { pub const DEFAULT: Self; }          // 16_384, 32_768, 8 MiB

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pixel { Mono(bool), Gray(u8), Rgb([u8; 3]), Cmyk([u8; 4]), Planes(u8 /* bit n = plane n */) }
pub enum BlitOp { Replace, Mark }   // Mark adds ink: OR for bit layouts, min for Gray8/Rgb8, max for Cmyk8

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raster { /* spec, stride, data: all private */ }

impl Raster {
    pub fn new(spec: RasterSpec, limits: RasterLimits) -> Result<Self, RasterError>;   // white / no ink
    pub fn from_rows(spec: RasterSpec, data: Vec<u8>, limits: RasterLimits) -> Result<Self, RasterError>;
    pub fn spec(&self) -> RasterSpec;
    pub fn as_bytes(&self) -> &[u8];
    pub fn row(&self, y: u32) -> Option<&[u8]>;
    pub fn get(&self, x: u32, y: u32) -> Option<Pixel>;
    pub fn set(&mut self, x: i64, y: i64, p: Pixel) -> Result<(), RasterError>;              // clips
    pub fn fill_rect(&mut self, x: i64, y: i64, w: u64, h: u64, p: Pixel) -> Result<(), RasterError>;
    pub fn blit(&mut self, src: &Raster, x: i64, y: i64, op: BlitOp) -> Result<(), RasterError>;
    pub fn rows(&self) -> RasterRows<'_>;                                                    // RowSource
}

pub trait RowSource {
    fn spec(&self) -> RasterSpec;
    /// Writes the next row into `out`, which must be exactly `spec().row_bytes()` long.
    /// Ok(true) exactly `height` times, then Ok(false) for ever.
    fn next_row(&mut self, out: &mut [u8]) -> Result<bool, RasterError>;
}
pub fn collect(source: &mut dyn RowSource, limits: RasterLimits) -> Result<Raster, RasterError>;

/// The bits `start..end` of a byte, counted from the most significant.
pub const fn span_mask(start: u8, end: u8) -> u8;

pub enum RasterError {
    ZeroResolution,
    BadPlaneCount,
    TooWide { width: u32, max: u32 },
    TooTall { height: u32, max: u32 },
    TooLarge { bytes: u64, max: usize },
    DataLength { expected: u64, actual: usize },
    PaddingBitsSet,
    RowBuffer { expected: usize, actual: usize },
    WrongLayout { expected: PixelLayout, actual: PixelLayout },
    UnsupportedLayout(PixelLayout),
    EndedEarly { rows: u32 },
    TooManyRows { rows: u32 },  // a row past the declared height
    Producer(&'static str),     // a RowSource failed to make a row
    AllocationFailed,
}
```

- Zero width or height is a valid empty raster.
- Sizes are computed in `u64` and checked before allocating; allocation uses
  `try_reserve_exact`.
- `set`, `fill_rect` and `blit` require the pixel or source layout to match.
- Clipping arithmetic saturates; `x = i64::MIN` and `w = u64::MAX` are legal.
  Loop counts depend on the clipped area, never on the requested area. A clip
  of no width loops over no rows, even on a 0-wide page that is billions of rows
  tall.
- A `RowSource` is **single pass**. A consumer that needs a page twice (copies)
  asks whoever made it for a new source.
- A consumer treats `Ok(false)` before `height` rows as `EndedEarly`, never as a
  short page.
- `collect` makes exactly one more call after `height` rows, into a scratch row:
  `Ok(true)` is `TooManyRows { rows: height }` (never a silently cut page), and an
  error is returned as it is. A scratch row longer than `max_bytes` (possible
  only when `height == 0`) is `TooLarge` before anything is allocated.
- For a row of 0 bytes (`width == 0`) `collect` returns the empty page without
  calling the source at all, so nothing about that source's rows is checked.
- Rows carry bytes, not a width. When the claimed and real widths take the same
  number of bytes, `collect` detects a source wider than it claims only if a dot
  is marked past the claimed width (`PaddingBitsSet`). A source narrower than it
  claims is **not detected**.
- Streaming is bounded by `width` and `height`, not by `max_bytes`: only one row
  is held.

A 720-dot `Mono1` row is 90 bytes, so font, row, dialect and link can run one row
at a time on a board with 2 KB of memory.

### Conversions (`print_raster::convert`)

`pixel-container` stays at the image-decoding edge. Conversions take plain
slices, so this crate does not depend on it:

```rust
pub fn luma(r: u8, g: u8, b: u8, a: u8) -> u8;
pub fn from_rgba8(width: u32, height: u32, rgba: &[u8], target: PixelLayout,
                  res: Resolution, limits: RasterLimits) -> Result<Raster, RasterError>;
pub struct LumaRows<S: RowSource>;       // Rgb8 -> Gray8, streaming
pub struct ScaleRows<S: RowSource>;      // Gray8 / Rgb8, Nearest or Box, streaming
pub enum Rotation { None, Cw90, Half, Cw270 }
pub fn rotate(src: &Raster, by: Rotation, limits: RasterLimits) -> Result<Raster, RasterError>;
pub struct SplitRedRows<S: RowSource>;   // Rgb8 -> Planes1 { count: 2 }, black then red
```

- `luma`: composite over white, `c' = (c*a + 255*(255-a)) / 255`, then
  `(299 r' + 587 g' + 114 b') / 1000`.
- `from_rgba8` checks `rgba.len() == width * height * 4` in `u64` before reading.
  To `Mono1` it marks pixels with `luma < 128`; tone-preserving output goes
  through `halftone` (IMG10) instead. It never splits planes.
- There is **no scaling of `Mono1`**: resampling one-bit art damages barcodes.
- Box scaling averages the source pixels covering a destination pixel with
  integer arithmetic, rounding to nearest; it uses a row accumulator, not the
  whole source.
- Rotation (quarter turns only, exact) needs the whole raster. A streaming
  pipeline that must rotate collects first and is bounded by `max_bytes`.
- Red split: a pixel is red when, after compositing, `r >= 128`, `g < 128` and
  `b < 128`; else black when `luma < 128`. No pixel marks both planes.

### Properties (E3)

| ID | Property | Mutant it must kill |
|---|---|---|
| RA-P1 | `get` after `set` returns the value; all other pixels unchanged (each built layout) | LSB-first packing |
| RA-P2 | `Mono1` padding bits stay 0 after any operation sequence | `fill_rect` that writes whole end bytes |
| RA-P3 | `fill_rect` equals the per-pixel reference loop | off-by-one right edge |
| RA-P4 | `blit` equals the reference loop for any signed offset and both ops | wrong sign on negative source offset |
| RA-P5 | `collect(r.rows()) == r` | last row dropped |
| RA-P6 | every constructor either errors or has `len == row_bytes * height` | unchecked `u32` multiply |
| RA-P7 | four `Cw90` rotations are the identity; `Cw90` then `Cw270` too | width and height not swapped |
| RA-P8 | box scaling keeps a uniform image uniform and equals the reference for any sizes | truncating instead of rounding |
| RA-P9 | `LumaRows` and `ScaleRows` output equals the whole-image reference | accumulator not reset between rows |

RA-P8 and RA-P9 arrive with image input.

### Fuzz (E4), hostile cases, proofs

- `fuzz_from_rows` (header and bytes); `fuzz_ops` (byte-decoded operation list
  against a per-pixel model); `fuzz_convert` (spec and RGBA bytes). Default
  budgets.
- Hostile: `u32::MAX` dimensions, zero resolution, plane count 0 and 255, short
  and long data, set padding, wrong row buffer length, a source that ends early,
  errors, or never ends, scale factors to and from width 1.
- **Fake:** `ScriptedRows`, behind the `testing` feature: yields given rows and
  injects, from a `FaultPlan` (DIO00), a `Producer` error at row n, an early end,
  or a wrong `spec()`.
- SAT/Warrant candidates: `pack8([bool; 8]) -> u8`, `unpack8`,
  `span_mask(start: u8, end: u8) -> u8` (end exclusive, 0..=8),
  `luma(r, g, b, a) -> u8`. Fallback: exhaustive tests over all bytes and all
  widths 0..=64, labelled `not-yet-provable` if both routes refuse.
- Coverage target: 95% line and branch.

### Built so far (2026-12-25)

The first build has `Mono1` `Raster`, `RowSource`, `collect` and `ScriptedRows`
(effects: producer failure, early end, dirty padding bits; a lying spec is made
by construction). `print_raster::convert` (conversions and rotation) and RA-P7
to RA-P9 are **not built**, and so neither are `fuzz_convert` or the `pack8`,
`unpack8` and `luma` proof candidates. `paint-vm-raster` is not built; it is needed before
a label can carry text.

## Part B — `paint-vm-raster`

### Purpose and layer

Renders a `PaintScene` (P2D00) to a raster, one device pixel per scene unit,
whole or in horizontal bands. Layer L5. `std`, `#![forbid(unsafe_code)]`.
Dependencies: `paint-instructions`, `paint-vm-runtime`, `pixel-container`,
`print-raster`, `bitmap-font`. Capabilities: none. Status: **build**, `Mono1` for
milestone 1; `Gray8` and images later.

### Required change to `paint-vm-runtime`

`PaintBackendFamily` is a closed enum (`Direct2D, Gdi, Metal, Cairo, Skia,
Vulkan, OpenGl, Wgpu, OpenCl, Mesa, CoreGraphics, Ascii`). Add `Raster`.
Re-check for exhaustive `match`es before merging. The existing trait is:

```rust
pub trait PaintRenderer {
    fn descriptor(&self) -> PaintBackendDescriptor;
    fn render(&self, scene: &PaintScene) -> Result<PixelContainer, PaintRenderError>;
}
```

### API

```rust
pub const BACKEND_ID: &str = "paint-vm-raster";

pub struct RasterRenderOptions {
    pub layout: PixelLayout,     // Mono1 or Gray8
    pub resolution: Resolution,  // a label on the output; scene units are already device pixels
    pub threshold: u8,           // Mono1 only, default 128
    pub limits: RasterLimits,
    pub max_instructions: usize, // default 100_000, counted over the whole tree
    pub max_depth: u32,          // default 64
    pub max_glyphs: usize,       // default 100_000
}

pub struct RasterRenderer<'f> { /* fonts: &'f dyn FontSet, options */ }
pub struct RenderReport { pub notdef_glyphs: u32 }

impl<'f> RasterRenderer<'f> {
    pub fn new(fonts: &'f dyn FontSet, options: RasterRenderOptions) -> Self;
    /// Validates the whole scene and flattens it to a display list. Draws nothing.
    pub fn prepare<'r>(&'r self, scene: &'r PaintScene) -> Result<Prepared<'r>, RasterRenderError>;
    pub fn render_raster(&self, scene: &PaintScene) -> Result<(Raster, RenderReport), RasterRenderError>;
}
impl<'r> Prepared<'r> {
    pub fn spec(&self) -> RasterSpec;
    pub fn report(&self) -> RenderReport;
    pub fn bands(&self, band_rows: u16) -> Result<BandRows<'_>, RasterRenderError>;  // impl RowSource
}
impl PaintRenderer for RasterRenderer<'_> { /* render_raster, then expand to RGBA8 */ }

pub enum RasterRenderError {
    NonFinite { field: &'static str },
    Negative { field: &'static str },
    OutOfRange { field: &'static str },     // |value| > 1e9
    BadColor,
    Unsupported { kind: &'static str },
    UnsupportedLayout,
    BadFontRef,
    UnknownFont,
    BadImage,
    ZeroBandRows,
    TooManyInstructions,
    TooDeep,
    TooManyGlyphs,
    Raster(RasterError),
}
```

`render` maps any error to
`PaintRenderError::RenderFailed { backend: BACKEND_ID, message }`; the message
names the variant and static field only, never scene data.

**Errors come before rows.** Every check happens in `prepare`, so a `BandRows`
made from a `Prepared` cannot fail because of the scene. An error after the first
job byte would leave the job in doubt. A band holds `band_rows` rows; its memory
is `row_bytes * band_rows`, and drawing a band visits only the operations that
intersect it.

### Supported instructions

| Instruction | Support |
|---|---|
| scene background | fills the page |
| `Rect` | fill; stroke with `stroke_width` drawn inside the edges; `corner_radius` `None` or 0; dashes unsupported |
| `Line` | horizontal or vertical after rounding; butt cap only; dashes unsupported |
| `Group` | `transform` `None` or `[1,0,0,1,tx,ty]`; `opacity` `None` or 1.0 |
| `Clip` | rectangle; `path` must be `None`; clips nest by intersection |
| `GlyphRun` | `font_ref` in the `bitmap-font:` scheme (FNT06) |
| `Image` | **specified, built with image input**: `ImageSrc::Pixels` on a `Gray8` target, nearest scaling, composited over the page. `ImageSrc::Uri` is always unsupported (it would be I/O). On a `Mono1` target an image is unsupported, so the planner must render `Gray8` and halftone |
| `Text`, `Ellipse`, `Path`, `Layer`, `Gradient` | `Unsupported { kind }` |

Nothing is skipped silently: the first unsupported item fails the render. The
repository has no pure-Rust path filler (P2D08 is a specification only); rects,
lines, bitmap glyphs and images cover labels and receipts.

### Geometry and colour

- Validate every number used: finite, sizes non-negative, magnitude <= 1e9.
- Page size: `round(scene.width)` by `round(scene.height)`; `f64::round`.
- A rectangle covers columns `round(x) .. round(x + width)` and rows
  `round(y) .. round(y + height)`.
- A horizontal line covers `max(1, round(w))` rows starting at `round(y - w/2)`.
- A glyph cell has its left edge at `round(g.x)` and its top at
  `round(g.y) - ascent * scale`; set bits are drawn in the run colour, clear bits
  are transparent. Rows are read one at a time (`BitmapFont::glyph_row`, FNT06).
  `font_size` is ignored (scale comes from `font_ref`). A glyph id outside the
  font draws `.notdef` and is counted.
- Accepted colours: `#rgb`, `#rrggbb`, `rgb(r, g, b)`, `rgba(r, g, b, a)` with
  `a` in 0..=1 (the forms `layout-to-paint` emits), `transparent`. Anything else
  is `BadColor`. `fill: None` means no fill. Alpha 0 draws nothing.
- `Mono1`: mark when `luma(colour) < threshold`. `Gray8`: the colour's luma,
  alpha composited over the existing value.
- Tree walking uses an explicit stack.

### Barcode rectangles are exact

Barcodes (PRN13) reach the renderer as rectangles with **integer** coordinates.
For such a rectangle the renderer marks exactly the pixels
`[x, x + width) x [y, y + height)`: no anti-aliasing, no half-pixel offset, no
growth to cover a fraction, no dependence on neighbouring rectangles or on the
band boundary. Adjacent rectangles leave no seam and no overlap error. Integer
translation by a `Group` preserves this.

### Capability descriptor

`family: Raster`, `acceleration: Software`, `tier: Tier1Smoke`, all platforms
true; `rect`, `glyph_run`, `clip`, `group`, `offscreen_pixels` = `Supported`;
`line`, `group_transform`, `image` (once built) = `Degraded`; everything else
`Unsupported`.

### Properties, fuzz, tests

| ID | Property | Mutant |
|---|---|---|
| VR-P1 | filled rects equal a pixel reference model | right edge computed from `round(width)` |
| VR-P2 | nothing is drawn outside the active clip | clip replaced instead of intersected |
| VR-P3 | translating a group by integers shifts the output | translation not applied to glyphs |
| VR-P4 | rendering is deterministic | depends on hash-map order |
| VR-P5 | a scene with an unsupported node anywhere makes `prepare` return `Err` | skips unsupported children |
| VR-P6 | bands of any height concatenate to exactly `render_raster`'s output | glyph crossing a band edge clipped to the first band |
| VR-P7 | for integer rects (bar patterns of widths 1..=12, abutting and separated), every output row equals the pattern bit for bit | right edge inclusive |

- Fuzz: byte-decoded scene trees (all variants, including NaN and infinities);
  default budgets.
- Hostile: every numeric field as NaN, +-inf, negative, 1e300; depth 65; 100,001
  instructions; unknown font; `scene.width = 1e9`; image whose public fields
  disagree with its data length; `band_rows = 0`.
- Fake: none of its own; fonts are injected through `FontSet`, and tests pass a
  `FontSet` that lacks a font.
- Proof candidates: colour parser nibble conversion, rectangle intersection on
  fixed-width integers. Float code: `not-yet-provable`.
- Coverage target: 95% line and branch.

## Divergences from earlier drafts and the v2 memo

| Before | Now | Why |
|---|---|---|
| crate `mono-bitmap`, type `MonoBitmap` | `print-raster`, `Raster` with `Mono1` | grey and colour printers |
| `from_pixels(&PixelContainer)` | `from_rgba8` on a slice | no dependency, so `pixel-container` need not become `no_std` |
| `paint-vm-mono`, family `Mono` | `paint-vm-raster`, family `Raster` | it also renders `Gray8` |
| render whole page only | `prepare` plus bands | small targets; all errors before the first row |
| `Image` unsupported | specified for `Gray8` | image content inside scenes |
| one `dpi` | `x_dpi` and `y_dpi` | many heads are not square |
| `Gray8` in milestone 1 | `Mono1` only in milestone 1 | barcodes and text need one bit; images come later |
