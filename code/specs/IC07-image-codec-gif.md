# IC07 — GIF Image Codec

**Specification version**: 0.1  
**Status**: Draft  
**Depends on**: CMP03 (LZW compression, `code/specs/CMP03-lzw.md`)

---

## 1. Overview

GIF (Graphics Interchange Format) is a royalty-free, widely-used raster image
format developed by CompuServe in 1987. The LZW patents (Unisys/Sperry) fully
expired in 2003 (US) and 2004 (worldwide), making GIF completely free to implement.

GIF key properties:
- **Color model**: indexed color, up to 256 palette entries per image
- **Bit depth**: 1, 2, 3, 4, 5, 6, 7, or 8 bits per pixel (always ≤ 8)
- **Compression**: GIF-variant LZW (LSB-first, variable-width codes, configurable minimum code size)
- **Transparency**: one palette index can be designated transparent (GIF89a)
- **Animation**: multiple frames with per-frame delay and disposal (GIF89a)
- **Interlacing**: optional 4-pass scan-line ordering for progressive display

Two versions:
- **GIF87a** (1987): Core format — header, color table, image data.
- **GIF89a** (1989): Adds extensions — transparency, animation, comments.

This spec covers:
- Phase 1: **Decode** GIF87a and GIF89a, including transparency; return first frame for animated GIFs.
- Phase 1: **Encode** static GIF87a (no animation) with up to 256 colors.

---

## 2. File Layout

A GIF file has the following top-level structure:

```
Header                  6 bytes
Logical Screen Descriptor  7 bytes
[Global Color Table]     0 or 3·N bytes  (N = 2^(size+1))
{Block}*                 zero or more blocks
Trailer                  1 byte (0x3B)
```

Blocks appear in sequence until the Trailer. Each block is identified by its
first byte (the **introducer**):

| Introducer | Block type |
|------------|-----------|
| `0x2C` | Image Descriptor (followed by image data) |
| `0x21` | Extension (followed by a 1-byte label) |
| `0x3B` | Trailer — end of file |

---

## 3. Header

```
Signature: 3 bytes  "GIF"
Version:   3 bytes  "87a" or "89a"
```

Total: 6 bytes. A decoder must accept both `GIF87a` and `GIF89a`. Any other
signature byte at offset 0-5 is an error.

---

## 4. Logical Screen Descriptor (LSD)

Immediately following the Header, 7 bytes:

```
canvas_width:   u16 LE   (pixels)
canvas_height:  u16 LE   (pixels)
packed:         u8
  bit 7:        global_color_table_flag  (1 = GCT present)
  bits 4-6:     color_resolution         (unused by most decoders)
  bit 3:        sort_flag                (1 = GCT sorted by importance)
  bits 0-2:     size_of_gct              (see below)
background_color_index: u8   (palette index for background; ignored if no GCT)
pixel_aspect_ratio:     u8   (0 = unspecified; else ratio = (N + 15) / 64)
```

`size_of_gct`: if `global_color_table_flag = 1`, the GCT contains
`2^(size_of_gct + 1)` color entries (range 2 to 256).

---

## 5. Color Tables

### 5.1 Global Color Table (GCT)

Follows the LSD if `global_color_table_flag = 1`. Size: `3 · 2^(size_of_gct + 1)` bytes.
Each entry is 3 bytes: `R, G, B` (unsigned 8-bit values).

The GCT applies to all images in the file that do not have a Local Color Table.

### 5.2 Local Color Table (LCT)

Each Image Descriptor may specify a Local Color Table (see Section 6). The LCT
overrides the GCT for that image only.

### 5.3 Palette to RGBA conversion

When decoding to an RGBA pixel buffer:
- Palette entry `i` produces `(R[i], G[i], B[i], 255)` (fully opaque)
- If a Graphic Control Extension sets the transparent index to `t`, then
  pixel with palette index `t` produces `(R[t], G[t], B[t], 0)` (fully transparent)
- All other pixels are fully opaque
- An index the table does not have, including every index when there is
  neither a local nor a global table, produces `(0, 0, 0, 255)`, opaque black.
  The transparent index stays transparent wherever it points.

The last rule follows what browsers render. Chromium decodes GIF with Skia's
`SkWuffsCodec`, and Wuffs (`std/gif/decode_gif.wuffs`) sets every palette
slot the file does not define to opaque black; it does not enable
`QUIRK_REJECT_EMPTY_PALETTE`. Pillow 13.0.0 gives the same pixel, and
Pillow and giflib 5.2.2 accept both files. Firefox (`nsGIFDecoder2`) differs:
it masks the index to the table's bit depth (widened, when needed, to cover
the transparent index), so without that widening it wraps to an earlier entry.
We follow Chromium.

