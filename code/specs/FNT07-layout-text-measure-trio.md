# FNT07 — layout-text-measure-trio

Parent: [PRN00](PRN00-composable-print-stack.md). Builds on TXT00, UI02, UI04.

## Purpose

A `layout_ir::TextMeasurer` built from any TXT00 resolver, metrics and shaper,
so layout works without an OS text engine. `std`, `#![forbid(unsafe_code)]`.
Dependencies: `layout-ir`, `text-interfaces`; dev: `layout-block`,
`layout-to-paint`, `paint-instructions`, `text-bitmap-font`, `bitmap-font`.
Capabilities: none. Status: **build**, milestone 1.

The measurer is generic over the trio, so it is not tied to bitmap fonts. An
outline trio built on `font-parser` (FNT00), `glyph-parser` (FNT02) and a future
rasteriser (FNT03) slots in here unchanged, as would a later shaper behind
TXT00. The only bitmap-specific behaviour is the reason for shaping at device
size below, which is also correct for hinted outline fonts.

## The existing contract

```rust
pub trait TextMeasurer {
    fn measure(&self, text: &str, font: &FontSpec, max_width: Option<f64>) -> MeasureResult;
}
pub struct MeasureResult { pub width: f64, pub height: f64, pub baseline: f64, pub line_count: u32 }
```

`measure` cannot return an error, and `layout-block` clamps widths, so problems
are recorded on the side and checked by the caller.

## API

```rust
pub struct TrioMeasurer<'a, S, M, R>
where S: TextShaper, M: FontMetrics<Handle = S::Handle>, R: FontResolver<Handle = S::Handle>
{ /* shaper, metrics, resolver, device_pixel_ratio, issues: RefCell<Vec<MeasureIssue>> */ }

impl<..> TrioMeasurer<'a, S, M, R> {
    pub fn new(shaper: &'a S, metrics: &'a M, resolver: &'a R, device_pixel_ratio: f64)
        -> Result<Self, ConfigError>;                  // finite, 0.01 ..= 1000
    pub fn take_issues(&self) -> Vec<MeasureIssue>;    // at most 32 are kept
}

pub enum ConfigError { BadDevicePixelRatio }
pub enum MeasureIssue {
    FontUnresolved,
    ShapingFailed(ShapingError),
    LineTooWide { width: f64, max_width: f64 },   // one unbreakable word
    BadInput,                                     // NaN or negative size / width
}

pub enum Fit { Fits, Overflow { excess_width: f64, excess_height: f64 } }
pub fn check_fit(root: &PositionedNode, page_width: f64, page_height: f64) -> Fit;
```

`check_fit` walks the tree iteratively, accumulating offsets, and reports the
largest amount by which any node box passes the page. Non-finite geometry is an
overflow of `f64::INFINITY`. A continuous page passes `f64::MAX` as height.

## Behaviour

Layout works in points and `layout-to-paint` shapes in device pixels. A bitmap
shaper's scale steps are not proportional, so this measurer **must shape at the
device size**:

```text
size_px        = (font.size * dpr) as f32        (as layout-to-paint does)
advance_pt     = advance_px / dpr
line_height_pt = max((ascent+descent+line_gap) * size_pt / upem, size_pt)
                 * max(font.line_height, 1) / 1.2
baseline_pt    = ascent * size_pt / upem
```

These are the formulas `layout-to-paint` uses. The query is built as
`layout-to-paint` builds it (empty family becomes `"Helvetica"`, weight, italic,
stretch), so both resolve the same face.

Wrapping: split on `\n`; if a segment fits, keep it unchanged; otherwise collapse
whitespace and fill greedily by words; an over-long word takes its own line and
records `LineTooWide`. `width` is the widest line, capped at `max_width`. Empty
text: width 0, one line. On `FontUnresolved` or shaping failure: width 0, one
line, height `font.size * font.line_height`, issue recorded; the caller must
treat any issue as failure (`layout-to-paint` would silently draw nothing).

## Properties

| ID | Property | Mutant |
|---|---|---|
| LM-P1 | for ASCII words and widths, `line_count` equals the number of distinct baselines `layout_to_paint` emits | shapes at point size instead of device size |
| LM-P2 | `width <= max_width` | omits the cap |
| LM-P3 | `height = line_count * line_height` | counts hard newlines only |
| LM-P4 | widening `max_width` never increases `line_count` | greedy fill drops the fit check |
| LM-P5 | any too-wide word produces an issue | records only for the first line |

## Fuzz, hostile, proofs, coverage

Fuzz arbitrary text, font sizes and widths from raw bits. Hostile: NaN, inf,
negative, zero width, 64 KiB of one word, unknown family. Step budget: linear in
text length times at most one reshape per word. Proofs: `not-yet-provable`
(floating point, generic traits). Coverage 95%.
