# data-matrix-decode

Reads **Data Matrix ECC200** symbols, from a module grid or from grayscale
pixels. It is the counterpart of the repository's `data-matrix` encoder, so
that our own software can read the labels our own print stack produces.
Specification:
[`data-matrix-decode-v1.md`](../../../specs/data-matrix-decode-v1.md).

`forbid(unsafe_code)`, no host access. Dependencies: `gf256` and `reed-solomon`
(the field and the correction). The source is `no_std + alloc`, but a build
links `std` through `gf256`.

## Usage

```rust
use data_matrix_decode::{decode_image, GrayImage, Options};

let pixels = vec![255u8; 640 * 480]; // from a camera: 0 black, 255 white
let image = GrayImage { data: &pixels, width: 640, height: 480, stride: 640 };

for found in decode_image(image, &Options::default())? {
    println!("{:?} at {:?}", found.bytes, found.corners);
}
# Ok::<(), data_matrix_decode::DecodeError>(())
```

`decode_grid(modules, rows, cols, &options)` reads an already sampled grid.

`bytes` are raw. Check `structured_append` (the message may be one part of
several), `gs1` and `eci` before acting on them.

## What is supported

All 30 ECC200 sizes (square and rectangular), any rotation, mirror images,
and every encodation: ASCII, digit pairs, upper shift, C40, Text, X12,
EDIFACT, Base 256, FNC1/GS1, Macro 05/06, ECI (reported) and structured
append (reported). Reader programming and FNC1 as an application indicator are
rejected.

## How it works

```text
picture -> threshold -> blobs -> hull -> candidate outlines
        -> frame fit (30 sizes x 8 orientations) -> corner refinement
        -> quiet zone -> sample -> Annex F placement backwards
        -> Reed-Solomon over 0x12D -> data decoding
```

## Fault matrix

Image rows run on 12x12, 20x20, 32x32 and 12x36 labels printed at 6 pixels per
module (`tests/faults.rs`). Each row injects the fault, checks that the result
is the exact message or nothing, and then that a good frame still reads.

| Fault | Handling | Recovery | Test |
| --- | --- | --- | --- |
| Rotation | read at 72 angles round the circle | next frame | `rotation_any_angle` |
| Scale | read at 3 to 17 px per module; nothing wrong from 1 px | next frame | `scale` |
| Blur | read at 4 passes of a 3x3 binomial filter; nothing wrong to 40 | next frame | `blur` |
| Sensor noise | read at sigma 30; nothing wrong to 130 | next frame | `noise` |
| Low contrast | read with a 20-level range; nothing wrong down to 0 | next frame | `low_contrast` |
| Uneven light | read with light falling to 35%; nothing wrong to 3% | next frame | `uneven_light` |
| Skew | read at shear 0.3; nothing wrong to 1.5 | next frame | `skew` |
| Keystone | read with the far edge 12% shorter; nothing wrong to 45% | next frame | `keystone` |
| Ink spread / erosion | read from -0.15 to +0.2 module; nothing wrong to 0.45 | next frame | `module_growth_and_shrink` |
| Mirror image | read, flagged `mirrored` | option to refuse | `mirror_images` |
| Reads two ways (symbol and mirror image differ) | not listed; `Ambiguous` if nothing else | next frame | `tests/ambiguity.rs` |
| Blot or glare | 202 of 240 read, none wrong | next frame | `occlusion` |
| Out of frame | nothing wrong at any cut | next frame | `truncated_at_every_edge` |
| No quiet zone | rejected | print with margin | `missing_quiet_zone` |
| Inverted | not supported; nothing wrong | none | `inverted_symbols_are_not_supported_and_not_misread` |
| Random clutter | nothing | not applicable | `noise_and_clutter_read_as_nothing` |
| Garbage in a perfect frame | rejected, 3,000 trials | not applicable | `perfect_frames_around_garbage_read_as_nothing` |
| Codeword damage up to capacity | corrected and counted, all 30 sizes | `errors_corrected` | `reed_solomon_capacity` |
| Codeword damage past capacity | `Uncorrectable` | rescan | `reed_solomon_capacity` |
| Several symbols | all read, up to 16 | `max_symbols` | `several_symbols_in_one_picture` |
| Hostile dimensions | typed error | fix the caller | `hostile_dimensions_and_stride` |

These are seeded samples, not proofs.

## Weakness matrix

