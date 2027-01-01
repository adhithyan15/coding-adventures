# PRN06 — print-media

Parent: [PRN00](PRN00-composable-print-stack.md). Default budgets, the
verification bar and the property API are in PRN00.

## Purpose and layer

The vocabulary for what is printed **on**: sizes, sheet or roll, die-cut pieces
and their shapes, margins, colorants and orientation. It is shared by content
layout, the planner, drivers and the pool. It holds no pixels and no device
commands. Layers L4 to L6.

`no_std + alloc` (names are owned strings), `#![forbid(unsafe_code)]`. No
dependencies. Capabilities: none. Status: **build**, milestone 1.

## Units

Integer hundredths of a millimetre, the unit of PWG 5101.1 and IPP `media-size`.

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Hmm(pub u32);
impl Hmm {
    pub const PER_INCH: u32 = 2540;
    pub const MAX: Hmm = Hmm(10_000_000);                     // 100 m
    pub fn to_px(self, dpi: u16) -> Result<u32, MediaError>;  // (h*dpi + 1270) / 2540, in u64; saturates
    pub fn from_px(px: u32, dpi: u16) -> Result<Hmm, MediaError>;
}
```

62 mm is `Hmm(6200)`, which is 732 dots at 300 dpi. Both conversions refuse a
`dpi` of 0 (`ZeroDpi`). A dot count is not a safe allocation size: whoever
sizes a buffer from one multiplies with `checked_mul` and applies its own cap.

## Types

```rust
pub enum MediaLength { Fixed(Hmm), Continuous { min: Hmm, max: Hmm } }
pub enum MediaForm { Sheet, ContinuousRoll, DieCutRoll { gap: Hmm }, MarkedRoll, FanFold }
#[non_exhaustive]
pub enum MediaShape {
    Rectangle,
    RoundedRectangle { radius: Hmm },
    Ellipse,                              // a circle when width == length
    Outline { safe: RectHmm },            // any other die-cut outline: bounding box = size,
}                                         //   and the caller states the safe rectangle
pub struct RectHmm { pub x: Hmm, pub y: Hmm, pub width: Hmm, pub height: Hmm }
pub struct Margins { pub top: Hmm, pub right: Hmm, pub bottom: Hmm, pub left: Hmm }
pub enum Colorants { Black, BlackRed, Gray, Cmy, Cmyk, Rgb }   // Rgb: the device takes RGB and separates itself
pub struct MediaName { /* private: 1..=64 bytes of [a-z0-9._-], not starting '.' or '-' */ }

pub struct Media {
    pub width: Hmm,                    // across the head
    pub length: MediaLength,           // along the feed direction
    pub form: MediaForm,
    pub shape: MediaShape,
    pub margins: Margins,              // hardware minimum
    pub colorants: Colorants,
    pub name: Option<MediaName>,       // PWG self-describing name when one exists
}
impl Media {
    pub fn validate(&self) -> Result<(), MediaError>;
    pub fn printable(&self) -> Result<RectHmm, MediaError>;   // size minus margins
    pub fn safe_area(&self) -> Result<RectHmm, MediaError>;   // printable, intersected with the shape's inscribed rectangle
}

pub enum Orientation { Portrait, Landscape, ReversePortrait, ReverseLandscape }
pub enum Sides { One, TwoLongEdge, TwoShortEdge }
```

For continuous media `printable` and `safe_area` report height
`max - top - bottom`.

`validate` requires: width in `1..=MAX`; fixed length likewise; `min <= max`;
`left + right < width` and `top + bottom < length` (for continuous,
`top + bottom < min`, so the shortest piece has something to print on and
`min` is at least 1); `radius <= min(width, length) / 2`; die-cut gap above 0;
`Outline.safe` inside the bounding box; `Continuous` only with `ContinuousRoll`
or `MarkedRoll`; `Ellipse`, `RoundedRectangle` and `Outline` only with fixed
length. A die-cut gap is at most `MAX`; an outline's safe rectangle is not
empty. A PWG name takes at most 6 fraction digits.

A media name never begins with `.` or `-`, so it cannot be `.`, `..` or look
like an option. No wider path or argument safety is promised.

### Shapes

Shape is **advice to layout**: a raster is always the bounding rectangle, and a
device prints whatever is in it. The safe area is the inscribed region:

| Shape | Inset from the bounding box on each side |
|---|---|
| `Rectangle` | none |
| `RoundedRectangle` | `ceil(radius * 2929 / 10_000)`, that is `r (1 - 1/sqrt 2)` |
| `Ellipse` | side kept is `floor(size * 7071 / 10_000)`, one less if `size - kept` is odd, so it centres exactly (an off-centre side can put a corner outside) |
| `Outline` | the stated `safe` rectangle |

Integer arithmetic, rounding inward, so two targets agree exactly. An ellipse
axis of `Hmm(1)` has no room: its area is empty (and so not centred). A barcode and
its quiet zones must lie inside the safe area (PRN13).

### Orientation

Media dimensions are as loaded. Orientation rotates the **content** onto them:
`Portrait` 0 degrees, `Landscape` 90 degrees counter-clockwise,
`ReverseLandscape` 90 degrees clockwise, `ReversePortrait` 180 degrees (IPP
`orientation-requested` 3, 4, 5, 6). `Orientation::swaps_axes()` is true for the
two landscape values.

## Requests and resolved geometry

```rust
pub enum MediaRequest {
    Loaded,                                             // whatever is in the device
    Named(MediaName),
    Size { width: Hmm, length: Option<Hmm> },           // None = continuous
    Exact(Media),
}
impl MediaRequest { pub fn matches(&self, media: &Media) -> bool; }

