# PRN13 — label-barcode

Parent: [PRN00](PRN00-composable-print-stack.md). Builds on PRN01, PRN06, FNT06,
[barcode symbologies v1](barcode-symbologies-v1.md),
[barcode layout v1](barcode-layout-1d-v1.md), [QR](qr-code.md),
[Data Matrix](data-matrix.md), [PDF417](pdf417.md), [Aztec](aztec-code.md).
Default budgets, the verification bar and the property API are in PRN00.

## Purpose and layer

Barcodes are the first content the stack must print. This crate turns data and a
symbology into geometry that **scans** on a given device and medium: whole dots
per module, quiet zones kept, size checked against the device's resolution, a
typed error when it cannot be done. Content layer (L7): it emits ordinary
`PaintScene` instructions that sit beside text, and `print-plan` (PRN08) calls
its sizing check. It encodes nothing itself; the repository's symbology crates
do.

It is its own specification and crate, not a section of PRN07 or PRN08, because
it has its own inputs, errors and evidence, and it is useful to any renderer.

`std` (the encoder crates are `std`), `#![forbid(unsafe_code)]`. Dependencies:
`print-media`, `paint-instructions`, `bitmap-font`, `barcode-layout-1d`,
`barcode-2d`, `code128`, `code39`, `codabar`, `itf`, `ean-13`, `upc-a`,
`qr-code`, `data-matrix`, `pdf417`, `aztec-code`; dev: `qr-decoder`,
`paint-vm-raster`. Capabilities: none. Status: **build**, milestone 1 for Code
128 and QR with a human-readable line; EAN-13 and UPC-A next; the rest after.

## Required changes to existing crates (blockers)

| Crate | Problem | Change |
|---|---|---|
| `barcode-2d` | depends on PNG and native renderers (`paint-vm-skia`, Cairo, Metal, Direct2D), so every 2-D encoder links platform FFI | put rendering behind a default-on `render` feature; `qr-code`, `data-matrix`, `pdf417`, `aztec-code` depend with `default-features = false` and forward the feature |
| `barcode-layout-1d` | depends on `text-native` (OS text engines) for its human-readable line | put that behind a default-on `native-text` feature; the six 1-D crates forward it |

Every edge in this stack's graph sets `default-features = false`. A test reads
`Cargo.lock`'s graph for `print-cli` and fails if a native renderer or
`text-native` is reachable. If features prove insufficient, split the crates.
All encoder crates join the hardening list of PRN00.

This crate does **not** use the existing `layout_*` scene builders: they take
fractional module sizes and native text. It takes module runs
(`expand_*_runs`) and `ModuleGrid`s and does its own integer geometry.

## API

```rust
pub enum Symbology {
    Code128, Code39, Codabar, Itf, Ean13, UpcA,
    Qr { ecc: qr_code::EccLevel /* default M */ },
    DataMatrix { shape: data_matrix::SymbolShape },
    Pdf417 { ecc_level: Option<u8>, columns: Option<u32> },
    Aztec { min_ecc_percent: u8 },
}
pub enum SymbolData { Text(String), Bytes(Vec<u8>), Gs1(Gs1Message) }
pub enum HumanReadable { None, Auto, Custom(String) }   // Auto is the default for 1-D, None for 2-D

pub struct SizePolicy {
    pub min_module: Option<Hmm>,        // may only raise the default
    pub preferred_module: Option<Hmm>,
    pub bar_height: Option<Hmm>,        // 1-D
    pub min_bar_height: Option<Hmm>,    // 1-D; may truncate, never below Hmm(500)
    pub allow_rotate: bool,
}
pub struct SymbolSpec {
    pub symbology: Symbology,
    pub data: SymbolData,
    pub human_readable: HumanReadable,
    pub size: SizePolicy,
    pub bar_reduction_dots: u8,         // 1-D only; default 0
}

pub enum EncodedSymbol {                // module space; knows no device
    Linear { runs: Vec<Run /* dark, modules */>, quiet_left: u32, quiet_right: u32, text: String },
    Matrix { grid: ModuleGrid, quiet: u32, text: String },
}
pub trait SymbolEncoder { fn encode(&self, spec: &SymbolSpec) -> Result<EncodedSymbol, SymbolError>; }
pub struct RepoEncoder;                 // the real one, over the crates above

pub struct RectPx { pub x: u32, pub y: u32, pub width: u32, pub height: u32 }
pub struct SymbolPlan {
    pub dots_x: u16, pub dots_y: u16,   // per module, integers
    pub rotated: bool,
    pub width_px: u32, pub height_px: u32,   // the reserved box: quiet zones and text included
    pub text_scale: u8,                      // 0 = no line
    pub truncated: bool,
}
pub fn fit(encoder: &dyn SymbolEncoder, spec: &SymbolSpec, media: &ResolvedMedia, area: RectPx)
    -> Result<(EncodedSymbol, SymbolPlan), SymbolError>;
pub fn draw(symbol: &EncodedSymbol, plan: &SymbolPlan, x: u32, y: u32) -> PaintInstruction;  // a Group
/// Fails if any other instruction of the scene touches a reserved box.
pub fn check_clear(scene: &PaintScene, reserved: &[RectPx]) -> Result<(), SymbolError>;

pub enum SymbolError {
    Encode { id: &'static str },        // the encoder's stable error identifier, payload blind
    DataTooLong,
    DoesNotFit { needed_px: u32, available_px: u32, min_dots: u16 },
    TooShort { needed_px: u32, available_px: u32 },
    TextDoesNotFit,
    ModuleBelowMinimum,
    BadBarReduction,
    NonSquareModule,
    QuietZoneViolated { index: usize },
    Unsupported { what: &'static str }, // e.g. GS1 before the encoders gain FNC1
    BadInput,
}
```

