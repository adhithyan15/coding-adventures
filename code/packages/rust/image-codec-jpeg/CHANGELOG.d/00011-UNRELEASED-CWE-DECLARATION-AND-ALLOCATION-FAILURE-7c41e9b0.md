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
