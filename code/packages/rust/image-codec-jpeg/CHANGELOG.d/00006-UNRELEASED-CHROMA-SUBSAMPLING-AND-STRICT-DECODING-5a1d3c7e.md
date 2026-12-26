## [Unreleased] - chroma subsampling, restart intervals, strict decoding

### Fixed

- 4:2:2, 4:4:0 and 4:2:0 files decoded to garbage with `Ok` (#23126). They are
  now decoded, with libjpeg's triangle upsampling.
- Restart intervals were ignored, giving garbage with `Ok` (#23225).
- Huffman tables followed the quantization table id instead of the scan
  header (#23226).
- A truncated or corrupt scan returned `Ok` with green areas (#23228). Every
  such file is now an error.
- The encoder panicked on a short pixel buffer, ignored a long one, and wrote
  only the low 16 bits of dimensions above 65535 (#23288).
- Now refused: samples other than 8-bit, AC runs past the block, a missing
  EOI or a stray marker, a second SOF0, duplicate component ids or Huffman
  symbols, a zero quantization value, RGB colour space. Progressive and other
  frame types are named in the error (#23231, part).
- IC04 matches the crate's errors, components and dependencies (#23289).

### Changed

- `encode_jpeg_inner` returns `Result<Vec<u8>, JpegError>`;
  `decode_jpeg_inner` and `decode_jpeg_with_limits` return `JpegError`.
  `ImageCodec::encode` and `encode_jpeg` return no bytes for an image they
  cannot encode.
- `DecodeLimits` gains `max_input_bytes` (default 64 MiB).
- Sample planes are bytes, not floats, and the encoder keeps none: peak decode
  memory falls from about 16 to 7 bytes a pixel.
- A block with no AC coefficients is written as one end-of-block code.

### Added

- `JpegError`, `JpegCodec::try_encode`.
- Reference fixtures from libjpeg-turbo, property and encoder fuzz tests, SAT
  proofs of the frame-size arithmetic, and `code/specs/image-codec-jpeg.warrant`.
