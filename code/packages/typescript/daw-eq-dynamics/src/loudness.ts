/**
 * ITU-R BS.1770-4 Loudness (Momentary, Short-Term, Integrated Gated LUFS),
 * RMS, and 4x Polyphase True-Peak Meter (`DAW05`).
 *
 * ## K-Weighting Pre-Filter
 *
 * - At `48_000 Hz`, uses the exact ITU-R BS.1770-4 Table 1 (high-shelf) and
 *   Table 2 (RLB high-pass) biquad coefficients.
 * - At general sample rates (`8_000.0..=384_000.0 Hz`), uses bilinear-warped
 *   coefficients derived from the BS.1770 analog prototype, verified for pole
 *   stability (`|p| < 1`) via `verifyBiquadPoles`.
 *
 * ## O(1)-Memory Integrated Gated LUFS (**CWE-400**)
 *
 * Each `400 ms` gating block (four consecutive `100 ms` sub-blocks, `75%`
 * overlap) is accumulated into a fixed `14_000`-bin (`0.01 LU` resolution over
 * `[-120.0, +20.0) LUFS`) histogram storing `(count, ScaledPower)`. This bounds
 * heap memory strictly to `O(1)` regardless of stream duration while computing
 * both the `-70.0 LUFS` absolute gate and `-10.0 LU` relative gate without
 * floating-point square overflow on extreme inputs.
 */

import { verifyBiquadPoles } from "./eq.js";
import {
  InvalidInputError,
  MIN_GAIN_DB,
  NonFiniteOutputError,
  ScaledPower,
  ScaledSqAccum,
  evalPolyphaseWindow,
  flushDenormalUnchecked,
  isFloat64Array,
  linearToDbFloored,
  readOwn,
  safeFormatValue,
  validateChannels,
  validateLoudnessSampleRate,
  validateRange,
  validateReadonlyAudioBlock,
} from "./error.js";

const ABSOLUTE_GATE_LUFS = -70.0;
const RELATIVE_GATE_OFFSET_LU = -10.0;
const SHORT_TERM_SUBBLOCKS = 30;
const MOMENTARY_SUBBLOCKS = 4;

// Fixed 0.01-LU histogram for O(1)-memory integrated gated LUFS (`[-120.0, +20.0)` LUFS).
const HIST_MIN_LUFS = -120.0;
const HIST_MAX_LUFS = 20.0;
const HIST_BIN_WIDTH_LU = 0.01;
const HIST_NUM_BINS = 14_000;

/** Surround channel power weight (`+1.5 dB` = `10^(1.5 / 10)`) per ITU-R BS.1770-4. */
export const SURROUND_WEIGHT = 1.412_537_544_622_754_4;

/** Loudness and peak measurement snapshot returned by `LoudnessMeter`. */
export interface LoudnessSnapshot {
  /** Momentary K-weighted loudness (`400 ms` sliding window) in LUFS (`>= -144.0`). */
  readonly momentaryLufs: number;
  /** Short-term K-weighted loudness (`3.0 s` sliding window) in LUFS (`>= -144.0`). */
  readonly shortTermLufs: number;
  /** Two-stage gated integrated loudness in LUFS (`>= -144.0`). */
  readonly integratedLufs: number;
  /** Unweighted cumulative RMS amplitude across all processed samples. */
  readonly rmsLinear: number;
  /** Unweighted cumulative RMS in dBFS (`>= -144.0`). */
  readonly rmsDbfs: number;
  /** Maximum absolute sample amplitude observed (`>= 0.0`). */
  readonly samplePeak: number;
  /** Maximum 4x polyphase true-peak amplitude observed (`>= samplePeak`). */
  readonly truePeak: number;
  /** Maximum 4x polyphase true-peak in dBTP (`>= -144.0`). */
  readonly truePeakDbfs: number;
}

interface KWeightBiquad {
  readonly b0: number;
  readonly b1: number;
  readonly b2: number;
  readonly a1: number;
  readonly a2: number;
}

