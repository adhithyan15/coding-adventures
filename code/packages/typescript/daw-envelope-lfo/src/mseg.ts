/**
 * @module mseg
 *
 * §1. Multi-Stage Breakpoint Envelope (MSEG) with Sustain & Loop Segments (`DAW01`).
 *
 * Enforces `MAX_STAGES = 32`, finite monotonic breakpoint times starting at
 * `0.0` (verified on raw timestamps *prior* to FTZ canonicalization), validated
 * sustain/loop indices (rejecting zero-sample loops so playback can never stall),
 * and bounded iterative stage advancement (**CWE-20 / CWE-400 / CWE-835**).
 *
 * §2. Playback Invariants.
 *
 * Given $n \in [2, \text{MAX\_STAGES}]$ breakpoints $P_0, \dots, P_{n-1}$,
 * segment $i \in [0, n - 2]$ interpolates from $P_i.\text{level}$ to
 * $P_{i+1}.\text{level}$ over $S_i = \text{round}((P_{i+1}.t - P_i.t) \cdot f_s)$
 * samples using curve $P_i.\text{curve}$.
 *
 * - If `loopRange = [start, end]` is present and `gateOn` is true, reaching
 *   breakpoint `end` wraps iteratively back to `start` (guaranteed non-zero
 *   total sample span by constructor validation).
 * - If `sustainIndex = s` is present and `gateOn` is true, reaching breakpoint
 *   `s` holds at $P_s.\text{level}$ until `noteOff()`.
 * - Calling `noteOff()` before `sustainIndex` (or mid-loop) clears `gateOn`
 *   without snapping `level`, letting the current segment complete smoothly
 *   into the release tail.
 */

import {
  CurveShape,
  shapeUnit,
  validateCurveShape,
} from "./curve.js";
import {
  checkedSumSamples,
  durationToSamples,
  flushDenormalUnchecked,
  InvalidLoopOrSustainError,
  LimitExceededError,
  MAX_STAGES,
  NonMonotonicTimeError,
  OutOfRangeError,
  readOwnProperty,
  safeFormatValue,
  validateConfigObject,
  validateFinite,
  validateFloat64Buffer,
  validateSafeInt,
  validateSampleRate,
  validateUnitInterval,
} from "./error.js";

/** A single breakpoint in an `MsegEnvelope`. */
export interface MsegPoint {
  /** Monotonic cumulative timestamp in seconds (first point must be `0.0`). */
  readonly timeSeconds: number;
  /** Normalized target level in `[0.0, 1.0]`. */
  readonly level: number;
  /** Curve applied on the segment **starting** at this point. */
  readonly curve: CurveShape;
}

/** Configuration for an `MsegEnvelope`. */
export interface MsegConfig {
  readonly points: readonly MsegPoint[];
  readonly sustainIndex?: number | null;
  readonly loopRange?: readonly [number, number] | null;
}

/**
 * Sample-accurate multi-stage breakpoint envelope generator.
 */
export class MsegEnvelope {
  #sampleRateHz: number;
  #points: readonly MsegPoint[];
  #segmentSamples: readonly number[];
  #sustainIndex: number | null;
  #loopRange: readonly [number, number] | null;

  #segmentIndex: number = 0;
  #sampleInSegment: number = 0;
  #gateOn: boolean = false;
  #holdingSustain: boolean = false;
  #active: boolean = false;
  #level: number = 0.0;

