## Unreleased — each side is capped

### Fixed

- A zero-area image passed the `MAX_PIXELS` cap whatever its other side was,
  so `createPixelContainer(0, 2^53 - 1)` allocated nothing but told
  row-by-row consumers to loop 2^53 times. Each side is now also capped at the
  new `MAX_SIDE` (2^26). Found in the REPO01 1b security review.
- Corrected the `setPixel` comment, which said a `Uint8Array` clamps channel
  values. It truncates and wraps: 256 is stored as 0, and -1 as 255.
- Moved the limits and `offsetOf` above `createPixelContainer`, so that
  `pixelAt`'s documentation sits above `pixelAt` again.

### Verified

- 32 tests; 100% lines and branches.

