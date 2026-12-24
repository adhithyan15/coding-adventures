/**
 * Exact-domain Warrant v1 validation and boundary operations matching
 * `code/specs/audio-midi-editing.warrant` (`AUD09` / `VER04h`).
 *
 * All 8 operations run purely in checked `bigint` arithmetic (`0n..=U64_MAX` /
 * `Nat` and signed `Int`) with zero floating-point math and deterministic
 * error taxonomy matching the formal Warrant v1 specification.
 */

import {
  MAX_ALLOC_BYTES,
  MAX_EVENTS,
  MAX_GRID_TICKS,
  MAX_MPE_BEND_RANGE_SEMITONES,
  MAX_PPQN,
  MAX_SWING_MILLI,
  MAX_WORK_BUDGET,
  MidiEditError,
  U64_MAX,
  validateSignedBigInt,
  validateU128,
  validateU64,
} from "./error.js";

const MAX_EVENTS_U64 = BigInt(MAX_EVENTS);
const MAX_PPQN_U64 = BigInt(MAX_PPQN);
const MAX_GRID_TICKS_U64 = BigInt(MAX_GRID_TICKS);
const MAX_WORK_BUDGET_U64 = BigInt(MAX_WORK_BUDGET);
const MAX_ALLOC_BYTES_U64 = BigInt(MAX_ALLOC_BYTES);
const MAX_SWING_MILLI_U64 = BigInt(MAX_SWING_MILLI);
const MAX_MPE_BEND_RANGE_U64 = BigInt(MAX_MPE_BEND_RANGE_SEMITONES);

/** Output tuple from `chargeWorkAndAllocNat`. */
export interface WorkAllocState {
  readonly workRemaining: bigint;
  readonly allocUsed: bigint;
}

/**
 * 1. Validate MIDI 1.0 pitch (`0..=127`), velocity (`0..=127`), and channel (`0..=15`).
 *
 * Matches `validate_midi_note_nat` in `audio-midi-editing.warrant`.
 */
export function validateMidiNoteNat(
  note: bigint,
  velocity: bigint,
  channel: bigint,
): bigint {
  const n = validateU64("note", note);
  const v = validateU64("velocity", velocity);
  const ch = validateU64("channel", channel);
  if (ch > 15n || n > 127n || v > 127n) {
    throw MidiEditError.invalidParameter(
      "midi_note",
      `out of range: note=${n}, velocity=${v}, channel=${ch}`,
    );
  }
  return n;
}

/**
 * 2. Validate metrical pulses-per-quarter-note (`1..=MAX_PPQN`), rejecting zero
 * with `ZeroDivision` (**CWE-369**).
 */
export function validatePpqnNat(ppqn: bigint): bigint {
  const p = validateU64("ppqn", ppqn);
  if (p === 0n) {
    throw MidiEditError.zeroDivision("ppqn");
  }
  if (p > MAX_PPQN_U64) {
    throw MidiEditError.limitExceeded("MAX_PPQN", p, MAX_PPQN_U64);
  }
  return p;
}

/**
 * 3. Validate that `currentEvents + deltaEvents` fits in `U64` and `<= MAX_EVENTS`.
 */
export function validateEventBudgetNat(
  currentEvents: bigint,
  deltaEvents: bigint,
): bigint {
  const cur = validateU64("current_events", currentEvents);
  const delta = validateU64("delta_events", deltaEvents);
  const total = cur + delta;
  if (total > U64_MAX) {
    throw MidiEditError.arithmeticOverflow("validateEventBudgetNat");
  }
  if (total > MAX_EVENTS_U64) {
    throw MidiEditError.limitExceeded("MAX_EVENTS", total, MAX_EVENTS_U64);
  }
  return total;
}

/**
 * 4. Compute exact integer grid step duration in ticks for metrical divisions
 * and tuplet ratios: `floor((ppqn * quarterNum * tupletNormal) / (quarterDen * tupletActual))`.
 */
