# IC04 — `image-codec-jpeg`: Baseline JPEG Encoder/Decoder

## Overview

JPEG (Joint Photographic Experts Group) is the world's most widely deployed
image format, introduced in 1992 and named after the committee that standardised
it (ISO/IEC 10918-1 / ITU-T T.81). Almost every photograph you have ever seen
on a website, in a text message, or on a digital camera memory card is a JPEG.

JPEG achieves its compression through a pipeline of mathematically elegant
transforms. Unlike BMP (raw pixels) or QOI (lossless delta coding), JPEG is
**lossy** — it throws away information that the human visual system is unlikely
to notice. The key insight is that the eye is far more sensitive to changes in
brightness (luminance) than to changes in colour (chrominance), and far more
sensitive to low-frequency spatial variation (gradual shading) than to
high-frequency detail (sharp edges at the pixel level).

This crate implements **baseline JPEG** (the most common and universally
compatible profile), wrapped in a **JFIF** (JPEG File Interchange Format)
container. This is what every major application produces when it "saves as JPEG".

### Key properties

| Property | Value |
|----------|-------|
| File extensions | `.jpg`, `.jpeg` |
| MIME type | `image/jpeg` |
| Compression | Lossy (DCT-based) |
| Colour model | YCbCr (BT.601 coefficients) |
| Chroma sampling | encode: 4:4:4; decode: 4:4:4, 4:2:2, 4:4:0, 4:2:0 |
| Quality range | 1 (worst, smallest) to 100 (best, largest) |
| Alpha channel | Not supported — discarded on encode |
| Bit depth | 8 bits per component (24-bit colour) |
| Patent status | Royalty-free — all JPEG patents expired by ~2006 |
| Standard | ISO/IEC 10918-1 / ITU-T T.81 |

### Why JPEG instead of PNG or QOI?

Compared to **QOI** (IC03), JPEG works in the *frequency domain* instead of
the spatial domain. Rather than predicting "this pixel is similar to the
previous pixel", JPEG asks "which *frequencies* make up this 8×8 image patch?"
Most natural images have most of their energy in low frequencies — smooth
gradients of colour and brightness. JPEG exploits this by discarding the
high-frequency coefficients that carry fine detail but little perceptual weight.

Compared to **PNG** (lossless DEFLATE), JPEG achieves 10–50× smaller files
for photographs at quality ≥ 75, with visual difference that is usually
imperceptible. PNG remains the right choice for screenshots, icons, line art,
and any image that must survive round-tripping without pixel changes.

### Relationship to other specs

- **DSP02** (`dsp-dct`): provides the `dct` / `idct` primitives used in Steps 3
  and 8 of the encode/decode pipelines below.
- **CMP04** (`huffman`): the entropy coding step (Steps 6 / 6′) uses Huffman
  coding; the standard JPEG Huffman tables are embedded as constants in this
  crate, which builds its own code tables.
- **IC00** (`pixel-container`): input and output type for encode/decode.

---

## JPEG File Structure

JPEG files consist of a sequence of **markers**. Every marker begins with the
byte `0xFF` followed by a one-byte marker code. Most markers are followed by a
**segment** that starts with a 2-byte big-endian **length field**; the length
counts itself (2 bytes) but does not count the `FF XX` marker prefix.

Two markers have no segment at all: `SOI` (Start of Image, `FF D8`) and `EOI`
(End of Image, `FF D9`).

### Marker table

| Marker | Hex | Segment? | Purpose |
|--------|-----|----------|---------|
| SOI | `FF D8` | No | Start of Image — always first two bytes |
| APP0 | `FF E0` | Yes | JFIF application header (signature, version, density) |
| DQT | `FF DB` | Yes | Define Quantization Table — one table per quality setting |
| SOF0 | `FF C0` | Yes | Start of Frame (baseline DCT) — dimensions and components |
| DHT | `FF C4` | Yes | Define Huffman Table — up to four tables (luma/chroma × DC/AC) |
| SOS | `FF DA` | Yes | Start of Scan — scan header + entropy-coded bitstream |
| EOI | `FF D9` | No | End of Image — always last two bytes |

### ASCII file layout diagram

The numbers below are byte offsets for a typical minimal-image JFIF file.
Actual offsets depend on image dimensions and quality; only the marker order
is fixed.

```
Offset  Size    Contents
------  ------  -------------------------------------------------------
0       2       FF D8          SOI (Start of Image)
2       2       FF E0          APP0 marker
4       2       00 10          APP0 length = 16 (2 length bytes + 14 data)
6       5       4A 46 49 46 00 "JFIF\0" — JFIF identifier
11      2       01 01          JFIF version 1.1
13      1       00             density units: 0 = pixel aspect ratio
14      2       00 01          X density = 1
16      2       00 01          Y density = 1
18      2       00 00          thumbnail width/height = 0 (no thumbnail)
                               ─── APP0 segment ends ───
20      2       FF DB          DQT marker
22      2       00 43          DQT length = 67 (2 + 1 precision/ID byte + 64 table)
24      1       00             0 = luma table, precision 8-bit
25      64      [64 bytes]     Luma quantization table, zigzag order
89      2       FF DB          DQT marker (chroma table)
91      67      ...            Chroma quantization table
                               ─── DQT segments end ───
160     2       FF C0          SOF0 marker (Start of Frame, baseline DCT)
162     2       00 11          SOF0 length = 17 (2 + 1 + 2 + 2 + 1 + 3×3)
164     1       08             sample precision = 8 bits
165     2       [height]       image height, big-endian u16
167     2       [width]        image width, big-endian u16
169     1       03             number of components = 3 (Y, Cb, Cr)
170     3       01 11 00       component 1: ID=1, H/V sampling=1:1, quant table 0
173     3       02 11 01       component 2: ID=2, H/V sampling=1:1, quant table 1
176     3       03 11 01       component 3: ID=3, H/V sampling=1:1, quant table 1
                               ─── SOF0 ends ───
179     2       FF C4          DHT marker (luma DC Huffman table)
...     ...     [luma DC]      Huffman counts + code values
...     2       FF C4          DHT marker (luma AC Huffman table)
...     ...     [luma AC]
...     2       FF C4          DHT marker (chroma DC)
...     ...     [chroma DC]
...     2       FF C4          DHT marker (chroma AC)
...     ...     [chroma AC]
                               ─── DHT segments end ───
...     2       FF DA          SOS marker (Start of Scan)
...     2       [length]       SOS header length
...     1       03             number of components in scan = 3
...     2       01 00          component 1 (Y):  DC table 0, AC table 0
...     2       02 11          component 2 (Cb): DC table 1, AC table 1
...     2       03 11          component 3 (Cr): DC table 1, AC table 1
...     3       00 3F 00       Ss=0 Se=63 Ah/Al=0 (baseline scan)
...     [N]     [entropy data] bit-packed Huffman-coded MCU data
                               ─── Entropy stream ends ───
...     2       FF D9          EOI (End of Image)
```

