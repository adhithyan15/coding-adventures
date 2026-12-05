/**
 * Metering (Sample Peak, RMS, 4x True-Peak) and brickwall True-Peak `SafetyLimiter` (`DAW02`).
 *
 * ## 4x Oversampled Polyphase True-Peak Estimator
 *
 * Between consecutive samples `[s[-1], s[0], s[1], s[2]]`, four polyphase FIR
 * taps evaluate fractional offsets `0.00`, `0.25`, `0.50`, `0.75`:
 *
 * - Phase `0` (`0.00`): `[ 0.0,        1.0,       0.0,       0.0       ]` (exact input sample)
 * - Phase `1` (`0.25`): `[-0.0703125,  0.8671875, 0.2265625,-0.0234375]`
 * - Phase `2` (`0.50`): `[-0.0625,     0.5625,    0.5625,   -0.0625   ]`
 * - Phase `3` (`0.75`): `[-0.0234375,  0.2265625, 0.8671875,-0.0703125]`
 *
 * Because Phase 0 is the exact identity sample, `truePeak >= samplePeak` is
 * guaranteed for every signal, while inter-sample overshoots (such as `+0.9, +0.9`
 * yielding `+1.0125` at phase 2) are detected before DAC / `i16` / `f32` conversion.
 */

import { assertAudioBlock, AudioBlock } from "./block.js";
import {
  clampNumber,
  DimensionMismatchError,
  flushDenormalUnchecked,
  InvalidInputError,
  MAX_CHANNELS,
  MAX_LOOKAHEAD_SECONDS,
  MAX_RELEASE_SECONDS,
  MIN_GAIN_DB,
  MIN_RELEASE_SECONDS,
  NonFiniteOutputError,
  OutOfRangeError,
  readOwnProperty,
  safeFormatValue,
  validateChannels,
  validateRawFinite,
  validateSampleRate,
} from "./error.js";

const TRUE_PEAK_PHASES: readonly [number, number, number, number][] = [
  [-0.0703125, 0.8671875, 0.2265625, -0.0234375],
  [-0.0625, 0.5625, 0.5625, -0.0625],
  [-0.0234375, 0.2265625, 0.8671875, -0.0703125],
];

/** Aggregate level measurements for an `AudioBlock`. */
export interface MeterSnapshot {
  /** Maximum absolute sample amplitude across all channels. */
  readonly samplePeak: number;
  /** Root-mean-square amplitude across all samples in the block. */
  readonly rms: number;
  /** Maximum 4x oversampled true-peak amplitude (`>= samplePeak`). */
  readonly truePeak: number;
  /** Sample peak expressed in dBFS (floored at `MIN_GAIN_DB = -144.0`). */
  readonly samplePeakDbfs: number;
  /** True peak expressed in dBFS (floored at `MIN_GAIN_DB = -144.0`). */
  readonly truePeakDbfs: number;
}

/** Telemetry returned by `SafetyLimiter.processBlock`. */
export interface LimiterTelemetry {
  /** Peak amplitude observed at the input before limiting. */
  readonly inputTruePeak: number;
  /** Peak amplitude emitted at the output after limiting (`<= ceilingLinear`). */
  readonly outputPeak: number;
  /** Minimum linear gain applied during the block (`<= 1.0`). */
  readonly minGainApplied: number;
  /** Number of samples whose instantaneous amplitude required brickwall clamping. */
  readonly clampedSamples: number;
}

function amplitudeToDbfsFloored(amp: number): number {
  if (!Number.isFinite(amp)) {
    throw new NonFiniteOutputError();
  }
  if (amp <= 0.0) {
    return MIN_GAIN_DB;
  }
  const db = 20.0 * Math.log10(amp);
  if (!Number.isFinite(db)) {
    throw new NonFiniteOutputError();
  }
  return flushDenormalUnchecked(Math.max(db, MIN_GAIN_DB));
}

