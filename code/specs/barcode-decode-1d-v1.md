# Barcode decode 1D v1

## Status and authority

This specification defines the **decoder** side of the 1D barcode track: the
Rust crate `barcode-decode-1d`. The encoder contract stays in
[barcode-symbologies-v1.md](barcode-symbologies-v1.md), which is encoder-only;
nothing here changes it. [barcodes.md](barcodes.md) lists the symbology specs.

The purpose is that a program built from this repository (first consumer: a
small phone app, through a C ABI shim) can read the labels this repository's
print stack produces, without any third-party or host barcode library.

## Boundary

The decoder is a pure function of its arguments. It is `no_std + alloc`,
forbids `unsafe`, and needs no filesystem, network, clock, randomness,
environment or device capability. Image capture and image file formats are the
caller's job.

## Input

- A **grayscale image**: `data: &[u8]`, `width`, `height`, and row `stride` in
  bytes (`stride >= width`). `0` is black, `255` is white. The buffer must hold
  at least `(height - 1) * stride + width` bytes.
- Or a **single scanline**: `&[u8]`.

Barcodes are dark on light. Inverted codes are out of scope.

## Output

A list of decoded symbols, at most 16 per call. Each has:

| Field | Meaning |
| --- | --- |
| `symbology` | Code 128, EAN-13, UPC-A, EAN-8, Code 39, ITF or Codabar |
| `text` | payload, normalised as below |
| `check` | `Verified`, `ConsistentOptional` or `Unchecked` |
| `orientation` | `Horizontal` (read along rows) or `Vertical` (along columns) |
| `reversed` | read right-to-left or bottom-to-top |
| `gs1` | Code 128 with FNC1 in first position |
| `bounds` | pixel rectangle covering the confirming scanline segments |
| `confirmations` | number of agreeing scanlines that share no pixels |

Text normalisation:

- **Code 128**: the data characters of code sets A, B and C (with Shift and set
  switches), without start, check or stop. A non-leading FNC1 becomes U+001D.
  Symbols using FNC2, FNC3 or FNC4 are rejected (not reported).
- **EAN-13 / EAN-8**: all digits including the check digit.
- **UPC-A**: an EAN-13 whose first digit is 0 is reported as UPC-A with the 12
  remaining digits, when UPC-A is enabled; otherwise as EAN-13.
- **Code 39**: data characters without the `*` delimiters. Full-ASCII
  extension pairs are not interpreted.
- **Codabar**: including the start and stop guard letters (`A40156B`), which
  matches the encoder's normalised form.
- **ITF**: the digits.

Check status: EAN, UPC and Code 128 are reported only when the mandatory
checksum is right (`Verified`). Code 39 and ITF have an optional check
character; if the last character happens to satisfy it (mod 43, or GS1 mod 10)
the status is `ConsistentOptional`, which is **not** proof that the label
carries a check digit. Otherwise `Unchecked`.

## Pipeline

1. **Scanlines.** `scanlines` rows (default 25, at most 64) spread evenly over
   the height; then, unless disabled, the same number of columns (the rotated
   pass). Each sample is the average of up to 5 pixels perpendicular to the
   scan direction, which suppresses noise and tolerates a few degrees of skew.
2. **Local adaptive threshold.** For each sample, the minimum and maximum in a
   sliding window; the threshold is their midpoint. A window whose contrast is
   small compared with the line's overall contrast is paper. Several window
   radii are tried, on the raw samples, on sharpened samples and on smoothed
   ones.
3. **Run lengths** with sub-pixel edge positions (1/256 px) by linear
   interpolation at the threshold crossing.
4. **Width normalisation.**
   - Module symbologies (Code 128, EAN, UPC): print growth (bars grow, spaces
     shrink) is estimated from known start or guard patterns and subtracted;
     the module width is re-estimated per character.
   - Two-width symbologies (Code 39, Codabar, ITF): bars and spaces are
     classified narrow/wide separately, so uniform growth cancels.
