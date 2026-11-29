# Changelog

## Unreleased

- Add the 52-byte `FTLE` erase-intent frame with explicit scalar and mask
  validation, CRC-32C, zero-value refusals and detached decode results. Verify
  the published nine-page and 128-page frames, independent checksum oracle,
  exhaustive small masks and clean-controlled bit-order, tail-bit and checksum
  mutations.