function measureChannelTruePeak(slice: Float64Array, scaleHint: number): number {
  let peak = 0.0;
  const n = slice.length;
  for (let i = 0; i < n; i++) {
    const a = Math.abs(slice[i]);
    if (a > peak) {
      peak = a;
    }
  }
  if (n < 2 || peak === 0.0) {
    return peak;
  }

  // Scale down when values are huge (`> 1e150`) to prevent intermediate overflow.
  const scale = scaleHint > 1.0e150 ? scaleHint : 1.0;

  for (let i = 0; i < n; i++) {
    const s0 = i === 0 ? 0.0 : slice[i - 1] / scale;
    const s1 = slice[i] / scale;
    const s2 = i + 1 < n ? slice[i + 1] / scale : 0.0;
    const s3 = i + 2 < n ? slice[i + 2] / scale : 0.0;

    for (let p = 0; p < TRUE_PEAK_PHASES.length; p++) {
      const c = TRUE_PEAK_PHASES[p];
      const interp = (c[0] * s0 + c[1] * s1 + c[2] * s2 + c[3] * s3) * scale;
      if (!Number.isFinite(interp)) {
        throw new NonFiniteOutputError();
      }
      const a = Math.abs(interp);
      if (a > peak) {
        peak = a;
      }
    }
  }
  return peak;
}

/** Stateless/per-block Peak, RMS, and 4x True-Peak meter (`DAW02`). */
export class MeterDetector {
  /** Measure sample peak, overflow-safe RMS, and 4x polyphase true-peak of an `AudioBlock`. */
  static measureBlock(block: AudioBlock): MeterSnapshot {
    assertAudioBlock(block, "block");
    const channels = block.channels;
    const frames = block.frames;

    let samplePeak = 0.0;
    for (let ch = 0; ch < channels; ch++) {
      const buf = block.channelMut(ch);
      for (let f = 0; f < frames; f++) {
        const s = validateRawFinite("sample", buf[f]);
        const a = Math.abs(s);
        if (a > samplePeak) {
          samplePeak = a;
        }
      }
    }
    samplePeak = flushDenormalUnchecked(samplePeak);

    // Overflow-safe RMS: normalize by `samplePeak` when non-zero so `x * x` never overflows.
    let rms = 0.0;
    if (samplePeak > 0.0) {
      let sumSq = 0.0;
      for (let ch = 0; ch < channels; ch++) {
        const buf = block.channelMut(ch);
        for (let f = 0; f < frames; f++) {
          const norm = buf[f] / samplePeak;
          sumSq += norm * norm;
        }
      }
      const meanSq = sumSq / block.sampleCount;
      const val = samplePeak * Math.sqrt(meanSq);
      if (!Number.isFinite(val)) {
        throw new NonFiniteOutputError();
      }
      rms = flushDenormalUnchecked(val);
    }

    let truePeak = samplePeak;
    for (let ch = 0; ch < channels; ch++) {
      const chTp = measureChannelTruePeak(block.channelMut(ch), samplePeak);
      if (chTp > truePeak) {
        truePeak = chTp;
      }
    }
    truePeak = flushDenormalUnchecked(truePeak);

    return Object.freeze({
      samplePeak,
      rms,
      truePeak,
      samplePeakDbfs: amplitudeToDbfsFloored(samplePeak),
      truePeakDbfs: amplitudeToDbfsFloored(truePeak),
    });
  }
}

/** Configuration for `SafetyLimiter`. */
export interface SafetyLimiterConfig {
  /** Linear ceiling amplitude in `(0.0, 1.0]` (for example `0.89125` ≈ `-1.0 dBTP`, `1.0` = `0.0 dBFS`). */
  readonly ceilingLinear: number;
  /** Lookahead delay in seconds (`0.0` = instantaneous brickwall, up to `MAX_LOOKAHEAD_SECONDS = 0.02`). */
  readonly lookaheadSeconds: number;
  /** Gain-recovery release time constant in seconds (`[MIN_RELEASE_SECONDS, MAX_RELEASE_SECONDS]`). */
  readonly releaseSeconds: number;
}

/** Default `SafetyLimiterConfig` (`1.0` ceiling, `2 ms` lookahead, `50 ms` release). */
export function defaultSafetyLimiterConfig(): SafetyLimiterConfig {
  return Object.freeze({
    ceilingLinear: 1.0,
    lookaheadSeconds: 0.002,
    releaseSeconds: 0.05,
  });
}

