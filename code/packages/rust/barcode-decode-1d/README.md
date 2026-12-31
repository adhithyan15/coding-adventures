# barcode-decode-1d

Reads 1D barcodes from grayscale pixels: **Code 128** (sets A, B, C),
**EAN-13**, **UPC-A**, **EAN-8**, **Code 39**, **ITF** and **Codabar**.

It is the counterpart of the repository's encoders (`code128`, `ean-13`,
`upc-a`, `code39`, `itf`, `codabar`), so that our own software can read the
labels our own print stack produces. Specification:
[`barcode-decode-1d-v1.md`](../../../specs/barcode-decode-1d-v1.md).

`no_std + alloc`, `forbid(unsafe_code)`, no dependencies, no host access.

## Usage

```rust
use barcode_decode_1d::{decode_image, DecodeOptions, GrayImage};

let pixels = vec![255u8; 640 * 480]; // from a camera: 0 black, 255 white
let image = GrayImage { data: &pixels, width: 640, height: 480, stride: 640 };

for found in decode_image(image, &DecodeOptions::default())? {
    println!("{} {} {:?}", found.symbology.name(), found.text, found.bounds);
}
# Ok::<(), barcode_decode_1d::DecodeError>(())
```

`decode_scanline` reads a single row of samples; with one line there is nothing
to agree with, so prefer `decode_image`.

The API is flat on purpose (borrowed bytes and dimensions in, plain values and
`repr(u8)` enums out) so a C ABI shim can wrap it.

## How it works

```text
picture -> 25 rows + 25 columns -> local threshold -> run widths
        -> decoders (both directions) -> quiet zones + checksums
        -> at least 2 scanlines agree -> results
```

A wrong read is worse than no read: the camera will send another frame.

## Fault and degradation matrix

Every row is applied to all seven symbologies in `tests/faults.rs`. "Read"
means the exact payload and nothing else is required; "no misread" means the
result is the right payload or nothing.

| Input fault | Expected handling | Test |
| --- | --- | --- |
| Blur | read at 2 passes of a 3x3 binomial filter (4 px modules); no misread at any strength | `blur` |
| Sensor noise | read at sigma 20 grey levels; no misread up to 130 | `noise` |
| Low contrast | read with a 50-level range; rejected at 4 levels; no misread between | `low_contrast` |
| Uneven light | read with light falling to 30%; no misread down to 4% | `uneven_light` |
| Skew | read at 5 degrees (tall bars); no misread up to 60 | `skew` |
| Rotation 90/180/270 | read | `rotation` |
| Bar growth or shrink | read at 25% of a module; no misread up to 80% | `bar_growth` |
| Partial occlusion | read when a corner is covered; no misread for random blobs | `partial_occlusion` |
| Glare over the full height | no misread in the seeded cases; **misreads are possible, see the limits below** | `glare_over_the_full_height` |
| Missing quiet zone | rejected | `missing_quiet_zone` |
| Truncated code (out of frame) | rejected, at every cut point, either end | `truncated_code` |
| Two codes in one frame | both read, stacked or side by side | `two_codes_in_one_frame` |
| Mirrored image | read, flagged `reversed` | `mirrored_image` |
| Inverted (white on black) | not supported; no misread | `inverted_white_on_black` |
| Random noise | rejected | `random_noise` |
| Random barcode-like stripes | rejected (4,000 seeded trials) | `random_stripes` |
| Hostile dimensions / stride / options | typed `DecodeError`, no panic | `hostile_dimensions_and_stride`, `tests/fuzz.rs` |
| Step budget spent | `WorkLimitExceeded`; the next frame reads | `a_frame_that_spends_its_budget_says_so_and_the_next_one_reads` (`src/lib.rs`) |
| A bad frame before a good one | the good frame reads as before: there is no state | `no_state_leaks_between_frames` |

These are seeded samples, not proofs.

### Known limit: ITF

ITF has no mandatory check digit, and its stop pattern can appear inside data.
If something white covers the end of a symbol over its **whole height** at such
a point, the remainder is a perfectly formed shorter ITF symbol, and no decoder
can tell. If your labels end in a GS1 check digit (ITF-14 does), set
`require_itf_check_digit`; if you know the length, check it. For the same
reason short reads are ignored by default (`min_itf_digits = 6`).

