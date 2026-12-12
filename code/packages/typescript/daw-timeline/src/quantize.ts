/**
 * Deterministic grid quantization and MPC-style swing engine (`DAW04`).
 *
 * ## Swung Grid Geometry & Idempotence
 *
 * Given grid spacing `G` ticks and MPC-style swing `s in [0.0, 0.75]`
 * (`swingMilli in 0..=750`), odd grid steps are delayed by
 * `d = round(G * s) < G`:
 *
 * ```text
 * Grid index:   0           1               2           3
 * Tick pos:     0         G + d            2G        3G + d
 *               |<-- G+d -->|<--- G-d ----->|<-- G+d -->|
 * ```
 *
 * Because `d <= 0.75 * G < G`, swung grid points remain strictly increasing
 * (`pos(k) < pos(k + 1)`). Snapping to the nearest swung grid point guarantees:
 * - **Monotonicity**: `t1 <= t2` implies `q(t1) <= q(t2)`.
 * - **Idempotence** at `strength = 1.0`: `q(q(t)) == q(t)`.
 * - **Exact Integer Math**: `quantizeTickSwungChecked` operates purely in
 *   arbitrary-precision `BigInt` arithmetic checked against `U64_MAX`
 *   (CWE-190 / CWE-369).
 */

import { getMidiClipEvents, isPlainRecord, readOwnProp } from "./_internal.js";
import { MidiClip, NoteEvent } from "./clip.js";
import {
  ArithmeticOverflowError,
  InvalidParameterError,
  MAX_GRID_TICKS,
  MAX_STRENGTH_MILLI,
  MAX_SWING,
  MAX_SWING_MILLI,
  U64_MAX,
  safeFormatValue,
  validateFiniteRange,
  validatePpqn,
  validateSafeIntRange,
  validateU64,
} from "./errors.js";

/** Standard musical rhythmic grid divisions (`1/1` through `1/64`). */
export const GridDivision = {
  /** Whole note (`1/1` = 4 quarter notes). */
  Whole: "Whole",
  /** Half note (`1/2` = 2 quarter notes). */
  Half: "Half",
  /** Quarter note (`1/4` = 1 quarter note). */
  Quarter: "Quarter",
  /** Eighth note (`1/8` = 1/2 quarter note). */
  Eighth: "Eighth",
  /** Sixteenth note (`1/16` = 1/4 quarter note). */
  Sixteenth: "Sixteenth",
  /** Thirty-second note (`1/32` = 1/8 quarter note). */
  ThirtySecond: "ThirtySecond",
  /** Sixty-fourth note (`1/64` = 1/16 quarter note). */
  SixtyFourth: "SixtyFourth",
} as const;

export type GridDivision = (typeof GridDivision)[keyof typeof GridDivision];

/** Grid rhythmic feel modifier. */
export const GridModifier = {
  /** Straight subdivision (`1/1`). */
  Straight: "Straight",
  /** Triplet subdivision (`2/3` of straight duration). */
  Triplet: "Triplet",
  /** Dotted subdivision (`3/2` of straight duration). */
  Dotted: "Dotted",
} as const;

export type GridModifier = (typeof GridModifier)[keyof typeof GridModifier];

/** Rational multiplier relative to a single quarter note `[numerator, denominator]`. */
export function gridDivisionQuarterRatio(division: GridDivision): [bigint, bigint] {
  switch (division) {
    case GridDivision.Whole:
      return [4n, 1n];
    case GridDivision.Half:
      return [2n, 1n];
    case GridDivision.Quarter:
      return [1n, 1n];
    case GridDivision.Eighth:
      return [1n, 2n];
    case GridDivision.Sixteenth:
      return [1n, 4n];
    case GridDivision.ThirtySecond:
      return [1n, 8n];
    case GridDivision.SixtyFourth:
      return [1n, 16n];
    default:
      throw new InvalidParameterError(
        "division",
        `unknown GridDivision: ${safeFormatValue(division)}`,
      );
  }
}