function evalPolyphaseWindow(w0: number, w1: number, w2: number, w3: number): number {
  const scale = Math.max(Math.abs(w0), Math.abs(w1), Math.abs(w2), Math.abs(w3));
  if (scale === 0.0) {
    return 0.0;
  }
  const denom = scale > 1.0e150 ? scale : 1.0;
  const x0 = w0 / denom;
  const x1 = w1 / denom;
  const x2 = w2 / denom;
  const x3 = w3 / denom;
  let peak = 0.0;
  for (let p = 0; p < TRUE_PEAK_PHASES.length; p++) {
    const c = TRUE_PEAK_PHASES[p];
    const interp = (c[0] * x0 + c[1] * x1 + c[2] * x2 + c[3] * x3) * denom;
    if (Number.isFinite(interp)) {
      const ia = Math.abs(interp);
      if (ia > peak) {
        peak = ia;
      }
    }
  }
  return peak;
}

/** Closed-form maximum gain `g ∈ [0.0, 1.0]` satisfying `|a + b * g| <= ceiling`. */
function constrainTruePeakGain(a: number, b: number, ceiling: number): number {
  if (b === 0.0) {
    return 1.0;
  }
  if (Math.abs(a) > ceiling) {
    return 0.0;
  }
  const raw = b > 0.0 ? (ceiling - a) / b : (-ceiling - a) / b;
  if (Number.isFinite(raw)) {
    return clampNumber(raw, 0.0, 1.0);
  }
  return 1.0;
}

/** O(1) amortized monotonic minimum deque for lookahead gain tracking. */
class MonotonicGainDeque {
  #indices: number[];
  #gains: number[];
  #head: number;

  constructor() {
    this.#indices = [];
    this.#gains = [];
    this.#head = 0;
  }

  clear(): void {
    this.#indices.length = 0;
    this.#gains.length = 0;
    this.#head = 0;
  }

  pushBack(idx: number, gain: number): void {
    while (this.#gains.length > this.#head) {
      const backIdx = this.#gains.length - 1;
      if (this.#gains[backIdx] >= gain) {
        this.#indices.pop();
        this.#gains.pop();
      } else {
        break;
      }
    }
    this.#indices.push(idx);
    this.#gains.push(gain);
  }

  evictBefore(windowStart: number): void {
    while (this.#head < this.#indices.length && this.#indices[this.#head] < windowStart) {
      this.#head++;
    }
    if (this.#head > 1024 && this.#head * 2 >= this.#indices.length) {
      this.#indices = this.#indices.slice(this.#head);
      this.#gains = this.#gains.slice(this.#head);
      this.#head = 0;
    }
  }

  frontGain(): number {
    if (this.#head < this.#gains.length) {
      return this.#gains[this.#head];
    }
    return 1.0;
  }

  clone(): MonotonicGainDeque {
    const copy = new MonotonicGainDeque();
    copy.#indices = this.#indices.slice(this.#head);
    copy.#gains = this.#gains.slice(this.#head);
    copy.#head = 0;
    return copy;
  }
}

/** Brickwall True-Peak safety limiter with optional lookahead and FTZ hygiene (`DAW02`). */
export class SafetyLimiter {
  readonly #channels: number;
  readonly #sampleRateHz: number;
  readonly #ceilingLinear: number;
  #lookaheadFrames: number;
  #releaseCoeff: number;
  #attackCoeff: number;
  #delayLines: Float64Array[];
  #delayPos: number;
  #tpHist: Float64Array[];
  #outTpHist: Float64Array[];
  #gainWindow: MonotonicGainDeque;
  #sampleCounter: number;
  #gainEnvelope: number;

