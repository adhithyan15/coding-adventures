/**
 * @coding-adventures/pixel-container
 *
 * IC00: Universal RGBA8 pixel buffer and image codec interface.
 *
 * This is the zero-dependency foundation for the IC image codec series.
 * Every image codec (BMP, PPM, QOI, PNG, ...) depends only on this package.
 * The paint stack (paint-instructions, paint-vm) re-exports these types so
 * that existing imports continue to work unchanged.
 *
 * ## Layout
 *
 * Pixels are stored row-major, top-left origin, RGBA interleaved:
 *
 *   offset = (y * width + x) * 4
 *   data[offset + 0] = R
 *   data[offset + 1] = G
 *   data[offset + 2] = B
 *   data[offset + 3] = A
 *
 * Every pixel is always 4 bytes — channel count and bit depth are fixed at
 * 4 channels, 8 bits each. This keeps codec implementations simple: no
 * conditional logic for RGB vs RGBA, no 16-bit paths.
 *
 * ## Why fixed RGBA8?
 *
 * The three codecs in this series (BMP, PPM, QOI) all operate on RGBA8 pixels.
 * Supporting variable channels and bit depths at the type level would require
 * conditional logic in every encode/decode path, every test, and every caller.
 * Fixed RGBA8 is the "lingua franca" of GPU textures and browser canvases.
 */
export const VERSION = "0.1.0";

// ============================================================================
// PixelContainer — the one data type
// ============================================================================

/**
 * A fixed-format RGBA8 pixel buffer.
 *
 * `data` is a flat Uint8Array of `width × height × 4` bytes.
 * The `data` property is readonly (you cannot swap in a different array), but
 * the array contents are mutable — setPixel() and fillPixels() both work by
 * writing directly into `data[i]`.
 *
 * Example — 2×1 image: one red pixel then one blue pixel:
 *
 *   const c = createPixelContainer(2, 1);
 *   setPixel(c, 0, 0, 255, 0, 0, 255); // (x=0, y=0) → red
 *   setPixel(c, 1, 0, 0, 0, 255, 255); // (x=1, y=0) → blue
 *   pixelAt(c, 0, 0); // → [255, 0, 0, 255]
 *   pixelAt(c, 1, 0); // → [0, 0, 255, 255]
 */
export interface PixelContainer {
  readonly width: number;
  readonly height: number;
  readonly data: Uint8Array; // RGBA8 row-major, offset = (y*width+x)*4
}

// ============================================================================
// ImageCodec — encode/decode contract
// ============================================================================

/**
 * An image codec: converts a PixelContainer to file bytes and back.
 *
 * Encode pipeline:
 *   const pixels = createPixelContainer(320, 240);
 *   fillPixels(pixels, 128, 0, 200, 255);     // purple
 *   const bytes = codec.encode(pixels);        // → BMP / PPM / QOI bytes
 *   fs.writeFileSync("out.bmp", Buffer.from(bytes));
 *
 * Decode pipeline:
 *   const raw = fs.readFileSync("photo.bmp");
 *   const pixels = codec.decode(new Uint8Array(raw));
 *   const [r, g, b, a] = pixelAt(pixels, 10, 20);
 */
export interface ImageCodec {
  readonly mimeType: string; // e.g. "image/bmp", "image/x-portable-pixmap"
  encode(pixels: PixelContainer): Uint8Array;
  decode(bytes: Uint8Array): PixelContainer;
}

// ============================================================================
// Limits and addressing
// ============================================================================

/**
 * The largest image, in pixels, `createPixelContainer` will allocate:
 * 2^26, which is 8192 x 8192, or 256 MiB of RGBA8. Big enough for any figure
 * or page this repository renders, small enough that one bad request cannot
 * take a process's memory with it.
 */
export const MAX_PIXELS = 1 << 26;

/**
 * The longest a single side may be. A zero-area image passes the pixel cap
 * whatever its other side is, so 0 x 2^53 would allocate nothing yet tell
 * every row-by-row consumer to loop 2^53 times. Capping each side at
 * MAX_PIXELS too keeps any loop over rows or columns bounded.
 */
export const MAX_SIDE = MAX_PIXELS;

/**
 * The byte offset of pixel (x, y), or -1 if (x, y) names no pixel.
 *
 * "Names a pixel" means both coordinates are whole numbers inside the image
 * AND the pixel's four bytes are inside the buffer. The integer check
 * matters: with x = 0.5 the offset would be 2, and the "pixel" read would be
 * the blue and alpha of one pixel followed by the red and green of the next.
 * NaN fails every comparison, so without it NaN passed the bounds check too.
 * The buffer check matters because PixelContainer is an interface, and a
 * hand-built one can claim more pixels than its buffer holds.
 */