/// What a driver says a given medium means on its own head.
pub struct ResolvedMedia {
    pub media: Media,
    pub dpi_x: u16, pub dpi_y: u16,
    pub printable_width_px: u32,
    pub printable_height_px: Option<u32>,               // None = continuous
    pub min_length_px: u32, pub max_length_px: u32,     // equal for fixed length
    pub offset_x_px: u32, pub offset_y_px: u32,         // printable top-left relative to the medium's
}

impl ResolvedMedia { pub fn validate(&self) -> Result<(), MediaError>; }

pub fn parse_pwg_name(name: &str) -> Result<(MediaName, Hmm, Hmm), MediaError>;

pub enum MediaError {
    ZeroDpi, ZeroSize, TooLarge, MarginsExceedSize, BadLengthRange, BadRadius,
    BadGap, BadSafeArea, FormMismatch, BadName, BadPwgName, OutsideMedium,
}
```

- `Loaded` matches any media. `Named` matches equal names only. `Size` matches
  when widths differ by at most `Hmm(100)` (1 mm, because devices report whole
  millimetres) and the lengths agree the same way, or both are continuous (a
  continuous medium also satisfies a given length within its range). `Exact`
  compares every field.
- `parse_pwg_name` reads `class_name_WxHunit` with unit `mm` or `in` and decimal
  dimensions, for example `iso_a4_210x297mm` or `na_letter_8.5x11in`, using
  integer arithmetic, rounded half up to a whole `Hmm`.
- `ResolvedMedia` comes from the **driver's** tables, not from `margins`, because
  pixel pitch and head offsets are device facts. Example: 62 mm continuous tape
  on a 720-dot, 300 dpi head prints 696 dots (PRN04), although 732 dots fit the
  tape.

`ResolvedMedia` is plain data, so **whoever constructs one must call
`validate`** (a driver for each table entry, and a consumer building one by
hand) and refuse it on error; this crate constructs none. It fails closed:
both `dpi` nonzero; the medium valid; `printable_width_px` and `min_length_px`
nonzero; `min_length_px <= max_length_px`; `offset_x_px + printable_width_px`
at most the width in dots. Fixed media state a nonzero printable height, have
`min_length_px == max_length_px`, at most the length in dots, and
`offset_y_px + height` within both it and `max_length_px`. Continuous media state no height, have both
lengths within the roll's range in dots, and `offset_y_px < max_length_px`.

Standard sizes are constructors in `print_media::standard`. The sheets (ISO A4,
A5 and A6, North American letter and legal) carry their PWG names, each checked
against `parse_pwg_name`. Rolls have no table: `standard::continuous_roll(width,
min, max)` builds one of any width, without a name. All of them are black with no
margins.

## Properties (E3)

| ID | Property | Mutant it must kill |
|---|---|---|
| ME-P1 | `to_px` equals the exact rational value rounded half up | truncating division |
| ME-P2 | `from_px(to_px(h))` is within one device pixel of `h` | inch constant 254 instead of 2540 |
| ME-P3 | for valid media, `safe_area` is inside `printable`, which is inside the bounding box | inset subtracted on one side only |
| ME-P4 | every corner of an ellipse's safe area lies inside the ellipse; same for rounded corners | rounding outward |
| ME-P5 | `validate` accepts exactly the rules above | margins compared with `<=` |
| ME-P6 | `parse_pwg_name` of a formatted size returns that size | inches treated as millimetres |
| ME-P7 | `matches` is true for a medium against its own `Exact`, `Named` and `Size` | tolerance applied to width only |

## Fuzz, hostile, fake, proofs, coverage

- Fuzz: `parse_pwg_name` on arbitrary strings; byte-decoded `Media` through
  `validate`, `printable`, `safe_area`, `matches`. Default budgets.
- Hostile: zero and `u32::MAX` sizes, margins summing past `u32`, radius larger
  than the label, `dpi` 0, names of 65 bytes, `1e999x1mm`, many decimal places.
- Fake: none. The crate has no collaborators to replace; drivers and the planner
  fake it by constructing values.
- SAT/Warrant candidates: `to_px` (bounded domain), the two inset formulas, the
  margin checks. Fallback: exhaustive over dpi values in use and sizes to 1 m.
- Test plan: unit tests per rule, the standard-size table, the properties.
- Coverage target: 95% line and branch.

## Divergences from the v2 memo

| Memo | Here | Why |
|---|---|---|
| three shapes | adds `Outline { safe }`, and the enum is non-exhaustive | any die-cut shape, without a path engine |
| `Gray`, `Cmy` not listed | listed | monochrome inkjets and tri-colour cartridges |
| `MediaRequest`, `ResolvedMedia` named only | defined here | they are shared by document, planner and drivers |
| `no_std` | `no_std + alloc` | media names |