  /** Construct a validated `SafetyLimiter` for `channels` at `sampleRateHz`. */
  constructor(
    channels: number,
    sampleRateHz: number,
    config: SafetyLimiterConfig = defaultSafetyLimiterConfig()
  ) {
    const ch = validateChannels(channels);
    const sr = validateSampleRate(sampleRateHz);
    if (
      config === null ||
      config === undefined ||
      typeof config !== "object" ||
      Array.isArray(config) ||
      ArrayBuffer.isView(config)
    ) {
      throw new InvalidInputError(
        `SafetyLimiterConfig must be an object; got ${safeFormatValue(config)}`
      );
    }

    // Raw bounds MUST be checked BEFORE FTZ flushing so `-5e-324` fails closed,
    // and own properties MUST be checked via `readOwnProperty` (CWE-1321).
    const rawCeiling = validateRawFinite("ceiling_linear", readOwnProperty(config, "ceilingLinear"));
    if (!(0.0 < rawCeiling && rawCeiling <= 1.0)) {
      throw new OutOfRangeError("ceiling_linear", `${rawCeiling} not in (0.0, 1.0]`);
    }
    const ceiling = flushDenormalUnchecked(rawCeiling);
    if (ceiling === 0.0) {
      throw new OutOfRangeError("ceiling_linear", `${rawCeiling} not in (0.0, 1.0]`);
    }

    const rawLookahead = validateRawFinite(
      "lookahead_seconds",
      readOwnProperty(config, "lookaheadSeconds")
    );
    if (rawLookahead < 0.0 || rawLookahead > MAX_LOOKAHEAD_SECONDS) {
      throw new OutOfRangeError(
        "lookahead_seconds",
        `${rawLookahead} not in [0.0, ${MAX_LOOKAHEAD_SECONDS}]`
      );
    }
    const lookahead = flushDenormalUnchecked(rawLookahead);

    const rawRelease = validateRawFinite("release_seconds", readOwnProperty(config, "releaseSeconds"));
    if (rawRelease < MIN_RELEASE_SECONDS || rawRelease > MAX_RELEASE_SECONDS) {
      throw new OutOfRangeError(
        "release_seconds",
        `${rawRelease} not in [${MIN_RELEASE_SECONDS}, ${MAX_RELEASE_SECONDS}]`
      );
    }
    const release = flushDenormalUnchecked(rawRelease);

    const lookaheadFrames = Math.round(lookahead * sr);
    const delayLines: Float64Array[] = [];
    if (lookaheadFrames > 0) {
      for (let i = 0; i < ch; i++) {
        delayLines.push(new Float64Array(lookaheadFrames));
      }
    }

    const releaseCoeff = Math.exp(-1.0 / (release * sr));
    const attackCoeff = lookaheadFrames > 0 ? Math.exp(-3.0 / lookaheadFrames) : 0.0;

    const tpHist: Float64Array[] = [];
    const outTpHist: Float64Array[] = [];
    for (let i = 0; i < ch; i++) {
      tpHist.push(new Float64Array(3));
      outTpHist.push(new Float64Array(3));
    }

    this.#channels = ch;
    this.#sampleRateHz = sr;
    this.#ceilingLinear = ceiling;
    this.#lookaheadFrames = lookaheadFrames;
    this.#releaseCoeff = releaseCoeff;
    this.#attackCoeff = attackCoeff;
    this.#delayLines = delayLines;
    this.#delayPos = 0;
    this.#tpHist = tpHist;
    this.#outTpHist = outTpHist;
    this.#gainWindow = new MonotonicGainDeque();
    this.#sampleCounter = 0;
    this.#gainEnvelope = 1.0;
  }

  /** Configured channel count. */
  get channels(): number {
    return this.#channels;
  }

  /** Configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Linear brickwall ceiling in `(0.0, 1.0]`. */
  get ceilingLinear(): number {
    return this.#ceilingLinear;
  }

  /** Lookahead delay in frames (`0` for instantaneous limiting). */
  get lookaheadFrames(): number {
    return this.#lookaheadFrames;
  }

  /** Reset internal lookahead delay lines and gain envelope without reallocating. */
  reset(): void {
    for (let i = 0; i < this.#delayLines.length; i++) {
      this.#delayLines[i].fill(0.0);
    }
    this.#delayPos = 0;
    for (let i = 0; i < this.#channels; i++) {
      this.#tpHist[i].fill(0.0);
      this.#outTpHist[i].fill(0.0);
    }
    this.#gainWindow.clear();
    this.#sampleCounter = 0;
    this.#gainEnvelope = 1.0;
  }

