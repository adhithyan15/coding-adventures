/**
 * Bounded, Zero-Regex Scala (`.scl`) Tuning Scale Parser & Exporter (`IND01`).
 *
 * Iterative, zero-regex (`CWE-1333`), bounded (`CWE-400`) parser for standard
 * Scala tuning documents:
 *
 * - Maximum document size: `MAX_SCL_BYTES` (`65_536` UTF-8 bytes)
 * - Maximum scale degrees: `MAX_SCL_DEGREES` (`128`)
 * - Supports `!` comment lines, description line, degree count line, rational
 *   ratios (`p/q`, `p`), and decimal cents (`c.d`).
 * - Rejects `NaN`, `Infinity`, zero denominators, `u64` overflow, non-positive
 *   intervals (`<= 1/1` or `<= 0` cents), oversized inputs, and degree-count mismatches.
 */

import { SCALA_DEGREES_STORE, VALID_SCALA_SCALE_BRAND, VALID_SCL_PITCH_BRAND } from "./_internal.js";
import {
  CapacityExceededError,
  InvalidInputError,
  MalformedScaleError,
  OverflowError,
  U64_MAX,
  readOwn,
  safeFormatValue,
  truncateUtf8Bytes,
  utf8ByteLength,
  validateSafeIntRange,
} from "./error.js";
import { RationalRatio, SHRUTI_TABLE, assertRationalRatio, validateSaHz } from "./shruti.js";

/** Maximum accepted Scala `.scl` document length in UTF-8 bytes (64 KiB, `CWE-400`). */
export const MAX_SCL_BYTES = 65_536;

/** Maximum accepted degree count in a Scala `.scl` document (`CWE-400`). */
export const MAX_SCL_DEGREES = 128;

/** Maximum cent value accepted on a single `.scl` pitch line (10 octaves = 12,000 cents). */
export const MAX_SCL_CENTS = 12_000.0;

/** Maximum retained description byte length. */
export const MAX_SCL_DESCRIPTION_BYTES = 512;

/** Discriminator for `SclPitch` variants. */
export const SclPitchKind = Object.freeze({
  Ratio: "Ratio",
  Cents: "Cents",
} as const);

export type SclPitchKind = (typeof SclPitchKind)[keyof typeof SclPitchKind];

const INTERNAL_CONSTRUCT = Symbol("SclPitch.internal");

/**
 * Single degree entry in a parsed Scala `.scl` tuning scale (either exact `Ratio` or `Cents`).
 */
export class SclPitch {
  readonly #kind: SclPitchKind;
  readonly #ratio: RationalRatio | undefined;
  readonly #cents: number | undefined;

  constructor(
    token: symbol,
    kind: SclPitchKind,
    ratio: RationalRatio | undefined,
    cents: number | undefined,
  ) {
    if (token !== INTERNAL_CONSTRUCT) {
      throw new InvalidInputError("use SclPitch.ratio() or SclPitch.cents() to construct SclPitch");
    }
    this.#kind = kind;
    this.#ratio = ratio;
    this.#cents = cents;
    VALID_SCL_PITCH_BRAND.add(this);
    Object.freeze(this);
  }

  /** Construct a rational `SclPitch` (`p/q > 1/1`). */
  static ratio(ratio: RationalRatio): SclPitch {
    const r = assertRationalRatio(ratio, "ratio");
    return new SclPitch(INTERNAL_CONSTRUCT, SclPitchKind.Ratio, r, undefined);
  }

  /** Construct a cent-based `SclPitch` (`0 < cents <= MAX_SCL_CENTS`). */
  static cents(cents: number): SclPitch {
    if (typeof cents !== "number" || !Number.isFinite(cents) || cents <= 0.0 || cents > MAX_SCL_CENTS) {
      throw new MalformedScaleError(
        `cents must be finite and in (0, ${MAX_SCL_CENTS}], got ${safeFormatValue(cents)}`,
      );
    }
    return new SclPitch(INTERNAL_CONSTRUCT, SclPitchKind.Cents, undefined, cents);
  }

  get kind(): SclPitchKind {
    return this.#kind;
  }

  get ratio(): RationalRatio | undefined {
    return this.#ratio;
  }

  get cents(): number | undefined {
    return this.#cents;
  }