function stepKWeightBiquad(
  bq: KWeightBiquad,
  x: number,
  state: Float64Array,
): number {
  const y = bq.b0 * x + state[0];
  const s0Next = bq.b1 * x - bq.a1 * y + state[1];
  const s1Next = bq.b2 * x - bq.a2 * y;
  if (!Number.isFinite(y) || !Number.isFinite(s0Next) || !Number.isFinite(s1Next)) {
    throw new NonFiniteOutputError();
  }
  state[0] = flushDenormalUnchecked(s0Next);
  state[1] = flushDenormalUnchecked(s1Next);
  return flushDenormalUnchecked(y);
}

function lufsToBin(lufs: number): number {
  if (lufs <= HIST_MIN_LUFS) {
    return 0;
  }
  if (lufs >= HIST_MAX_LUFS) {
    return HIST_NUM_BINS - 1;
  }
  const idx = Math.floor((lufs - HIST_MIN_LUFS) / HIST_BIN_WIDTH_LU);
  return Math.min(Math.max(0, idx), HIST_NUM_BINS - 1);
}

function powerToLufsFloored(power: ScaledPower): number {
  const lufs = power.toLufs();
  if (lufs === null) {
    return MIN_GAIN_DB;
  }
  return flushDenormalUnchecked(Math.max(lufs, MIN_GAIN_DB));
}

function defaultChannelWeights(channels: number): number[] {
  switch (channels) {
    case 1:
      return [1.0];
    case 2:
      return [1.0, 1.0];
    case 3:
      return [1.0, 1.0, 1.0];
    case 4:
      return [1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT];
    case 5:
      return [1.0, 1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT];
    default: {
      const w = new Array<number>(channels).fill(1.0);
      w[3] = 0.0; // LFE excluded per ITU-R BS.1770-4
      w[4] = SURROUND_WEIGHT;
      w[5] = SURROUND_WEIGHT;
      return w;
    }
  }
}

/** Design ITU-R BS.1770-4 Stage 1 (head-shelf) and Stage 2 (RLB high-pass) biquads. */
function designKWeighting(fs: number): [KWeightBiquad, KWeightBiquad] {
  let s1: KWeightBiquad;
  let s2: KWeightBiquad;

  if (Math.abs(fs - 48_000.0) <= 1.0e-6) {
    s1 = {
      b0: 1.535_124_859_586_97,
      b1: -2.691_696_189_406_38,
      b2: 1.198_392_810_852_85,
      a1: -1.690_659_293_182_41,
      a2: 0.732_480_774_215_85,
    };
    s2 = {
      b0: 1.0,
      b1: -2.0,
      b2: 1.0,
      a1: -1.990_047_454_833_98,
      a2: 0.990_072_250_366_21,
    };
  } else {
    // Bilinear-warped BS.1770-4 analog prototype parameters.
    const f01 = 1_681.974_450_955_533;
    const dbGain = 3.999_843_853_973_347;
    const q1 = 0.707_175_236_955_419_6;
    const vh = Math.pow(10.0, dbGain / 20.0);
    const vb = Math.pow(vh, 0.499_666_774_154_541_6);
    const k1 = Math.tan((Math.PI * f01) / fs);
    const d1 = 1.0 + k1 / q1 + k1 * k1;
    s1 = {
      b0: (vh + (vb * k1) / q1 + k1 * k1) / d1,
      b1: (2.0 * (k1 * k1 - vh)) / d1,
      b2: (vh - (vb * k1) / q1 + k1 * k1) / d1,
      a1: (2.0 * (k1 * k1 - 1.0)) / d1,
      a2: (1.0 - k1 / q1 + k1 * k1) / d1,
    };

    const f02 = 38.135_470_876_024_44;
    const q2 = 0.500_327_037_323_877_3;
    const k2 = Math.tan((Math.PI * f02) / fs);
    const d2 = 1.0 + k2 / q2 + k2 * k2;
    s2 = {
      b0: 1.0,
      b1: -2.0,
      b2: 1.0,
      a1: (2.0 * (k2 * k2 - 1.0)) / d2,
      a2: (1.0 - k2 / q2 + k2 * k2) / d2,
    };
  }

  verifyBiquadPoles(s1.a1, s1.a2);
  verifyBiquadPoles(s2.a1, s2.a2);
  return [s1, s2];
}

