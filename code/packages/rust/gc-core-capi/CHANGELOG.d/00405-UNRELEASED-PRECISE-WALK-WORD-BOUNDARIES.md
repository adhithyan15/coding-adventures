### Fixed

- Preserve complete conservative candidate words when a precise stack walk meets
  an incomplete frame record or a frame boundary off the SP-relative eight-byte
  grid. Reject an off-grid start before splitting the prefix and an off-grid
  caller link before resolving maps. Scan readable short tails through the
  existing remainder fallback while preserving valid mapped-frame precision.
- Add owned-buffer geometry cases for every short tail and absolute SP alignment,
  plus local-heap regressions pairing live-root retention with cold reclamation.
