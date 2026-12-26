## [Unreleased] - typed rejections, canvas composition

### Added

- `try_encode_gif` returns `Result<Vec<u8>, GifEncodeError>` and
  `try_decode_gif` returns `Result<PixelContainer, GifDecodeError>`.
  `encode_gif` and `decode_gif` keep their signatures and delegate to them; a
  refused image still gives an empty `Vec` from `encode_gif` and
  `ImageCodec::encode` (#23333).
- `MAX_PIXELS` (decoder only), `MAX_DIMENSION`, `LzwError`. The encoder
  refuses only what GIF cannot hold, and its peak heap is measured.
- Property tests, an encoder fuzz test, SAT proofs of the LZW width step and
  the size arithmetic, and `code/specs/image-codec-gif.warrant`.
- `DecodeLimits`, `try_decode_gif_with_limits`, the `_counting` forms,
  `InputTooLarge` and `OutOfMemory`.
- A CWE declaration with an exploit test per class, no-panic and numeric
  lints, `forbid(unsafe_code)` and an empty capability manifest.

### Changed

- In decoder and encoder alike, buffers whose size follows the input or image
  are allocated fallibly (`OutOfMemory`); only the palette, the median-cut
  bucket list and the code tables, with fixed bounds, are not. A broken internal invariant is a typed
  `Internal` error instead of silently wrong pixels. LZW strings are rebuilt
  in place without per-code allocation, and de-interlacing no longer copies.
- An unknown version's bytes are escaped in the error message.
- Files over 64 MiB are refused by default.

- The decoded image is the canvas: the frame is placed at its offset on the
  logical screen, which grows to fit it.

### Fixed

- A side over 65535 was written modulo 65536 into a corrupt file (#23287).
- A code cut off at the end of the data was padded with zeros into an invented
  pixel (#23286).
- In a quantized image with transparency, dark opaque pixels could be matched
  to the transparent slot and vanish.
- A wrong-length buffer panicked; empty images were written; 0x0 images were
  decoded; the encoder kept oversized copies of the pixels while
  quantizing.
- Malformed Graphic Control Extensions are refused, as in Chromium.
- A color index the table does not have, or a file with no color table, is
  opaque black, as in Chromium, instead of an error.
