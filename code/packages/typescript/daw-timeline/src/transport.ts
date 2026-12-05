/**
 * Bar / Beat / Indian *Tala* transport, time signature, and piecewise-constant
 * / linear-ramp tempo map (`DAW04`).
 *
 * ## Indian *Tala* Beat-Cycle Grid
 *
 * A *Tala* divides a rhythmic cycle (*Avartan*) into `M` beats (*Matras*)
 * grouped into subdivisions (*Vibhags*), each marked as:
 * - *Sam* (`X`): primary arrival beat of the cycle (Matra 1 in Hindustani
 *   *Teental* / *Jhaptaal*, or paired with *Khali* on beat 1 in *Rupak*),
 * - *Tali* (`2`, `3`, ...): clapped stress beat starting a vibhag,
 * - *Khali* (`0`): empty/wave beat starting an unstressed vibhag.
 *
 * ```text
 * Teental (16 matras: 4 + 4 + 4 + 4):
 *   Matra:   1  2  3  4 | 5  6  7  8 | 9 10 11 12 | 13 14 15 16
 *   Marker: Sam (X)     | Tali (2)   | Khali (0)  | Tali (3)
 * ```
 */

import {
  isPlainRecord,
  readOwnIndex,
  readOwnProp,
  registerTransportInternal,
} from "./_internal.js";
import {
  ArithmeticOverflowError,
  InvalidParameterError,
  LimitExceededError,
  MAX_TALA_MATRAS,
  MAX_TALA_VIBHAGS,
  MAX_TEMPO_POINTS,
  MAX_TIME_SIG_NUM,
  U64_MAX,
  checkedMulU64,
  safeFormatValue,
  validateBoolean,
  validatePositiveU64,
  validatePpqn,
  validateSafeIntRange,
  validateSampleRate,
  validateSampleRateU32,
  validateTempoBpm,
  validateTempoBpmX100,
  validateU64,
} from "./errors.js";

/** Transport playback / recording state. */
export const TransportState = {
  Stopped: "Stopped",
  Playing: "Playing",
  Paused: "Paused",
  Recording: "Recording",
} as const;

export type TransportState = (typeof TransportState)[keyof typeof TransportState];

function validateTransportState(state: unknown): TransportState {
  switch (state) {
    case TransportState.Stopped:
    case TransportState.Playing:
    case TransportState.Paused:
    case TransportState.Recording:
      return state;
    default:
      throw new InvalidParameterError(
        "state",
        `unknown TransportState: ${safeFormatValue(state)}`,
      );
  }
}

/**
 * Validated time signature (`numerator in 1..=64`, power-of-two
 * `denominator in {1, 2, 4, 8, 16, 32}`).
 */
export class TimeSignature {
  readonly numerator: number;
  readonly denominator: number;

  constructor(numerator: number, denominator: number) {
    const validNum = validateSafeIntRange("numerator", numerator, 1, MAX_TIME_SIG_NUM);
    const validDen = validateSafeIntRange("denominator", denominator, 1, 32);
    if (
      validDen !== 1 &&
      validDen !== 2 &&
      validDen !== 4 &&
      validDen !== 8 &&
      validDen !== 16 &&
      validDen !== 32
    ) {
      throw new InvalidParameterError(
        "denominator",
        `denominator ${validDen} must be in {1, 2, 4, 8, 16, 32}`,
      );
    }
    this.numerator = validNum;
    this.denominator = validDen;
    Object.freeze(this);
  }

  /** Validate and construct a `TimeSignature` from an untrusted value. */
  static from(raw: unknown): TimeSignature {
    if (!isPlainRecord(raw)) {
      throw new InvalidParameterError(
        "time_signature",
        `TimeSignature must be an object, got ${safeFormatValue(raw)}`,
      );
    }
    return new TimeSignature(
      readOwnProp(raw, "numerator") as number,
      readOwnProp(raw, "denominator") as number,
    );
  }

  /**
   * Ticks per beat (`(ppqn * 4) / denominator`), rejecting invalid signatures
   * and zero-tick beats (CWE-369).
   */
  ticksPerBeat(ppqn: number): bigint {
    const valid = new TimeSignature(this.numerator, this.denominator);
    const validPpqn = BigInt(validatePpqn(ppqn));
    const tpb = (validPpqn * 4n) / BigInt(valid.denominator);
    if (tpb === 0n) {
      throw new InvalidParameterError(
        "ppqn",
        `ppqn ${validPpqn.toString()} with denominator ${valid.denominator} yields 0 ticks per beat`,
      );
    }
    return tpb;
  }

