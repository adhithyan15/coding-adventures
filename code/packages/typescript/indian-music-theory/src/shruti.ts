/**
 * 22-Shruti Exact-Rational Tuning & Just Intonation (`IND01`).
 *
 * Indian classical music divides the octave (*Saptak*) into 22 microtonal
 * intervals (*Shrutis*). Every ratio `num / den` is represented as an exact
 * irreducible pair of unsigned 64-bit integers (`bigint` in `[1n, U64_MAX]`),
 * reduced via iterative Euclidean GCD (`CWE-674`), with checked `u128`/`u64`
 * arithmetic (`CWE-190`) and bounded `Sa` tonic transposition (`CWE-20`).
 */

import { VALID_RATIO_BRAND } from "./_internal.js";
import {
  InvalidInputError,
  OverflowError,
  U128_MAX,
  U64_MAX,
  safeFormatValue,
  validateSafeIntRange,
  validateU128,
  validateU64,
} from "./error.js";

/** Number of canonical Shrutis in an octave (*Saptak*). */
export const SHRUTI_COUNT = 22;

/** Minimum allowed tonic *Sa* frequency in Hertz (`CWE-20`). */
export const MIN_SA_HZ = 20.0;

/** Maximum allowed tonic *Sa* frequency in Hertz (`CWE-20`). */
export const MAX_SA_HZ = 2000.0;

/** Default concert tonic *Sa* frequency (C4 in equal-tempered A4=440 Hz). */
export const DEFAULT_SA_HZ = 261.625_565_300_598_6;

/** Minimum allowed octave shift relative to middle *Madhya Saptak*. */
export const MIN_OCTAVE_SHIFT = -8;

/** Maximum allowed octave shift relative to middle *Madhya Saptak*. */
export const MAX_OCTAVE_SHIFT = 8;

/**
 * Compute the greatest common divisor of two `u64` values iteratively (`CWE-674`).
 */
export function gcdU64(a: number | bigint, b: number | bigint): bigint {
  let x = validateU64("a", a);
  let y = validateU64("b", b);
  while (y !== 0n) {
    const r = x % y;
    x = y;
    y = r;
  }
  return x;
}

/**
 * Compute the greatest common divisor of two `u128` values iteratively (`CWE-674`).
 */
export function gcdU128(a: number | bigint, b: number | bigint): bigint {
  let x = validateU128("a", a);
  let y = validateU128("b", b);
  while (y !== 0n) {
    const r = x % y;
    x = y;
    y = r;
  }
  return x;
}

/**
 * Validate that a tonic *Sa* frequency is finite and within `[MIN_SA_HZ, MAX_SA_HZ]`.
 */
export function validateSaHz(saHz: unknown): number {
  if (
    typeof saHz !== "number" ||
    !Number.isFinite(saHz) ||
    saHz < MIN_SA_HZ ||
    saHz > MAX_SA_HZ
  ) {
    throw new InvalidInputError(
      `sa_hz must be finite and within [${MIN_SA_HZ}, ${MAX_SA_HZ}], got ${safeFormatValue(saHz)}`,
    );
  }
  return saHz;
}

