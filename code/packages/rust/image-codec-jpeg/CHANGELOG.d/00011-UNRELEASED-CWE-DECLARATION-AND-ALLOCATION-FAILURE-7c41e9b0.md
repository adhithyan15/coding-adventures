## [Unreleased] - weakness declaration, fallible allocation, no-panic lints

### Added

- `JpegError::AllocationFailed`: a refused buffer is an error, not an abort.
- `code/specs/image-codec-jpeg.hardening.json` and a `cwe_<id>_` exploit test
  for every class it marks discharged.
- An allocation-refusal test binary, and encoder heap bounds beside the
  decoder's.

### Changed

- The no-panic and numeric lint sets are on, and `#![forbid(unsafe_code)]`.
- Fixed-array Huffman tables and a non-allocating 8x8 inverse DCT: a
  4096x4096 decode takes under an eighth of the time it did.
- Fuzz seeds are constants, or arguments to the `explore` target; nothing
  reads the environment.
- Decoded pixels can differ by a level from the earlier transform. Exact .5
  ties in blocks of frequencies 0 and 4 round up, as exact arithmetic does.
  Elsewhere float rounding next to .5 can go either way: on 3059 cjpeg files,
  67 of 9.8 million samples differ (by at most 2 after upsampling and colour
  conversion), and the largest difference from libjpeg-turbo is still 3.
- `AllocationFailed` reports the size that was asked for.
- `decode_jpeg_metered`, `WorkMeter` and `NoMeter`: a test can count the
  bytes every marker search looks at, reported once per search.
- The inverse DCT's basis is literals, not computed with libm at run time.
