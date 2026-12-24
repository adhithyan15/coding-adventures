/**
 * Deterministic 64-bit SplitMix64 PRNG (`BigInt` arithmetic) matching
 * `@coding-adventures/test-bootstrap`'s `SplitMix64` (`AUD09`).
 *
 * Used for reproducible humanization jitter and random arpeggiator ordering.
 * Never touches `Math.random`, `Date.now`, `performance.now`, or OS entropy.
 */

import {
  I64_MAX,
  MidiEditError,
  U64_MAX,
  safeFormatValue,
  validateSafeInt,
  validateU64,
} from "./error.js";

const MASK64 = 0xffff_ffff_ffff_ffffn;
const GOLDEN_GAMMA = 0x9e37_79b9_7f4a_7c15n;
const MIX_MUL1 = 0xbf58_476d_1ce4_e5b9n;
const MIX_MUL2 = 0x94d0_49bb_1331_11ebn;
const U64_SPAN = 1n << 64n;

const validSplitMix64 = new WeakSet<SplitMix64>();

/** Deterministic 64-bit `SplitMix64` pseudo-random number generator. */
export class SplitMix64 {
  #state: bigint;

  constructor(seed: bigint | number = 0n) {
    if (typeof seed === "number") {
      const s = validateSafeInt("seed", seed);
      if (s < 0) {
        throw MidiEditError.invalidParameter("seed", "seed must be >= 0");
      }
      this.#state = BigInt(s) & MASK64;
    } else {
      this.#state = validateU64("seed", seed) & MASK64;
    }
    validSplitMix64.add(this);
  }

  /** Current internal 64-bit state word. */
  get state(): bigint {
    return this.#state;
  }

  /** Advance state and return the next 64-bit unsigned `bigint` word. */
  nextU64(): bigint {
    this.#state = (this.#state + GOLDEN_GAMMA) & MASK64;
    let z = this.#state;
    z = ((z ^ (z >> 30n)) * MIX_MUL1) & MASK64;
    z = ((z ^ (z >> 27n)) * MIX_MUL2) & MASK64;
    return (z ^ (z >> 31n)) & MASK64;
  }

  /**
   * Unbiased rejection-sampled integer in `[0n, n - 1n]` for `n >= 1n`
   * (returns `0n` for `n <= 1n`, matching Rust `SplitMix64::bounded_u64`).
   */
  boundedU64(n: bigint | number): bigint {
    let bound: bigint;
    if (typeof n === "number") {
      const bn = validateSafeInt("n", n);
      if (bn < 0) {
        throw MidiEditError.invalidParameter("n", "n must be >= 0");
      }
      bound = BigInt(bn);
    } else if (typeof n === "bigint") {
      if (n < 0n || n > U64_SPAN) {
        throw MidiEditError.invalidParameter(
          "n",
          `n must be in 0..=2^64, got ${n}`,
        );
      }
      bound = n;
    } else {
      throw MidiEditError.invalidParameter(
        "n",
        `must be a non-negative integer or bigint, got ${safeFormatValue(n)}`,
      );
    }
    if (bound <= 1n) {
      return 0n;
    }
    if (bound === U64_SPAN) {
      return this.nextU64();
    }
    const threshold = (U64_SPAN - bound) % bound;
    // Rejection sampling terminates with probability >= 0.5 per step; cap loop at 256 iterations (**CWE-835**).
    for (let iter = 0; iter < 256; iter++) {
      const x = this.nextU64();
      if (x >= threshold) {
        return x % bound;
      }
    }
    return this.nextU64() % bound;
  }

  /** Return an unbiased `number` in `[0, n - 1]` for safe integer `n >= 0`. */
  bounded(n: number): number {
    const bn = validateSafeInt("n", n);
    if (bn < 0) {
      throw MidiEditError.invalidParameter("n", "n must be >= 0");
    }
    return Number(this.boundedU64(BigInt(bn)));
  }

  /**
   * Return an unbiased signed integer in `[-capped, +capped]` where
   * `capped = min(maxAbs, I64_MAX)`.
   */
  signedRange(maxAbs: bigint | number): bigint {
    let ma: bigint;
    if (typeof maxAbs === "number") {
      const m = validateSafeInt("max_abs", maxAbs);
      if (m < 0) {
        throw MidiEditError.invalidParameter("max_abs", "must be >= 0");
      }
      ma = BigInt(m);
    } else {
      ma = validateU64("max_abs", maxAbs);
    }
    if (ma === 0n) {
      return 0n;
    }
    const capped = ma <= I64_MAX ? ma : I64_MAX;
    const span = capped * 2n + 1n;
    const r = this.boundedU64(span);
    return r - capped;
  }

  /** Return an unbiased signed safe `number` in `[-maxAbs, +maxAbs]`. */
  signedRangeNumber(maxAbs: number): number {
    const m = validateSafeInt("max_abs", maxAbs);
    if (m < 0) {
      throw MidiEditError.invalidParameter("max_abs", "must be >= 0");
    }
    if (m === 0) {
      return 0;
    }
    return Number(this.signedRange(BigInt(m)));
  }

  /** Compare internal state with another verified `SplitMix64` instance. */
  equals(other: unknown): boolean {
    if (!(other instanceof SplitMix64) || !validSplitMix64.has(other)) {
      return false;
    }
    return this.#state === other.#state;
  }
}

/** Validate that `rng` is a genuine `SplitMix64` via `instanceof` + `WeakSet`. */
export function assertSplitMix64(rng: unknown): SplitMix64 {
  if (!(rng instanceof SplitMix64) || !validSplitMix64.has(rng)) {
    throw MidiEditError.invalidParameter(
      "rng",
      `expected SplitMix64, got ${safeFormatValue(rng)}`,
    );
  }
  return rng;
}