  /** Ticks per bar (`ticksPerBeat * numerator`), checked against `u64` overflow. */
  ticksPerBar(ppqn: number): bigint {
    const tpb = this.ticksPerBeat(ppqn);
    return checkedMulU64(tpb, BigInt(this.numerator), "TimeSignature::ticksPerBar");
  }

  /** Return a fresh copy of this `TimeSignature`. */
  clone(): TimeSignature {
    return new TimeSignature(this.numerator, this.denominator);
  }
}

/** 1-based bar/beat and 0-based tick-in-beat coordinate. */
export interface BarBeatTick {
  readonly bar: bigint;
  readonly beat: bigint;
  readonly tick: bigint;
}

/** Validated sample count returned by `ticksToSampleCount`. */
export interface SampleCount {
  readonly samples: bigint;
}

/** Validated *Tala* cycle step returned by `talaPositionAtTick`. */
export interface TalaStep {
  readonly avartan: bigint;
  readonly matra: number;
  readonly tickInMatra: bigint;
}

/**
 * Exact integer conversion of `deltaTicks` to sample frames at fixed BPM (`bpm * 100`).
 */
export function ticksToSampleCount(
  deltaTicks: bigint,
  ppqn: number,
  tempoBpmX100: number,
  sampleRateHz: number,
): SampleCount {
  const ticks = validateU64("delta_ticks", deltaTicks);
  const validPpqn = BigInt(validatePpqn(ppqn));
  const validBpm = BigInt(validateTempoBpmX100(tempoBpmX100));
  const validSr = BigInt(validateSampleRateU32(sampleRateHz));

  const num = ticks * 6_000n * validSr;
  const den = validPpqn * validBpm;
  const samples = num / den;
  if (samples > U64_MAX) {
    throw new ArithmeticOverflowError("ticksToSampleCount result");
  }
  return { samples };
}

/**
 * Decompose an absolute `tick` into 1-based `(bar, beat)` and 0-based `tick` within the beat.
 */
export function tickToBarBeatTick(
  tick: bigint,
  ppqn: number,
  numerator: number,
  denominator: number,
): BarBeatTick {
  const t = validateU64("tick", tick);
  const validPpqn = validatePpqn(ppqn);
  const sig = new TimeSignature(numerator, denominator);
  const tpb = sig.ticksPerBeat(validPpqn);
  const tpbar = tpb * BigInt(sig.numerator);

  const bar = 1n + t / tpbar;
  if (bar > U64_MAX) {
    throw new ArithmeticOverflowError("tickToBarBeatTick bar");
  }
  const remBar = t % tpbar;
  const beat = 1n + remBar / tpb;
  if (beat > U64_MAX) {
    throw new ArithmeticOverflowError("tickToBarBeatTick beat");
  }
  const tickInBeat = remBar % tpb;
  return { bar, beat, tick: tickInBeat };
}

/**
 * Pure Warrant-bound *Tala* cycle decomposition (`avartan >= 1n`, `matra in 1..=talaMatras`).
 */
export function talaPositionAtTick(
  tick: bigint,
  matraTicks: bigint,
  talaMatras: number,
): TalaStep {
  const t = validateU64("tick", tick);
  const mt = validatePositiveU64("matra_ticks", matraTicks);
  const matras = validateSafeIntRange("tala_matras", talaMatras, 1, MAX_TALA_MATRAS);

  const cycle = mt * BigInt(matras);
  const avartan = 1n + t / cycle;
  if (avartan > U64_MAX) {
    throw new ArithmeticOverflowError("talaPositionAtTick avartan");
  }
  const remCycle = t % cycle;
  const matra = Number(1n + remCycle / mt);
  const tickInMatra = remCycle % mt;
  return { avartan, matra, tickInMatra };
}

/** Beat-stress marker for an Indian *Tala* vibhag. */
export const VibhagMarker = {
  /** First beat of the cycle (*Sam*). */
  Sam: "Sam",
  /** Clapped stressed subdivision (*Tali*). */
  Tali: "Tali",
  /** Wave / unstressed subdivision (*Khali*). */
  Khali: "Khali",
} as const;