/**
 * ITU-R BS.1770-4 LUFS, RMS, and 4x Polyphase True-Peak Meter (`DAW05`).
 */
export class LoudnessMeter {
  readonly #sampleRateHz: number;
  readonly #channels: number;
  readonly #channelWeights: Float64Array;
  readonly #stage1: KWeightBiquad;
  readonly #stage2: KWeightBiquad;
  #stage1State: Float64Array[];
  #stage2State: Float64Array[];
  readonly #hopFrames: number;
  #hopAccumSq: ScaledSqAccum[];
  #hopPos: number;
  #subblocks: ScaledPower[];
  #subblockHead: number;
  #subblockCount: number;
  #histCount: Float64Array;
  #histScale: Float64Array;
  #histScaledVal: Float64Array;
  #totalFrames: number;
  #totalUnweightedSq: ScaledSqAccum;
  #samplePeak: number;
  #truePeak: number;
  #tpHist: Float64Array[];

  /**
   * Construct a `LoudnessMeter` with ITU-R BS.1770-4 default channel weights (or
   * explicit validated `channelWeights` when supplied):
   * - 1-3 ch: `1.0` (L, R, C)
   * - 4 ch: `[1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT]`
   * - 5 ch: `[1.0, 1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT]`
   * - 6+ ch (5.1+): `[1.0, 1.0, 1.0, 0.0 (LFE), SURROUND_WEIGHT, SURROUND_WEIGHT, 1.0...]`
   */
  constructor(
    sampleRateHz: number,
    channels: number,
    channelWeights?: readonly number[] | Float64Array,
  ) {
    const sr = validateLoudnessSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const weights = new Float64Array(ch);
    if (channelWeights !== undefined) {
      const isArr =
        Array.isArray(channelWeights) && Object.getPrototypeOf(channelWeights) === Array.prototype;
      const isF64 = isFloat64Array(channelWeights);
      if (!isArr && !isF64) {
        throw new InvalidInputError(
          `channelWeights must be an array or Float64Array; got ${safeFormatValue(channelWeights)}`,
        );
      }
      if (channelWeights.length !== ch) {
        throw new InvalidInputError(
          `channelWeights length ${channelWeights.length} must match channels ${ch}`,
        );
      }
      for (let i = 0; i < ch; i++) {
        const rawW = isArr ? readOwn(channelWeights, String(i)) : channelWeights[i];
        weights[i] = validateRange("channel_weight", rawW, 0.0, 16.0);
      }
    } else {
      const defaults = defaultChannelWeights(ch);
      for (let i = 0; i < ch; i++) {
        weights[i] = defaults[i];
      }
    }
    const [stage1, stage2] = designKWeighting(sr);

    this.#sampleRateHz = sr;
    this.#channels = ch;
    this.#channelWeights = weights;
    this.#stage1 = stage1;
    this.#stage2 = stage2;
    this.#stage1State = Array.from({ length: ch }, () => new Float64Array(2));
    this.#stage2State = Array.from({ length: ch }, () => new Float64Array(2));
    this.#hopFrames = Math.max(1, Math.round(0.1 * sr));
    this.#hopAccumSq = Array.from({ length: ch }, () => new ScaledSqAccum());
    this.#hopPos = 0;
    this.#subblocks = Array.from({ length: SHORT_TERM_SUBBLOCKS }, () => new ScaledPower());
    this.#subblockHead = 0;
    this.#subblockCount = 0;
    this.#histCount = new Float64Array(HIST_NUM_BINS);
    this.#histScale = new Float64Array(HIST_NUM_BINS);
    this.#histScaledVal = new Float64Array(HIST_NUM_BINS);
    this.#totalFrames = 0;
    this.#totalUnweightedSq = new ScaledSqAccum();
    this.#samplePeak = 0.0;
    this.#truePeak = 0.0;
    this.#tpHist = Array.from({ length: ch }, () => new Float64Array(3));
  }