export function computeTupletGridTicksNat(
  ppqn: bigint,
  quarterNum: bigint,
  quarterDen: bigint,
  tupletNormal: bigint,
  tupletActual: bigint,
): bigint {
  const p = validateU64("ppqn", ppqn);
  const qn = validateU64("quarter_num", quarterNum);
  const qd = validateU64("quarter_den", quarterDen);
  const tn = validateU64("tuplet_normal", tupletNormal);
  const ta = validateU64("tuplet_actual", tupletActual);

  if (p === 0n) throw MidiEditError.zeroDivision("ppqn");
  if (qd === 0n) throw MidiEditError.zeroDivision("quarter_den");
  if (ta === 0n) throw MidiEditError.zeroDivision("tuplet_actual");
  if (p > MAX_PPQN_U64) {
    throw MidiEditError.limitExceeded("MAX_PPQN", p, MAX_PPQN_U64);
  }
  if (qn === 0n || qn > 4n) {
    throw MidiEditError.invalidParameter(
      "quarter_num",
      `quarter_num ${qn} out of 1..=4`,
    );
  }
  if (qd > 16n) {
    throw MidiEditError.invalidParameter(
      "quarter_den",
      `quarter_den ${qd} out of 1..=16`,
    );
  }
  if (tn === 0n || tn > 64n) {
    throw MidiEditError.invalidParameter(
      "tuplet_normal",
      `tuplet_normal ${tn} out of 1..=64`,
    );
  }
  if (ta > 64n) {
    throw MidiEditError.invalidParameter(
      "tuplet_actual",
      `tuplet_actual ${ta} out of 1..=64`,
    );
  }
  const num = p * qn * tn;
  const den = qd * ta;
  const ticks = num / den;
  if (ticks === 0n) {
    throw MidiEditError.invalidParameter(
      "grid_ticks",
      "grid resolution underflowed to 0 ticks",
    );
  }
  return ticks;
}

/**
 * 5. Exact-domain MPC swung grid quantization with nearest-candidate search
 * (`c0 = max(0, base - 1)`, `c1 = base`, `c2 = base + 1`) and pull strength.
 */
export function quantizeTickSwungNat(
  tick: bigint,
  gridTicks: bigint,
  strengthMilli: bigint,
  swingMilli: bigint,
): bigint {
  const t = validateSignedBigInt("tick", tick);
  const g = validateSignedBigInt("grid_ticks", gridTicks);
  const st = validateSignedBigInt("strength_milli", strengthMilli);
  const sw = validateSignedBigInt("swing_milli", swingMilli);

  if (g <= 0n) {
    throw MidiEditError.zeroDivision("grid_ticks");
  }
  if (g > MAX_GRID_TICKS_U64) {
    throw MidiEditError.limitExceeded("MAX_GRID_TICKS", g, MAX_GRID_TICKS_U64);
  }
  if (t < 0n) {
    throw MidiEditError.invalidParameter("tick", "tick must be >= 0n");
  }
  if (st < 0n || st > 1000n) {
    throw MidiEditError.invalidParameter(
      "strength_milli",
      `strength_milli ${st} out of 0..=1000`,
    );
  }
  if (sw < 0n || sw > MAX_SWING_MILLI_U64) {
    throw MidiEditError.invalidParameter(
      "swing_milli",
      `swing_milli ${sw} out of 0..=${MAX_SWING_MILLI}`,
    );
  }

  const delay = (g * sw + 500n) / 1000n;
  const swungPos = (idx: bigint): bigint =>
    idx * g + (idx % 2n === 1n ? delay : 0n);

  const baseIdx = t / g;
  const c0 = baseIdx > 0n ? baseIdx - 1n : 0n;
  const c1 = baseIdx;
  const c2 = baseIdx + 1n;

  const p0 = swungPos(c0);
  const p1 = swungPos(c1);
  const p2 = swungPos(c2);

  const d0 = t >= p0 ? t - p0 : p0 - t;
  const d1 = t >= p1 ? t - p1 : p1 - t;
  const d2 = t >= p2 ? t - p2 : p2 - t;

  let bestIdx = c1;
  let bestDist = d1;
  if (d0 < bestDist) {
    bestIdx = c0;
    bestDist = d0;
  }
  if (d2 <= bestDist) {
    bestIdx = c2;
  }
  const target = swungPos(bestIdx);
  if (target >= t) {
    return t + ((target - t) * st + 500n) / 1000n;
  }
  return t - ((t - target) * st + 500n) / 1000n;
}