Error messages never include the payload.

## Scan reliability rules

1. **Whole dots.** Each module is `dots_x` by `dots_y` device pixels, integers.
   No fractional scaling, no resampling, no anti-aliasing. A wide element of
   Code 39, ITF or Codabar is a whole number of modules as the encoder states it.
2. **Snap to the grid.** Every rectangle has integer coordinates, and
   `paint-vm-raster` renders such rectangles exactly (PRN01, VR-P7). The plan is
   never scaled, shrunk or halftoned afterwards (PRN08 rule 4). Rotation is by
   quarter turns only.
3. **Quiet zones are mandatory** and part of the reserved box. `check_clear`
   refuses a scene that draws into one. They lie inside the media's safe area,
   not in the unprintable margin.
4. **Module size.** `min_dots = ceil(min_module * dpi / 2540)` and
   `preferred_dots = max(min_dots, round(preferred * dpi / 2540))`, in integers.
   `dots` is the largest value in `min_dots..=preferred_dots` whose total width
   fits the area. If `min_dots` does not fit, try the other orientation when
   allowed, else `DoesNotFit`.
5. **Ink spread.** Thermal heads widen bars. `bar_reduction_dots = r` narrows
   each bar by `r` dots and widens the following space; `2r < dots_x` is
   required. 2-D symbols are not reduced (nonzero is `BadBarReduction`).
6. **Orientation.** For 1-D codes the preferred layout runs the modules across
   the head, so bar edges come from fixed head elements and not from media
   motion. `rotated` is used only when `allow_rotate` is set and the preferred
   layout does not fit.
7. **Unequal resolution.** For 2-D codes `dots_y = round(dots_x * dpi_y / dpi_x)`;
   if the module's aspect error exceeds 5%, the next smaller `dots_x` is tried.

### Defaults

| Symbology | Min / preferred module (`Hmm`) | Quiet zone (modules) | Min bar height |
|---|---|---|---|
| Code 128, Code 39, Codabar, ITF | 25 / 33 | 10 and 10 | larger of `Hmm(635)` and 15% of the bar width |
| EAN-13 | 26 / 33 | 11 left, 7 right | `Hmm(1828)` |
| UPC-A | 26 / 33 | 9 and 9 | `Hmm(1828)` |
| QR | 25 / 40 | 4 on every side | |
| Data Matrix | 25 / 40 | 1 on every side | |
| PDF417 | 25 / 33 | 2 on every side | row height at least 3 modules |
| Aztec | 25 / 40 | 1 on every side (our margin; the symbology needs none) | |

