# Data Matrix decode v1

## Status and authority

This specification defines the **decoder** side of Data Matrix ECC200: the
Rust crate `data-matrix-decode`. The symbol format (sizes, placement, check
symbols) is described in [data-matrix.md](data-matrix.md); ISO/IEC 16022 is
the outside authority for it. The API and test style follow the 1D decoder,
`barcode-decode-1d`.

The purpose is that a program built from this repository (first consumer: a
phone app, through a C ABI shim) can read the Data Matrix labels this
repository prints, without any third-party or host barcode library.

## Boundary

A pure function of its arguments: `forbid(unsafe_code)`, no filesystem,
network, clock, randomness, environment or device capability. Dependencies are
repository crates only: `gf256` (field arithmetic) and `reed-solomon`
(correction). The crate's own source is `no_std + alloc`, but a build of it is
**not** free of `std`: `gf256` uses `std::sync::OnceLock`, so a consumer such
as a C ABI shim links `std`.

## Input

- A **grayscale image** `GrayImage { data, width, height, stride }`, `0`
  black, `255` white. The buffer holds at least `(height-1)*stride + width`
  bytes. Symbols are dark on light; inverted symbols are out of scope.
- Or a **module grid**: `&[bool]` (row-major, `true` = dark) with `rows` and
  `cols`, without quiet zone.

## Output

`Decoded`:

| Field | Meaning |
| --- | --- |
| `bytes` | the message, byte for byte (no character-set conversion) |
| `rows`, `cols` | symbol size |
| `errors_corrected` | codewords changed by Reed-Solomon, over all blocks |
| `gs1` | FNC1 in first data position |
| `eci` | each ECI designator with the offset in `bytes` where it starts |
| `structured_append` | position, total and file id, if this is one part of a set |
| `mirrored` | read as a mirror image |
| `corners` | four image points (module-grid corners), or zeros for grid input |

A part of a structured-append set is reported as such, never silently as a
whole message. There is no partial result: any decoding fault rejects the
whole symbol.

## Module grid decoding

1. **Size.** `rows x cols` (or the transpose) must be one of the 30 ECC200
   sizes: 24 square from 10x10 to 144x144 and 8x18, 8x32, 12x26, 12x36, 16x36,
   16x48.
2. **Orientation.** All eight rotations and reflections are considered. Those
   whose finder and clock modules mostly match (at least 85%) are tried. A
   square symbol's finder is unchanged by one reflection, so Reed-Solomon
   decides between a symbol and its mirror image. If two orientations decode to
   different messages the result is `Ambiguous`.
3. **Extraction.** Each data region's one-module frame is dropped and the
   regions are joined into the mapping matrix.
4. **Placement.** The Annex F placement is run to get, for every module, its
   codeword and bit; codewords are read back.
5. **De-interleaving.** Block `b` of `n` owns data codewords `b, b+n, ...` and
   check codewords `b, b+n, ...` of the check area, except for 144x144, whose
   check area starts at block 8 (8, 9, 0, ..., 7).
6. **Correction.** Reed-Solomon over GF(256)/0x12D, roots `α^1..α^k`, per
   block, correcting up to `floor(k/2)` codewords. The corrected block must
   have zero syndromes. Any uncorrectable block rejects the symbol.

## Data codewords

| Mode | Handling |
| --- | --- |
| ASCII, digit pairs, upper shift | decoded |
| Pad (129) | ends data; the remaining pads must follow the 253-state sequence |
| C40, Text | three sets, shifts, upper shift, unlatch 254, implicit return with one codeword left |
| X12 | decoded |
| EDIFACT | unlatch value 31; implicit return with at most two codewords left |
| Base 256 | 255-state un-randomising; length 0 = rest of symbol, 1-249, or two-byte |
| FNC1 | first position: `gs1`; later: byte 29; second position of a non-GS1 symbol (AIM indicator): rejected |
| Macro 05 / 06 | first position: header and trailer expanded |
| ECI (241) | designator recorded in `eci`; bytes unchanged |
| Structured append (233) | first position: recorded in `structured_append` |
| Reader programming (234), reserved values | rejected |

