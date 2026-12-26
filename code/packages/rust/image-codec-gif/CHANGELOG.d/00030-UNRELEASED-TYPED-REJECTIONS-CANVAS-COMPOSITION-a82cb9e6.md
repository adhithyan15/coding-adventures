## [Unreleased] - typed rejections, canvas composition

### Changed (breaking)

- `encode_gif` returns `Result<Vec<u8>, GifEncodeError>`, and `decode_gif`
  returns `Result<PixelContainer, GifDecodeError>`. `ImageCodec::encode`
  returns an empty `Vec` for a refused image.
- The decoded image is the canvas: the frame is placed at its offset on the
  logical screen, which grows to fit it.

### Fixed

- A side over 65535 was written modulo 65536 into a corrupt file (#23287).
- A code cut off at the end of the data was padded with zeros into an invented
  pixel (#23286).
- In a quantized image with transparency, dark opaque pixels could be matched
  to the transparent slot and vanish.
- A wrong-length buffer panicked; empty images were written; 0x0 images were
  decoded; over-limit images could be encoded that could not be decoded.
- Color indices past the table and malformed Graphic Control Extensions are
  refused.

### Added

- `MAX_PIXELS`, `MAX_DIMENSION`, `LzwError`.
- Property tests, an encoder fuzz test, SAT proofs of the LZW width step and
  the size arithmetic, and `code/specs/image-codec-gif.warrant`.