/** Rational modifier ratio `[numerator, denominator]`. */
export function gridModifierRatio(modifier: GridModifier): [bigint, bigint] {
  switch (modifier) {
    case GridModifier.Straight:
      return [1n, 1n];
    case GridModifier.Triplet:
      return [2n, 3n];
    case GridModifier.Dotted:
      return [3n, 2n];
    default:
      throw new InvalidParameterError(
        "modifier",
        `unknown GridModifier: ${safeFormatValue(modifier)}`,
      );
  }
}

/**
 * Validated quantization configuration.
 *
 * Enforces:
 * - `strength in [0.0, 1.0]` (raw bounds checked before FTZ canonicalization),
 * - `swing in [0.0, 0.75]` (MPC-style swing, raw bounds checked before FTZ canonicalization).
 */
export class QuantizeConfig {
  readonly division: GridDivision;
  readonly modifier: GridModifier;
  readonly strength: number;
  readonly swing: number;

  constructor(
    division: GridDivision,
    modifier: GridModifier,
    strength: number,
    swing: number,
  ) {
    gridDivisionQuarterRatio(division);
    gridModifierRatio(modifier);
    const validStrength = validateFiniteRange("strength", strength, 0.0, 1.0);
    const validSwing = validateFiniteRange("swing", swing, 0.0, MAX_SWING);

    this.division = division;
    this.modifier = modifier;
    this.strength = validStrength;
    this.swing = validSwing;
    Object.freeze(this);
  }

  /** Validate and clone a `QuantizeConfig` or untrusted config-like object. */
  static from(raw: unknown): QuantizeConfig {
    if (!isPlainRecord(raw)) {
      throw new InvalidParameterError(
        "config",
        `QuantizeConfig must be an object, got ${safeFormatValue(raw)}`,
      );
    }
    return new QuantizeConfig(
      readOwnProp(raw, "division") as GridDivision,
      readOwnProp(raw, "modifier") as GridModifier,
      readOwnProp(raw, "strength") as number,
      readOwnProp(raw, "swing") as number,
    );
  }
}

/**
 * Compute exact integer grid step duration in ticks for `ppqn`, `division`, and `modifier`.
 *
 * Rejects invalid `ppqn` and configurations where `ppqn` is too coarse to
 * yield at least 1 tick per grid step (CWE-369).
 */
export function gridTicksChecked(
  ppqn: number,
  division: GridDivision,
  modifier: GridModifier,
): bigint {
  const validPpqn = BigInt(validatePpqn(ppqn));
  const [dNum, dDen] = gridDivisionQuarterRatio(division);
  const [mNum, mDen] = gridModifierRatio(modifier);
  const num = validPpqn * dNum * mNum;
  const den = dDen * mDen;
  const ticks = num / den;
  if (ticks === 0n) {
    throw new InvalidParameterError(
      "ppqn",
      "grid step resolves to 0 ticks at this PPQN",
    );
  }
  if (ticks > MAX_GRID_TICKS) {
    throw new InvalidParameterError(
      "grid_ticks",
      `grid step ${ticks.toString()} exceeds MAX_GRID_TICKS (${MAX_GRID_TICKS.toString()})`,
    );
  }
  return ticks;
}

function swungGridPos(idx: bigint, g: bigint, swingDelay: bigint): bigint {
  const base = idx * g;
  return idx % 2n === 1n ? base + swingDelay : base;
}

function absDiffBigInt(a: bigint, b: bigint): bigint {
  return a >= b ? a - b : b - a;
}

/**
 * Pure Warrant-bound integer quantize & MPC-style swing kernel.
 *
 * - `tick` in `0n..=U64_MAX`,
 * - `gridTicks` in `1n..=MAX_GRID_TICKS`,
 * - `strengthMilli` in `0..=1000`,
 * - `swingMilli` in `0..=750`.
 *
 * Returns `[quantizedTick, targetGridIndex]`.
 */
