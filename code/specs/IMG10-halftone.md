# IMG10 — halftone

Builds on [IMG00](IMG00-image-model.md) and
[PRN01](PRN01-print-raster-and-paint-vm-raster.md). Part of the stack in
[PRN00](PRN00-composable-print-stack.md), whose default budgets, verification bar
and property API apply.

## Purpose and layer

Turns grey rows into one-bit rows for devices that only mark or do not mark. The
repository has thresholding over whole `PixelContainer`s
(`image-point-ops`, IMG03; IMG09 is adaptive thresholding) but no dithering. Layer
L5. Text and barcodes rendered straight to `Mono1` never pass through here.

`no_std + alloc`, `#![forbid(unsafe_code)]`. Dependencies: `print-raster`.
Capabilities: none. Integer arithmetic only. Status: **build**, later: after the
barcode label and reliability milestones.

## API

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Threshold { level: u8 },              // mark when gray < level
    Bayer4,
    Bayer8,
    FloydSteinberg { serpentine: bool },
    Atkinson { serpentine: bool },
}
pub const MAX_WIDTH: u32 = 16_384;

pub struct Halftoner { /* width, method, row number, carried error rows */ }
impl Halftoner {
    pub fn new(width: u32, method: Method) -> Result<Self, HalftoneError>;
    /// `gray` is `width` bytes (0 = black); `out` is ceil(width/8) bytes, 1 = mark, padding 0.
    pub fn row(&mut self, gray: &[u8], out: &mut [u8]) -> Result<(), HalftoneError>;
    pub fn reset(&mut self);              // back to row 0 with no carried error
}
pub struct HalftoneRows<S: RowSource> { /* Gray8 source -> Mono1 rows */ }
impl<S: RowSource> HalftoneRows<S> { pub fn new(source: S, method: Method) -> Result<Self, HalftoneError>; }

pub enum HalftoneError {
    ZeroWidth, TooWide { width: u32 },
    RowLength { expected: usize, actual: usize },
    NotGray8,
    AllocationFailed,
}
```

Each output row depends only on the input rows seen so far, so a whole page never
needs to be in memory.

## Algorithms

All pixels are processed left to right, except odd rows when `serpentine` is set,
which run right to left with the kernel mirrored.

### Threshold

Mark when `gray < level`. Level 0 marks nothing; level 255 marks everything
except pure white. The usual level is 128.

### Ordered (Bayer)

`M2 = [[0, 2], [3, 1]]`, and `M2n = [[4M, 4M+2], [4M+3, 4M+1]]`, giving for 4x4:

```text
 0  8  2 10
12  4 14  6
 3 11  1  9
15  7 13  5
```

With `n = 4` or `8` and `m = M[y mod n][x mod n]`, mark when
`gray * 2n^2 < (2m + 1) * 255`. Black marks every pixel and white none.

### Error diffusion

`v = gray + carried`; mark when `v < 128`; error `e = v - (mark ? 0 : 255)`.

| Method | Shares (X = current pixel) | Carried rows |
|---|---|---|
| Floyd-Steinberg | right 7/16; next row: left 3/16, below 5/16, right 1/16 | one |
| Atkinson | 1/8 each to x+1, x+2, next row x-1, x, x+1, and x two rows down; 2/8 is dropped | two |

Shares are accumulated as integers in units of 1/16 (or 1/8) and applied as
`carried = floor((acc + 8) / 16)` (or `floor((acc + 4) / 8)`), so no precision is
lost between pixels. Shares that fall outside the image are discarded.

Bound: by induction `|e| <= 128`, so `acc` is within `+-16 * 128` and `v` within
`-128..=383`. `i16` suffices. Atkinson deliberately does not preserve average
tone: it trades it for contrast.

## Properties (E3)

| ID | Property | Mutant it must kill |
|---|---|---|
| HT-P1 | output equals a whole-image reference written straightforwardly, for every method | carried row not cleared before reuse |
| HT-P2 | black input marks every pixel and white input none, for every method (`Threshold` with `level > 0`) | comparison inverted |
| HT-P3 | over a uniform field, one Bayer tile marks exactly the number of thresholds above the grey, and marks never increase as grey gets lighter | matrix not scaled by `n^2` |
| HT-P4 | Floyd-Steinberg on a large uniform field marks within 2% of `(255 - g) / 255` | error sign flipped |
| HT-P5 | `HalftoneRows` equals row-by-row `Halftoner`, and `reset` reproduces the first run | state not reset |
| HT-P6 | padding bits are always 0, and no call panics for any width in range | whole final byte written |
| HT-P7 | on a single odd row, serpentine output of a mirrored input is the mirror of the plain output | kernel not mirrored |

## Fuzz, hostile, fake, proofs, coverage

- Fuzz: method, width and rows from raw bytes, against the reference; default
  budgets.
- Hostile: width 0, `MAX_WIDTH + 1`, `u32::MAX`, short and long buffers, a
  non-`Gray8` source, a source that errors or ends early, alternating 0/255 rows,
  all-127 and all-128 fields.
- Fake: none of its own; failures come from `ScriptedRows` (PRN01), driven by
  `FaultPlan`.
- SAT/Warrant candidates: the Bayer comparison (exhaustive over 256 greys and 64
  cells), and the error bound `|e| <= 128` as one inductive step over fixed-width
  integers. Fallback: exhaustive tests of the step function.
- Test plan: golden 16x16 outputs of a ramp for each method; the properties;
  streaming behind `print-plan`.
- Coverage target: 95% line and branch.

## Divergences from the v2 memo

| Memo | Here | Why |
|---|---|---|
| "error diffusion needs one row of carry" | Atkinson needs two | its kernel reaches two rows down |
| built with the pool and image wave | built after barcodes and reliability | priority |
| `no_std` | `no_std + alloc` | carried error rows are sized by the page width |