export type VibhagMarker = (typeof VibhagMarker)[keyof typeof VibhagMarker];

function validateVibhagMarker(marker: unknown): VibhagMarker {
  switch (marker) {
    case VibhagMarker.Sam:
    case VibhagMarker.Tali:
    case VibhagMarker.Khali:
      return marker;
    default:
      throw new InvalidParameterError(
        "vibhags",
        `unknown VibhagMarker: ${safeFormatValue(marker)}`,
      );
  }
}

/** Classical Indian *Tala* presets. */
export const TalaPreset = {
  /** Hindustani *Teental*: 16 matras (`4 + 4 + 4 + 4`, Sam / Tali / Khali / Tali). */
  Teental: "Teental",
  /** Hindustani *Jhaptaal*: 10 matras (`2 + 3 + 2 + 3`, Sam / Tali / Khali / Tali). */
  Jhaptaal: "Jhaptaal",
  /** Hindustani *Rupak*: 7 matras (`3 + 2 + 2`, Khali on Sam / Tali / Tali). */
  Rupak: "Rupak",
  /** Carnatic *Adi Tala*: 8 matras (`4 + 2 + 2`, Sam / Tali / Tali). */
  Adi: "Adi",
  /** Hindustani *Ektaal*: 12 matras (`2 + 2 + 2 + 2 + 2 + 2`, Sam / Khali / Tali / Khali / Tali / Tali). */
  Ektaal: "Ektaal",
  /** Hindustani *Dadra*: 6 matras (`3 + 3`, Sam / Khali). */
  Dadra: "Dadra",
  /** Hindustani *Keherwa*: 8 matras (`4 + 4`, Sam / Khali). */
  Keherwa: "Keherwa",
} as const;

export type TalaPreset = (typeof TalaPreset)[keyof typeof TalaPreset];

const TALA_PRESET_SPECS = new Map<TalaPreset, ReadonlyArray<readonly [number, VibhagMarker]>>([
  [
    TalaPreset.Teental,
    [
      [4, VibhagMarker.Sam],
      [4, VibhagMarker.Tali],
      [4, VibhagMarker.Khali],
      [4, VibhagMarker.Tali],
    ],
  ],
  [
    TalaPreset.Jhaptaal,
    [
      [2, VibhagMarker.Sam],
      [3, VibhagMarker.Tali],
      [2, VibhagMarker.Khali],
      [3, VibhagMarker.Tali],
    ],
  ],
  [
    TalaPreset.Rupak,
    [
      [3, VibhagMarker.Khali],
      [2, VibhagMarker.Tali],
      [2, VibhagMarker.Tali],
    ],
  ],
  [
    TalaPreset.Adi,
    [
      [4, VibhagMarker.Sam],
      [2, VibhagMarker.Tali],
      [2, VibhagMarker.Tali],
    ],
  ],
  [
    TalaPreset.Ektaal,
    [
      [2, VibhagMarker.Sam],
      [2, VibhagMarker.Khali],
      [2, VibhagMarker.Tali],
      [2, VibhagMarker.Khali],
      [2, VibhagMarker.Tali],
      [2, VibhagMarker.Tali],
    ],
  ],
  [
    TalaPreset.Dadra,
    [
      [3, VibhagMarker.Sam],
      [3, VibhagMarker.Khali],
    ],
  ],
  [
    TalaPreset.Keherwa,
    [
      [4, VibhagMarker.Sam],
      [4, VibhagMarker.Khali],
    ],
  ],
]);

/** Single *Vibhag* (subdivision) inside a `TalaGrid`. */
export interface TalaVibhag {
  /** 1-based starting matra index. */
  readonly startMatra: number;
  /** Number of matras in this vibhag. */
  readonly matraCount: number;
  /** Vibhag stress marker. */
  readonly marker: VibhagMarker;
}

/** Full *Tala* position including vibhag and *Sam*, *Tali*, or *Khali* marker flags. */
export interface TalaPosition {
  /** 1-based *Avartan* (cycle) index. */
  readonly avartan: bigint;
  /** 1-based *Matra* index within the cycle. */
  readonly matra: number;
  /** 1-based *Vibhag* index within the cycle. */
  readonly vibhag: number;
  /** 0-based tick offset inside the current matra. */
  readonly tickInMatra: bigint;
  /** True when at the *Sam* (cycle downbeat: `matra === 1 && tickInMatra === 0n`). */
  readonly isSam: boolean;
  /** True when at the start of any vibhag (`tickInMatra === 0n` on vibhag's first matra). */
  readonly isVibhagStart: boolean;
  /** Marker of the current vibhag (`Sam`, `Tali`, or `Khali`). */
  readonly marker: VibhagMarker;
}