function offsetOf(c: PixelContainer, x: number, y: number): number {
  if (!Number.isInteger(x) || !Number.isInteger(y)) return -1;
  if (x < 0 || x >= c.width || y < 0 || y >= c.height) return -1;
  const i = (y * c.width + x) * 4;
  return i + 4 <= c.data.length ? i : -1;
}

// ============================================================================
// createPixelContainer — factory
// ============================================================================

/**
 * Create a new pixel container filled with transparent black (R=G=B=A=0).
 *
 * `width` and `height` must be non-negative integers. A 0×0 container is
 * valid and has an empty data array.
 *
 * Example:
 *   const c = createPixelContainer(320, 240);
 *   console.log(c.data.length); // 307200 (320 * 240 * 4)
 */
export function createPixelContainer(width: number, height: number): PixelContainer {
  // A container's dimensions are used to index its buffer, so they must be
  // what an index is: a non-negative whole number. 1.5 would make `width`
  // disagree with the buffer; NaN would make a zero-length buffer that claims
  // a width. And the product is capped, because the buffer is allocated
  // here, at once: a caller asking for 100,000 x 100,000 pixels should get a
  // RangeError, not a 40 GB allocation attempt.
  for (const [name, value] of [["width", width], ["height", height]] as const) {
    if (!Number.isSafeInteger(value) || value < 0) {
      throw new RangeError(`pixel-container: ${name} must be a non-negative integer, got ${value}`);
    }
  }
  if (width > MAX_SIDE || height > MAX_SIDE) {
    throw new RangeError(
      `pixel-container: ${width} x ${height} has a side longer than MAX_SIDE (${MAX_SIDE})`,
    );
  }
  if (width * height > MAX_PIXELS) {
    throw new RangeError(
      `pixel-container: ${width} x ${height} is more than MAX_PIXELS (${MAX_PIXELS}) pixels`,
    );
  }
  return {
    width,
    height,
    data: new Uint8Array(width * height * 4),
  };
}

// ============================================================================
// pixelAt — read one pixel
// ============================================================================

/**
 * Return the RGBA components of the pixel at column `x`, row `y`.
 *
 * Returns [0, 0, 0, 0] for out-of-bounds coordinates so callers do not need
 * to bounds-check before reading border pixels.
 *
 * Example:
 *   const c = createPixelContainer(4, 4);
 *   setPixel(c, 1, 2, 200, 100, 50, 255);
 *   pixelAt(c, 1, 2);  // → [200, 100, 50, 255]
 *   pixelAt(c, 99, 0); // → [0, 0, 0, 0]  (out of bounds)
 */
export function pixelAt(
  c: PixelContainer,
  x: number,
  y: number,
): [number, number, number, number] {
  const i = offsetOf(c, x, y);
  if (i < 0) return [0, 0, 0, 0];
  return [c.data[i]!, c.data[i + 1]!, c.data[i + 2]!, c.data[i + 3]!];
}

// ============================================================================
// setPixel — write one pixel
// ============================================================================

/**
 * Write the RGBA components of the pixel at column `x`, row `y`.
 *
 * No-op for out-of-bounds coordinates.
 *
 * Values are expected in [0, 255]. They are written as-is into the Uint8Array,
 * which does NOT clamp: it truncates toward zero, then wraps modulo 256, so
 * 256 is stored as 0 and -1 as 255. Clamp before calling if that matters.
 *
 * Example:
 *   setPixel(c, 2, 3, 255, 128, 0, 255); // orange at (2, 3)
 */
export function setPixel(
  c: PixelContainer,
  x: number,
  y: number,
  r: number,
  g: number,
  b: number,
  a: number,
): void {
  const i = offsetOf(c, x, y);
  if (i < 0) return;
  c.data[i]     = r;
  c.data[i + 1] = g;
  c.data[i + 2] = b;
  c.data[i + 3] = a;
}

// ============================================================================
// fillPixels — flood the whole buffer with one colour
// ============================================================================

/**
 * Set every pixel in the container to the given RGBA colour.
 *
 * Useful for clearing a canvas before drawing, or for creating solid-colour
 * test fixtures:
 *
 *   fillPixels(c, 255, 255, 255, 255); // solid white
 *   fillPixels(c, 0, 0, 0, 0);         // transparent black (clear)
 *   fillPixels(c, 0, 0, 128, 255);     // solid navy blue
 */
export function fillPixels(
  c: PixelContainer,
  r: number,
  g: number,
  b: number,
  a: number,
): void {
  for (let i = 0; i < c.data.length; i += 4) {
    c.data[i]     = r;
    c.data[i + 1] = g;
    c.data[i + 2] = b;
    c.data[i + 3] = a;
  }
}