---

## 6. Image Descriptor

An image block starts with the `0x2C` introducer byte, followed by:

```
left:   u16 LE   (pixel offset from canvas left)
top:    u16 LE   (pixel offset from canvas top)
width:  u16 LE   (image width in pixels)
height: u16 LE   (image height in pixels)
packed: u8
  bit 7: local_color_table_flag   (1 = LCT present)
  bit 6: interlace_flag           (1 = image is interlaced)
  bit 5: sort_flag
  bits 3-4: reserved
  bits 0-2: size_of_lct           (same formula as GCT: 2^(n+1) entries)
```

If `local_color_table_flag = 1`, the LCT immediately follows (before image data).

---

## 7. GIF LZW Compression

GIF uses a specific variant of LZW that differs from the CMP03 baseline in
several ways. Implementors must use this GIF-specific LZW, not the generic
CMP03 encoding.

### 7.1 Minimum code size

The first byte of the image data section is `lzw_minimum_code_size` (range 2-8).

For a 256-color image, `lzw_minimum_code_size = 8`.
For a 4-color image,  `lzw_minimum_code_size = 2`.
For a 2-color image,  `lzw_minimum_code_size = 2` (minimum is always 2).

### 7.2 Control codes

```
CLEAR_CODE = 2^lzw_minimum_code_size
EOI_CODE   = CLEAR_CODE + 1
first_dynamic_code = EOI_CODE + 1
```

Initial code width = `lzw_minimum_code_size + 1` bits.

### 7.3 Code table

The code table is pre-initialized with `CLEAR_CODE` single-byte entries:
- Code 0 → byte value 0
- Code 1 → byte value 1
- …
- Code `CLEAR_CODE - 1` → byte value `CLEAR_CODE - 1`
- Code `CLEAR_CODE` → CLEAR (reset)
- Code `EOI_CODE` → End of information

After initialization, the next available code is `first_dynamic_code`.

### 7.4 Code width

GIF89a (Appendix F) starts at `lzw_minimum_code_size + 1` bits and adds one
bit as soon as the table reaches a size the current width cannot express,
up to a maximum of 12 bits. The **decoder's** table defines the width, because
both sides must agree on the width of every code in the stream.

Let `next_code` be the decoder's next free table slot *before* it reads a code.
Then that code is

```
width = min(12, bit_length(next_code))
```

wide. Equivalently: after adding an entry, when `next_code` reaches
`1 << code_size` and `code_size < 12`, increment `code_size`.

Count the codes after a CLEAR from `k = 1` (the first literal). The decoder
adds no entry for `k = 1` and one entry for each later code, so before reading
code `k` its `next_code` is `first_dynamic_code + max(0, k - 2)`, capped at
4096. The same formula gives the width of the CLEAR or EOI that ends the run.

For `lzw_minimum_code_size = 2` (`first_dynamic_code = 6`):

| k (code after CLEAR) | 1 | 2 | 3 | 4 | 5 | ... | 11 | 12 |
|----------------------|---|---|---|---|---|-----|----|----|
| `next_code` before   | 6 | 6 | 7 | 8 | 9 | ... | 15 | 16 |
| width in bits        | 3 | 3 | 3 | 4 | 4 | ... | 4  | 5  |

**The encoder is one entry ahead.** It adds an entry right after emitting a
code, but the decoder can only add the matching entry after reading the *next*
code. So the encoder widens when *its own* `next_code` **exceeds**
`1 << code_size`, not when it reaches it.

There is one catch at the end of the stream. The last data code adds no entry
in the encoder, yet the decoder still adds one when it reads it (unless it was
the only code since CLEAR). Before writing EOI the encoder must therefore widen
if its `next_code >= 1 << code_size` (and `code_size < 12`).

**Table full.** The table holds 4096 entries (codes 0..4095). Once
`next_code = 4096` the decoder adds nothing more and keeps reading 12-bit
codes until it sees CLEAR or EOI; an encoder may keep using a full table
("deferred clear code"), so a decoder must accept that. This package's encoder
does not defer: at its next mismatch it emits the pending code and then CLEAR,
both 12 bits wide, and starts over.