Damage that spans **every scanline** can also turn an ITF symbol, like a Code
39 one, into wrong digits of the **same length**, so a length check does not
catch it: fuzzing saw this in about 1% of heavily damaged symbols. The
mitigation is `require_itf_check_digit`, for labels that carry a check digit.

Code 39 and Codabar have no checksum either; they rely on their framing
characters, quiet zones and scanline agreement.

### Known limit: full-height damage on checksummed symbologies

Damage that crosses **every scanline** can turn a Code 128, EAN or UPC symbol
into a different message that is still reported as `Verified`. All scanlines
see the same damage, so their agreement proves nothing, and only the check
character is left. A check makes such a misread less likely; it does not rule
it out. When two or more characters change, about 1 in 10 gets past the EAN and
UPC check digit and about 1 in 103 past Code 128's. In fuzzing this came to
about 1 in 9,000 damaged symbols each for Code 128 and EAN-13. One Code 128
case is kept as a test
(`full_height_damage_can_get_past_the_code128_check_character`). A caller that
knows which messages are possible (a price list, a length, a prefix) should
check the read against them.

## Limits

Images up to 8,192 pixels a side and 16 Mpixel; work grows with
`scanlines x line length`, with a fixed budget of character-matching steps.
The budget is a backstop: no picture of an accepted size is known to spend it.

## Invariants

Each is a `check_property` test with a fixed seed and `num_tests > 0`.

| # | Invariant | Test | Mutant that must fail |
| --- | --- | --- | --- |
| P1 | A printed, degraded label reads exactly once, as its payload, for each of the seven symbologies. | `tests/roundtrip.rs` | `a_broken_decoder_is_caught` (drops a character) |
| P2 | In the seeded sample, damage to a checksummed label produces no other message of that symbology. This is not a guarantee: see the limit on full-height damage. | `p2_damage_never_produces_another_message` | `p2_mutant_damage_is_strong_enough_to_stop_reads` |
| P3 | Quarter turns and mirroring keep the message and report orientation and direction. | `p3_turning_or_mirroring_keeps_the_message` | the column pass turned off |
| P4 | Random stripes read as nothing. | `p4_random_stripes_read_as_nothing` | `min_itf_digits = 2` |
| P5 | A picture too thin for two independent scanlines reads as nothing. | `p5_a_thin_picture_cannot_agree_with_itself` | `min_confirmations = 1` |

P2 to P5 are in `tests/properties.rs`. The mutants of P3 to P5 switch off a
rule of the real pipeline through its options; those of P1 and P2 change the
output or strengthen the claim. None is a source-level mutation.

## Verification status

| Rung | State |
| --- | --- |
| E0 capabilities | none declared; manifest, module and certificate checked in BUILD |
| E1 line coverage | 97.7% over `src/` without test-only modules; BUILD gates 95% on Linux (tarpaulin) |
| Branch coverage | 93.5% (245/262), below the 95% target, measured with the method in the `hnl-builder` README; **ungated** |
| E3 properties | P1 to P5 above |
| E4 fuzzing | seeded, semantic, black-box-uninstrumented; allocation and step budgets, **no time budget**, so no timeout outcome |
| Hostile inputs | `src/hostile.rs`, `tests/faults.rs` |
| E5 formal proof | **not-yet-provable**: allocation and data-dependent loops over pictures are outside what the proof front ends here accept; no per-helper proof was attempted |
| Assurance report (VER01) | not produced |

## Weaknesses

[WEAKNESS_MATRIX.md](WEAKNESS_MATRIX.md) accounts for every class in the
repository's weakness registry, with the evidence and the known gaps.

## Testing

```sh
cargo test -p barcode-decode-1d --release
```

Unit tests, round-trip properties (repository encoder, simulated print and
camera, decoder) including a mutant that must be caught, the fault matrix,
fuzzing with an allocation budget, and real label previews from the print
stack (`tests/fixtures/`).