const TALA_GRID_TOKEN = Symbol("TalaGrid");

/** Indian *Tala* beat-cycle grid with *Matra*, *Vibhag*, and *Sam*, *Tali*, or *Khali* tracking. */
export class TalaGrid {
  readonly #matraTicks: bigint;
  readonly #totalMatras: number;
  readonly #vibhags: TalaVibhag[];

  private constructor(
    token: symbol,
    matraTicks: bigint,
    totalMatras: number,
    vibhags: TalaVibhag[],
  ) {
    if (token !== TALA_GRID_TOKEN) {
      throw new InvalidParameterError(
        "tala_grid",
        "use TalaGrid.fromPreset or TalaGrid.custom",
      );
    }
    this.#matraTicks = matraTicks;
    this.#totalMatras = totalMatras;
    this.#vibhags = vibhags;
    Object.freeze(this);
  }

  /** Construct a `TalaGrid` from a standard classical preset. */
  static fromPreset(preset: TalaPreset, matraTicks: bigint): TalaGrid {
    const spec = TALA_PRESET_SPECS.get(preset);
    if (!spec) {
      throw new InvalidParameterError(
        "preset",
        `unknown TalaPreset: ${safeFormatValue(preset)}`,
      );
    }
    return TalaGrid.custom(matraTicks, spec);
  }

  /** Construct and validate a custom `TalaGrid` from `[matraCount, marker]` pairs. */
  static custom(
    matraTicks: bigint,
    vibhags: ReadonlyArray<readonly [number, VibhagMarker]>,
  ): TalaGrid {
    const mt = validatePositiveU64("matra_ticks", matraTicks);
    if (!Array.isArray(vibhags)) {
      throw new InvalidParameterError(
        "vibhags",
        `vibhags must be an Array, got ${safeFormatValue(vibhags)}`,
      );
    }
    if (vibhags.length === 0) {
      throw new InvalidParameterError(
        "vibhags",
        "TalaGrid requires at least 1 vibhag",
      );
    }
    if (vibhags.length > MAX_TALA_VIBHAGS) {
      throw new LimitExceededError(
        "MAX_TALA_VIBHAGS",
        vibhags.length,
        MAX_TALA_VIBHAGS,
      );
    }

    let total = 0;
    const built: TalaVibhag[] = [];
    for (let i = 0; i < vibhags.length; i++) {
      const entry = readOwnIndex(vibhags, i);
      if (!Array.isArray(entry) || entry.length !== 2) {
        throw new InvalidParameterError(
          "vibhags",
          `vibhag entry at index ${i} must be [matraCount, marker]`,
        );
      }
      const count = validateSafeIntRange("vibhags", readOwnIndex(entry, 0), 1, 16);
      const marker = validateVibhagMarker(readOwnIndex(entry, 1));
      const startMatra = total + 1;
      total += count;
      if (total > MAX_TALA_MATRAS) {
        throw new LimitExceededError("MAX_TALA_MATRAS", total, MAX_TALA_MATRAS);
      }
      built.push({ startMatra, matraCount: count, marker });
    }

    return new TalaGrid(TALA_GRID_TOKEN, mt, total, built);
  }

  /** Ticks per *Matra* (`>= 1n`). */
  get matraTicks(): bigint {
    return this.#matraTicks;
  }

  /** Total matras per *Avartan* (`1..=128`). */
  get totalMatras(): number {
    return this.#totalMatras;
  }