The **entropy-coded segment** (between SOS header and EOI) is a raw bitstream —
not chunked — and any `FF` byte within it is byte-stuffed as `FF 00` (see
Step 7 in the encoding pipeline).

---

## APP0 Segment Detail

The APP0 segment carries the JFIF signature and basic metadata:

| Offset (from segment start) | Size | Field | Value |
|----|----|----|---|
| 0 | 2 | Length | `0x0010` = 16 |
| 2 | 5 | Identifier | `"JFIF\0"` (ASCII, null-terminated) |
| 7 | 1 | Version major | `0x01` (version 1) |
| 8 | 1 | Version minor | `0x01` (revision 1) |
| 9 | 1 | Density units | `0` = pixel aspect ratio only |
| 10 | 2 | X density | `0x0001` |
| 12 | 2 | Y density | `0x0001` |
| 14 | 1 | Thumbnail width | `0` (no embedded thumbnail) |
| 15 | 1 | Thumbnail height | `0` |

The decoder must verify the identifier string is exactly `"JFIF\0"`.

---

## Encoding Pipeline

The encoder transforms a `PixelContainer` (RGBA8, row-major) into a JPEG byte
stream in eight steps. Each step is described below with its purpose, the
mathematics involved, and intuitive explanations.

### Step 1 — Colour Conversion: RGBA → YCbCr

**Why YCbCr?** The human visual system devotes far more neural bandwidth to
processing *brightness* than *colour*. The YCbCr colour space separates
luminance (Y) from chrominance (Cb = blue difference, Cr = red difference).
This lets the codec represent colour channels with lower precision while keeping
brightness sharp, and the eye barely notices.

BT.601 forward transform (used in standard-definition video and JFIF):

```
Y  =  0.299  · R + 0.587  · G + 0.114  · B
Cb = -0.168736 · R - 0.331264 · G + 0.5    · B + 128
Cr =  0.5    · R - 0.418688 · G - 0.081312 · B + 128
```

All three output values are clamped to [0, 255] and stored as u8.

The constants add up intuitively:
- Y mixes RGB to match luminosity (0.299+0.587+0.114 = 1.0). Green gets the
  biggest weight because the eye is most sensitive to green light.
- Cb and Cr are centred at 128 so that a neutral grey (R=G=B) produces
  Cb=Cr=128, fitting the full [0,255] range without negative values.
- Alpha is discarded — JPEG has no alpha channel.

**Integer-friendly approximation** (avoids floating-point in tight loops):

```
// Scale factors × 2^16 (shift right 16 after multiply, then round)
Y  = ( 19595·R + 38470·G +  7471·B          ) >> 16
Cb = (-11056·R - 21712·G + 32768·B + 8388608) >> 16
Cr = ( 32768·R - 27440·G -  5328·B + 8388608) >> 16
```

The implementation may use either floating-point or integer arithmetic; results
must agree within 1 LSB of the exact floating-point values.

### Step 2 — 8×8 Block Extraction and Level Shifting

JPEG processes images in **8×8 pixel blocks** (called Minimum Coded Units, or
MCUs). This block size is the sweet spot for the DCT: large enough to capture
useful frequency information, small enough to compute cheaply.

**Padding**: if the image width or height is not a multiple of 8, the image is
padded by replicating the nearest edge pixels. For example, a 10×10 image is
padded to 16×16 by copying column 9 into column 10-15 and row 9 into rows
10-15. The decoder discards the padding.

**Level shifting**: DCT is defined for symmetric input centred around zero.
JPEG samples range [0, 255], so each sample is shifted by subtracting 128
before the DCT, producing values in [−128, 127].

```
shifted[y][x] = original[y][x] - 128
```

This matters because the DCT of zero-centred data places all the energy in
the AC (non-DC) coefficients for constant blocks, making quantization uniform.

### Step 3 — Forward 2-D DCT

The **Discrete Cosine Transform** (DCT-II, see DSP02) converts an 8×8 block of
spatial-domain pixel values into an 8×8 block of frequency-domain coefficients.

**How it works**: think of the 8×8 block as a superposition of 64 "basis
patterns" — cosine waves oscillating at different horizontal and vertical
frequencies. The DCT finds how much of each basis pattern is present. The top-
left coefficient F[0][0] is the **DC coefficient** (average brightness of the
block). The other 63 are **AC coefficients** (variations around that average).

```
F[u][v] = Σ_{x=0..7} Σ_{y=0..7}  f[x][y]
           · cos( π(2x+1)u / 16 )
           · cos( π(2y+1)v / 16 )

where f[x][y] is the level-shifted block sample and
F[u][v] is the (u,v) frequency coefficient.
```

The 2-D DCT is computed as a row-then-column 1-D DCT:

```rust
// Apply 1-D DCT-II to each of the 8 rows
for row in 0..8 {
    let out = dsp_dct::dct(&block[row], DctType::II, DctNorm::None)?;
    // write back
}
// Apply 1-D DCT-II to each of the 8 resulting columns
for col in 0..8 {
    let out = dsp_dct::dct(&column, DctType::II, DctNorm::None)?;
    // write back
}
```

**Why DCT compacts energy**: for smooth image regions, nearby pixels differ by
small amounts. When you take the DCT of a nearly-constant signal, the sum
(DC coefficient) is large, but the oscillating cosine terms nearly cancel out,
leaving AC coefficients close to zero. This is called "energy compaction" — the
useful information is packed into a few large coefficients. Quantization (Step 4)
then aggressively rounds the small AC coefficients to zero, achieving compression.

For a natural photo at quality 75, typically only 5–15 of the 64 DCT
coefficients per block survive quantization as non-zero values.

### Step 4 — Quantization

**This is the lossy step.** Quantization divides each DCT coefficient by a
value from a **quantization table** and rounds to the nearest integer:

```
Q[u][v] = round( F[u][v] / Qtable[u][v] )
```

Dividing by a larger number discards more precision — that is, throws away more
information. The standard quantization tables (from Annex K of ISO/IEC 10918-1)
are tuned to human perception: high-frequency entries (bottom-right of the
table) have large divisors (coarse quantization) because the eye cannot see
fine-grained high-frequency variation. Low-frequency entries (top-left) have
small divisors (fine quantization) because brightness gradients are visible.

**Quality scaling**: the `quality` parameter (1–100) scales the standard tables:

```
// Convert quality 1–100 to a scale factor
if quality < 50 {
    scale = 5000 / quality        // quality 1 → scale 5000 (very coarse)
} else {
    scale = 200 - 2 * quality     // quality 100 → scale 0; quality 50 → scale 100
}

// Scale each table entry; clamp to [1, 255]
qtable[i] = clamp((std_qtable[i] * scale + 50) / 100, 1, 255)
```

A scale of 100 means "use the standard tables unchanged" (quality 50).
A scale of 1 means "divide by almost nothing" — very little loss (quality ~99).
A scale of 5000 means "divide by 50× the standard" — extreme compression (quality 1).

**Standard luma quantization table** (Annex K, Table K.1), row-major, zig-zag
order explained in Step 5:

```
Standard luminance quantization table (8×8, u, v ∈ 0..7):

     u=0  u=1  u=2  u=3  u=4  u=5  u=6  u=7
v=0 [ 16   11   10   16   24   40   51   61 ]
v=1 [ 12   12   14   19   26   58   60   55 ]
v=2 [ 14   13   16   24   40   57   69   56 ]
v=3 [ 14   17   22   29   51   87   80   62 ]
v=4 [ 18   22   37   56   68  109  103   77 ]
v=5 [ 24   35   55   64   81  104  113   92 ]
v=6 [ 49   64   78   87  103  121  120  101 ]
v=7 [ 72   92   95   98  112  100  103   99 ]
```

Notice: the top-left entry (DC, u=v=0) is 16. The bottom-right entry
(highest frequency AC, u=v=7) is 99. Dividing by 99 instead of 16 means
high-frequency components lose 6× more precision.

**Standard chroma quantization table** (Annex K, Table K.2):

```
Standard chrominance quantization table (8×8):

     u=0  u=1  u=2  u=3  u=4  u=5  u=6  u=7
v=0 [ 17   18   24   47   99   99   99   99 ]
v=1 [ 18   21   26   66   99   99   99   99 ]
v=2 [ 24   26   56   99   99   99   99   99 ]
v=3 [ 47   66   99   99   99   99   99   99 ]
v=4 [ 99   99   99   99   99   99   99   99 ]
v=5 [ 99   99   99   99   99   99   99   99 ]
v=6 [ 99   99   99   99   99   99   99   99 ]
v=7 [ 99   99   99   99   99   99   99   99 ]
```

The chroma table is much coarser than luma (many entries are 99), because
colour information can be stored at lower precision without visible degradation.

### Step 5 — Zigzag Reordering

After quantization, the 8×8 block is serialised into a 1-D sequence of 64
values. A naive row-major scan would not work well because adjacent spatial
coefficients differ in meaningful ways, and run-length coding (Step 6) needs
the zeros grouped together.

The standard **zigzag scan** traverses the 8×8 coefficient matrix diagonally,
starting from the DC coefficient (top-left) and snaking down-right toward the
high-frequency corner (bottom-right). Because energy compacts toward the
top-left, this ensures that the non-zero coefficients come first and the zeros
(quantized away) form a long run at the end — ideal for run-length coding.

**Zigzag permutation table** (each entry is the linear index `v*8 + u` in the
8×8 block that appears at position `i` in the output stream):

```
Position in zigzag output stream → 2-D block index (row*8 + col)

 i=  0   1   5   6  14  15  27  28
 i=  2   4   7  13  16  26  29  42
 i=  3   8  12  17  25  30  41  43
 i=  9  11  18  24  31  40  44  53
 i= 10  19  23  32  39  45  52  54
 i= 20  22  33  38  46  51  55  60
 i= 21  34  37  47  50  56  59  61
 i= 35  36  48  49  57  58  62  63
```

As a flat lookup table (zigzag_index → block_index):

```
ZIGZAG: [usize; 64] = [
     0,  1,  8, 16,  9,  2,  3, 10,
    17, 24, 32, 25, 18, 11,  4,  5,
    12, 19, 26, 33, 40, 48, 41, 34,
    27, 20, 13,  6,  7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36,
    29, 22, 15, 23, 30, 37, 44, 51,
    58, 59, 52, 45, 38, 31, 39, 46,
    53, 60, 61, 54, 47, 55, 62, 63,
]
```