5. **Decoders**, tried at every bar, in both directions.
6. **Quiet zones.** Paper on both sides, inside the image, of at least 5
   modules (Code 128, EAN, UPC), 5 narrow elements (Code 39, Codabar) or 6
   narrow elements (ITF). These are deliberately more forgiving than the print
   requirement (about 10), which encoders must still honour.
7. **Agreement.** A symbol is reported only if at least `min_confirmations`
   (default 2) independent scanlines decode the same symbology and text in
   overlapping positions. Two scanlines are independent only if the bands of
   pixels they average (step 1) are disjoint, so a picture fewer than six
   pixels across the bars cannot confirm anything. Where reported symbols overlap, the one with more
   confirmations wins.

The single-scanline entry point cannot apply step 7; it reports
`confirmations = 1` and is correspondingly less protected against misreads.

## Limits and errors

| Name | Value |
| --- | ---: |
| width or height | 8,192 |
| pixels (`width * height`) | 16,777,216 |
| stride | 65,536 |
| scanlines per direction | 64 |
| symbol characters per symbol (digit pairs for ITF; Code 128 set C so returns up to 160 digits) | 80 |
| results per call | 16 |
| character-match steps per call | 600,000 |

Work is proportional to `scanlines x line length`, not to image area, and the
step budget caps adversarial inputs. Errors are typed, payload-free values:
`EmptyImage`, `DimensionTooLarge`, `StrideTooSmall`, `BufferTooSmall`,
`InvalidOptions`, `WorkLimitExceeded` (budget spent with nothing to report).
The step budget is a backstop: the dimension and scanline limits keep the
amount of character data a frame can hold below it, so no picture of an
accepted size is known to reach it. It is tested with a smaller budget injected
below the public API.

Options: enabled symbology set, `scanlines`, `min_confirmations`,
`scan_vertical`, `min_itf_digits` (default 6, even: random stripes can form a short valid ITF) and
`require_itf_check_digit` (default off).

An ITF read that is a piece of a longer ITF read at the same place on any
scanline is dropped.

## Known limitations

- ITF has no mandatory check digit and its stop pattern (wide, narrow, narrow)
  can occur inside data. A code cut short by the image edge is rejected by the
  quiet-zone rule. One covered with white over part of its height is rejected
  by the longer-read rule above, but one covered over its **whole height** at
  exactly such a point reads as a shorter number. Callers whose labels carry a
  check digit should set `require_itf_check_digit`; callers that know their
  length should check it.
- Damage that spans **every scanline** can make ITF, like Code 39, return
  wrong digits of the **same length**, which a length check cannot catch.
  Fuzzing saw this in about 1% of heavily damaged symbols. The mitigation is
  `require_itf_check_digit`, for labels that carry a check digit.
- Damage that spans **every scanline** can make Code 128, EAN and UPC report a
  different message as verified, because only the check character is left to
  catch it. A check reduces such misreads but does not eliminate them: given
  two or more changed characters, about 1 in 10 passes the EAN and UPC check
  digit and 1 in 103 Code 128's. Fuzzing saw about 1 in 9,000 damaged symbols
  each for Code 128 and EAN-13.
- Code 39 and Codabar have no checksum; a damaged character can in principle
  become a different valid one on two scanlines that cross the same damage.
- Skew beyond a few degrees needs the bars to be tall enough that one row still
  crosses the whole code; there is no arbitrary-angle search.
- No inverted (light-on-dark) codes, no perspective rectification, no GS1
  DataBar, no add-on supplements.

## Verification

Unit tests per symbology (tables checked against the repository encoders);
round-trip properties (random payload, repository encoder, rendering, then
degradation: blur, noise, low contrast, lighting gradient, skew, bar growth);
negative properties (noise, stripes and truncated codes give nothing); a
mutant that must be caught; fuzzing over arbitrary bytes with no panic and
bounded allocation and steps (no time budget); and decoding of real label previews from the print stack.