  /**
   * Construct and validate an `MsegEnvelope`.
   */
  constructor(sampleRateHz: number, config: MsegConfig) {
    const rate = validateSampleRate(sampleRateHz);
    const cfgObj = validateConfigObject("config", config);

    const rawPoints = readOwnProperty(cfgObj, "points", undefined);
    if (!Array.isArray(rawPoints)) {
      throw new OutOfRangeError("points", `expected array of MsegPoint, got ${safeFormatValue(rawPoints)}`);
    }

    const n = rawPoints.length;
    if (n > MAX_STAGES) {
      throw new LimitExceededError("MAX_STAGES", n, MAX_STAGES);
    }
    if (n < 2) {
      throw new OutOfRangeError("points", `MSEG requires at least 2 breakpoints, got ${n}`);
    }

    const cleanPoints: MsegPoint[] = [];
    let prevT = 0.0;
    for (let i = 0; i < n; i++) {
      if (!Object.prototype.hasOwnProperty.call(rawPoints, i)) {
        throw new OutOfRangeError("points", `sparse array hole at breakpoint index ${i}`);
      }
      const ptObj = validateConfigObject(`points[${i}]`, rawPoints[i]);
      const rawTime = readOwnProperty(ptObj, "timeSeconds", undefined);
      const rawLevel = readOwnProperty(ptObj, "level", undefined);
      const rawCurve = readOwnProperty(ptObj, "curve", CurveShape.Linear);

      const t = validateFinite("time_seconds", rawTime);
      // Check raw numeric domain BEFORE FTZ canonicalization so -5e-324 and 5e-324
      // at index 0, or sub-threshold non-monotonic timestamps, cannot slip past.
      if (t < 0.0) {
        throw new OutOfRangeError(
          "time_seconds",
          `breakpoint ${i} has negative time ${safeFormatValue(t)}`,
        );
      }
      if (i === 0 && t !== 0.0) {
        throw new OutOfRangeError(
          "time_seconds",
          `first breakpoint must have time 0.0, got ${safeFormatValue(t)}`,
        );
      }
      if (i > 0 && t < prevT) {
        throw new NonMonotonicTimeError(i);
      }

      const lvl = validateUnitInterval("level", rawLevel);
      const curve = validateCurveShape("curve", rawCurve);
      cleanPoints.push(
        Object.freeze({
          timeSeconds: flushDenormalUnchecked(t),
          level: lvl,
          curve,
        }),
      );
      prevT = t;
    }

    const segmentSamples: number[] = [];
    for (let i = 0; i < n - 1; i++) {
      const dt = cleanPoints[i + 1].timeSeconds - cleanPoints[i].timeSeconds;
      const samples = durationToSamples("segment_duration", dt, rate);
      segmentSamples.push(samples);
    }
    checkedSumSamples(segmentSamples);

    const rawSustain = readOwnProperty(cfgObj, "sustainIndex", null);
    let sustainIndex: number | null = null;
    if (rawSustain !== null && rawSustain !== undefined) {
      let s: number;
      try {
        s = validateSafeInt("sustain_index", rawSustain);
      } catch {
        throw new InvalidLoopOrSustainError(
          `sustain_index must be a non-negative safe integer, got ${safeFormatValue(rawSustain)}`,
        );
      }
      if (s < 0 || s >= n) {
        throw new InvalidLoopOrSustainError(
          `sustain_index ${s} out of bounds for ${n} points`,
        );
      }
      sustainIndex = s;
    }

    const rawLoop = readOwnProperty(cfgObj, "loopRange", null);
    let loopRange: readonly [number, number] | null = null;
    if (rawLoop !== null && rawLoop !== undefined) {
      if (!Array.isArray(rawLoop) || rawLoop.length !== 2) {
        throw new InvalidLoopOrSustainError(
          `loop_range must be a [start, end] pair, got ${safeFormatValue(rawLoop)}`,
        );
      }
      let start: number;
      let end: number;
      try {
        start = validateSafeInt("loop_start", rawLoop[0]);
        end = validateSafeInt("loop_end", rawLoop[1]);
      } catch {
        throw new InvalidLoopOrSustainError(
          `loop_range bounds must be safe integers, got [${safeFormatValue(rawLoop[0])}, ${safeFormatValue(rawLoop[1])}]`,
        );
      }
      if (start < 0 || start >= end || end >= n) {
        throw new InvalidLoopOrSustainError(
          `loop_range (${start}, ${end}) must satisfy 0 <= start < end < ${n}`,
        );
      }
      if (sustainIndex !== null && end > sustainIndex) {
        throw new InvalidLoopOrSustainError(
          `loop_range end ${end} cannot exceed sustain_index ${sustainIndex}`,
        );
      }
      const loopLen = checkedSumSamples(segmentSamples.slice(start, end));
      if (loopLen === 0) {
        throw new InvalidLoopOrSustainError("loop_range must span at least one sample");
      }
      loopRange = Object.freeze([start, end] as const);
    }

    this.#sampleRateHz = rate;
    this.#points = Object.freeze(cleanPoints);
    this.#segmentSamples = Object.freeze(segmentSamples);
    this.#sustainIndex = sustainIndex;
    this.#loopRange = loopRange;
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Current envelope level in `[0.0, 1.0]`. */
  level(): number {
    return this.#level;
  }

  /** Whether the MSEG is currently playing or holding sustain. */
  isActive(): boolean {
    return this.#active;
  }

  /** Reset playback to idle at `0.0`. */
  reset(): void {
    this.#segmentIndex = 0;
    this.#sampleInSegment = 0;
    this.#gateOn = false;
    this.#holdingSustain = false;
    this.#active = false;
    this.#level = 0.0;
  }

  /** Trigger note-on starting from breakpoint `0`. */
  noteOn(): void {
    this.#segmentIndex = 0;
    this.#sampleInSegment = 0;
    this.#gateOn = true;
    this.#holdingSustain = false;
    this.#active = true;
    this.#level = this.#points[0].level;
    this.#advanceZeroSegments();
  }

  /** Release the gate, allowing playback to proceed past sustain/loop into the release tail. */
  noteOff(): void {
    if (!this.#active || !this.#gateOn) {
      return;
    }
    this.#gateOn = false;
    if (this.#holdingSustain) {
      this.#holdingSustain = false;
      if (this.#sustainIndex !== null) {
        const s = this.#sustainIndex;
        if (s >= this.#points.length - 1) {
          this.#level = this.#points[this.#points.length - 1].level;
          this.#active = false;
          return;
        }
        this.#segmentIndex = s;
        this.#sampleInSegment = 0;
        this.#advanceZeroSegments();
      }
    }
  }

  /**
   * Skip zero-sample segments iteratively without ever looping infinitely (**CWE-835**).
   */
  #advanceZeroSegments(): void {
    const maxIters = this.#points.length + 2;
    for (let iter = 0; iter < maxIters; iter++) {
      if (!this.#active || this.#holdingSustain) {
        return;
      }
      if (this.#gateOn) {
        if (this.#loopRange !== null) {
          const [start, end] = this.#loopRange;
          if (this.#segmentIndex >= end) {
            this.#segmentIndex = start;
            this.#sampleInSegment = 0;
            if (this.#segmentSamples[start] === 0) {
              this.#level = this.#points[start].level;
            }
          }
        }
        if (this.#sustainIndex !== null && this.#sustainIndex === this.#segmentIndex) {
          this.#holdingSustain = true;
          this.#level = this.#points[this.#segmentIndex].level;
          return;
        }
      }
      if (this.#segmentIndex >= this.#segmentSamples.length) {
        this.#level = this.#points[this.#points.length - 1].level;
        this.#active = false;
        return;
      }
      if (this.#segmentSamples[this.#segmentIndex] > 0) {
        return;
      }
      // Zero-sample segment: snap to segment's end breakpoint and advance.
      const nextPt = this.#segmentIndex + 1;
      this.#level = this.#points[nextPt].level;
      this.#segmentIndex = nextPt;
      this.#sampleInSegment = 0;
    }
  }

