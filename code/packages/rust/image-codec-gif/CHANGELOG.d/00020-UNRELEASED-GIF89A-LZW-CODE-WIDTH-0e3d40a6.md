## [Unreleased] — GIF89a LZW code width

### Fixed

- **LZW code width (#23224).** Encoder and decoder both widened codes one table
  entry early, and the two errors cancelled in self round trips. GIFs written by
  other encoders were rejected once their codes crossed a width boundary, and
  `encode_gif` output could not be read by other decoders. Both now follow the
  GIF89a rule (IC07 §7.4), and the encoder widens before EOI when the decoder
  will have. **The bytes `encode_gif` produces change** for any image whose
  stream crosses a boundary.
- **Repeated CLEAR (part of #23229).** A CLEAR straight after a CLEAR is a
  second reset. At the start of a stream it used to decode as two extra pixels;
  later in a stream it was rejected.

### Added

- Interoperability fixtures from ImageMagick and Pillow, encoder output verified
  by Pillow and giflib, property tests, and a hostile-input corpus.

### Removed

- A first-byte table in the LZW decoder that was written and never read.

