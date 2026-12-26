# image-codec-jpeg

Baseline JPEG (JFIF SOF0) encoder and decoder in pure Rust. IC04 implementation.

## What it does

Encodes a `PixelContainer` (RGBA8 pixel buffer) into a complete JFIF/JPEG byte
stream, and decodes JFIF/JPEG bytes back into a `PixelContainer`.

The contract (limits, error cases, supported modes) is stated in the Warrant
document [`code/specs/image-codec-jpeg.warrant`](../../../specs/image-codec-jpeg.warrant)
and the prose spec [IC04](../../../specs/IC04-image-codec-jpeg.md).
The weakness (CWE) classes and how each is closed are declared in
[`image-codec-jpeg.hardening.json`](../../../specs/image-codec-jpeg.hardening.json).

## How it fits in the stack

```
paint-instructions  →  image-codec-jpeg  →  JPEG files
pixel-container     ↗
dsp-dct             ↗  (2-D forward DCT)
```

`image-codec-jpeg` depends only on:
- `pixel-container` — for `PixelContainer` and `ImageCodec`
- `dsp-dct` — for the encoder's 2-D forward DCT (the decoder's inverse is
  `src/idct.rs`, which does not allocate)

## Usage

```rust
use pixel_container::PixelContainer;
use image_codec_jpeg::{encode_jpeg, decode_jpeg, JpegCodec};
use pixel_container::ImageCodec;

// Encode at default quality (75)
let mut image = PixelContainer::new(640, 480);
// ... fill pixels ...
let jpeg_bytes = encode_jpeg(&image);

// Encode at a custom quality level
let codec = JpegCodec::new(90); // quality 1–100
let jpeg_bytes = codec.encode(&image);

// Decode
let decoded = decode_jpeg(&jpeg_bytes).expect("invalid JPEG");
println!("{}×{}", decoded.width, decoded.height);
```

## Decoding untrusted bytes

Every refusal is a typed `JpegError`. A JPEG states its own size, so a tiny
file can ask for gigabytes; the decoder checks, before allocating, that

- the file is at most 64 MiB,
- the frame has at most `4096 * 4096` pixels (the cap the GIF decoder uses).

Set your own caps with `DecodeLimits`:

```rust
use image_codec_jpeg::{decode_jpeg_with_limits, DecodeLimits};

let limits = DecodeLimits { max_pixels: 1920 * 1080, ..DecodeLimits::default() };
assert!(decode_jpeg_with_limits(b"not a jpeg", &limits).is_err());
```

## Damaged files

Truncated and damaged files decode as libjpeg-turbo, and so a browser, decodes
them: missing blocks are mid grey. What libjpeg refuses is still an error. Ask
for the warnings to find out:

```rust
use image_codec_jpeg::{decode_jpeg_detailed, encode_jpeg, DecodeLimits};
use pixel_container::PixelContainer;

let file = encode_jpeg(&PixelContainer::new(64, 64));
let cut = &file[..file.len() - 10];
let decoded = decode_jpeg_detailed(cut, &DecodeLimits::default()).unwrap();
assert!(decoded.warnings.truncated);
```

## Encoding

`encode_jpeg_inner` and `JpegCodec::try_encode` return
`Result<Vec<u8>, JpegError>`: dimensions must be 1 to 65535 and the buffer
exactly `width * height * 4` bytes. `ImageCodec::encode` and `encode_jpeg`
cannot report an error, so for such an image they return no bytes.

## JPEG basics

JPEG compression has five stages:

1. **Colour transform** — RGB → YCbCr (separates brightness from colour)
2. **Block splitting** — 8×8 pixel blocks
3. **DCT** — converts pixel values to spatial frequencies
4. **Quantization** — divides frequencies by step sizes (lossy!)
5. **Huffman coding** — lossless entropy compression

Decoding reverses these steps exactly.

## Quality parameter

| Quality | Description                          |
|---------|--------------------------------------|
| 100     | Near-lossless (large files)          |
| 75      | Default — good balance (recommended) |
| 50      | Annex K base tables unchanged        |
| 1       | Maximum compression (visible artefacts) |

## Format support

- Encoder: baseline JFIF, 4:4:4, embedded Annex K Huffman tables
- Decoder: sequential Huffman DCT (SOF0 and SOF1), 8-bit samples, grey,
  YCbCr or RGB, any whole sampling ratio, restart intervals
- Refused by name: progressive, lossless, hierarchical and arithmetic JPEG,
  12-bit samples, CMYK and YCCK, files with several scans. EXIF orientation is
  not applied.

On files written by libjpeg-turbo, every channel is within 3 levels of
libjpeg-turbo's own decode (`tests/reference.rs`).

## Round-trip accuracy

| Input | Tolerance per channel |
|---------|----------------------|
| any image, quality 100 | ±4 |
| flat colour, quality 75+ | ±3 |
| smooth gradient, quality 75+ | ±8 |

## Testing

```sh
cargo test -p image-codec-jpeg
cargo test -p image-codec-jpeg --release
# a longer fuzz run; seeds are arguments, nothing reads the environment
cargo test --release -p image-codec-jpeg --test explore -- --from 1000 --count 50
```

Exploit tests are named `cwe_<id>_...`.