  /**
   * Construct a `LoudnessMeter` with explicit non-negative finite channel weights.
   */
  static withChannelWeights(
    sampleRateHz: number,
    channelWeights: readonly number[] | Float64Array,
  ): LoudnessMeter {
    validateLoudnessSampleRate(sampleRateHz);
    const isArr =
      Array.isArray(channelWeights) && Object.getPrototypeOf(channelWeights) === Array.prototype;
    if (!isArr && !isFloat64Array(channelWeights)) {
      throw new InvalidInputError(
        `channelWeights must be an array or Float64Array; got ${safeFormatValue(channelWeights)}`,
      );
    }
    return new LoudnessMeter(sampleRateHz, channelWeights.length, channelWeights);
  }

  /** Configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Configured channel count. */
  get channels(): number {
    return this.#channels;
  }

  /** Copy of configured ITU-R BS.1770 channel weights. */
  get channelWeights(): Float64Array {
    return new Float64Array(this.#channelWeights);
  }

  /** Discrete `100 ms` gating hop size in frames. */
  get hopFrames(): number {
    return this.#hopFrames;
  }

  /** Reset all filters, sub-blocks, gating histogram, and peak meters without reallocating. */
  reset(): void {
    for (let c = 0; c < this.#channels; c++) {
      this.#stage1State[c].fill(0.0);
      this.#stage2State[c].fill(0.0);
      this.#hopAccumSq[c].reset();
      this.#tpHist[c].fill(0.0);
    }
    this.#hopPos = 0;
    for (let i = 0; i < SHORT_TERM_SUBBLOCKS; i++) {
      this.#subblocks[i].reset();
    }
    this.#subblockHead = 0;
    this.#subblockCount = 0;
    this.#histCount.fill(0.0);
    this.#histScale.fill(0.0);
    this.#histScaledVal.fill(0.0);
    this.#totalFrames = 0;
    this.#totalUnweightedSq.reset();
    this.#samplePeak = 0.0;
    this.#truePeak = 0.0;
  }

  /** Deep-clone this `LoudnessMeter` including K-weighting filters and gating histogram. */
  clone(): LoudnessMeter {
    const copy = new LoudnessMeter(
      this.#sampleRateHz,
      this.#channels,
      this.#channelWeights,
    );
    copy.#stage1State = this.#stage1State.map((s) => new Float64Array(s));
    copy.#stage2State = this.#stage2State.map((s) => new Float64Array(s));
    copy.#hopAccumSq = this.#hopAccumSq.map((a) => a.clone());
    copy.#hopPos = this.#hopPos;
    copy.#subblocks = this.#subblocks.map((b) => b.clone());
    copy.#subblockHead = this.#subblockHead;
    copy.#subblockCount = this.#subblockCount;
    copy.#histCount.set(this.#histCount);
    copy.#histScale.set(this.#histScale);
    copy.#histScaledVal.set(this.#histScaledVal);
    copy.#totalFrames = this.#totalFrames;
    copy.#totalUnweightedSq = this.#totalUnweightedSq.clone();
    copy.#samplePeak = this.#samplePeak;
    copy.#truePeak = this.#truePeak;
    copy.#tpHist = this.#tpHist.map((h) => new Float64Array(h));
    return copy;
  }

  /**
   * Feed a read-only multi-channel `Float64Array[]` audio block and return updated `LoudnessSnapshot`.
   *
   * Transactional on error: validates channels, disjointness/no-overlap across channels,
   * equal slice lengths (`<= MAX_BLOCK_FRAMES`), and finiteness of every sample, committing
   * meter state only if all frames succeed.
   */
  processBlock(channels: readonly Float64Array[]): LoudnessSnapshot {
    const frames = validateReadonlyAudioBlock(this.#channels, channels);
    const trial = this.clone();
    const snap = trial.#processBlockStaged(channels, frames);
    this.#stage1State = trial.#stage1State;
    this.#stage2State = trial.#stage2State;
    this.#hopAccumSq = trial.#hopAccumSq;
    this.#hopPos = trial.#hopPos;
    this.#subblocks = trial.#subblocks;
    this.#subblockHead = trial.#subblockHead;
    this.#subblockCount = trial.#subblockCount;
    this.#histCount.set(trial.#histCount);
    this.#histScale.set(trial.#histScale);
    this.#histScaledVal.set(trial.#histScaledVal);
    this.#totalFrames = trial.#totalFrames;
    this.#totalUnweightedSq = trial.#totalUnweightedSq;
    this.#samplePeak = trial.#samplePeak;
    this.#truePeak = trial.#truePeak;
    this.#tpHist = trial.#tpHist;
    return snap;
  }

  /** Compute the current `LoudnessSnapshot` without advancing frames. */
  snapshot(): LoudnessSnapshot {
    const momentaryPower = this.#windowMeanPower(MOMENTARY_SUBBLOCKS);
    const shortTermPower = this.#windowMeanPower(SHORT_TERM_SUBBLOCKS);

    const momentaryLufs = powerToLufsFloored(momentaryPower);
    const shortTermLufs = powerToLufsFloored(shortTermPower);
    const integratedLufs = this.#computeIntegratedLufs();

    const totalSamples = this.#totalFrames * this.#channels;
    const rmsLinear = this.#totalUnweightedSq.meanRms(totalSamples);

    // Non-destructively include end-of-stream zero-flush polyphase windows when >= 2 frames arrived.
    let truePeak = this.#truePeak;
    if (this.#totalFrames >= 2) {
      for (let ch = 0; ch < this.#channels; ch++) {
        const th = this.#tpHist[ch];
        const h0 = th[0];
        const h1 = th[1];
        const h2 = th[2];
        truePeak = Math.max(truePeak, evalPolyphaseWindow(h0, h1, h2, 0.0));
        truePeak = Math.max(truePeak, evalPolyphaseWindow(h1, h2, 0.0, 0.0));
      }
    }
    const cleanTp = flushDenormalUnchecked(truePeak);

    return Object.freeze({
      momentaryLufs,
      shortTermLufs,
      integratedLufs,
      rmsLinear,
      rmsDbfs: linearToDbFloored(rmsLinear, MIN_GAIN_DB),
      samplePeak: flushDenormalUnchecked(this.#samplePeak),
      truePeak: cleanTp,
      truePeakDbfs: linearToDbFloored(cleanTp, MIN_GAIN_DB),
    });
  }

  #processBlockStaged(channels: readonly Float64Array[], frames: number): LoudnessSnapshot {
    for (let f = 0; f < frames; f++) {
      for (let ch = 0; ch < this.#channels; ch++) {
        const s = flushDenormalUnchecked(channels[ch][f]);
        const absS = Math.abs(s);
        if (absS > this.#samplePeak) {
          this.#samplePeak = absS;
        }
        if (absS > this.#truePeak) {
          this.#truePeak = absS;
        }

        // Interior causal 4-tap polyphase true-peak window `[x[k-3], x[k-2], x[k-1], x[k]]`
        // once at least 3 samples have arrived (`totalFrames >= 2`, with `h0 = 0.0` at `k = 2`).
        const th = this.#tpHist[ch];
        const h0 = th[0];
        const h1 = th[1];
        const h2 = th[2];
        if (this.#totalFrames >= 2) {
          const tp = evalPolyphaseWindow(h0, h1, h2, s);
          if (tp > this.#truePeak) {
            this.#truePeak = tp;
          }
        }
        th[0] = h1;
        th[1] = h2;
        th[2] = s;

        // Overflow-safe unweighted RMS power.
        this.#totalUnweightedSq.addSample(s);

        // K-weighting cascade (Stage 1 shelf -> Stage 2 RLB HPF).
        const k1 = stepKWeightBiquad(this.#stage1, s, this.#stage1State[ch]);
        const k2 = stepKWeightBiquad(this.#stage2, k1, this.#stage2State[ch]);
        this.#hopAccumSq[ch].addSample(k2);
      }

      if (this.#totalFrames < Number.MAX_SAFE_INTEGER) {
        this.#totalFrames += 1;
      }
      this.#hopPos += 1;

      if (this.#hopPos === this.#hopFrames) {
        this.#commitHop();
      }
    }

    return this.snapshot();
  }

  #commitHop(): void {
    const weightedPower = new ScaledPower();
    for (let ch = 0; ch < this.#channels; ch++) {
      const chMean = this.#hopAccumSq[ch].meanPower(this.#hopFrames);
      weightedPower.addWeighted(chMean, this.#channelWeights[ch]);
      this.#hopAccumSq[ch].reset();
    }

    this.#subblocks[this.#subblockHead | 0] = weightedPower;
    this.#subblockHead = (this.#subblockHead + 1) % SHORT_TERM_SUBBLOCKS;
    if (this.#subblockCount < Number.MAX_SAFE_INTEGER) {
      this.#subblockCount += 1;
    }
    this.#hopPos = 0;

    // Every 100 ms hop once at least 4 sub-blocks (400 ms) exist forms a gating block.
    if (this.#subblockCount >= MOMENTARY_SUBBLOCKS) {
      const blockPower = this.#completedWindowMean(MOMENTARY_SUBBLOCKS);
      const lufs = blockPower.toLufs();
      if (lufs !== null && lufs > ABSOLUTE_GATE_LUFS) {
        const bin = lufsToBin(lufs);
        if (this.#histCount[bin] < Number.MAX_SAFE_INTEGER) {
          this.#histCount[bin] += 1;
        }
        const binAccum = new ScaledPower(this.#histScale[bin], this.#histScaledVal[bin]);
        binAccum.addWeighted(blockPower, 1.0);
        this.#histScale[bin | 0] = binAccum.scale;
        this.#histScaledVal[bin | 0] = binAccum.scaledVal;
      }
    }
  }

  #completedWindowMean(maxSubblocks: number): ScaledPower {
    const count = Math.min(this.#subblockCount, maxSubblocks);
    if (count === 0) {
      return new ScaledPower();
    }
    const sum = new ScaledPower();
    for (let k = 1; k <= count; k++) {
      const idx = (this.#subblockHead + SHORT_TERM_SUBBLOCKS - k) % SHORT_TERM_SUBBLOCKS;
      sum.addWeighted(this.#subblocks[idx], 1.0);
    }
    return sum.divCount(count);
  }

  #windowMeanPower(maxSubblocks: number): ScaledPower {
    if (this.#subblockCount > 0) {
      return this.#completedWindowMean(maxSubblocks);
    }
    if (this.#hopPos === 0) {
      return new ScaledPower();
    }
    const weighted = new ScaledPower();
    for (let ch = 0; ch < this.#channels; ch++) {
      const chMean = this.#hopAccumSq[ch].meanPower(this.#hopPos);
      weighted.addWeighted(chMean, this.#channelWeights[ch]);
    }
    return weighted;
  }

  #computeIntegratedLufs(): number {
    let absCount = 0;
    const absPowerSum = new ScaledPower();
    for (let bin = 0; bin < HIST_NUM_BINS; bin++) {
      const count = this.#histCount[bin];
      if (count > 0) {
        absCount += count;
        absPowerSum.addWeighted(
          new ScaledPower(this.#histScale[bin], this.#histScaledVal[bin]),
          1.0,
        );
      }
    }
    const absMean = absPowerSum.divCount(absCount);
    const absLufs = absMean.toLufs();
    if (absLufs === null) {
      return MIN_GAIN_DB;
    }
    const relThreshold = absLufs + RELATIVE_GATE_OFFSET_LU;

    let relCount = 0;
    const relPowerSum = new ScaledPower();
    for (let bin = 0; bin < HIST_NUM_BINS; bin++) {
      const count = this.#histCount[bin];
      if (count === 0) {
        continue;
      }
      const binPower = new ScaledPower(this.#histScale[bin], this.#histScaledVal[bin]);
      const binLufs = binPower.divCount(count).toLufs();
      if (binLufs !== null && binLufs > relThreshold) {
        relCount += count;
        relPowerSum.addWeighted(binPower, 1.0);
      }
    }
    if (relCount === 0) {
      return MIN_GAIN_DB;
    }
    return powerToLufsFloored(relPowerSum.divCount(relCount));
  }
}
