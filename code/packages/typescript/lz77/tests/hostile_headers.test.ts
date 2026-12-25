/**
 * Security regression tests: hostile headers must not drive work or memory.
 *
 * Each case is a few bytes of input whose header claims an enormous count or
 * length.  An implementation that sized an allocation or loop from the claim
 * would exhaust memory or run for minutes; these tests assert bounded time
 * and a typed refusal, plus round trips over every input of length <= 2 and a
 * seeded random sample.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { Lz77Error, compress, decompress } from "../src/lz77.js";

const LIMIT_MS = 10_000;

function quick<T>(fn: () => T): T {
  const start = Date.now();
  const out = fn();
  // Elapsed milliseconds; failing here means hostile input took too long.
  expect(Date.now() - start).toBeLessThan(LIMIT_MS);
  return out;
}

const bytes = (...b: number[]) => new Uint8Array(b);
const text = (u: Uint8Array) => new TextDecoder().decode(u);
const u32 = (n: number) => [(n >>> 24) & 255, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];

// Small deterministic PRNG (mulberry32).
function rng(seed: number) {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

// The error code a call fails with.  A call that returns anything at all, a
// partial result included, reports "returned", so it can never pass for a
// refusal.
function codeOf(fn: () => unknown): string {
  try {
    fn();
  } catch (error) {
    return error instanceof Lz77Error ? error.code : "not an Lz77Error";
  }
  return "returned";
}

describe("lz77 hostile headers", () => {
  it("max count header only", () => {
    expect(quick(() => codeOf(() => decompress(bytes(255, 255, 255, 255))))).toBe(
      "TOKEN_LIMIT_EXCEEDED",
    );
  });

  it("count larger than the tokens present is refused, never a prefix", () => {
    const two = [0, 0, 0, 104, 0, 0, 0, 105];
    // A count over the token budget is judged on the count alone.
    const huge = bytes(255, 255, 255, 255, ...two);
    expect(quick(() => codeOf(() => decompress(huge)))).toBe("TOKEN_LIMIT_EXCEEDED");
    expect(codeOf(() => decompress(bytes(255, 255, 255, 255, ...two, 0, 0, 0)))).toBe(
      "TOKEN_LIMIT_EXCEEDED",
    );
    // A count within the budget, one token and then half a token short.
    expect(codeOf(() => decompress(bytes(0, 0, 0, 3, ...two)))).toBe("TRUNCATED_INPUT");
    expect(codeOf(() => decompress(bytes(0, 0, 0, 3, ...two, 0, 0, 0)))).toBe("TRUNCATED_INPUT");
  });

  it("count smaller than the bytes present is refused", () => {
    expect(codeOf(() => decompress(bytes(0, 0, 0, 1, 0, 0, 0, 104, 0, 0, 0, 105)))).toBe(
      "TRAILING_BYTES",
    );
  });

  it("invalid offsets are refused, never a prefix", () => {
    expect(codeOf(() => decompress(bytes(0, 0, 0, 1, 0, 5, 3, 120)))).toBe("OFFSET_OUT_OF_RANGE");
    expect(codeOf(() => decompress(bytes(0, 0, 0, 1, 0, 0, 3, 120)))).toBe("OFFSET_OUT_OF_RANGE");
    expect(codeOf(() => decompress(bytes(0, 0, 0, 2, 0, 0, 0, 97, 0, 9, 2, 122)))).toBe(
      "OFFSET_OUT_OF_RANGE",
    );
  });
});

describe("lz77 round trips", () => {
  it("round-trips every input of length <= 2", () => {
    const inputs: Uint8Array[] = [bytes()];
    for (let a = 0; a < 256; a++) {
      inputs.push(bytes(a));
      for (let b = 0; b < 256; b++) inputs.push(bytes(a, b));
    }
    for (const d of inputs) {
      expect(decompress(compress(d))).toEqual(d);
    }
  });

  it("round-trips a seeded random sample", () => {
    const next = rng(0x5eed);
    const alphabets = [2, 4, 16, 256];
    for (let i = 0; i < 300; i++) {
      const len = 3 + Math.floor(next() * 597);
      const d = new Uint8Array(len);
      for (let j = 0; j < len; j++) d[j] = Math.floor(next() * alphabets[i % 4]);
      expect(decompress(compress(d))).toEqual(d);
    }
  });
});