/**
 * 6. Exact-domain 14-bit MPE pitch-bend computation (`0n..=16383n`) from signed
 * cent offset `(isNeg, absCents)` and `bendRange` semitones.
 */
export function mpeBend14SignedNat(
  isNeg: bigint,
  absCents: bigint,
  bendRange: bigint,
): bigint {
  const neg = validateU128("is_neg", isNeg);
  const ac = validateU128("abs_cents", absCents);
  const br = validateU128("bend_range", bendRange);

  if (br === 0n) {
    throw MidiEditError.zeroDivision("bend_range");
  }
  if (br > MAX_MPE_BEND_RANGE_U64) {
    throw MidiEditError.invalidParameter(
      "bend_range",
      `bend_range ${br} out of 1..=${MAX_MPE_BEND_RANGE_SEMITONES}`,
    );
  }
  if (neg > 1n) {
    throw MidiEditError.invalidParameter(
      "is_neg",
      `is_neg ${neg} must be 0n or 1n`,
    );
  }
  const maxCents = br * 100n;
  if (ac > maxCents) {
    throw MidiEditError.outOfBounds("mpeBend14SignedNat abs_cents");
  }
  const delta = (ac * 8192n) / maxCents;
  if (neg === 0n) {
    const up = 8192n + delta;
    return up > 16383n ? 16383n : up;
  }
  if (delta > 8192n) {
    return 0n;
  }
  return 8192n - delta;
}

/**
 * 7. Exact-domain iterative RDP loop-step & stack-depth guard (`steps < 2 * N`,
 * `stackDepth <= pointCount`, **CWE-674 / CWE-835**).
 */
export function rdpStepBudgetNat(
  pointCount: bigint,
  stepsTaken: bigint,
  stackDepth: bigint,
): bigint {
  const nPts = validateU128("point_count", pointCount);
  const steps = validateU128("steps_taken", stepsTaken);
  const depth = validateU128("stack_depth", stackDepth);

  if (nPts > MAX_EVENTS_U64) {
    throw MidiEditError.limitExceeded("MAX_EVENTS", nPts, MAX_EVENTS_U64);
  }
  if (depth > nPts) {
    throw MidiEditError.outOfBounds("rdpStepBudgetNat stack_depth");
  }
  const maxSteps = nPts * 2n;
  if (steps >= maxSteps) {
    throw MidiEditError.limitExceeded("MAX_RDP_STEPS", steps, maxSteps);
  }
  return steps + 1n;
}

/**
 * 8. Exact-domain non-rollback work & cumulative allocation budget update.
 */
export function chargeWorkAndAllocNat(
  workRem: bigint,
  workCost: bigint,
  allocUsed: bigint,
  allocDelta: bigint,
): WorkAllocState {
  const wr = validateU128("work_rem", workRem);
  const wc = validateU128("work_cost", workCost);
  const au = validateU128("alloc_used", allocUsed);
  const ad = validateU128("alloc_delta", allocDelta);

  if (wr > MAX_WORK_BUDGET_U64) {
    throw MidiEditError.limitExceeded("MAX_WORK_BUDGET", wr, MAX_WORK_BUDGET_U64);
  }
  if (au > MAX_ALLOC_BYTES_U64) {
    throw MidiEditError.limitExceeded("MAX_ALLOC_BYTES", au, MAX_ALLOC_BYTES_U64);
  }
  if (wc > wr) {
    throw MidiEditError.workBudgetExhausted(wc, wr);
  }
  const nextAlloc = au + ad;
  if (nextAlloc > MAX_ALLOC_BYTES_U64) {
    throw MidiEditError.limitExceeded(
      "MAX_ALLOC_BYTES",
      nextAlloc,
      MAX_ALLOC_BYTES_U64,
    );
  }
  return Object.freeze({
    workRemaining: wr - wc,
    allocUsed: nextAlloc,
  });
}
