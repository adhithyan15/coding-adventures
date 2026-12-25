# FNT06 — Bitmap font and its text bindings

Parent: [PRN00](PRN00-composable-print-stack.md). Builds on TXT00.
(FNT01 and FNT04 are reserved by FNT00 for the shaper and line layout.)

## Part A — `bitmap-font`

### Purpose

A fixed-cell 1-bit font format with one built-in ASCII font, usable with no OS
and no outline rasterizer. `no_std + alloc`, `#![forbid(unsafe_code)]`.
No dependencies. Capabilities: none.

### Binary format `BFN1`

```text
offset size
0      4   magic "BFN1"
4      1   cell_width   1..=32
5      1   cell_height  1..=64
6      1   ascent       1..=cell_height   (rows above the baseline)
7      1   reserved, 0
8      2   glyph_count, little endian, 1..=4096
10     1   name_len 1..=32
11     n   name: [a-z0-9-]
..         codepoints: glyph_count x u32 LE, strictly ascending; entry 0 is 0 = .notdef
..         rows: glyph_count x cell_height x ceil(cell_width/8), MSB = left, padding 0
```
No trailing bytes.

### API

```rust
pub struct BitmapFont<'a> { /* validated view over the bytes */ }
impl<'a> BitmapFont<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, FontError>;
    pub fn name(&self) -> &str;
    pub fn cell_width(&self) -> u8;  pub fn cell_height(&self) -> u8;
    pub fn ascent(&self) -> u8;      pub fn glyph_count(&self) -> u16;
    pub fn glyph_id(&self, c: char) -> u32;                // 0 when missing
    pub fn pixel(&self, glyph: u32, x: u8, y: u8) -> bool; // unknown glyph -> .notdef; outside cell -> false
    /// Row `y` of a glyph as ceil(cell_width / 8) bytes, MSB = left, padding 0.
    /// Unknown glyph -> .notdef; `y` outside the cell -> None. Borrows the font
    /// bytes: no copy and no allocation.
    pub fn glyph_row(&self, glyph: u32, y: u8) -> Option<&'a [u8]>;
}
pub fn builtin() -> BitmapFont<'static>;                   // "mono-8x16"

pub trait FontSet { fn font(&self, name: &str) -> Option<&BitmapFont<'_>>; }

pub const MAX_SCALE: u8 = 32;
pub struct FontRef<'s> { pub name: &'s str, pub scale: u8 }
pub fn parse_font_ref(s: &str) -> Result<FontRef<'_>, FontRefError>;   // "bitmap-font:<name>@<scale>"
pub fn format_font_ref(name: &str, scale: u8) -> String;

pub enum FontError { Truncated, BadMagic, BadCell, BadCount, BadName,
    UnsortedCodepoints, MissingNotdef, PaddingBitsSet, TrailingBytes }
pub enum FontRefError { WrongScheme, BadName, BadScale }
```

`scale` is a decimal 1..=32 with no sign, spaces or leading zero.

### Row at a time

`glyph_row` lets a small target print without a page buffer: for each output row,
a caller copies the matching row of each glyph on that line into one `Mono1` row
(PRN01), repeating bits and rows for the scale, and hands it to a `RowSource`.
On the built-in font this touches one byte per glyph per row, and the only memory
is that one output row (90 bytes for a 720-dot head). Fonts stay in flash,
because the font is a borrowed view.

The same font prints the human-readable line under barcodes (PRN13).

### Built-in font `mono-8x16`

8x16 cell, ascent 13. `.notdef` (a hollow box) plus the 95 printable ASCII
characters U+0020..=U+007E. Glyphs are drawn by hand for this repository, in
source as one byte per row with the picture in a comment; they are not copied or
traced from any existing font. Licensed with the repository (the README says
so). A test checks that every non-space glyph is non-empty and that all
printable glyphs are pairwise different.

### Properties, fuzz, hostile, proofs

| ID | Property | Mutant |
|---|---|---|
| BF-P1 | parse(serialize(font)) reproduces every pixel (the test has its own serializer) | wrong row stride for widths > 8 |
| BF-P2 | `glyph_id` equals a linear search | binary search off by one |
| BF-P3 | `parse` never succeeds on a truncated prefix of a valid font | missing length check |
| BF-P4 | `parse_font_ref(format_font_ref(n, s)) == (n, s)` | accepts scale 0 |
| BF-P5 | bit `x` of `glyph_row(g, y)` equals `pixel(g, x, y)` for every glyph and cell position, and rows outside the cell are `None` | row offset ignores the glyph's row stride |