### 7.5 Encoder algorithm

```
Initialize code table (CLEAR_CODE single-byte entries)
code_size = lzw_minimum_code_size + 1
next_code = first_dynamic_code
Emit CLEAR_CODE

current_prefix = empty
For each pixel p in the input:
  If current_prefix is empty:
    current_prefix = {p}
  Else if (current_prefix + p) is in the code table:
    current_prefix = (current_prefix + p)
  Else:
    Emit code for current_prefix
    If next_code < 4096:
      Add (current_prefix + p) to the table at next_code
      next_code += 1
      If next_code > (1 << code_size) and code_size < 12:
        code_size += 1
    Else:                                  # table full
      Emit CLEAR_CODE
      Reset code table, next_code and code_size
    current_prefix = {p}

If current_prefix is not empty:
  Emit code for current_prefix
  If next_code >= (1 << code_size) and code_size < 12:
    code_size += 1                         # for EOI
Emit EOI_CODE
```

### 7.5.1 Decoder algorithm

```
Initialize code table (CLEAR_CODE single-byte entries)
code_size = lzw_minimum_code_size + 1
next_code = first_dynamic_code

Read first code; must be CLEAR_CODE
prev_code = none

Loop:
  Read code (code_size bits)
  If code == EOI_CODE: stop
  If code == CLEAR_CODE:
    Reset code table, next_code and code_size
    prev_code = none
    Continue
  If prev_code is none:                    # first code of a run
    code must be a literal (< CLEAR_CODE)
    Output code_table[code]
    prev_code = code
    Continue

  If code < next_code:
    entry = code_table[code]
  Else if code == next_code:
    entry = code_table[prev_code] + [first byte of code_table[prev_code]]
  Else:
    Error: invalid code

  Output entry
  If next_code < 4096:
    code_table[next_code] = code_table[prev_code] + [entry[0]]
    next_code += 1
    If next_code == (1 << code_size) and code_size < 12:
      code_size += 1
  prev_code = code
```

A code is read only when all of its bits are present. The bits left over at
the end of the data are ignored, never padded into a code, so a truncated
stream cannot yield pixels that are not in the file. A stream that stops
without EOI is still accepted if it has filled the image.

A CLEAR may follow a CLEAR (at the start of the stream or later). It resets the
already empty table and outputs nothing; Pillow and giflib accept such streams.
The first code that is not CLEAR or EOI must be a literal.

### 7.6 Bit packing

GIF LZW uses **LSB-first** bit packing within each byte. This is the same
convention as the `lzw` crate (CMP03). Codes are packed continuously across
byte boundaries.

### 7.7 Sub-blocks

GIF image data is stored in **sub-blocks**. Each sub-block is:
```
length: u8       (1-255 bytes of data; 0 = terminator)
data:   [u8; length]
```

The decoder reads sub-blocks one at a time, concatenating data bytes into a
flat byte stream for the LZW decoder. A zero-length sub-block terminates the
image data.

---

## 8. Extension Blocks (GIF89a)

Extensions start with `0x21` (Extension Introducer) followed by a 1-byte
label identifying the extension type.

### 8.1 Graphic Control Extension (label: `0xF9`)

Appears immediately before an Image Descriptor (or Plain Text Extension).
Provides transparency and animation timing for the following image.

```
0x21 0xF9 0x04   (fixed header: introducer, label, block size)
packed: u8
  bits 5-7: reserved (must be 0)
  bits 2-4: disposal_method (see below)
  bit 1:    user_input_flag  (wait for user input before advancing; rare)
  bit 0:    transparent_color_flag  (1 = transparent index is valid)
delay_time:                u16 LE   (centiseconds between frames; 0 = no delay)
transparent_color_index:   u8
0x00   (block terminator)
```

**Disposal methods**:
| Value | Meaning |
|-------|---------|
| 0 | Not specified (leave in place) |
| 1 | Do not dispose (accumulate frames) |
| 2 | Restore to background color |
| 3 | Restore to previous state |

### 8.2 Application Extension (label: `0xFF`)

Used by Netscape to add loop count for animated GIFs:

```
0x21 0xFF 0x0B   (11-byte application block header)
application_id:      8 bytes ASCII   "NETSCAPE"
authentication_code: 3 bytes ASCII   "2.0"
[sub-blocks]

Sub-block for loop count:
  0x03 0x01 loop_count_lo loop_count_hi
  (loop_count: u16 LE; 0 = loop forever)
```