  /** Defensive copy of vibhag layout. */
  vibhags(): TalaVibhag[] {
    const out: TalaVibhag[] = new Array(this.#vibhags.length);
    for (let i = 0; i < this.#vibhags.length; i++) {
      const v = this.#vibhags[i];
      out[i] = {
        startMatra: v.startMatra,
        matraCount: v.matraCount,
        marker: v.marker,
      };
    }
    return out;
  }

  /** Resolve full `TalaPosition` at `tick`. */
  positionAtTick(tick: bigint): TalaPosition {
    const step = talaPositionAtTick(tick, this.#matraTicks, this.#totalMatras);
    let vibhagIdx = 1;
    let marker: VibhagMarker = VibhagMarker.Sam;
    let vibhagStartMatra = 1;
    for (let i = 0; i < this.#vibhags.length; i++) {
      const v = this.#vibhags[i];
      const endMatra = v.startMatra + v.matraCount;
      if (step.matra >= v.startMatra && step.matra < endMatra) {
        vibhagIdx = i + 1;
        marker = v.marker;
        vibhagStartMatra = v.startMatra;
        break;
      }
    }
    const isSam = step.matra === 1 && step.tickInMatra === 0n;
    const isVibhagStart =
      step.matra === vibhagStartMatra && step.tickInMatra === 0n;
    return {
      avartan: step.avartan,
      matra: step.matra,
      vibhag: vibhagIdx,
      tickInMatra: step.tickInMatra,
      isSam,
      isVibhagStart,
      marker,
    };
  }

  /** Deep-copy this `TalaGrid`. */
  clone(): TalaGrid {
    const pairs: [number, VibhagMarker][] = [];
    for (let i = 0; i < this.#vibhags.length; i++) {
      pairs.push([this.#vibhags[i].matraCount, this.#vibhags[i].marker]);
    }
    return TalaGrid.custom(this.#matraTicks, pairs);
  }
}

/** Segment interpolation mode for `TempoPoint`. */
export const TempoCurve = {
  /** Piecewise-constant tempo until the next `TempoPoint`. */
  Constant: "Constant",
  /** Linear BPM ramp in ticks toward the next `TempoPoint`. */
  LinearRamp: "LinearRamp",
} as const;

export type TempoCurve = (typeof TempoCurve)[keyof typeof TempoCurve];

function validateTempoCurve(curve: unknown): TempoCurve {
  switch (curve) {
    case TempoCurve.Constant:
    case TempoCurve.LinearRamp:
      return curve;
    default:
      throw new InvalidParameterError(
        "curve",
        `unknown TempoCurve: ${safeFormatValue(curve)}`,
      );
  }
}

/** Validated tempo automation point (`bpm in [20.0, 400.0]`). */
export class TempoPoint {
  readonly tick: bigint;
  readonly bpm: number;
  readonly curve: TempoCurve;

  constructor(tick: bigint, bpm: number, curve: TempoCurve = TempoCurve.Constant) {
    this.tick = validateU64("tick", tick);
    this.bpm = validateTempoBpm(bpm);
    this.curve = validateTempoCurve(curve);
    Object.freeze(this);
  }

  /** Validate and construct a `TempoPoint` from an untrusted value. */
  static from(raw: unknown): TempoPoint {
    if (!isPlainRecord(raw)) {
      throw new InvalidParameterError(
        "points",
        `TempoPoint must be an object, got ${safeFormatValue(raw)}`,
      );
    }
    return new TempoPoint(
      readOwnProp(raw, "tick") as bigint,
      readOwnProp(raw, "bpm") as number,
      readOwnProp(raw, "curve") as TempoCurve,
    );
  }

  /** Return a fresh copy of this `TempoPoint`. */
  clone(): TempoPoint {
    return new TempoPoint(this.tick, this.bpm, this.curve);
  }
}

const TEMPO_MAP_TOKEN = Symbol("TempoMap");

/** Piecewise-constant / linear-ramp tempo map bounded to `MAX_TEMPO_POINTS`. */
export class TempoMap {
  readonly #points: TempoPoint[];

  private constructor(token: symbol, points: TempoPoint[]) {
    if (token !== TEMPO_MAP_TOKEN) {
      throw new InvalidParameterError(
        "tempo_map",
        "use TempoMap.constant or TempoMap.fromPoints",
      );
    }
    this.#points = points;
    Object.freeze(this);
  }

  /** Construct a single-point constant tempo map anchored at tick `0n`. */
  static constant(initialBpm: number): TempoMap {
    const pt = new TempoPoint(0n, initialBpm, TempoCurve.Constant);
    return new TempoMap(TEMPO_MAP_TOKEN, [pt]);
  }

  /**
   * Construct and validate a multi-point tempo map.
   *
   * Enforces `1 <= points.length <= MAX_TEMPO_POINTS`, `points[0].tick === 0n`,
   * strictly increasing ticks, and `bpm in [20.0, 400.0]`.
   */
  static fromPoints(points: readonly TempoPoint[]): TempoMap {
    if (!Array.isArray(points)) {
      throw new InvalidParameterError(
        "points",
        `points must be an Array, got ${safeFormatValue(points)}`,
      );
    }
    if (points.length === 0) {
      throw new InvalidParameterError(
        "points",
        "TempoMap requires at least 1 tempo point at tick 0",
      );
    }
    if (points.length > MAX_TEMPO_POINTS) {
      throw new LimitExceededError(
        "MAX_TEMPO_POINTS",
        points.length,
        MAX_TEMPO_POINTS,
      );
    }

    const clean: TempoPoint[] = [];
    for (let i = 0; i < points.length; i++) {
      const p = TempoPoint.from(readOwnIndex(points, i));
      if (i === 0) {
        if (p.tick !== 0n) {
          throw new InvalidParameterError(
            "points",
            `first tempo point must be at tick 0, got ${p.tick.toString()}`,
          );
        }
      } else if (p.tick <= clean[i - 1].tick) {
        throw new InvalidParameterError(
          "points",
          `tempo point ticks must be strictly increasing (${p.tick.toString()} <= ${clean[i - 1].tick.toString()})`,
        );
      }
      clean.push(p);
    }
    return new TempoMap(TEMPO_MAP_TOKEN, clean);
  }

  /** Transactionally insert or update a tempo point at `point.tick`. */
  setPoint(point: TempoPoint): void {
    const p = TempoPoint.from(point);
    // Binary search for p.tick
    let lo = 0;
    let hi = this.#points.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (this.#points[mid].tick < p.tick) {
        lo = mid + 1;
      } else {
        hi = mid;
      }
    }
    if (lo < this.#points.length && this.#points[lo].tick === p.tick) {
      this.#points.splice(lo, 1, p);
      return;
    }
    if (this.#points.length >= MAX_TEMPO_POINTS) {
      throw new LimitExceededError(
        "MAX_TEMPO_POINTS",
        this.#points.length + 1,
        MAX_TEMPO_POINTS,
      );
    }
    this.#points.splice(lo, 0, p);
  }

  /** Defensive copy of tempo points in strictly ascending tick order. */
  points(): TempoPoint[] {
    const out: TempoPoint[] = new Array(this.#points.length);
    for (let i = 0; i < this.#points.length; i++) {
      out[i] = this.#points[i].clone();
    }
    return out;
  }

  /** Index of the active tempo segment containing `tick`. */
  segmentIndex(tick: bigint): number {
    const t = validateU64("tick", tick);
    let lo = 0;
    let hi = this.#points.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (this.#points[mid].tick <= t) {
        lo = mid + 1;
      } else {
        hi = mid;
      }
    }
    return lo > 0 ? lo - 1 : 0;
  }

  /** Instantaneous BPM at `tick`. */
  tempoAtTick(tick: bigint): number {
    const t = validateU64("tick", tick);
    const idx = this.segmentIndex(t);
    const p0 = this.#points[idx];
    if (p0.curve === TempoCurve.LinearRamp && idx + 1 < this.#points.length) {
      const p1 = this.#points[idx + 1];
      const span = Number(p1.tick - p0.tick);
      const dt = Number(t - p0.tick);
      const rawFrac = dt / span;
      const frac = rawFrac < 0.0 ? 0.0 : rawFrac > 1.0 ? 1.0 : rawFrac;
      return p0.bpm + (p1.bpm - p0.bpm) * frac;
    }
    return p0.bpm;
  }

  /** Exact elapsed seconds from tick `0n` to `tick` across all constant and linear-ramp segments. */
  tickToSeconds(tick: bigint, ppqn: number): number {
    const t = validateU64("tick", tick);
    const validPpqn = validatePpqn(ppqn);
    let secs = 0.0;
    for (let i = 0; i < this.#points.length; i++) {
      const p0 = this.#points[i];
      if (t <= p0.tick) {
        break;
      }
      const segEnd =
        i + 1 < this.#points.length && this.#points[i + 1].tick < t
          ? this.#points[i + 1].tick
          : t;
      const delta = Number(segEnd - p0.tick);
      if (p0.curve === TempoCurve.LinearRamp && i + 1 < this.#points.length) {
        const p1 = this.#points[i + 1];
        const fullSpan = Number(p1.tick - p0.tick);
        const bEnd = p0.bpm + (p1.bpm - p0.bpm) * (delta / fullSpan);
        const db = bEnd - p0.bpm;
        if (Math.abs(db) <= 1.0e-6) {
          const bMid = 0.5 * (p0.bpm + bEnd);
          secs += (delta * 60.0) / (validPpqn * bMid);
        } else {
          secs += ((delta * 60.0) / (validPpqn * db)) * Math.log(bEnd / p0.bpm);
        }
      } else {
        secs += (delta * 60.0) / (validPpqn * p0.bpm);
      }
    }
    return secs;
  }

  /** Deep-copy this `TempoMap`. */
  clone(): TempoMap {
    return TempoMap.fromPoints(this.#points);
  }
}

/** Transport state, time signature, cycle loop region, tempo map, and *Tala* grid. */
export class Transport {
  #state: TransportState;
  readonly #ppqn: number;
  readonly #sampleRateHz: number;
  #positionTicks: bigint;
  #subTickPhase: number;
  #positionSamples: bigint;
  #loopEnabled: boolean;
  #loopStartTick: bigint;
  #loopEndTick: bigint;
  #timeSignature: TimeSignature;
  #tempoMap: TempoMap;
  #tala: TalaGrid;

  constructor(ppqn: number, sampleRateHz: number, initialBpm: number) {
    const validPpqn = validatePpqn(ppqn);
    const validSr = validateSampleRate(sampleRateHz);
    const tempoMap = TempoMap.constant(initialBpm);
    const timeSignature = new TimeSignature(4, 4);
    const defaultLoopEnd = timeSignature.ticksPerBar(validPpqn);
    const tala = TalaGrid.fromPreset(TalaPreset.Teental, BigInt(validPpqn));

    this.#state = TransportState.Stopped;
    this.#ppqn = validPpqn;
    this.#sampleRateHz = validSr;
    this.#positionTicks = 0n;
    this.#subTickPhase = 0.0;
    this.#positionSamples = 0n;
    this.#loopEnabled = false;
    this.#loopStartTick = 0n;
    this.#loopEndTick = defaultLoopEnd;
    this.#timeSignature = timeSignature;
    this.#tempoMap = tempoMap;
    this.#tala = tala;

    registerTransportInternal(this, {
      getTempoMap: () => this.#tempoMap,
      getTala: () => this.#tala,
      commitCursor: (
        positionTicks: bigint,
        subTickPhase: number,
        positionSamples: bigint,
      ) => {
        this.#positionTicks = positionTicks;
        this.#subTickPhase = subTickPhase === 0.0 ? 0.0 : subTickPhase;
        this.#positionSamples = positionSamples;
      },
      copyStateFrom: (src: Transport) => {
        this.#state = src.#state;
        this.#positionTicks = src.#positionTicks;
        this.#subTickPhase = src.#subTickPhase;
        this.#positionSamples = src.#positionSamples;
        this.#loopEnabled = src.#loopEnabled;
        this.#loopStartTick = src.#loopStartTick;
        this.#loopEndTick = src.#loopEndTick;
        this.#timeSignature = src.#timeSignature.clone();
        this.#tempoMap = src.#tempoMap.clone();
        this.#tala = src.#tala.clone();
      },
    });
    Object.freeze(this);
  }

  get state(): TransportState {
    return this.#state;
  }

  get ppqn(): number {
    return this.#ppqn;
  }

  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  get positionTicks(): bigint {
    return this.#positionTicks;
  }

  get subTickPhase(): number {
    return this.#subTickPhase;
  }

  get positionSamples(): bigint {
    return this.#positionSamples;
  }

  get loopEnabled(): boolean {
    return this.#loopEnabled;
  }

  get loopStartTick(): bigint {
    return this.#loopStartTick;
  }

  get loopEndTick(): bigint {
    return this.#loopEndTick;
  }

  get timeSignature(): TimeSignature {
    return this.#timeSignature.clone();
  }

  /** Defensive copy of the current `TempoMap`. */
  tempoMap(): TempoMap {
    return this.#tempoMap.clone();
  }

  /** Defensive copy of the current `TalaGrid`. */
  tala(): TalaGrid {
    return this.#tala.clone();
  }

  /** Set transport state. Stopping resets playhead ticks/samples to `0n`. */
  setState(state: TransportState): void {
    const validState = validateTransportState(state);
    this.#state = validState;
    if (validState === TransportState.Stopped) {
      this.#positionTicks = 0n;
      this.#subTickPhase = 0.0;
      this.#positionSamples = 0n;
    }
  }

  /** Seek playhead position in ticks, updating `positionSamples` transactionally. */
  locateTick(tick: bigint): void {
    const validTick = validateU64("tick", tick);
    const secs = this.#tempoMap.tickToSeconds(validTick, this.#ppqn);
    const samplesF = Math.round(secs * this.#sampleRateHz);
    if (
      !Number.isFinite(samplesF) ||
      samplesF < 0.0 ||
      samplesF >= 18_446_744_073_709_551_616.0
    ) {
      throw new ArithmeticOverflowError("Transport::locateTick samples");
    }
    this.#positionTicks = validTick;
    this.#subTickPhase = 0.0;
    this.#positionSamples = BigInt(samplesF === 0 ? 0 : samplesF);
  }

  /** Set cycle/loop bounds, enforcing `loopStartTick < loopEndTick`. */
  setLoopRegion(startTick: bigint, endTick: bigint): void {
    const start = validateU64("loop_start_tick", startTick);
    const end = validateU64("loop_end_tick", endTick);
    if (start >= end) {
      throw new InvalidParameterError(
        "loop_end_tick",
        `loopStartTick (${start.toString()}) must be < loopEndTick (${end.toString()})`,
      );
    }
    this.#loopStartTick = start;
    this.#loopEndTick = end;
  }

  /** Enable or disable cycle looping (verifying `loopStartTick < loopEndTick`). */
  setLoopEnabled(enabled: boolean): void {
    const valid = validateBoolean("loop_enabled", enabled);
    if (valid && this.#loopStartTick >= this.#loopEndTick) {
      throw new InvalidParameterError(
        "loop_enabled",
        "cannot enable loop with loopStartTick >= loopEndTick",
      );
    }
    this.#loopEnabled = valid;
  }

  /** Transactionally set time signature (validating `ticksPerBar` at current PPQN). */
  setTimeSignature(sig: TimeSignature): void {
    const valid = TimeSignature.from(sig);
    valid.ticksPerBar(this.#ppqn);
    this.#timeSignature = valid;
  }

  /** Transactionally replace the tempo map. */
  setTempoMap(tempoMap: TempoMap): void {
    if (!(tempoMap instanceof TempoMap)) {
      throw new InvalidParameterError(
        "tempo_map",
        `expected TempoMap, got ${safeFormatValue(tempoMap)}`,
      );
    }
    const validated = tempoMap.clone();
    this.#tempoMap = validated;
  }

  /** Transactionally replace the *Tala* grid. */
  setTala(tala: TalaGrid): void {
    if (!(tala instanceof TalaGrid)) {
      throw new InvalidParameterError(
        "tala",
        `expected TalaGrid, got ${safeFormatValue(tala)}`,
      );
    }
    const validated = tala.clone();
    this.#tala = validated;
  }

  /** Current bar/beat/tick at `positionTicks`. */
  currentBarBeatTick(): BarBeatTick {
    return tickToBarBeatTick(
      this.#positionTicks,
      this.#ppqn,
      this.#timeSignature.numerator,
      this.#timeSignature.denominator,
    );
  }

  /** Current Indian *Tala* position at `positionTicks`. */
  currentTalaPosition(): TalaPosition {
    return this.#tala.positionAtTick(this.#positionTicks);
  }

  /** Deep-copy this `Transport` preserving exact playhead and configuration state. */
  clone(): Transport {
    const copy = new Transport(
      this.#ppqn,
      this.#sampleRateHz,
      this.#tempoMap.points()[0].bpm,
    );
    copy.#state = this.#state;
    copy.#positionTicks = this.#positionTicks;
    copy.#subTickPhase = this.#subTickPhase;
    copy.#positionSamples = this.#positionSamples;
    copy.#loopEnabled = this.#loopEnabled;
    copy.#loopStartTick = this.#loopStartTick;
    copy.#loopEndTick = this.#loopEndTick;
    copy.#timeSignature = this.#timeSignature.clone();
    copy.#tempoMap = this.#tempoMap.clone();
    copy.#tala = this.#tala.clone();
    return copy;
  }
}