  /** Advance one sample and return the level in `[0.0, 1.0]`. */
  nextSample(): number {
    if (!this.#active || this.#holdingSustain) {
      return this.#level;
    }
    if (this.#segmentIndex >= this.#segmentSamples.length) {
      this.#level = this.#points[this.#points.length - 1].level;
      this.#active = false;
      return this.#level;
    }

    const rawSegLen = this.#segmentSamples[this.#segmentIndex];
    const segLen = rawSegLen > 1 ? rawSegLen : 1;
    const nextIdx = this.#sampleInSegment + 1;
    const u = nextIdx / segLen;
    const p0 = this.#points[this.#segmentIndex];
    const p1 = this.#points[this.#segmentIndex + 1];
    const shaped = shapeUnit(u, p0.curve);
    const val = p0.level + (p1.level - p0.level) * shaped;
    const clamped = val < 0.0 ? 0.0 : val > 1.0 ? 1.0 : val;
    const out = flushDenormalUnchecked(clamped);
    this.#level = out;
    this.#sampleInSegment = nextIdx;

    if (this.#sampleInSegment >= segLen) {
      this.#level = p1.level;
      this.#segmentIndex += 1;
      this.#sampleInSegment = 0;
      this.#advanceZeroSegments();
    }
    return out;
  }

  /**
   * Fill `output` (`Float64Array`) with sample-accurate MSEG values,
   * bounded by `MAX_BLOCK_FRAMES`.
   */
  processBlock(output: Float64Array): void {
    const buf = validateFloat64Buffer(output, "output");
    for (let i = 0; i < buf.length; i++) {
      buf[i] = this.nextSample();
    }
  }
}