At 300 dpi the Code 128 minimum is 3 dots (0.254 mm) and EAN-13 is 4; at 203 dpi
they are 2 and 3. These are engineering defaults drawn from commonly published
guidance. They are **not** a claim of ISO or GS1 conformance and must be
confirmed by scanning printed samples.

A worked case: the 14-character job label identifier (PRN02) in Code 128 set B is
189 modules, 209 with quiet zones, 627 dots at 3 dots per module, inside the
696-dot print width of 62 mm tape.

## Human-readable line

For 1-D codes the line is the encoder's **normalised** text (check digit
included), so it matches what scans. It is drawn with `bitmap-font` `mono-8x16`
at an integer scale: 2, reduced to 1 if wider than the box, else
`TextDoesNotFit`. It sits `2 * dots_y` below the bars, centred, outside the quiet
zones' sides. EAN and UPC guard bars are not extended and digits are not split
around them.

## GS1 element strings and gaps in the existing crates

Structured data such as dates is normally carried as GS1 application identifiers,
which need the `FNC1` function character.

```rust
pub struct Gs1Message { pub elements: Vec<Gs1Element> }     // at most 16
pub struct Gs1Element { pub ai: u16, pub value: String }
// Built first: 01 (14-digit item number with check digit), 10 (batch, 1..=20),
// 17 (date YYMMDD), 21 (serial, 1..=20). FNC1 leads the message and follows each
// variable-length element except the last.
```

`SymbolData::Gs1` is **specified only** and returns `Unsupported` until an
encoder carries `FNC1`.

| Crate | Gap |
|---|---|
| `code128` | code set B only: no set C (digits cost twice the width), no set A, no `FNC1`, so no GS1-128 |
| `data-matrix` | no `FNC1` (codeword 232), no ECI |
| `qr-code` | no FNC1 mode indicator, no ECI, no structured append |
| `aztec-code`, `pdf417` | no FLG or ECI escapes |
| all | no application-identifier model or validation |
| `itf`, `code39` | no check digit; ITF has no bearer bars |
| decoders | only QR has one (`qr-decoder`) to use as a test oracle |

Extending `code128` (set C and `FNC1`) and `data-matrix` (`FNC1`) is the next
barcode work after milestone 1.

## Properties (E3)

| ID | Property | Mutant it must kill |
|---|---|---|
| LB-P1 | the rendered raster's run lengths equal module runs times `dots_x`, less the bar reduction | module width computed in floating point |
| LB-P2 | the quiet zones of the rendered box are white | right quiet zone omitted |
| LB-P3 | `dots_x` is the largest allowed value that fits, and `fit` fails exactly when `min_dots` does not fit | minimum rounded down |
| LB-P4 | sampling module centres of a rendered QR decodes to the input (`qr-decoder`); a test reader recovers Code 128 data from the raster | transposed grid |
| LB-P5 | `check_clear` rejects any instruction overlapping a reserved box by one pixel | inclusive right edge |
| LB-P6 | the human-readable text equals the normalised data | shows the input without its check digit |
| LB-P7 | a rotated symbol equals the quarter turn of the unrotated one | width and height not swapped |
| LB-P8 | bar reduction never removes a bar or changes module pitch | reduction applied to the module size |

## Fuzz, hostile, fake, proofs, coverage

- Fuzz: symbology, data bytes, policy, resolution and area from raw input,
  through `fit`, `draw` and `check_clear`; default budgets.
- Hostile: empty data, data at and past each symbology's limit, control and
  non-ASCII characters, dpi 0 and 65,535, zero area, `bar_reduction_dots` 255, a
  minimum module larger than the medium.
- Fake: `ScriptedEncoder` implements `SymbolEncoder` and, from a `FaultPlan`
  (DIO00), returns encode errors, empty runs, a ragged grid or an enormous grid;
  `fit` must reject each with a typed error.
- SAT/Warrant candidates: the `ceil` and `round` dot formulas and the bar
  reduction bound. Fallback: exhaustive over dpi 1..=1200 and module sizes in
  use. Encoder wrappers: `not-yet-provable`.
- Test plan: golden rasters for one Code 128 and one QR label; the properties.
  **Hardware acceptance (milestone 1):** both codes on a printed label read back
  with a scanner and match the data. Until then the gap label "scan reliability
  unverified on hardware" is carried.
- Coverage target: 95% line and branch.