VER00 section 8.2 / VER15, one row per class of
`code/specs/data/weakness-registry-v2.json` (`tests/weakness_matrix.rs` keeps
it complete). This is a reviewed argument with tests, **not** the mechanical
assurance report: *discharged* means attack tests, a seeded fuzz target and an
argument, which is the label `tested`. No discharged row reaches the registry's
formal floor, so under VER15a each of them is still open for release
authorisation.

| Class | Status | Evidence |
| --- | --- | --- |
| CWE-416 | excluded | `forbid(unsafe_code)` here; capability analyzer run by BUILD finds no unsafe or FFI. Dependencies: see gaps. |
| CWE-787 | excluded | Safe Rust, bounds-checked indexing; same evidence as CWE-416. |
| CWE-125 | excluded | Safe Rust, bounds-checked indexing; pixel reads outside the picture return paper. |
| CWE-415 | excluded | Safe Rust ownership; no manual allocation. |
| CWE-476 | excluded | No raw pointers; references and `Option` only. |
| CWE-190 | discharged | Sizes are bounded before any multiplication (`validate_image`: grid sides at most 144); Base 256 lengths are at most 1,555 and checked against what is left; ECI is range-checked. `hostile_dimensions_and_stride`, `base_256`, `eci_designators`, `codeword_streams` (debug build, overflow checks on). |
| CWE-78 | excluded | Declares no capability; the analyzer verifies it. |
| CWE-89 | excluded | No database access; declares no capability. |
| CWE-22 | excluded | No filesystem access; declares no capability. |
| CWE-79 | excluded | No user-interface output; declares no capability. |
| CWE-94 | excluded | Compiled language; input is never evaluated. |
| CWE-116 | excluded | Serialises nothing. Callers must escape `bytes`: a symbol can carry any byte. |
| CWE-117 | excluded | Writes no logs; errors carry no input data. |
| CWE-400 | discharged | Caps on dimensions, pixels, dark runs, blobs tried, module samples, symbol attempts and hull sides; work per pixel is constant. `worst_case_frames_stay_bounded`, `a_sheet_of_symbols_is_capped`, allocation budgets in `arbitrary_bytes_as_images`. |
| CWE-409 | excluded | Input is raw pixels; nothing is decompressed. Output is at most two bytes per codeword plus framing (`codeword_streams`). |
| CWE-674 | excluded | No recursive functions (by review); union-find is a loop. |
| CWE-1333 | excluded | No regular expressions. The locator's loops are capped, see CWE-407. |
| CWE-407 | discharged | Hull uses at most four points a row; the quadratic rectangle search sees at most 128 sides; size search is a fixed table under a sample budget; union-find halves paths. `worst_case_frames_stay_bounded`, `damaged_pictures`. |
| CWE-208 | excluded | No secret operands. |
| CWE-330 | excluded | No randomness (the standard's padding sequence is fixed arithmetic). |
| CWE-327 | excluded | No cryptography. Reed-Solomon is error correction, not authentication. |
| CWE-326 | excluded | No cryptography. |
| CWE-362 | excluded | No threads or shared mutable state; the pixel borrow is immutable. |
| CWE-367 | excluded | No external state; a shared borrow cannot change between check and use. |
| CWE-502 | excluded | Creates no objects chosen by the input; output is one fixed struct. |
| CWE-1321 | excluded | No prototype chain. |
| CWE-20 | discharged | Every size and option is checked first; undefined codewords, bad padding and truncated fields reject the whole symbol. `bad_c40_is_rejected`, `upper_shift_padding_and_reserved`, `hostile_grids_and_options`, `module_grids`, `arbitrary_bytes_as_images`. |
| CWE-843 | excluded | Statically typed; no `unsafe`, `Any` or transmute. |
| CWE-704 | discharged | Narrowing casts are of values bounded by table sizes or field ranges (C40 value below 64,000, placement index below 17,424). `placement_uses_every_bit_of_every_codeword_exactly_once`, `codeword_streams`, `every_byte_value_and_digit_pairs`. |

Classes outside the registry, and one property:

| Class | Status | Evidence |
| --- | --- | --- |
| CWE-129 | discharged | Indices come from the validated size table; stream-driven reads use `get`. `module_grids`, `damaged_pictures`, `codeword_streams`. |
| CWE-617 | discharged | No `unwrap`, `expect`, `panic!` or `assert!` in this crate's code outside tests. `gf256` panics on division by zero; `reed-solomon` divides only by non-zero values. `damaged_codewords`, `codeword_streams`. |
| CWE-248 | discharged | Same evidence as CWE-617; every fuzz target counts a panic as a crash. `module_grids`. |
| CWE-770 | discharged | Same caps as CWE-400; `a_sheet_of_symbols_is_capped`. |
| CWE-835 | discharged | Loops advance an index or have a fixed pass count; placement ends for all 30 sizes. `every_size_is_consistent`, `worst_case_frames_stay_bounded`. |
| CWE-1284 | discharged | Width, height, stride, rows, cols and the symbol limit are range-checked. `hostile_dimensions_and_stride`, `hostile_grids_and_options`. |
| Wrong-read integrity | discharged | Frame match, quiet zone, Reed-Solomon with syndrome re-check, padding check, strict modes. `perfect_frames_around_garbage_read_as_nothing`, `reed_solomon_capacity`, `damaged_pictures`, `damaged_codewords`, `mutants_are_caught`. |

### Gaps

- No formal proof of any row.
- Fuzzing is seeded and mutation-based, not coverage-guided.
- The analyzer does not analyse `gf256` or `reed-solomon`. `gf256` uses
  `std::sync::OnceLock` (in functions this crate does not call), so although
  this crate is `no_std` source, the build links `std`.
- A wrong read is unlikely, not impossible. Damage far past capacity can reach
  another codeword: for random data in a 10x10 symbol about 1.7 in a million,
  12x12 about 5 in 100 million, much less for larger sizes, before the frame,
  padding and mode checks. A label format with its own check digit closes
  this.
- CPU time is bounded by the caps; the worst-case frames take under 0.2 s in
  release on a desktop, which no test asserts.
- Hostile clutter can use up the blob or sample limits and hide a real symbol
  (a missed read).
- Peak memory for a 16-megapixel frame is not asserted (about 150 MB by
  construction of the caps).

## Known limitations

- No inverted or dot-peen symbols.
- One projective transform per symbol: curved surfaces and lens distortion are
  not corrected, and inner alignment patterns are not used to do so.
- A symbol whose L finder is broken or covered is not located.

## Invariants

Each is a `check_property` test with a fixed seed and `num_tests > 0`.

| # | Invariant | Test |
| --- | --- | --- |
| P1 | An encoded payload reads back exactly from its module grid. | `random_payloads_round_trip_through_grids` |
| P2 | A printed, rotated symbol never reads as anything but its payload, and is read. | `random_payloads_round_trip_through_pictures` |
| P3 | Up to half the check codewords of damage is repaired exactly. | `p3_damage_within_capacity_is_repaired` |
| P4 | Arbitrary module damage yields the payload or an error, never another message. | `p4_damage_never_changes_the_message` |
| P5 | All eight orientations of a grid give the same message, with `mirrored` set for the four reflections. | `p5_orientation_does_not_change_the_message` |

Mutants that must fail: `mutants_are_caught` (P1: a dropped byte, a changed
payload, heavy damage) and `mutants_of_p3_to_p5_are_caught` (damage past
capacity; a claim that damage never stops a read; a decoder with mirrors turned
off). These change inputs, outputs or options. They are **not** source-level
mutations of the decoder.

## Verification status

| Rung | State |
| --- | --- |
| E0 capabilities | none declared; manifest, module and certificate checked in BUILD. `gf256` and `reed-solomon` are not analysed |
| E1 line coverage | 96.3% over `src/` (`symbol.rs` alone 89.5%); BUILD gates 95% on Linux (tarpaulin) |
| Branch coverage | 89.6% (353/394), below the 95% target, measured with the method in the `hnl-builder` README; **ungated** |
| E3 properties | P1 to P5 above |
| E4 fuzzing | seeded, semantic, black-box-uninstrumented; allocation budgets, no time budget |
| Hostile inputs | `tests/faults.rs`, `tests/fuzz.rs` |
| E5 formal proof | **not-yet-provable**: the decoder uses floating point, allocation and data-dependent loops that no proof front end here accepts; no proof was attempted per function |
| Assurance report (VER01) | not produced |

## Testing

```sh
cargo test -p data-matrix-decode --release
```

`tests/roundtrip.rs` (repository encoder, P1, P2), `tests/properties.rs` (P3 to
P5), `tests/ambiguity.rs`, `tests/modes.rs` (hand-built symbols),
`tests/faults.rs`, `tests/fuzz.rs`, `tests/previews.rs` (label images at
300 dpi, 0.5 mm modules).