### 8.3 Comment Extension (label: `0xFE`)

Arbitrary text comment. Contains one or more sub-blocks of UTF-8 text.
The decoder may ignore the content.

### 8.4 Plain Text Extension (label: `0x01`)

Rarely used text rendering extension. May be silently skipped by the decoder.

### 8.5 Unknown extensions

Extensions with unrecognized labels must be silently skipped by reading
and discarding all sub-blocks until a zero-length terminator is found.

---

## 9. Interlacing

When `interlace_flag = 1`, the decompressed pixel data is in interlaced order.
The 4-pass de-interlace mapping:

| Pass | Starting row | Row step |
|------|-------------|----------|
| 1 | 0 | 8 |
| 2 | 4 | 8 |
| 3 | 2 | 4 |
| 4 | 1 | 2 |

To de-interlace: create a flat output buffer of `width × height` pixels.
For each pass `p` with start `s` and step `t`:
- Row numbers in the decompressed pixel stream: s, s+t, s+2t, …
- Write each output row to the appropriate position in the output buffer

The encoder (Phase 1) always writes non-interlaced images.

---

## 10. Animation (GIF89a)

A GIF file may contain multiple Image Descriptor blocks, each preceded by an
optional Graphic Control Extension. Each image is one animation **frame**.

For Phase 1 (decode):
- **Static GIF**: Only one Image Descriptor → decode normally.
- **Animated GIF**: More than one Image Descriptor → return an error:
  `"GIF: animated GIF not supported (multiple frames detected)"`

Phase 2 (future): add `decode_gif_animated()` returning `Vec<(PixelContainer, Duration)>`.

---

## 11. API

```rust
pub const MAX_PIXELS: usize = 4096 * 4096;   // decoder only: frame and canvas
pub const MAX_DIMENSION: u32 = 65535;        // GIF's 16-bit sides
pub const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;

/// Every value is legal; 0 refuses everything.
pub struct DecodeLimits { pub max_input_bytes: usize, pub max_pixels: usize }

pub fn try_decode_gif_with_limits(bytes: &[u8], limits: &DecodeLimits)
    -> Result<PixelContainer, GifDecodeError>;
/// Also the work done: LZW codes read, and quantizer pixel visits.
pub fn try_decode_gif_counting(bytes: &[u8], limits: &DecodeLimits)
    -> Result<(PixelContainer, u64), GifDecodeError>;
pub fn try_encode_gif_counting(pixels: &PixelContainer)
    -> Result<(Vec<u8>, u64), GifEncodeError>;

/// A static GIF87a, or GIF89a when a pixel has alpha < 128.
pub fn try_encode_gif(pixels: &PixelContainer) -> Result<Vec<u8>, GifEncodeError>;

/// The first (only) frame, composed onto the canvas, as RGBA8.
pub fn try_decode_gif(bytes: &[u8]) -> Result<PixelContainer, GifDecodeError>;

/// Older signatures, delegating to the two above. `encode_gif` yields an
/// empty `Vec` (not a GIF file) for a refused image and loses the reason;
/// `decode_gif` gives the error's `Display` text.
pub fn encode_gif(pixels: &PixelContainer) -> Vec<u8>;
pub fn decode_gif(bytes: &[u8]) -> Result<PixelContainer, String>;

/// `ImageCodec` behaves as the two older functions: the trait has no encode
/// error channel, which is a defect of the trait (#23333), not fixed here.
pub struct GifCodec;
```

### 11.0 Canvas and strictness

* The canvas is `max(screen, left + width)` by `max(screen, top + height)`,
  as browsers and Pillow do. Pixels outside the frame are transparent.
  Both the frame and the canvas are limited to `MAX_PIXELS`, checked before
  any allocation.
* A frame with width or height 0 is refused (Pillow 13.0.0 and giflib 5.2.2
  refuse it too).
* A palette index past the color table is opaque black (§5.3).
* A Graphic Control Extension is exactly one 4-byte block and a terminator
  (§8.1), as in Chromium (Wuffs `decode_gc` reports "bad graphic control"
  otherwise). Others are looser: Firefox skips an empty one and ignores bytes
  past the fourth; Pillow 13.0.0 and giflib 5.2.2 accept a 5-byte block, and
  giflib a 3-byte one. We follow Chromium.

Files that two decoders could read differently (CWE-436), checked against
Wuffs `std/gif/decode_gif.wuffs`, which Chromium decodes GIF with:

| In the file | This decoder | Wuffs |
|-------------|--------------|-------|
| bytes after the trailer | ignored | ignored |
| two Graphic Controls before the image | the later one counts | the same |
| Graphic Control, Plain Text, image | the control applies to the image | the same |
| local color table shorter than the global one | missing slots are opaque black | the same |
| a second image | `Animated` (§10) | animates it |
| an introducer other than `0x21`, `0x2C`, `0x3B` | `UnknownBlock` | ends the file |

The last two differ on purpose: this decoder refuses, and never shows a
different picture.

### 11.1 Encoder algorithm (Phase 1)

For the encoder, a simple palette quantization is acceptable in Phase 1:

1. Collect all distinct ARGB values in the input.
2. If `count <= 256`: use the exact set as the palette (no quantization needed).
3. If `count > 256`: use **median-cut** with 256 buckets, or fall back to
   a simple uniform quantization of the RGB cube. For Phase 1 a simple
   approach is acceptable; quality can be improved later.
4. Find the smallest `lzw_minimum_code_size` such that `2^n >= palette_size`
   (minimum 2).
5. Map each transparent pixel to the reserved transparent slot, and each
   opaque pixel to its closest **opaque** palette entry (never that slot).
6. Write GIF header, LSD, GCT, optional GCE (if any fully transparent pixel),
   Image Descriptor, LZW data, Trailer.

### 11.2 Error cases

`try_encode_gif`, checked in this order:

| `GifEncodeError` | Condition |
|------------------|-----------|
| `ZeroDimension` | width or height is 0 |
| `DimensionTooLarge` | width or height over 65535 |
| `DataLength` | `data.len() != width * height * 4` (compared as `u64`) |
| `OutOfMemory` | a working or output buffer is refused |
| `Internal` | an invariant of the encoder did not hold |

The encoder refuses only what GIF cannot hold. `MAX_PIXELS` is the decoder's
budget against hostile files and is not applied: the caller already holds the
pixels, and older callers of `encode_gif` rely on large images being written.
So the encoder can produce a valid GIF that `try_decode_gif` declines.

`OutOfMemory` and `Internal` come after these: the allocator refused a buffer
whose size follows the image (`try_reserve`; only the palette, the median-cut
bucket list of at most 256 entries and the code tables, whose bounds are
fixed, are allocated infallibly), or a check inside
the encoder did not hold, which is a bug in it. The decoder has `Internal`
with the same meaning.

**Encoder memory.** Peak working heap, output included, is at most
`3 * data.len() + 256 KiB` (`tests/cwe_heap_encode.rs` measures it).

`try_decode_gif`:

| `GifDecodeError` | Condition |
|------------------|-----------|
| `InputTooLarge` | longer than `max_input_bytes`, checked first |
| `OutOfMemory` | the allocator refused a buffer (`try_reserve`); no abort |
| `Internal` | an invariant of the decoder did not hold (a bug, not the input) |
| `TooShort` | fewer than 6 bytes |
| `NotGif` / `UnknownVersion` | bad signature or version |
| `TruncatedHeader` | Logical Screen Descriptor cut off |
| `UnexpectedEnd` | a table, block or sub-block runs past the data, or no trailer |
| `GraphicControl` | malformed Graphic Control Extension |
| `Animated` | a second image |
| `ZeroDimension` | frame with no pixels |
| `TooManyPixels` | frame or canvas over `max_pixels` |
| `ShortImage` | data ends before the image is full |
| `Lzw` | invalid code size, first code or code, or too many pixels |
| `UnknownBlock` | introducer other than `0x21`, `0x2C`, `0x3B` |
| `NoImage` | trailer before any image |

The formal contract is [image-codec-gif.warrant](image-codec-gif.warrant).
The weakness classes and their exploit tests are declared in
[image-codec-gif.hardening.json](image-codec-gif.hardening.json).

---

## 12. Crate Layout

```
image-codec-gif/
  Cargo.toml      (deps: pixel-container, paint-instructions; no lzw dep — GIF LZW inline)
  BUILD
  README.md
  CHANGELOG.d/
  src/
    lib.rs          GifCodec, encode_gif, decode_gif, VERSION, limits
    lzw.rs          GIF-variant LZW encoder + decoder (NOT the generic CMP03 crate)
    error.rs        GifEncodeError, GifDecodeError, LzwError
    decoder.rs      GIF file parser: header, LSD, GCT, blocks, extensions, image data
    encoder.rs      GIF file writer: header, LSD, GCT, GCE (if transparent), image data
```

