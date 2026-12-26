/**
 * Property and fuzz tests for pixel-container (REPO01 1b).
 *
 * A pixel container is a flat RGBA8 buffer, and every function indexes into
 * it with `(y * width + x) * 4`. The properties that keep that safe:
 *
 *   1. A pixel inside the image round-trips: what setPixel writes, pixelAt
 *      reads back (as a byte, the way Uint8Array stores any number).
 *   2. Any coordinate that does not name a pixel -- negative, past the edge,
 *      fractional, NaN, infinite -- reads as transparent black and writes
 *      nothing. A fractional x must not read half of one pixel and half of
 *      the next.
 *   3. setPixel changes exactly the four bytes of its pixel.
 *   4. createPixelContainer refuses dimensions that cannot describe an
 *      image, or would allocate without limit, with a RangeError.
 *
 * Seeded (xorshift32), so every failure names a reproducible case.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { MAX_PIXELS, MAX_SIDE, createPixelContainer, fillPixels, pixelAt, setPixel, type PixelContainer } from "../src/index.js";

class Rng {
  private state: number;
  constructor(seed: number) {
    this.state = seed >>> 0 || 1;
  }
  below(bound: number): number {
    let x = this.state;
    x ^= x << 13;
    x >>>= 0;
    x ^= x >>> 17;
    x ^= x << 5;
    this.state = x >>> 0;
    return this.state % bound;
  }
}

const ODD_COORDINATES = [-1, -0.5, 0.5, 1.5, Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, 1e9, -1e9, Number.MAX_SAFE_INTEGER + 2];
const ODD_CHANNELS = [-1, 256, 300, 1.7, -0.2, Number.NaN, Number.POSITIVE_INFINITY, 1e10];

/** What a Uint8Array stores for `value`: truncate, then wrap modulo 256 (NaN and infinities are 0). */
function asByte(value: number): number {
  return new Uint8Array([value])[0]!;
}

function container(rng: Rng): PixelContainer {
  return createPixelContainer(1 + rng.below(12), 1 + rng.below(12));
}

describe("a pixel inside the image round-trips", () => {
  it("over 5000 random writes, including channel values a byte cannot hold", () => {
    const rng = new Rng(0x91c5);
    for (let index = 0; index < 5000; index++) {
      const c = container(rng);
      const x = rng.below(c.width);
      const y = rng.below(c.height);
      const channel = () => (rng.below(4) === 0 ? ODD_CHANNELS[rng.below(ODD_CHANNELS.length)]! : rng.below(256));
      const rgba = [channel(), channel(), channel(), channel()] as const;
      setPixel(c, x, y, ...rgba);
      expect(pixelAt(c, x, y)).toEqual(rgba.map(asByte));
    }
  });
});

describe("a coordinate that names no pixel reads as transparent and writes nothing", () => {
  it("over 5000 random coordinates mixing valid and invalid axes", () => {
    const rng = new Rng(0x0b0b);
    for (let index = 0; index < 5000; index++) {
      const c = container(rng);
      fillPixels(c, 10, 20, 30, 40);
      const before = Uint8Array.from(c.data);
      const odd = () => ODD_COORDINATES[rng.below(ODD_COORDINATES.length)]!;
      const [x, y] = rng.below(3) === 0 ? [odd(), rng.below(c.height)] : rng.below(2) === 0 ? [rng.below(c.width), odd()] : [odd(), odd()];
      // An "odd" value can still land inside a large-enough image only if it
      // is a non-negative integer below the edge; none of ODD_COORDINATES is.
      expect(pixelAt(c, x, y)).toEqual([0, 0, 0, 0]);
      setPixel(c, x, y, 1, 2, 3, 4);
      expect(c.data).toEqual(before);
    }
  });

  it("a fractional x does not read across two pixels (negative control for the old indexing)", () => {
    const c = createPixelContainer(3, 1);
    setPixel(c, 0, 0, 1, 2, 3, 4);
    setPixel(c, 1, 0, 5, 6, 7, 8);
    // (0 * 3 + 0.5) * 4 = 2: bytes 2..5 would be [3, 4, 5, 6], a pixel that
    // does not exist.
    expect(pixelAt(c, 0.5, 0)).toEqual([0, 0, 0, 0]);
  });

  it("a container whose buffer is shorter than its dimensions reads as transparent past the buffer", () => {
    // PixelContainer is an interface; a hand-built one can disagree with
    // itself. Reading must not return undefined channels.
    const lying: PixelContainer = { width: 4, height: 4, data: new Uint8Array(8) };
    expect(pixelAt(lying, 3, 3)).toEqual([0, 0, 0, 0]);
    setPixel(lying, 3, 3, 9, 9, 9, 9);
    expect([...lying.data]).toEqual([0, 0, 0, 0, 0, 0, 0, 0]);
  });
});

describe("setPixel changes exactly its own four bytes", () => {
  it("over 3000 random writes", () => {
    const rng = new Rng(0x5e7);
    for (let index = 0; index < 3000; index++) {
      const c = container(rng);
      fillPixels(c, 7, 7, 7, 7);
      const x = rng.below(c.width);
      const y = rng.below(c.height);
      setPixel(c, x, y, 1, 2, 3, 4);
      const at = (y * c.width + x) * 4;
      for (let i = 0; i < c.data.length; i++) {
        const expected = i >= at && i < at + 4 ? i - at + 1 : 7;
        if (c.data[i] !== expected) throw new Error(`case ${index}: byte ${i} is ${c.data[i]}, expected ${expected}`);
      }
    }
  });
});

describe("createPixelContainer refuses dimensions that describe no image", () => {
  it("accepts zero and ordinary sizes, with a buffer of exactly width * height * 4 bytes", () => {
    for (const [w, h] of [[0, 0], [0, 5], [5, 0], [1, 1], [640, 480]] as const) {
      expect(createPixelContainer(w, h).data.length).toBe(w * h * 4);
    }
  });

  it("refuses negative, fractional, non-finite and oversized dimensions with a RangeError", () => {
    const bad = [[-1, 1], [1, -1], [1.5, 2], [2, 0.5], [Number.NaN, 1], [1, Number.POSITIVE_INFINITY], [MAX_PIXELS + 1, 1], [100_000, 100_000]];
    for (const [w, h] of bad) {
      expect(() => createPixelContainer(w!, h!)).toThrow(RangeError);
    }
  });
  it("a zero-area image still has each side capped, so row and column loops stay bounded", () => {
    expect(createPixelContainer(0, MAX_SIDE).data.length).toBe(0);
    expect(createPixelContainer(MAX_SIDE, 0).data.length).toBe(0);
    for (const [w, h] of [[0, MAX_SIDE + 1], [MAX_SIDE + 1, 0], [0, Number.MAX_SAFE_INTEGER]] as const) {
      expect(() => createPixelContainer(w, h)).toThrow(RangeError);
    }
  });
});