export function quantizeTickSwungChecked(
  tick: bigint,
  gridTicks: bigint,
  strengthMilli: number,
  swingMilli: number,
): [bigint, bigint] {
  const t = validateU64("tick", tick);
  const g = validateU64("grid_ticks", gridTicks);
  if (g === 0n || g > MAX_GRID_TICKS) {
    throw new InvalidParameterError(
      "grid_ticks",
      `grid_ticks ${g.toString()} out of range 1..=${MAX_GRID_TICKS.toString()}`,
    );
  }
  const validStrength = validateSafeIntRange(
    "strength_milli",
    strengthMilli,
    0,
    MAX_STRENGTH_MILLI,
  );
  const validSwing = validateSafeIntRange(
    "swing_milli",
    swingMilli,
    0,
    MAX_SWING_MILLI,
  );

  const swingDelay = (g * BigInt(validSwing) + 500n) / 1_000n;
  const baseIdx = t / g;
  const c0 = baseIdx > 0n ? baseIdx - 1n : 0n;
  const c1 = baseIdx;
  const c2 = baseIdx + 1n;

  const p0 = swungGridPos(c0, g, swingDelay);
  const p1 = swungGridPos(c1, g, swingDelay);
  const p2 = swungGridPos(c2, g, swingDelay);

  const d0 = absDiffBigInt(t, p0);
  const d1 = absDiffBigInt(t, p1);
  const d2 = absDiffBigInt(t, p2);

  const [best01Idx, best01Dist] = d1 <= d0 ? [c1, d1] : [c0, d0];
  const bestIdx = d2 <= best01Dist ? c2 : best01Idx;
  const target = swungGridPos(bestIdx, g, swingDelay);

  const sm = BigInt(validStrength);
  const q =
    target >= t
      ? t + ((target - t) * sm + 500n) / 1_000n
      : t - ((t - target) * sm + 500n) / 1_000n;

  if (q > U64_MAX) {
    throw new ArithmeticOverflowError("quantizeTickSwungChecked tick");
  }
  if (bestIdx > U64_MAX) {
    throw new ArithmeticOverflowError("quantizeTickSwungChecked grid index");
  }
  return [q, bestIdx];
}

/** Quantize a single tick using `QuantizeConfig` and `ppqn`. */
export function quantizeTick(
  tick: bigint,
  ppqn: number,
  config: QuantizeConfig,
): bigint {
  const clean = QuantizeConfig.from(config);
  const gridTicks = gridTicksChecked(ppqn, clean.division, clean.modifier);
  const strengthMilli = Math.round(clean.strength * 1_000.0);
  const swingMilli = Math.round(clean.swing * 1_000.0);
  const [q] = quantizeTickSwungChecked(tick, gridTicks, strengthMilli, swingMilli);
  return q;
}

/**
 * Non-destructively quantize all notes in a `MidiClip`, returning a new
 * validated `MidiClip` without mutating the source clip.
 *
 * Rejects if quantization causes same-`(channel, note)` collisions or tick overflow.
 */
export function quantizeMidiClip(
  clip: MidiClip,
  ppqn: number,
  config: QuantizeConfig,
): MidiClip {
  if (!(clip instanceof MidiClip)) {
    throw new InvalidParameterError(
      "clip",
      `expected MidiClip, got ${safeFormatValue(clip)}`,
    );
  }
  const clean = QuantizeConfig.from(config);
  const gridTicks = gridTicksChecked(ppqn, clean.division, clean.modifier);
  const strengthMilli = Math.round(clean.strength * 1_000.0);
  const swingMilli = Math.round(clean.swing * 1_000.0);

  const srcEvents = getMidiClipEvents(clip);
  const outEvents: NoteEvent[] = [];
  let maxEnd = clip.lengthTicks;

  for (let i = 0; i < srcEvents.length; i++) {
    const ev = srcEvents[i];
    const [newStart] = quantizeTickSwungChecked(
      ev.startTick,
      gridTicks,
      strengthMilli,
      swingMilli,
    );
    const newNote = new NoteEvent(
      newStart,
      ev.durationTicks,
      ev.channel,
      ev.note,
      ev.velocity,
      ev.pitchBendCents,
      ev.timbre,
      ev.pressure,
    );
    const end = newNote.endTick();
    if (end > maxEnd) {
      maxEnd = end;
    }
    outEvents.push(newNote);
  }

  return new MidiClip(maxEnd, outEvents);
}