/** Verify an external value is a genuine `RationalRatio` instance (not prototype-spoofed). */
export function assertRationalRatio(value: unknown, field = "ratio"): RationalRatio {
  if (
    typeof value !== "object" ||
    value === null ||
    !(value instanceof RationalRatio) ||
    !VALID_RATIO_BRAND.has(value)
  ) {
    throw new InvalidInputError(
      `${field} must be a valid RationalRatio; got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/**
 * Exact, irreducible positive rational pitch ratio `num / den` (`1 <= num, den <= U64_MAX`).
 */
export class RationalRatio {
  readonly #num: bigint;
  readonly #den: bigint;

  constructor(num: number | bigint, den: number | bigint) {
    const n = validateU64("num", num);
    const d = validateU64("den", den);
    if (n === 0n || d === 0n) {
      throw new InvalidInputError(
        "rational pitch ratio numerator and denominator must both be > 0",
      );
    }
    const g = gcdU64(n, d);
    this.#num = n / g;
    this.#den = d / g;
    VALID_RATIO_BRAND.add(this);
    Object.freeze(this);
  }

  /** Construct a reduced positive rational ratio `num / den`. */
  static create(num: number | bigint, den: number | bigint): RationalRatio {
    return new RationalRatio(num, den);
  }

  /** Reduced numerator (`>= 1n`). */
  get num(): bigint {
    return this.#num;
  }

  /** Reduced denominator (`>= 1n`). */
  get den(): bigint {
    return this.#den;
  }

  /** Multiply two ratios with cross-term GCD reduction and `u64`/`u128` overflow checks (`CWE-190`). */
  checkedMul(other: RationalRatio): RationalRatio {
    const rhs = assertRationalRatio(other, "other");
    const g1 = gcdU64(this.#num, rhs.#den);
    const g2 = gcdU64(rhs.#num, this.#den);
    const a = this.#num / g1;
    const b = rhs.#num / g2;
    const c = this.#den / g2;
    const d = rhs.#den / g1;

    const numWide = a * b;
    if (numWide > U128_MAX) {
      throw new OverflowError("rational multiplication numerator overflow");
    }
    const denWide = c * d;
    if (denWide > U128_MAX) {
      throw new OverflowError("rational multiplication denominator overflow");
    }

    const g = gcdU128(numWide, denWide);
    const reducedNum = numWide / g;
    const reducedDen = denWide / g;
    if (reducedNum > U64_MAX) {
      throw new OverflowError("rational numerator exceeds u64");
    }
    if (reducedDen > U64_MAX) {
      throw new OverflowError("rational denominator exceeds u64");
    }
    return new RationalRatio(reducedNum, reducedDen);
  }

  /** Return the reciprocal `den / num`. */
  recip(): RationalRatio {
    return new RationalRatio(this.#den, this.#num);
  }

  /** Divide `this` by `other` using exact checked rational multiplication. */
  checkedDiv(other: RationalRatio): RationalRatio {
    const rhs = assertRationalRatio(other, "other");
    return this.checkedMul(rhs.recip());
  }

  /** Fold any positive rational ratio by powers of 2 into the canonical octave `[1/1, 2/1)`. */
  normalizeToOctave(): RationalRatio {
    let num = this.#num;
    let den = this.#den;

    while (num < den) {
      const next = num * 2n;
      if (next > U128_MAX) {
        throw new OverflowError("octave fold numerator overflow");
      }
      num = next;
    }
    while (num >= den * 2n) {
      const next = den * 2n;
      if (next > U128_MAX) {
        throw new OverflowError("octave fold denominator overflow");
      }
      den = next;
    }

    const g = gcdU128(num, den);
    const reducedNum = num / g;
    const reducedDen = den / g;
    if (reducedNum > U64_MAX) {
      throw new OverflowError("normalized numerator exceeds u64");
    }
    if (reducedDen > U64_MAX) {
      throw new OverflowError("normalized denominator exceeds u64");
    }
    return new RationalRatio(reducedNum, reducedDen);
  }

  /** Convert this exact rational ratio to an IEEE-754 `number`. */
  toF64(): number {
    return Number(this.#num) / Number(this.#den);
  }

  /** Convert this ratio to cents relative to `1/1` (`1200.0 * log2(num / den)`). */
  toCents(): number {
    return 1200.0 * Math.log2(this.toF64());
  }

  /** Compute frequency in Hertz for a given tonic `saHz` and `octaveShift` in `[-8, 8]`. */
  toFrequencyHz(saHz: number, octaveShift: number): number {
    const sa = validateSaHz(saHz);
    const shift = validateSafeIntRange(
      "octave_shift",
      octaveShift,
      MIN_OCTAVE_SHIFT,
      MAX_OCTAVE_SHIFT,
    );
    const hz = sa * this.toF64() * (2.0 ** shift);
    if (!Number.isFinite(hz) || hz < 1.0e-30) {
      throw new OverflowError("computed frequency is non-finite or underflowed");
    }
    return hz;
  }

  /** Exact value equality against another `RationalRatio`. */
  equals(other: unknown): boolean {
    if (
      typeof other !== "object" ||
      other === null ||
      !(other instanceof RationalRatio) ||
      !VALID_RATIO_BRAND.has(other)
    ) {
      return false;
    }
    return this.#num === other.#num && this.#den === other.#den;
  }

  /** Exact ordering via cross-multiplication (`-1 | 0 | 1`). */
  compareTo(other: RationalRatio): -1 | 0 | 1 {
    const rhs = assertRationalRatio(other, "other");
    const lhsVal = this.#num * rhs.#den;
    const rhsVal = rhs.#num * this.#den;
    if (lhsVal < rhsVal) return -1;
    if (lhsVal > rhsVal) return 1;
    return 0;
  }

  /** Format as `"num/den"`. */
  toString(): string {
    return `${this.#num}/${this.#den}`;
  }
}

/** Immutable metadata for one of the 22 canonical Shrutis. */
export class ShrutiInfo {
  readonly #index: number;
  readonly #name: string;
  readonly #swaraSymbol: string;
  readonly #ratio: RationalRatio;

  constructor(index: number, name: string, swaraSymbol: string, ratio: RationalRatio) {
    this.#index = validateSafeIntRange("index", index, 0, SHRUTI_COUNT - 1);
    this.#name = String(name);
    this.#swaraSymbol = String(swaraSymbol);
    this.#ratio = assertRationalRatio(ratio, "ratio");
    Object.freeze(this);
  }

  get index(): number {
    return this.#index;
  }

  get name(): string {
    return this.#name;
  }

  get swaraSymbol(): string {
    return this.#swaraSymbol;
  }

  get ratio(): RationalRatio {
    return this.#ratio;
  }
}

const RAW_SHRUTI_ENTRIES: readonly ShrutiInfo[] = [
  new ShrutiInfo(0, "Shadja (Sa)", "S", new RationalRatio(1n, 1n)),
  new ShrutiInfo(1, "Ekashruti Rishabh", "r1", new RationalRatio(256n, 243n)),
  new ShrutiInfo(2, "Dvishruti Rishabh", "r2", new RationalRatio(16n, 15n)),
  new ShrutiInfo(3, "Trishruti Rishabh", "R1", new RationalRatio(10n, 9n)),
  new ShrutiInfo(4, "Chatushruti Rishabh", "R2", new RationalRatio(9n, 8n)),
  new ShrutiInfo(5, "Ekashruti Gandhar", "g1", new RationalRatio(32n, 27n)),
  new ShrutiInfo(6, "Sadharana Gandhar", "g2", new RationalRatio(6n, 5n)),
  new ShrutiInfo(7, "Antara Gandhar", "G1", new RationalRatio(5n, 4n)),
  new ShrutiInfo(8, "Chyuta Madhyama Gandhar", "G2", new RationalRatio(81n, 64n)),
  new ShrutiInfo(9, "Shuddha Madhyama", "M1", new RationalRatio(4n, 3n)),
  new ShrutiInfo(10, "Ekashruti Madhyama", "M2", new RationalRatio(27n, 20n)),
  new ShrutiInfo(11, "Prati Madhyama", "m1", new RationalRatio(45n, 32n)),
  new ShrutiInfo(12, "Tivra Madhyama", "m2", new RationalRatio(729n, 512n)),
  new ShrutiInfo(13, "Panchama (Pa)", "P", new RationalRatio(3n, 2n)),
  new ShrutiInfo(14, "Ekashruti Dhaivat", "d1", new RationalRatio(128n, 81n)),
  new ShrutiInfo(15, "Dvishruti Dhaivat", "d2", new RationalRatio(8n, 5n)),
  new ShrutiInfo(16, "Trishruti Dhaivat", "D1", new RationalRatio(5n, 3n)),
  new ShrutiInfo(17, "Chatushruti Dhaivat", "D2", new RationalRatio(27n, 16n)),
  new ShrutiInfo(18, "Kaishiki Nishad", "n1", new RationalRatio(16n, 9n)),
  new ShrutiInfo(19, "Komal Nishad", "n2", new RationalRatio(9n, 5n)),
  new ShrutiInfo(20, "Kakali Nishad", "N1", new RationalRatio(15n, 8n)),
  new ShrutiInfo(21, "Chyuta Shadja Nishad", "N2", new RationalRatio(243n, 128n)),
];

const SHRUTI_BY_INDEX = new Map<number, ShrutiInfo>(
  RAW_SHRUTI_ENTRIES.map((entry) => [entry.index, entry]),
);

/** Canonical 22-Shruti just-intonation table (Bharata / Daniélou / Chandraguptan ratios). */
export const SHRUTI_TABLE: readonly ShrutiInfo[] = Object.freeze([...RAW_SHRUTI_ENTRIES]);

/** Look up full metadata for Shruti `index` in `0..21`. */
export function shrutiInfo(index: number): ShrutiInfo {
  const idx = validateSafeIntRange("shruti_index", index, 0, SHRUTI_COUNT - 1);
  const entry = SHRUTI_BY_INDEX.get(idx);
  if (entry === undefined) {
    throw new InvalidInputError(`shruti index must be in 0..${SHRUTI_COUNT}, got ${idx}`);
  }
  return entry;
}

/** Look up the exact rational ratio for Shruti `index` in `0..21` (Warrant-bound). */
export function shrutiRatio(index: number): RationalRatio {
  return shrutiInfo(index).ratio;
}

/** Compute the frequency in Hertz of Shruti `index` relative to `saHz` and `octaveShift`. */
export function shrutiFrequencyHz(index: number, saHz: number, octaveShift: number): number {
  const ratio = shrutiRatio(index);
  return ratio.toFrequencyHz(saHz, octaveShift);
}