  /** Return the interval in cents relative to the scale root. */
  toCents(): number {
    if (this.#kind === SclPitchKind.Ratio && this.#ratio !== undefined) {
      return this.#ratio.toCents();
    }
    return this.#cents ?? Number.NaN;
  }

  /** Return the linear frequency multiplier relative to the scale root. */
  toMultiplier(): number {
    if (this.#kind === SclPitchKind.Ratio && this.#ratio !== undefined) {
      return this.#ratio.toF64();
    }
    return 2.0 ** ((this.#cents ?? Number.NaN) / 1200.0);
  }

  /** Structural equality check against another `SclPitch`. */
  equals(other: unknown): boolean {
    if (
      typeof other !== "object" ||
      other === null ||
      !(other instanceof SclPitch) ||
      !VALID_SCL_PITCH_BRAND.has(other)
    ) {
      return false;
    }
    if (this.#kind !== other.#kind) {
      return false;
    }
    if (this.#kind === SclPitchKind.Ratio) {
      return this.#ratio !== undefined && this.#ratio.equals(other.#ratio);
    }
    return this.#cents === other.#cents;
  }
}

function assertSclPitch(value: unknown, field: string): SclPitch {
  if (
    typeof value !== "object" ||
    value === null ||
    !(value instanceof SclPitch) ||
    !VALID_SCL_PITCH_BRAND.has(value)
  ) {
    throw new InvalidInputError(`${field} must be a valid SclPitch; got ${safeFormatValue(value)}`);
  }
  return value;
}

/**
 * Immutable parsed Scala `.scl` tuning scale.
 */
export class ScalaScale {
  readonly #description: string;

  constructor(description: string, degrees: readonly SclPitch[]) {
    if (typeof description !== "string") {
      throw new InvalidInputError(`description must be a string; got ${safeFormatValue(description)}`);
    }
    if (!Array.isArray(degrees)) {
      throw new InvalidInputError(`degrees must be an array; got ${safeFormatValue(degrees)}`);
    }
    if (degrees.length > MAX_SCL_DEGREES) {
      throw new CapacityExceededError(
        `Scala degree count ${degrees.length} exceeds MAX_SCL_DEGREES (${MAX_SCL_DEGREES})`,
      );
    }
    const copy: SclPitch[] = [];
    for (let i = 0; i < degrees.length; i++) {
      copy.push(assertSclPitch(readOwn(degrees, String(i)), `degrees[${i}]`));
    }
    this.#description = truncateUtf8Bytes(description, MAX_SCL_DESCRIPTION_BYTES);
    SCALA_DEGREES_STORE.set(this, Object.freeze(copy));
    VALID_SCALA_SCALE_BRAND.add(this);
    Object.freeze(this);
  }

  get description(): string {
    return this.#description;
  }

  /** Return a fresh defensive copy of the scale's pitch degrees. */
  get degrees(): SclPitch[] {
    const stored = SCALA_DEGREES_STORE.get(this) as readonly SclPitch[] | undefined;
    return stored ? [...stored] : [];
  }

  get degreeCount(): number {
    const stored = SCALA_DEGREES_STORE.get(this) as readonly SclPitch[] | undefined;
    return stored ? stored.length : 0;
  }

  /** Return the octave/period multiplier (the last degree, or `2.0` if empty). */
  periodMultiplier(): number {
    const stored = SCALA_DEGREES_STORE.get(this) as readonly SclPitch[] | undefined;
    if (!stored || stored.length === 0) {
      return 2.0;
    }
    return stored[stored.length - 1].toMultiplier();
  }

  /** Compute the frequency in Hertz for a 0-based scale `degree` (wrapping across periods). */
  frequencyForDegree(baseHz: number, degree: number): number {
    const base = validateSaHz(baseHz);
    const deg = validateSafeIntRange("degree", degree, -1024, 1024);
    const stored = SCALA_DEGREES_STORE.get(this) as readonly SclPitch[] | undefined;
    const len = stored ? stored.length : 0;

    if (len === 0) {
      if (deg === 0) {
        return base;
      }
      throw new InvalidInputError("0-degree Scala scale only defines degree 0");
    }

    const octave = Math.floor(deg / len);
    const step = ((deg % len) + len) % len;
    const period = this.periodMultiplier();
    if (!Number.isFinite(period) || period <= 0.0) {
      throw new InvalidInputError("invalid scale period");
    }

    const stepMult = step === 0 ? 1.0 : stored![step - 1].toMultiplier();
    if (!Number.isFinite(stepMult) || stepMult <= 0.0) {
      throw new InvalidInputError("invalid scale degree multiplier");
    }

    const hz = base * (period ** octave) * stepMult;
    if (!Number.isFinite(hz) || hz < 1.0e-30) {
      throw new OverflowError("computed Scala frequency underflowed or is non-finite");
    }
    return hz;
  }
}

function isAsciiWhitespace(code: number): boolean {
  return (
    code === 0x20 || // space
    code === 0x09 || // tab
    code === 0x0d || // CR
    code === 0x0a || // LF
    code === 0x0b || // VT
    code === 0x0c    // FF
  );
}

function trimAsciiStart(s: string): string {
  let start = 0;
  while (start < s.length && isAsciiWhitespace(s.charCodeAt(start))) {
    start++;
  }
  return s.slice(start);
}

function trimAscii(s: string): string {
  let start = 0;
  let end = s.length;
  while (start < end && isAsciiWhitespace(s.charCodeAt(start))) {
    start++;
  }
  while (end > start && isAsciiWhitespace(s.charCodeAt(end - 1))) {
    end--;
  }
  return s.slice(start, end);
}

function firstAsciiToken(s: string): string {
  const trimmed = trimAsciiStart(s);
  let end = 0;
  while (end < trimmed.length && !isAsciiWhitespace(trimmed.charCodeAt(end))) {
    end++;
  }
  return trimmed.slice(0, end);
}

function parseStrictU64(raw: string): bigint {
  if (raw.length === 0) {
    throw new MalformedScaleError("expected unsigned ASCII integer in ratio");
  }
  for (let i = 0; i < raw.length; i++) {
    const c = raw.charCodeAt(i);
    if (c < 0x30 || c > 0x39) {
      throw new MalformedScaleError("expected unsigned ASCII integer in ratio");
    }
  }
  const value = BigInt(raw);
  if (value > U64_MAX) {
    throw new MalformedScaleError("integer overflow in ratio");
  }
  return value;
}

function parseStrictCents(token: string): number {
  if (token.includes("/")) {
    throw new MalformedScaleError("pitch line cannot mix '.' cents and '/' ratio");
  }
  let dotCount = 0;
  let digitCount = 0;
  for (let i = 0; i < token.length; i++) {
    const c = token.charCodeAt(i);
    if (c === 0x2e) {
      dotCount++;
      if (dotCount > 1) {
        throw new MalformedScaleError("invalid cents literal");
      }
    } else if (c >= 0x30 && c <= 0x39) {
      digitCount++;
    } else {
      throw new MalformedScaleError("invalid cents literal");
    }
  }
  if (digitCount === 0 || dotCount !== 1) {
    throw new MalformedScaleError("invalid cents literal");
  }
  const cents = Number(token);
  if (!Number.isFinite(cents) || cents <= 0.0 || cents > MAX_SCL_CENTS) {
    throw new MalformedScaleError(
      `cents must be finite and in (0, ${MAX_SCL_CENTS}], got ${cents}`,
    );
  }
  return cents;
}

function extractPitchToken(line: string): string {
  const bangIdx = line.indexOf("!");
  const beforeComment = bangIdx === -1 ? line : line.slice(0, bangIdx);
  const trimmed = trimAscii(beforeComment);
  if (trimmed.length === 0) {
    throw new MalformedScaleError("empty pitch line");
  }
  const token = firstAsciiToken(trimmed);
  if (token.length === 0) {
    throw new MalformedScaleError("missing pitch token");
  }
  return token;
}

function parsePitchToken(token: string): SclPitch {
  if (token.includes(".")) {
    return SclPitch.cents(parseStrictCents(token));
  }

  const slashIdx = token.indexOf("/");
  if (slashIdx !== -1) {
    const numStr = token.slice(0, slashIdx);
    const denStr = token.slice(slashIdx + 1);
    if (denStr.includes("/")) {
      throw new MalformedScaleError("ratio line contains multiple '/' separators");
    }
    const num = parseStrictU64(numStr);
    const den = parseStrictU64(denStr);
    if (num === 0n || den === 0n) {
      throw new MalformedScaleError(
        "rational pitch ratio numerator and denominator must both be > 0",
      );
    }
    const ratio = new RationalRatio(num, den);
    if (ratio.num <= ratio.den) {
      throw new MalformedScaleError("Scala pitch ratio must be > 1/1 (strictly positive cents)");
    }
    return SclPitch.ratio(ratio);
  }

  const num = parseStrictU64(token);
  if (num === 0n) {
    throw new MalformedScaleError(
      "rational pitch ratio numerator and denominator must both be > 0",
    );
  }
  const ratio = new RationalRatio(num, 1n);
  if (ratio.num <= ratio.den) {
    throw new MalformedScaleError("Scala pitch ratio must be > 1/1 (strictly positive cents)");
  }
  return SclPitch.ratio(ratio);
}

/**
 * Parse a Scala (`.scl`) tuning file iteratively with strict size and degree caps (`CWE-400 / CWE-1333`).
 */
export function parseScl(input: string): ScalaScale {
  if (typeof input !== "string") {
    throw new InvalidInputError(`Scala .scl input must be a string; got ${safeFormatValue(input)}`);
  }
  const byteLen = utf8ByteLength(input);
  if (byteLen > MAX_SCL_BYTES) {
    throw new CapacityExceededError(
      `Scala .scl input exceeds ${MAX_SCL_BYTES} bytes (got ${byteLen})`,
    );
  }
  if (input.length === 0) {
    throw new MalformedScaleError("empty Scala .scl input");
  }

  let description: string | null = null;
  let expectedDegrees: number | null = null;
  const degrees: SclPitch[] = [];

  let pos = 0;
  while (pos <= input.length) {
    const nlIdx = input.indexOf("\n", pos);
    const rawLine = nlIdx === -1 ? input.slice(pos) : input.slice(pos, nlIdx);
    const line = rawLine.endsWith("\r") ? rawLine.slice(0, -1) : rawLine;

    if (nlIdx === -1 && pos === input.length && rawLine.length === 0) {
      break;
    }
    pos = nlIdx === -1 ? input.length + 1 : nlIdx + 1;

    const trimmedStart = trimAsciiStart(line);
    if (trimmedStart.startsWith("!")) {
      continue;
    }

    if (description === null) {
      const desc = trimAscii(line);
      description = truncateUtf8Bytes(desc, MAX_SCL_DESCRIPTION_BYTES);
      continue;
    }

    if (expectedDegrees === null) {
      const countStr = trimAscii(line);
      const countBig = parseStrictU64(countStr);
      if (countBig > BigInt(MAX_SCL_DEGREES)) {
        throw new CapacityExceededError(
          `Scala degree count ${countBig} exceeds MAX_SCL_DEGREES (${MAX_SCL_DEGREES})`,
        );
      }
      expectedDegrees = Number(countBig);
      continue;
    }

    if (degrees.length >= expectedDegrees) {
      if (trimAscii(line).length === 0) {
        continue;
      }
      throw new MalformedScaleError(
        `extra pitch line beyond declared ${expectedDegrees} degrees`,
      );
    }

    const token = extractPitchToken(line);
    degrees.push(parsePitchToken(token));
  }

  if (description === null) {
    throw new MalformedScaleError("missing description line in Scala .scl file");
  }
  if (expectedDegrees === null) {
    throw new MalformedScaleError("missing degree count line in Scala .scl file");
  }
  if (degrees.length !== expectedDegrees) {
    throw new MalformedScaleError(
      `declared ${expectedDegrees} degrees, but parsed ${degrees.length}`,
    );
  }

  return new ScalaScale(description, degrees);
}

/**
 * Export the canonical 22-Shruti just-intonation scale as a valid Scala `.scl` string.
 */
export function export22ShrutiScl(): string {
  const lines: string[] = [
    "! Canonical 22-Shruti Just Intonation Scale (IND01)",
    "22-Shruti",
    "22",
    "!",
  ];
  for (let i = 1; i < SHRUTI_TABLE.length; i++) {
    const info = SHRUTI_TABLE[i];
    lines.push(`${info.ratio.num}/${info.ratio.den} ! ${info.name}`);
  }
  lines.push("2/1 ! Tara Shadja");
  return `${lines.join("\n")}\n`;
}