- Fuzz: `parse` on arbitrary and mutated fonts, then every accessor;
  `parse_font_ref` on arbitrary strings.
- Hostile: count 0 and 65535, cell 0 and 255, huge claimed size, tiny input,
  `glyph_row` with `u32::MAX` glyph and `y` of 255.
- Proof candidates: row byte/bit index from `x`; total size in `u64`.
  Fallback: exhaustive over widths 1..=32.
- Coverage 95%.

## Part B — `text-bitmap-font`

### Purpose

The TXT00 trio over `bitmap-font`, left to right only. Outline fonts slot in
behind the **same trio** later: `font-parser` (FNT00, metrics) and
`glyph-parser` (FNT02, outlines) exist, and a rasteriser (FNT03, a specification
with no crate yet) turns outlines into coverage. Layout, measurement and the
planner do not change when that arrives; the renderer gains a second
`font_ref` scheme beside `bitmap-font:`, and its grey coverage is halftoned
(IMG10) or thresholded for one-bit devices. `std`,
`#![forbid(unsafe_code)]`. Dependencies: `text-interfaces`, `bitmap-font`.
Capabilities: none.

### API

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BitmapFontHandle(usize);
pub struct BitmapFontResolver<'f> { /* &'f [BitmapFont<'f>] */ }
pub struct BitmapMetrics<'f>      { /* same slice */ }
pub struct BitmapShaper<'f>       { /* same slice */ }
impl<'f> BitmapFontResolver<'f> { pub fn new(fonts: &'f [BitmapFont<'f>]) -> Self; } // same for the others
impl FontSet for BitmapFontResolver<'_> { .. }
pub fn missing_codepoints(font: &BitmapFont<'_>, text: &str) -> Vec<char>;
```

implementing the existing traits `FontResolver`, `FontMetrics`, `TextShaper`:

```rust
fn resolve(&self, &FontQuery) -> Result<Self::Handle, FontResolutionError>;
fn units_per_em / ascent / descent / line_gap / x_height / cap_height / family_name
fn shape(&self, text: &str, font: &Self::Handle, size: f32, options: &ShapeOptions)
    -> Result<ShapedText, ShapingError>;
fn font_ref(&self, font: &Self::Handle) -> String;
```

### Behaviour

| Item | Rule |
|---|---|
| resolve | first family name equal to a font name; empty list `EmptyQuery`; weight outside 1..=1000 `InvalidWeight`; otherwise `NoFamilyFound`. Weight, style and stretch do not change the face. No alias for other family names |
| metrics | `units_per_em` = cell height, `ascent`, `descent` = height - ascent, `line_gap` = 0 |
| scale | `floor(size / cell_height + 0.001)`, at least 1; non-finite or `size <= 0` or scale > 32 gives `ShapingFailed` |
| glyphs | one per `char`; `cluster` = UTF-8 byte offset; `x_advance` = cell_width x scale; offsets 0; missing characters (including controls) use glyph 0 |
| direction | only `Ltr`, else `UnsupportedDirection` |
| script | `None`, `"Latn"` or `"Zyyy"`, else `UnsupportedScript` |
| empty text | `ShapedText::empty()` |
| text limit | more than 65,536 bytes gives `ShapingFailed` |
| `font_ref(handle)` | `bitmap-font:<name>@1` (it has no size); shaped runs carry the real scale |

Layout is exact when the size in device pixels is a multiple of the cell height;
other sizes round the scale down (below one cell, scale 1).

### Properties, tests

| ID | Property | Mutant |
|---|---|---|
| TB-P1 | total advance = chars x width x scale | counts bytes instead of chars |
| TB-P2 | every cluster is a char boundary, strictly increasing | char index instead of byte offset |
| TB-P3 | `parse_font_ref(run.font_ref)` gives the face and the scale used for advances | ref always `@1` |
| TB-P4 | any `(text, size)` returns, never panics | unchecked float-to-int |

- Fuzz: arbitrary text, sizes from raw bits, arbitrary queries.
- Hostile: NaN/inf/0/negative/1e30 sizes, unknown family, RTL, huge text.
- Proofs: none beyond Part A (float input: `not-yet-provable`). Coverage 95%.