Reading `zigzag[i]` gives the position in the row-major flat block that should
appear at position `i` in the zigzag-ordered output.

### Step 6 — Entropy Coding (Huffman + RLE)

Entropy coding converts the quantized, zigzag-ordered 64-coefficient sequence
into a compact bitstream. JPEG uses a combination of **Huffman coding** (for
compact variable-length codes) and **run-length encoding** for AC coefficients.

All bits are packed MSB-first (most-significant bit first) into bytes.

#### DC coefficient encoding

The DC coefficient (zigzag position 0) is encoded **differentially**: instead
of the absolute value, the difference from the previous block's DC coefficient
for the same component is coded.

```
diff = DC[current_block] - DC[previous_block]    // initialise prev = 0
```

The difference is encoded as a **(category, magnitude)** pair:

- **Category** (0–11): the number of bits needed to represent `|diff|`.
  Category 0 means diff=0. Category k means `2^(k-1) ≤ |diff| < 2^k`.
- **Magnitude**: the actual bit representation of `diff` within its category.
  For positive diff: the binary representation. For negative diff: the binary
  representation of `diff + 2^category - 1` (one's complement).

The **Huffman code for the category** is looked up in the DC Huffman table,
then the magnitude bits are appended directly (not Huffman-coded).

Component Y uses the **luminance DC table**; Cb and Cr use the **chrominance
DC table**.

#### AC coefficient encoding (zigzag positions 1–63)

AC coefficients are run-length encoded as **(run, category, magnitude)** triples:
- **run**: number of consecutive zero coefficients preceding this non-zero value
  (0–15).
- **category** (1–10): bit-length of the non-zero value.
- The pair `(run, category)` is packed as a single byte `(run << 4) | category`
  and Huffman-coded from the AC table.
- **Magnitude bits** (category bits) are appended after the Huffman code.

Two special AC symbols:
- **EOB** (End of Block): the symbol `(run=0, category=0)` = byte `0x00`.
  Emitted when all remaining coefficients are zero. Terminates the AC stream
  for this block.
- **ZRL** (Zero Run Length): the symbol `(run=15, category=0)` = byte `0xF0`.
  Emitted when there are 16 or more consecutive zeros. A single ZRL codes 16
  zeros; subsequent zeros need another ZRL or a regular symbol.

Component Y uses **luminance AC table**; Cb and Cr use **chrominance AC table**.

#### Standard Huffman tables (Annex K of T.81)

Each Huffman table is stored in the DHT segment as a list of code-length counts
followed by the code values in increasing-length order.

**Luminance DC table** (12 categories):

```
Code lengths (number of codes of each bit-length, 1..16):
  0  1  5  1  1  1  1  1  1  0  0  0  0  0  0  0

Code values (in order of increasing length):
  00 01 02 03 04 05 06 07 08 09 0A 0B
```

**Chrominance DC table** (12 categories):

```
Code lengths:
  0  3  1  1  1  1  1  1  1  1  1  0  0  0  0  0

Code values:
  00 01 02 03 04 05 06 07 08 09 0A 0B
```

**Luminance AC table** (162 symbols):

```
Code lengths (codes of bit-length 1..16):
  0  2  1  3  3  2  4  3  5  5  4  4  0  0  1  125

Code values (162 bytes, hex):
  01 02 03 00 04 11 05 12 21 31 41 06 13 51 61
  07 22 71 14 32 81 91 A1 08 23 42 B1 C1 15 52
  D1 F0 24 33 62 72 82 09 0A 16 17 18 19 1A 25
  26 27 28 29 2A 34 35 36 37 38 39 3A 43 44 45
  46 47 48 49 4A 53 54 55 56 57 58 59 5A 63 64
  65 66 67 68 69 6A 73 74 75 76 77 78 79 7A 83
  84 85 86 87 88 89 8A 92 93 94 95 96 97 98 99
  9A A2 A3 A4 A5 A6 A7 A8 A9 AA B2 B3 B4 B5 B6
  B7 B8 B9 BA C2 C3 C4 C5 C6 C7 C8 C9 CA D2 D3
  D4 D5 D6 D7 D8 D9 DA E1 E2 E3 E4 E5 E6 E7 E8
  E9 EA F1 F2 F3 F4 F5 F6 F7 F8 F9 FA
```

**Chrominance AC table** (162 symbols):

```
Code lengths (codes of bit-length 1..16):
  0  2  1  2  4  4  3  4  7  5  4  4  0  1  2  119

Code values (162 bytes, hex):
  00 01 02 03 11 04 05 21 31 06 12 41 51 07 61
  71 13 22 32 81 08 14 42 91 A1 B1 C1 09 23 33
  52 F0 15 62 72 D1 0A 16 24 34 E1 25 F1 17 18
  19 1A 26 27 28 29 2A 35 36 37 38 39 3A 43 44
  45 46 47 48 49 4A 53 54 55 56 57 58 59 5A 63
  64 65 66 67 68 69 6A 73 74 75 76 77 78 79 7A
  82 83 84 85 86 87 88 89 8A 92 93 94 95 96 97
  98 99 9A A2 A3 A4 A5 A6 A7 A8 A9 AA B2 B3 B4
  B5 B6 B7 B8 B9 BA C2 C3 C4 C5 C6 C7 C8 C9 CA
  D2 D3 D4 D5 D6 D7 D8 D9 DA E2 E3 E4 E5 E6 E7
  E8 E9 EA F2 F3 F4 F5 F6 F7 F8 F9 FA
```

To build a Huffman code table from counts + values:

```
1. Start with code = 0, length = 1
2. For each bit-length L from 1 to 16:
     For each code value in values_of_length[L]:
       assign (value → code, L bits)
       code += 1
     code <<= 1    // next length: shift left
```

This produces canonical Huffman codes: the shortest codes go to the most-
frequent symbols, and the codes are numerically ordered within each length group.

### Step 7 — Byte Stuffing

The entropy-coded bitstream is written directly into the file between the SOS
header and the EOI marker, with no framing. Because the decoder searches the
stream for marker bytes (`FF`), any `0xFF` that appears in the entropy data would
be misinterpreted as a marker prefix.

**Byte stuffing** prevents this: after every `0xFF` byte in the entropy stream,
the encoder inserts a `0x00` byte. The decoder discards `0x00` bytes that
follow `0xFF` in the entropy region.

```
entropy byte 0xFF → output bytes 0xFF 0x00
any other byte b  → output byte b (unchanged)
```

Note that actual marker bytes in the entropy stream (e.g., restart markers
`FF D0`–`FF D7`) do appear and are valid; the decoder distinguishes them from
stuffed bytes by the fact that a stuffed byte always has `0x00` as its second
byte, while restart markers have `D0`–`D7`.

### Step 8 — JFIF Container Assembly

Write the segments in order:

```
1. SOI         (2 bytes, no length)
2. APP0        (18 bytes + 2-byte length field = 20 bytes total)
3. DQT luma    (2 marker + 2 length + 1 precision/ID + 64 table = 69 bytes)
4. DQT chroma  (69 bytes)
5. SOF0        (2 marker + 2 length + 1 precision + 2 height + 2 width +
                1 count + 3×3 component specs = 19 bytes)
6. DHT luma DC (2 marker + 2 length + 1 class/ID + 16 counts + N values)
7. DHT luma AC
8. DHT chroma DC
9. DHT chroma AC
10. SOS        (scan header + entropy-coded segment)
11. EOI        (2 bytes, no length)
```

**Segment length field** is always big-endian u16 and always includes the 2
length bytes themselves. For example, a DQT segment with 64 table bytes and 1
precision/ID byte has `length = 2 + 1 + 64 = 67 = 0x0043`.

---

## Decoding Pipeline

Decoding is the reverse of encoding. The decoder scans markers sequentially,
parses each segment, then uses the gathered tables to entropy-decode and
inverse-transform the image data.

### Step 1 — Find and Validate SOI

```
if bytes[0..2] != [0xFF, 0xD8]:
    return Err("JPEG decode: missing SOI marker")
pos = 2
```

### Step 2 — Markers, APPn and COM Segments

Markers are found as libjpeg finds them: fill bytes are legal; any other bytes
before a marker are skipped and reported as corruption. `APPn`, `COM`, `DNL`
and `DAC` segments are skipped (a length below 2 is tolerated, as libjpeg
does); `TEM` and `RSTn` carry nothing and are passed over. A second `SOI`, an
unknown marker, or `EOI` before `SOS` is an error.

Two segments decide the colour space of a three-component file, with the same
precedence libjpeg uses:

1. an `APP0` starting `"JFIF\0"` (length at least 14) means YCbCr;
2. otherwise an `APP14` starting `"Adobe"` decides: transform byte 0 means
   RGB, anything else YCbCr;
3. otherwise component ids `'R' 'G' 'B'` mean RGB;
4. otherwise YCbCr.

`APP0` is not required.

### Step 3 — Parse DQT Segments

For each `FF DB` marker:

```
length = big-endian u16 at pos+2   // includes itself
precision_and_id = byte at pos+4
precision = precision_and_id >> 4  // 0 = 8-bit table entries
table_id  = precision_and_id & 0xF // 0 = luma, 1 = chroma
```

Read 64 bytes (for 8-bit precision) or 128 bytes (for 16-bit precision, uncommon
in baseline) as the quantization table in zigzag order.

A JPEG file may have two DQT segments (luma + chroma) or one segment containing
both tables (distinguished by length). Store both tables indexed by `table_id`.

### Step 4 — Parse SOF0 or SOF1

```
precision    = byte        // must be 8
height       = u16 BE      // not 0 (the DNL form is not supported)
width        = u16 BE      // not 0
n_components = byte        // 1 (grey) or 3
per component: id, sampling (H<<4 | V), quantisation table id
```

The segment length is exactly `6 + 3 * n_components` and there is exactly one
frame header. `SOF1` (extended sequential, Huffman) is the same coding as
`SOF0` and is read the same way. Component ids may repeat, as in libjpeg-turbo.

Each `H` and `V` is 1 to 4. With several components, every component's factors
must divide the largest (`Hmax`, `Vmax`), and an MCU holds at most ten blocks.
A single component is never interleaved, so its factors are treated as 1x1.
Common layouts are 4:4:4 (1x1), 4:2:2 (2x1), 4:4:0 (1x2), 4:2:0 (2x2) and
4:1:1 (4x1), stated as the luma factors over 1x1 chroma. The frame size is
checked against the limits here (see "Decoder Limits and Hostile Input").

### Step 5 — Parse DHT Segments

For each `FF C4` marker:

```
class_and_id = byte
class = class_and_id >> 4   // 0 = DC table, 1 = AC table
id    = class_and_id & 0xF  // 0..3; usually 0 = luma, 1 = chroma
```

Read 16 bytes of code-length counts, then the code values in order.
Reconstruct canonical Huffman codes (same algorithm as encoding, Step 6).
Store up to four tables of each class. As in libjpeg, a table is judged only
when the scan uses it: its code lengths must be a prefix code that leaves the
all-ones code unused, and a DC symbol must be at most 15.

### Step 6 — Parse SOS and Decode Entropy Data

The SOS header must describe one scan of all the frame's components, listed in
frame order, with a DC and an AC table id for each. **The tables named here are
the ones used.** Ids 0 and 1 that no DHT defined fall back to the Annex K
tables, as libjpeg-turbo does for Motion-JPEG frames. `Ss`, `Se`, `Ah`, `Al`
should be `0, 63, 0, 0`; other values are reported as corruption and ignored.
Files with several scans are not supported.

The **bit reader** reads MSB first and treats `FF 00` as one data byte `FF`.

An MCU holds `H * V` blocks of each component (left to right, top to bottom),
and there are `ceil(width / (8 Hmax)) * ceil(height / (8 Vmax))` MCUs.

```
// DC
category = decode_huffman(dc_table)          // 0..15
DC       = DC_prev + extend(read(category))  // stored as i16, wrapping
// AC
i = 1
while i < 64:
    (run, size) = decode_huffman(ac_table)
    if size != 0:  i += run; ac[min(i, 63)] = extend(read(size)); i += 1
    elif run == 15: i += 16                  // ZRL
    else: break                              // EOB
```

#### Restart intervals

`DRI` (`FF DD`, payload of exactly 2 bytes) sets the number of MCUs per
restart interval; 0 turns restarts off. After each interval except the last,
the decoder discards the padding bits of the current byte, takes the marker
`RSTn` (`FF D0`..`FF D7`, numbered modulo 8 from 0) and resets all DC
predictors to 0. A wrong marker is handled by libjpeg's
`jpeg_resync_to_restart` rules, with `d` the expected number:

| found | action |
|---|---|
| `RSTd` | consume it |
| `RSTd+1`, `RSTd+2` | leave it: markers were lost |
| `RSTd-1`, `RSTd-2` | skip to the next marker |
| another `RSTn` | consume it |
| a code below `C0` | skip to the next marker |
| any other marker | leave it: the scan is over |

#### Damaged and truncated data

Browsers show damaged JPEGs as libjpeg-turbo decodes them, and this decoder
does the same. The rule: **what libjpeg only warns about is decoded and
reported; what libjpeg refuses is an error.**

- When the data ends (end of file or a marker) the bits that follow are zeros.
  The MCU being read is finished with them; the rest of the restart interval
  is left undecoded, which shows as mid grey.
- Bits matching no Huffman code read as symbol 0.
- The end of the file stands for `EOI`.
- After the last MCU the decoder reads on to `EOI`: table and application
  segments are accepted; a second `SOI`, frame header or scan, an unknown
  marker or a bad or cut-off table is an error. A cut-off `APPn` or `COM`
  segment is only truncation. Data after `EOI` is ignored.
- A file that ends before the scan starts is an error.

`decode_jpeg_detailed` reports `JpegWarnings { truncated, corrupt }`:
`truncated` when data was missing or there was no `EOI`, `corrupt` when
something had to be skipped or guessed. Both are false for an intact file. The
other entry points return the same picture without the flags.

### Step 7 — Dequantization

Multiply each zigzag-ordered coefficient by the corresponding quantization
table entry (using the table assigned to this component's channel):

```
F[zigzag_pos] = Q[zigzag_pos] * qtable[zigzag_pos]
```

Then reorder from zigzag back to 2-D block layout (inverse zigzag permutation).

### Step 8 — Inverse 2-D DCT

Apply the 2-D DCT-III (inverse DCT-II) to recover the spatial-domain block:

```rust
// Apply DCT-III to each column first, then each row
// (inverse of the encode order: encode was row then column)
for col in 0..8 {
    dsp_dct::dct(&column, DctType::III, DctNorm::None)
}
for row in 0..8 {
    dsp_dct::dct(&row, DctType::III, DctNorm::None)
}
```

Note: with `DctNorm::None`, the IDCT must be scaled by `1/(4N)` where N=8
(i.e., `1/32` per application of 1-D). The encode + decode combination
introduces a factor of `(2N)^2 = 256`; divide by 256 after the two IDCT passes
to recover the original scale, or use `DctNorm::Ortho` at both ends.

### Step 9 — Level Un-shifting and Clamp

Add 128 back to each sample (reversing the level shift from encoding Step 2):

```
pixel = clamp(idct_output + 128, 0, 255)
```

### Step 10 — Upsampling and Colour Conversion

Subsampled planes are brought to full size with libjpeg's default "fancy"
(triangle) filter, in integer arithmetic. `H` and `V` below are the image
pixels per sample of the plane (`Hmax / h`, `Vmax / v`). With
`dw = ceil(width / H)` and `dh = ceil(height / V)` the plane's real size, and
edges repeated:

```
4:2:2  out[2i]   = (3*in[i] + in[i-1] + 1) >> 2
       out[2i+1] = (3*in[i] + in[i+1] + 2) >> 2
4:4:0  top       = (3*near + above + 1) >> 2
       bottom    = (3*near + below + 2) >> 2
4:2:0  col[i]    = 3*near[i] + far[i]          // far: the row above or below
       out[2i]   = (3*col[i] + col[i-1] + 8) >> 4
       out[2i+1] = (3*col[i] + col[i+1] + 7) >> 4
```

As in libjpeg, 4:2:2 and 4:2:0 planes with `dw <= 2` are upsampled by plain
repetition instead. Every other ratio is plain repetition, as in libjpeg.

A grey image copies its one sample to R, G and B; an RGB image is not
converted.

Then the BT.601 inverse transform, rounded and clamped to [0, 255]:

```
R = Y                       + 1.402    · (Cr - 128)
G = Y - 0.344136 · (Cb - 128) - 0.714136 · (Cr - 128)
B = Y + 1.772    · (Cb - 128)
```

#### Agreement with the reference decoder

The IDCT is floating point, so output is not bit-identical to libjpeg's integer
IDCT. For fixtures produced by `cjpeg` and Pillow, every channel of every pixel
is within 3 levels of libjpeg-turbo's default decode, and the mean absolute
difference is below 0.6. That includes damaged files. The exception is data
corrupt enough to produce coefficients far out of range, where libjpeg-turbo's
own SIMD and plain builds disagree with each other too.

### Step 11 — Alpha Insertion and PixelContainer Assembly

JPEG has no alpha channel. The decoder sets A = 255 for every pixel and
constructs the output `PixelContainer`:

```rust
for each decoded (R, G, B):
    output.push(R);
    output.push(G);
    output.push(B);
    output.push(255);  // alpha = fully opaque

PixelContainer::from_data(width, height, output)
```

Discard padding rows/columns introduced during encoding (crop to the original
`width` and `height` declared in the SOF0 segment).

---

## Public API

```rust
pub struct JpegCodec { pub quality: u8 }

impl JpegCodec {
    /// Quality is clamped to 1..=100.
    pub fn new(quality: u8) -> Self;
    /// The encoder, with a typed error for images JPEG cannot hold.
    pub fn try_encode(&self, pixels: &PixelContainer) -> Result<Vec<u8>, JpegError>;
}

impl ImageCodec for JpegCodec {
    fn mime_type(&self) -> &'static str;                 // "image/jpeg"
    /// The trait cannot report errors: an image `try_encode` refuses gives
    /// an empty byte vector, which no decoder accepts.
    fn encode(&self, pixels: &PixelContainer) -> Vec<u8>;
    /// `Err` carries `JpegError`'s display text.
    fn decode(&self, bytes: &[u8]) -> Result<PixelContainer, String>;
}

pub fn encode_jpeg(pixels: &PixelContainer) -> Vec<u8>;  // quality 75
pub fn decode_jpeg(bytes: &[u8]) -> Result<PixelContainer, String>;
pub fn decode_jpeg_with_limits(bytes: &[u8], limits: &DecodeLimits)
    -> Result<PixelContainer, JpegError>;
/// The same, also saying what damage was decoded around.
pub fn decode_jpeg_detailed(bytes: &[u8], limits: &DecodeLimits)
    -> Result<DecodedJpeg, JpegError>;

pub struct DecodedJpeg { pub image: PixelContainer, pub warnings: JpegWarnings }
pub struct JpegWarnings { pub truncated: bool, pub corrupt: bool }
pub fn encode_jpeg_inner(width: u32, height: u32, rgba: &[u8], quality: u8)
    -> Result<Vec<u8>, JpegError>;
pub fn decode_jpeg_inner(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), JpegError>;

pub struct DecodeLimits {
    /// Largest `width * height` a frame may declare. Default 4096 * 4096.
    pub max_pixels: usize,
    /// Largest file, in bytes. Default 64 MiB.
    pub max_input_bytes: usize,
}

pub const VERSION: &str = "0.1.0";
```

`decode_jpeg_metered(bytes, limits, meter: &dyn WorkMeter)` is
`decode_jpeg_detailed` with a meter told how many bytes marker searching
looked at; it exists so that a test can hold that searching linear (CWE-407).
Reported, once per search: every search for the next marker (before the scan,
at restart resync, at the end of the scan and after it) and each run of `FF`
fill bytes met while reading the scan's bits. Segments skipped by their length
and bytes read as bits are not reported. The other decode calls pass
`NoMeter`, which does nothing. A meter that returns cannot change the result.
A panic in the meter propagates to the caller; the decoder holds no state
across calls.

The inverse DCT's basis is written out as literals in `src/idct.rs`, so pixel
values do not depend on the platform's `cos()`.

### Encoder input

`encode_jpeg_inner` and `try_encode` require `1 <= width, height <= 65535`
(SOF0 holds 16 bits) and exactly `width * height * 4` bytes of RGBA. Alpha is
ignored. Output is always 4:4:4 baseline.

---

## Decoder Limits and Hostile Input

The decoder is fed bytes from the network, so every number in the file is a
claim made by a stranger. The rules below hold in debug and release builds:
for every byte string, decoding returns `Ok` or `Err`. It never panics and
never asks for memory out of proportion to the limits.

### Input and frame size

1. `data.len() <= max_input_bytes`, checked first.
2. While SOF0 is parsed: `width != 0`, `height != 0`,
   `width * height <= max_pixels`, and every buffer size computed with checked
   arithmetic and no larger than `isize::MAX` bytes.
Tables are judged before the sample planes are allocated. A short file may
still claim a large frame, as a truncated download does, and costs what an
intact frame of that size costs: `max_pixels` is the bound. With the default
cap the largest buffers are the RGBA output (64 MiB) and three 8-bit sample
planes (just over 48 MiB).

### Allocation failure and hardening

Every buffer whose size comes from the input (the sample planes, the output,
the upsampling rows, and the encoder's growing scan and file) is reserved with
`try_reserve`, after the limit checks. A refusal is `AllocationFailed`; the
process does not abort. The other allocations are bounded by constants.

The decoder uses fixed-size canonical Huffman tables and a separable 8x8
inverse DCT of its own (`src/idct.rs`), neither of which allocates per block.
The encoder's forward transform is `dsp-dct`'s.

The weakness classes that apply, and how each is closed, are declared in
[`image-codec-jpeg.hardening.json`](image-codec-jpeg.hardening.json).

### Values taken from the file

| Field | Accepted | Otherwise |
|-------|----------|-----------|
| SOF precision | 8 | unsupported |
| SOF component count | 1 or 3 | unsupported |
| SOF sampling factors | 1 to 4, whole ratios, at most 10 blocks an MCU | error / unsupported |
| SOF quantisation table id | a table a DQT defined | error (CWE-129) |
| DQT id | 0 to 3 (values 8- or 16-bit, not judged) | error |
| DHT class / id | 0 or 1 / 0 to 3 | error |
| DHT code-length counts, when used | a prefix code leaving all-ones unused | error |
| DHT DC symbols, when used | 0 to 15 | error (CWE-1335) |
| SOS table ids | a defined table, or 0 or 1 | error (CWE-129) |
| SOS components | the frame's, in order | error |
| DC predictor | wraps, explicitly | (CWE-190) |
| AC run | clamped to the last coefficient | (CWE-129) |

---

## Error Cases

`JpegError` is the typed error. Its variants are the contract; the display text
is for people and may change.

| Variant | Meaning |
|---------|---------|
| `EmptyImage` | encoder: a dimension is 0 |
| `DimensionTooLarge` | encoder: a dimension exceeds 65535 |
| `BufferLength` | encoder: the pixel buffer is not `width * height * 4` bytes |
| `InputTooLarge` | decoder: the file exceeds `max_input_bytes` |
| `TooManyPixels` | decoder: the frame exceeds `max_pixels` |
| `SizeOverflow` | decoder: a buffer size is not representable |
| `AllocationFailed` | either direction: the allocator refused a buffer sized from the input |
| `Truncated` | decoder: the file ends before its picture data, or in a table after it |
| `Unsupported` | decoder: a valid JPEG feature outside this crate's scope: progressive, lossless, hierarchical or arithmetic frames, 12-bit samples, component counts other than 1 and 3 (CMYK), fractional sampling or more than 10 blocks an MCU, several scans |
| `Malformed` | decoder: the bytes break the rules of T.81 |

---

## Round-Trip Properties

JPEG is **lossy**. For the encoder's one mode (4:4:4), over random images and
sizes:

| Input | Guarantee |
|---------|-----------|
| any | `decode(encode(img))` has the same width and height, alpha 255 |
| any image, quality 100 | every channel within ±4 of the original |
| flat colour, any quality >= 75 | every channel within ±3 |
| smooth gradient, quality >= 75 | every channel within ±8 |

## Teaching Notes

### JPEG vs QOI: spatial vs frequency domain

QOI (IC03) predicts "this pixel is close to the previous pixel" and codes the
small difference. JPEG asks a different question: "if I represent this 8×8
patch as a sum of cosine waves, which waves matter?" Both exploit spatial
redundancy, but JPEG's frequency-domain representation is much more powerful
for photographs with smooth gradients and complex textures.

| Codec | Domain | Lossless? | Good for |
|-------|--------|-----------|----------|
| BMP | Spatial (raw) | Yes | Simplicity, editing |
| QOI | Spatial (delta) | Yes | Fast encode/decode, exact pixels |
| PNG | Spatial (prediction + DEFLATE) | Yes | Screenshots, line art, icons |
| JPEG | Frequency (DCT) | No | Photographs, web images |

### Where the loss comes from

The encoding pipeline has exactly one lossy step: **quantization** (Step 4).
Every other step is reversible:
- Colour conversion: invertible within 1 LSB rounding
- DCT: perfectly invertible (given infinite precision)
- Zigzag: a pure permutation
- Huffman: lossless entropy coding

Increasing quality means dividing by smaller quantization table values, which
preserves more of the DCT coefficients at full precision. At quality=100, most
entries become 1 (divide-by-1 = no change), and only floating-point rounding
is lost.

### Why DCT, not wavelet or FFT?

- **Wavelet (JPEG 2000)**: wavelets handle the full image at once, avoiding
  visible 8×8 block boundaries ("blocking artefacts") at low quality. But
  baseline JPEG's 8×8 DCT is simpler and its hardware support is ubiquitous.
- **FFT**: the Discrete Fourier Transform produces complex outputs and assumes
  periodic signals (causing edge wrap-around). The DCT-II assumes an even
  reflection at the boundaries, which better matches the natural continuity of
  images. The DCT is also real-valued, halving storage.

### Blocking artefacts

At low quality (≤ 30), the block boundaries become visible as a grid of 8×8
tiles with discontinuous brightness. This "blocking" artefact is the signature
tell of aggressive JPEG compression. It happens because each block is quantized
independently: the encoder doesn't know that a coefficient in one block should
"agree" with its neighbour.

### Chroma subsampling

The encoder writes **4:4:4**: Y, Cb, Cr all at full resolution. Most
real-world JPEG files use **4:2:0**: Cb and Cr are stored at half horizontal
and half vertical resolution. Because the eye is less sensitive to colour than
brightness, this halves chroma data with little visible impact. The decoder
reads it (Step 10); the encoder does not write it.

### Connecting to DSP02 and CMP04

- **DSP02** (DCT spec): Steps 3 and 8 above are a direct application of
  `dct_2d` / `idct_2d` from DSP02's Phase 4 API.
- **CMP04** (Huffman spec): the same canonical Huffman construction, with the
  code tables from Annex K of T.81 embedded in this crate.

---

## Crate Layout

```
code/packages/rust/image-codec-jpeg/
├── Cargo.toml   BUILD   README.md   CHANGELOG.d/
├── src/
│   ├── lib.rs       (JpegCodec, encode_jpeg, decode_jpeg)
│   ├── error.rs     (JpegError, fallible buffers)
│   ├── idct.rs      (8x8 inverse DCT)
│   ├── limits.rs    (DecodeLimits and the frame-size arithmetic)
│   ├── color.rs     (BT.601 forward/inverse)
│   ├── quantize.rs  (Annex K tables, quality scaling)
│   ├── entropy.rs   (bit I/O, Huffman tables, DC/AC coding)
│   ├── upsample.rs  (chroma upsampling)
│   ├── encoder.rs   (RGBA to JFIF)
│   └── decoder.rs   (marker parsing and scan decoding)
└── tests/           (reference fixtures, hostile corpus, property and fuzz)
```

Warrant: `code/specs/image-codec-jpeg.warrant`.

---

## Dependencies

| Crate | Used for |
|-------|---------|
| `dsp-dct` | Forward DCT-II (the decoder has its own inverse) |
| `pixel-container` | `PixelContainer` and the `ImageCodec` trait |

No external (crates.io) libraries. No `unsafe`. No `std::io`; all I/O through
`&[u8]` slices and `Vec<u8>`.