> **Why not reuse the `lzw` crate?**
> The CMP03 `lzw` crate uses a fixed 9-bit initial code size and CLEAR_CODE=256,
> hardcoded to the CMP03 wire format (with a 4-byte length prefix). GIF requires
> variable minimum code sizes (2-8 bits) and CLEAR_CODE = 2^mcs. Rather than
> complicate the CMP03 API, the GIF-specific LZW lives in `lzw.rs` within this
> crate.

---

## 13. Test Plan

| Test | Description |
|------|-------------|
| `decode_1x1_red` | Minimal GIF: 1×1 red pixel, GIF87a |
| `decode_2x2_4color` | 2×2 image using 4 palette entries |
| `decode_transparent_pixel` | GIF89a with one transparent pixel; alpha=0 |
| `round_trip_solid_color` | Encode 4×4 solid blue → decode → pixel-exact |
| `round_trip_gradient` | Encode 8×8 gradient → decode → pixel-exact |
| `round_trip_256_colors` | Exactly 256 distinct colors; no quantization needed |
| `decode_interlaced` | Interlaced GIF; verify de-interlaced output matches non-interlaced |
| `decode_with_comments` | GIF89a with Comment Extension; must not error |
| `decode_with_app_extension` | Netscape loop extension present; must decode frame |
| `decode_animated_error` | Animated GIF → Err with descriptive message |
| `decode_gif89a_version` | GIF89a header accepted |
| `decode_gif87a_version` | GIF87a header accepted |
| `decode_bad_magic` | "PNG" header → descriptive Err |
| `decode_truncated` | Data cut off in middle of image → Err |
| `lzw_encode_decode_simple` | LZW round-trip for small sequences |
| `lzw_code_size_grows` | Verify code width grows at correct threshold |
| `lzw_width_reference` | Property: every code's width equals the §7.4 formula (mcs 2..8, CLEAR, table full) |
| `interop_decode_fixtures` | Streams from independent encoders crossing 9, 10, 11, 12 bits and table-full decode exactly |
| `interop_encoder_output` | Encoder output is read exactly by independent decoders over the same range |
| `lzw_clear_code_resets` | CLEAR_CODE mid-stream resets and continues correctly |
| `palette_exact_256` | 256 distinct colors → exact palette, no quantization |
| `palette_overflow_quantizes` | >256 colors → quantization applied, round-trip close |

Target coverage: ≥95% on all non-stub code paths.

---

## 14. Relationship to Other Packages

| Dependency | Role |
|------------|------|
| pixel-container | RGBA pixel buffer |
| paint-instructions | `ImageCodec` trait |
| CMP03 (lzw crate) | Conceptually related, but GIF LZW is implemented inline |
| IC00-IC06 | Sibling image codecs (BMP, JPEG, PPM, QOI, WebP, JXL) |

---

## 15. Historical Context and Teaching Notes

### Why LZW?

CompuServe chose LZW for GIF in 1987 because it was the state of the art for
dictionary compression. LZW requires no pre-analysis of the data (unlike Huffman
which needs a frequency count pass) — it builds its dictionary on the fly, making
it suitable for streaming use.

### The Patent Problem

In 1994, Unisys announced it would enforce a software patent on LZW. This caused
a major controversy — millions of existing GIF files became legally encumbered.
The PNG format was developed as a royalty-free alternative. By 2004, all GIF/LZW
patents had expired worldwide, making GIF royalty-free again.

### Why is GIF still used?

Despite PNG's superior lossless compression and APNG/WebP's better animation,
GIF has near-universal browser support and strong cultural momentum (internet memes,
reaction GIFs). Many tools and platforms still use GIF for animation.

### Compression quality

GIF's LZW compression is significantly worse than DEFLATE (PNG) or even early
Huffman coding because it doesn't have a second-pass entropy coder. LZW alone
achieves roughly 30-60% size reduction on typical indexed images vs. raw, while
PNG achieves 60-80%.

### The 256-color limit

GIF's hard limit of 256 colors per frame comes from the 8-bit palette index.
This was a significant limitation even in 1987 when 24-bit color displays were
rare. The "GIF dithering" aesthetic (visible color banding) became a characteristic
look of early web images.

For animated GIFs, each frame can have its own Local Color Table, allowing a
wider effective color range across frames — though each frame is still limited
to 256 simultaneous colors.
