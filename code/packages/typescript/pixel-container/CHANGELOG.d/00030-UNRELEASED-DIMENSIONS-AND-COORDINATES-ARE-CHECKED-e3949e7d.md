## Unreleased — dimensions and coordinates are checked

### Fixed

Found by the REPO01 1b property tests:

- A fractional coordinate passed the bounds check, so `pixelAt(c, 0.5, 0)`
  returned bytes from two neighbouring pixels. `NaN` passed too, and
  `pixelAt` returned `undefined` channels. A coordinate that is not a whole
  number inside the image now reads as transparent black and writes nothing,
  as one past the edge always did. So does one whose bytes lie past the end
  of a hand-built container's buffer.
- `createPixelContainer` accepted fractional, negative, `NaN` and enormous
  dimensions. It now throws a `RangeError` unless both are non-negative
  integers with a product at most the new `MAX_PIXELS` (2^26).

### Verified

- `tests/properties.test.ts`:
  - 5,000 in-image writes round-trip, including channel values a byte cannot
    hold;
  - 5,000 invalid coordinates read transparent and write nothing;
  - 3,000 writes change exactly their own four bytes.
- Every library package that depends on this one still passes its own
  suite against it: image-geometric-transforms, image-point-ops,
  image-codec-png/qoi/ppm/bmp, path-raster, paint-instructions and
  diagram-to-paint.
- 31 tests; 100% lines and branches.