Every other irregularity (a reserved value, a Base 256 length past the end, a
truncated ECI, or a C40/Text segment that ends with Shift 2, Shift 3 or an
upper shift still pending) rejects the symbol. A trailing Shift 1 is accepted:
it is how a short last triple is padded.

## Locating symbols in an image

1. **Binarise.** Up to three passes: a global (Otsu) threshold, then local
   mean thresholds with a large and a small window. Later passes are skipped
   once the call's symbol limit is reached.
2. **Components.** Dark pixels are grouped by 8-connectivity on run lengths.
   Large components are candidates, alone and together with the components
   lying within them (isolated clock modules).
3. **Outlines.** From each candidate's convex hull: the minimum-area
   rectangle, the quadrilateral of the four longest sides (perspective), and
   the parallelogram completed from two long adjacent sides (the L finder).
4. **Fit.** For each outline, every size and orientation is scored by how well
   the finder and clock modules match; the best are refined by moving corners,
   then sampled through a projective transform.
5. **Quiet zone.** A ring outside the outline must be mostly light (can be
   turned off).
6. **Decode** as above. A fitted outline fixes the module order only up to the
   reflection that leaves a square frame unchanged, so (unless mirrors are
   refused) both readings of the sampled modules are decoded. If both decode
   and differ, the symbol is **not listed**; if that leaves nothing to report,
   the call returns `Ambiguous`. Components inside an already decided symbol
   are skipped, so several symbols per image are supported.

## Limits and errors

| Name | Value |
| --- | ---: |
| width or height | 8,192 |
| pixels | 16,777,216 |
| stride | 65,536 |
| dark runs per pass | 1,000,000 |
| candidate components per pass | 24 |
| hull sides in the rectangle search | 128 |
| symbols per call | 16 |
| module samples per call | 40,000,000 |
| sampled frames decoded per call (a square one in up to two readings) | 96 |

The sample budget was first written here as 6,000,000. That was wrong: four
700-character symbols tilted a few degrees in one frame need about 7,800,000,
and returned nothing but `WorkLimitExceeded`; eight need about 15,600,000.
Hostile frames at the size limit used under 1,000,000 and took the same time
under either figure, since the run, candidate and attempt caps bind first.
40,000,000 is the budget.

Errors are typed, payload-free values: `EmptyImage`, `DimensionTooLarge`,
`StrideTooSmall`, `BufferTooSmall`, `InvalidOptions`, `WorkLimitExceeded`
(budget spent with nothing to report), and for grid input `UnsupportedSize`,
`NotDataMatrix`, `Uncorrectable`, `Ambiguous`, `Malformed`,
`UnsupportedFeature`. An image in which nothing decodes is `Ok` with an empty
list, except that `Ambiguous` and `WorkLimitExceeded` are reported as above.

## Integrity

A wrong read is worse than no read. Defences, together: finder and clock
match, quiet zone, Reed-Solomon with a syndrome re-check, the pad sequence,
and strict mode decoding. Reed-Solomon cannot by itself rule out that damage
far beyond its capacity lands on another valid codeword; the smallest symbols
(10x10, 12x12) have the least margin.

## Known limitations

- No inverted (light-on-dark) symbols, no dot-peen (separated-dot) marks.
- Strong perspective or curved surfaces are not rectified beyond a single
  projective transform fitted to the outline; large multi-region symbols do
  not use their inner alignment patterns to correct distortion.
- A symbol whose finder is covered or broken is not located.
- A symbol needs roughly 3 pixels per module.

## Verification

Round trips through the repository `data-matrix` encoder for all 30 sizes;
hand-built symbols for the modes the encoder does not produce; seeded property
tests with mutants that must fail; Reed-Solomon error injection up to and past
capacity; image degradations; hostile and fuzz inputs; golden label images.
The weakness matrix (VER00 section 8.2, VER15) is in the crate README, and a
test checks it has one row per registry class.
