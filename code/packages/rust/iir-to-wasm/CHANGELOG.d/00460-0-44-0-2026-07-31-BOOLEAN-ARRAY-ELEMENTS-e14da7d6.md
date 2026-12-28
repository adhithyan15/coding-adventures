## [0.44.0] — 2026-07-31 (boolean array elements)

`array<bool>` now uses full-width i32 cells in linear memory. The four-byte
stride preserves the existing i32 load/store representation without allowing
adjacent boolean writes to overlap.