  /** Deep-clone this `SafetyLimiter` including delay lines and envelope state. */
  clone(): SafetyLimiter {
    const copy = new SafetyLimiter(this.#channels, this.#sampleRateHz, {
      ceilingLinear: this.#ceilingLinear,
      lookaheadSeconds: 0.0,
      releaseSeconds: MIN_RELEASE_SECONDS,
    });
    copy.#lookaheadFrames = this.#lookaheadFrames;
    copy.#releaseCoeff = this.#releaseCoeff;
    copy.#attackCoeff = this.#attackCoeff;
    copy.#delayLines = this.#delayLines.map((line) => new Float64Array(line));
    copy.#delayPos = this.#delayPos;
    copy.#tpHist = this.#tpHist.map((h) => new Float64Array(h));
    copy.#outTpHist = this.#outTpHist.map((h) => new Float64Array(h));
    copy.#gainWindow = this.#gainWindow.clone();
    copy.#sampleCounter = this.#sampleCounter;
    copy.#gainEnvelope = this.#gainEnvelope;
    return copy;
  }

  /**
   * Process `block` in-place through the brickwall limiter.
   *
   * - Atomic on errors: validates channel count, sample rate, and finiteness of
   *   all samples before mutating `this` or `block`.
   * - Strictly guarantees every emitted sample satisfies `|s| <= ceilingLinear`
   *   with subnormals and `-0.0` flushed to `+0.0`.
   */
  processBlock(block: AudioBlock): LimiterTelemetry {
    assertAudioBlock(block, "block");
    if (block.channels !== this.#channels) {
      throw new DimensionMismatchError(`${this.#channels} channels`, `${block.channels} channels`);
    }
    if (Math.abs(block.sampleRateHz - this.#sampleRateHz) > Number.EPSILON) {
      throw new DimensionMismatchError(`${this.#sampleRateHz} Hz`, `${block.sampleRateHz} Hz`);
    }

    const frames = block.frames;
    const channels = this.#channels;
    for (let ch = 0; ch < channels; ch++) {
      const buf = block.channelMut(ch);
      for (let f = 0; f < frames; f++) {
        validateRawFinite("sample", buf[f]);
      }
    }

    let inputTruePeak = 0.0;
    let outputPeak = 0.0;
    let minGainApplied = 1.0;
    let clampedSamples = 0;
    const ceiling = this.#ceilingLinear;
    const outSamples = new Float64Array(MAX_CHANNELS);

    for (let f = 0; f < frames; f++) {
      let frameTp = 0.0;

      for (let ch = 0; ch < channels; ch++) {
        const hist = this.#tpHist[ch];
        const s = flushDenormalUnchecked(block.channelMut(ch)[f]);
        const absS = Math.abs(s);
        if (absS > frameTp) {
          frameTp = absS;
        }
        const h0 = hist[0];
        const h1 = hist[1];
        const h2 = hist[2];
        frameTp = Math.max(frameTp, evalPolyphaseWindow(h0, h1, h2, s));
        frameTp = Math.max(frameTp, evalPolyphaseWindow(h1, h2, s, 0.0));
        if (f === 1) {
          frameTp = Math.max(frameTp, evalPolyphaseWindow(0.0, h2, s, 0.0));
        } else if (f === 2) {
          frameTp = Math.max(frameTp, evalPolyphaseWindow(0.0, h1, h2, s));
        }
        hist[0] = h1;
        hist[1] = h2;
        hist[2] = s;
      }

      if (frameTp > inputTruePeak) {
        inputTruePeak = frameTp;
      }

      const reqGain = frameTp > ceiling ? clampNumber(ceiling / frameTp, 0.0, 1.0) : 1.0;

      let targetGain: number;
      if (this.#lookaheadFrames > 0) {
        const idx = this.#sampleCounter;
        this.#gainWindow.pushBack(idx, reqGain);
        const windowStart = Math.max(0, idx - this.#lookaheadFrames);
        this.#gainWindow.evictBefore(windowStart);
        targetGain = this.#gainWindow.frontGain();
      } else {
        targetGain = reqGain;
      }

      if (targetGain < this.#gainEnvelope) {
        if (this.#lookaheadFrames === 0) {
          this.#gainEnvelope = targetGain;
        } else {
          this.#gainEnvelope =
            targetGain + this.#attackCoeff * (this.#gainEnvelope - targetGain);
        }
      } else {
        this.#gainEnvelope = 1.0 - this.#releaseCoeff * (1.0 - this.#gainEnvelope);
      }
      this.#gainEnvelope = clampNumber(this.#gainEnvelope, 0.0, 1.0);

      const delayPos = this.#delayPos;
      for (let ch = 0; ch < channels; ch++) {
        const chSlice = block.channelMut(ch);
        const inS = flushDenormalUnchecked(chSlice[f]);
        if (this.#lookaheadFrames > 0) {
          const delayArray = this.#delayLines[ch];
          const delayed = delayArray[delayPos];
          delayArray[delayPos] = inS;
          outSamples[ch] = delayed;
        } else {
          outSamples[ch] = inS;
        }
      }

      // Closed-form channel-linked frame gain `g <= gainEnvelope` guaranteeing
      // both `|y| <= ceiling` and all 4x polyphase true-peak taps remain `<= ceiling`.
      let gFrame = this.#gainEnvelope;
      for (let ch = 0; ch < channels; ch++) {
        const u = outSamples[ch];
        const absU = Math.abs(u);
        if (absU > 0.0) {
          gFrame = Math.min(gFrame, clampNumber(ceiling / absU, 0.0, 1.0));
          const oh = this.#outTpHist[ch];
          const h0 = oh[0];
          const h1 = oh[1];
          const h2 = oh[2];
          for (let p = 0; p < TRUE_PEAK_PHASES.length; p++) {
            const c = TRUE_PEAK_PHASES[p];
            // [h0, h1, h2, y]
            gFrame = Math.min(
              gFrame,
              constrainTruePeakGain(c[0] * h0 + c[1] * h1 + c[2] * h2, c[3] * u, ceiling)
            );
            // [h1, h2, y, 0.0]
            gFrame = Math.min(
              gFrame,
              constrainTruePeakGain(c[0] * h1 + c[1] * h2, c[2] * u, ceiling)
            );
            // [h2, y, 0.0, 0.0]
            gFrame = Math.min(gFrame, constrainTruePeakGain(c[0] * h2, c[1] * u, ceiling));
            if (f === 1) {
              // [0.0, h2, y, 0.0]
              gFrame = Math.min(gFrame, constrainTruePeakGain(c[1] * h2, c[2] * u, ceiling));
            } else if (f === 2) {
              // [0.0, h1, h2, y]
              gFrame = Math.min(
                gFrame,
                constrainTruePeakGain(c[1] * h1 + c[2] * h2, c[3] * u, ceiling)
              );
            }
          }
        }
      }

      gFrame = clampNumber(gFrame, 0.0, 1.0);
      if (gFrame < minGainApplied) {
        minGainApplied = gFrame;
      }
      const wasClamped = gFrame < this.#gainEnvelope;

      for (let ch = 0; ch < channels; ch++) {
        if (wasClamped) {
          clampedSamples++;
        }
        const scaled = clampNumber(outSamples[ch] * gFrame, -ceiling, ceiling);
        const clean = flushDenormalUnchecked(scaled);
        block.channelMut(ch)[f] = clean;
        const oh = this.#outTpHist[ch];
        oh[0] = oh[1];
        oh[1] = oh[2];
        oh[2] = clean;
        const a = Math.abs(clean);
        if (a > outputPeak) {
          outputPeak = a;
        }
      }

      if (this.#lookaheadFrames > 0) {
        this.#delayPos = (this.#delayPos + 1) % this.#lookaheadFrames;
      }
      this.#sampleCounter++;
    }

    return Object.freeze({
      inputTruePeak: flushDenormalUnchecked(inputTruePeak),
      outputPeak: flushDenormalUnchecked(outputPeak),
      minGainApplied: flushDenormalUnchecked(minGainApplied),
      clampedSamples,
    });
  }
}
