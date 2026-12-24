/**
 * ITU-R BS.1770-4 Loudness Metering & True-Peak Normalization (`AUD04 §3`).
 *
 * ## Literate Design Overview
 *
 * 1. **Self-Contained K-Weighting Filter (`KWeightingFilter`)**:
 *    Cascades BS.1770-4 Stage 1 high-shelf pre-filter (`+4 dB` above
 *    `~1681.97 Hz`) and Stage 2 RLB high-pass (`~38.14 Hz`). Uses exact
 *    ITU-R BS.1770-4 Table 1 coefficients at `48,000 Hz` and bilinear-
 *    transformed analog prototype coefficients across `[8,000, 384,000] Hz`.
 *    Every stage is proven BIBO-stable (`|p| < 1.0`) via `verifyBiquadPoles`.
 * 2. **Channel Weights (`ChannelWeights`)**:
 *    `1.0` for `L/R/C` (`1..=3` ch), `1.41` (`+1.5 dB`) for surround channels
 *    when `channels >= 4`, plus optional `ChannelWeights.ITU_51_WITH_LFE`
 *    (`0.0` on ch 3 LFE) and `ChannelWeights.custom(...)`.
 * 3. **Gated Loudness & LRA**:
 *    Computes `100 ms` Neumaier-compensated sub-block sums, then evaluates:
 *    - **Momentary**: `400 ms` sliding blocks (`100 ms` hop).
 *    - **Short-Term**: `3000 ms` sliding blocks (`100 ms` hop).
 *    - **Integrated LUFS**: `-70.0 LKFS` absolute gate followed by `-10.0 LU`
 *      relative gate per ITU-R BS.1770-4.
 *    - **LRA**: EBU Tech 3342 Loudness Range (`P95 - P10` over `-20.0 LU`-gated
 *      Short-Term blocks).
 * 4. **4x Polyphase True-Peak & `normalizeLufs`**:
 *    Uses a 4-phase 48-tap (12 taps/phase, `sum == 1.0` per phase)
 *    Kaiser-windowed sinc interpolator to bound inter-sample peaks under
 *    `truePeakCeilingDbtp`.
 */

import {
  BiquadCoeffs,
  BiquadState,
  MAX_CHANNELS,
  MAX_INPUT_FRAMES,
  MAX_LUFS,
  MAX_SAMPLE_AMPLITUDE,
  MAX_TRUE_PEAK_DBTP,
  MIN_CHANNELS,
  MIN_LUFS,
  MIN_TRUE_PEAK_DBTP,
  SUBNORMAL_THRESHOLD,
  SpectralEditorError,
  WorkBudget,
  assertPlainRecord,
  assertWorkBudget,
  canonicalizeSample,
  canonicalizeScalar,
  dbToLinear,
  finalizeBiquad,
  finishOutputSample,
  flushDenormalUnchecked,
  neumaierAdd,
  readOwnProp,
  validateAudioBlockWithBudget,
  validateChannels,
  validateFiniteRange,
  validateMutableAudioBlockWithBudget,
  validateSampleRate,
  validateSequenceBounds,
  validateSignedSafeInt,
  writeBackBlockInplace,
} from "./error.js";

const hasOwn = Object.prototype.hasOwnProperty;

const LUFS_OFFSET = -0.691;
const ABSOLUTE_GATE_LUFS = -70.0;
const INTEGRATED_REL_GATE_LU = -10.0;
const LRA_REL_GATE_LU = -20.0;
const SURROUND_WEIGHT = 1.41;

const TRUE_PEAK_4X_PHASES: readonly (readonly number[])[] = [
  [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
  [
    -0.002_219_205_771_647,
    0.009_415_582_054_955,
    -0.026_927_822_930_988,
    0.064_784_622_145_767,
    -0.157_976_270_417_561,
    0.895_783_078_900_285,
    0.286_407_790_608_447,
    -0.099_250_996_508_165,
    0.042_266_168_565_477,
    -0.016_437_240_659_960,
    0.004_915_372_018_941,
    -0.000_761_078_005_551,
  ],
  [
    -0.001_931_505_880_082,
    0.009_756_638_454_069,
    -0.029_947_091_501_604,
    0.074_125_630_109_520,
    -0.175_592_259_458_507,
    0.623_588_588_276_605,
    0.623_588_588_276_605,
    -0.175_592_259_458_507,
    0.074_125_630_109_520,
    -0.029_947_091_501_604,
    0.009_756_638_454_069,
    -0.001_931_505_880_082,
  ],
  [
    -0.000_761_078_005_551,
    0.004_915_372_018_941,
    -0.016_437_240_659_960,
    0.042_266_168_565_477,
    -0.099_250_996_508_165,
    0.286_407_790_608_447,
    0.895_783_078_900_285,
    -0.157_976_270_417_561,
    0.064_784_622_145_767,
    -0.026_927_822_930_988,
    0.009_415_582_054_955,
    -0.002_219_205_771_647,
  ],
];

export type ChannelWeightsMode = "auto" | "itu_51_with_lfe" | "custom";

const validChannelWeights = new WeakSet<ChannelWeights>();
const validLoudnessConfigs = new WeakSet<LoudnessConfig>();
const validLoudnessReports = new WeakSet<LoudnessReport>();

export interface ChannelWeightsInit {
  readonly mode?: ChannelWeightsMode;
  readonly weights?: Float64Array | readonly number[];
}

/** Immutable channel weighting policy for ITU-R BS.1770-4 loudness measurement. */
export class ChannelWeights {
  readonly mode: ChannelWeightsMode;
  readonly weights: readonly number[];

  static readonly AUTO: ChannelWeights = new ChannelWeights("auto", []);
  static readonly ITU_51_WITH_LFE: ChannelWeights = new ChannelWeights(
    "itu_51_with_lfe",
    [],
  );

  constructor(
    modeOrInit: ChannelWeightsMode | ChannelWeightsInit = "auto",
    weights: Float64Array | readonly number[] = [],
  ) {
    let rawMode: unknown;
    let rawWeights: unknown;
    if (typeof modeOrInit === "object" && modeOrInit !== null) {
      const rec = assertPlainRecord(
        modeOrInit,
        "channel_weights",
        "must be a ChannelWeights",
        (v) => validChannelWeights.has(v as ChannelWeights),
      );
      rawMode = readOwnProp(rec, "mode");
      rawWeights = readOwnProp(rec, "weights");
      if (rawMode === undefined) rawMode = "auto";
      if (rawWeights === undefined) rawWeights = [];
    } else {
      rawMode = modeOrInit;
      rawWeights = weights;
    }

    if (
      typeof rawMode !== "string" ||
      (rawMode !== "auto" && rawMode !== "itu_51_with_lfe" && rawMode !== "custom")
    ) {
      throw SpectralEditorError.invalidParameter(
        "mode",
        "ChannelWeights mode must be 'auto', 'itu_51_with_lfe', or 'custom'",
      );
    }

    const seq = validateSequenceBounds(
      rawWeights,
      "weights",
      MAX_CHANNELS,
      "MAX_CHANNELS",
    );
    const cleanedWeights: number[] = [];
    if (rawMode !== "custom") {
      if (seq.length !== 0) {
        throw SpectralEditorError.invalidParameter(
          "weights",
          "non-custom ChannelWeights mode must have empty weights",
        );
      }
    } else {
      if (seq.length === 0) {
        throw SpectralEditorError.zeroDimension("weights");
      }
      for (let i = 0; i < seq.length; i++) {
        if (!(seq instanceof Float64Array) && !hasOwn.call(seq, i)) {
          throw SpectralEditorError.shapeMismatch(
            `weights sparse hole at index ${i}`,
          );
        }
        cleanedWeights.push(
          validateFiniteRange("channel_weight", seq[i], 0.0, 10.0),
        );
      }
    }

    this.mode = rawMode;
    this.weights = Object.freeze(cleanedWeights);
    Object.freeze(this);
    validChannelWeights.add(this);
  }

  /** Construct custom per-channel linear weights (`[0.0, 10.0]`). */
  static custom(weights: Float64Array | readonly number[]): ChannelWeights {
    return new ChannelWeights("custom", weights);
  }
}

/** Resolve BS.1770-4 channel linear weights for `channels` channels. */
export function resolveChannelWeights(
  channels: number,
  policy: ChannelWeights | ChannelWeightsInit = ChannelWeights.AUTO,
): number[] {
  const ch = validateChannels(channels);
  const resolved =
    policy instanceof ChannelWeights && validChannelWeights.has(policy)
      ? policy
      : new ChannelWeights(policy);

  if (resolved.mode === "auto") {
    if (ch <= 3) {
      return new Array<number>(ch).fill(1.0);
    }
    if (ch === 4) {
      return [1.0, 1.0, SURROUND_WEIGHT, SURROUND_WEIGHT];
    }
    const out: number[] = [];
    for (let c = 0; c < ch; c++) {
      out.push(c < 3 ? 1.0 : SURROUND_WEIGHT);
    }
    return out;
  }

  if (resolved.mode === "itu_51_with_lfe") {
    const out: number[] = [];
    for (let c = 0; c < ch; c++) {
      if (c < 3) out.push(1.0);
      else if (c === 3) out.push(0.0);
      else out.push(SURROUND_WEIGHT);
    }
    return out;
  }

  if (resolved.weights.length !== ch) {
    throw SpectralEditorError.shapeMismatch(
      `custom channel weights length ${resolved.weights.length} != channels ${ch}`,
    );
  }
  return resolved.weights.map((w) =>
    validateFiniteRange("channel_weight", w, 0.0, 10.0),
  );
}

export interface LoudnessConfigInit {
  readonly sampleRateHz?: number;
  readonly channelWeights?: ChannelWeights | ChannelWeightsInit;
}

/** Validated immutable configuration for ITU-R BS.1770-4 loudness metering. */
export class LoudnessConfig {
  readonly sampleRateHz: number;
  readonly channelWeights: ChannelWeights;

  constructor(init: LoudnessConfigInit = {}) {
    const rec = assertPlainRecord(
      init,
      "config",
      "must be a LoudnessConfig",
      (v) => validLoudnessConfigs.has(v as LoudnessConfig),
    );
    const rawSr = readOwnProp(rec, "sampleRateHz");
    const rawCw = readOwnProp(rec, "channelWeights");

    this.sampleRateHz = validateSampleRate(
      rawSr === undefined ? 48_000.0 : rawSr,
    );
    if (rawCw === undefined) {
      this.channelWeights = ChannelWeights.AUTO;
    } else if (rawCw instanceof ChannelWeights && validChannelWeights.has(rawCw)) {
      this.channelWeights = rawCw;
    } else {
      this.channelWeights = new ChannelWeights(rawCw as ChannelWeightsInit);
    }
    Object.freeze(this);
    validLoudnessConfigs.add(this);
  }
}

export interface LoudnessReportInit {
  readonly integratedLufs: number | null;
  readonly momentaryMaxLufs: number | null;
  readonly shortTermMaxLufs: number | null;
  readonly momentaryLufs: readonly (number | null)[];
  readonly shortTermLufs: readonly (number | null)[];
  readonly lraLu: number;
  readonly truePeakLinear: number;
  readonly truePeakDbtp: number | null;
}

/** Immutable ITU-R BS.1770-4 / EBU R128 loudness & 4x true-peak report. */
export class LoudnessReport {
  readonly integratedLufs: number | null;
  readonly momentaryMaxLufs: number | null;
  readonly shortTermMaxLufs: number | null;
  readonly momentaryLufs: readonly (number | null)[];
  readonly shortTermLufs: readonly (number | null)[];
  readonly lraLu: number;
  readonly truePeakLinear: number;
  readonly truePeakDbtp: number | null;

  constructor(init: LoudnessReportInit) {
    const rec = assertPlainRecord(
      init,
      "report",
      "must be a LoudnessReport",
      (v) => validLoudnessReports.has(v as LoudnessReport),
    );
    const intRaw = readOwnProp(rec, "integratedLufs");
    const mMaxRaw = readOwnProp(rec, "momentaryMaxLufs");
    const sMaxRaw = readOwnProp(rec, "shortTermMaxLufs");
    const mArrRaw = readOwnProp(rec, "momentaryLufs");
    const sArrRaw = readOwnProp(rec, "shortTermLufs");
    const lraRaw = readOwnProp(rec, "lraLu");
    const tpLinRaw = readOwnProp(rec, "truePeakLinear");
    const tpDbRaw = readOwnProp(rec, "truePeakDbtp");

    this.integratedLufs =
      intRaw === null ? null : canonicalizeScalar("integrated_lufs", intRaw);
    this.momentaryMaxLufs =
      mMaxRaw === null ? null : canonicalizeScalar("momentary_max_lufs", mMaxRaw);
    this.shortTermMaxLufs =
      sMaxRaw === null ? null : canonicalizeScalar("short_term_max_lufs", sMaxRaw);
    this.truePeakDbtp =
      tpDbRaw === null ? null : canonicalizeScalar("true_peak_dbtp", tpDbRaw);
    this.lraLu = validateFiniteRange("lra_lu", lraRaw, 0.0, 200.0);
    this.truePeakLinear = validateFiniteRange(
      "true_peak_linear",
      tpLinRaw,
      0.0,
      MAX_SAMPLE_AMPLITUDE,
    );

    const cleanSeries = (raw: unknown, field: string): readonly (number | null)[] => {
      const seq = validateSequenceBounds(raw, field, MAX_INPUT_FRAMES);
      if (seq instanceof Float64Array) {
        const out: number[] = [];
        for (let i = 0; i < seq.length; i++) {
          out.push(canonicalizeScalar(field, seq[i]));
        }
        return Object.freeze(out);
      }
      const out: Array<number | null> = [];
      for (let i = 0; i < seq.length; i++) {
        if (!hasOwn.call(seq, i)) {
          throw SpectralEditorError.shapeMismatch(`${field} sparse hole at ${i}`);
        }
        const item = seq[i];
        out.push(item === null ? null : canonicalizeScalar(field, item));
      }
      return Object.freeze(out);
    };

    this.momentaryLufs = cleanSeries(mArrRaw, "momentary_lufs");
    this.shortTermLufs = cleanSeries(sArrRaw, "short_term_lufs");
    Object.freeze(this);
    validLoudnessReports.add(this);
  }
}

/** Self-contained pole-checked ITU-R BS.1770-4 K-weighting filter (`AUD04 §3`). */
export class KWeightingFilter {
  private readonly _sampleRateHz: number;
  private readonly _stage1: BiquadCoeffs;
  private readonly _stage2: BiquadCoeffs;
  private readonly _s1State: BiquadState[];
  private readonly _s2State: BiquadState[];

  constructor(sampleRateHz: number, channels: number) {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);

    let s1: BiquadCoeffs;
    let s2: BiquadCoeffs;
    if (sr === 48_000.0) {
      s1 = finalizeBiquad(
        1.535_124_859_586_97,
        -2.691_696_189_406_38,
        1.198_392_810_852_85,
        1.0,
        -1.690_659_293_182_41,
        0.732_480_774_215_85,
      );
      s2 = finalizeBiquad(
        1.0,
        -2.0,
        1.0,
        1.0,
        -1.990_047_454_833_98,
        0.990_072_250_366_21,
      );
    } else {
      const db = 3.999_843_853_973_347;
      const f01 = 1_681.974_450_955_533;
      const q1 = 0.707_175_236_955_419_6;
      const k1 = Math.tan((Math.PI * f01) / sr);
      const vh = Math.pow(10.0, db / 20.0);
      const vb = Math.pow(vh, 0.499_666_774_154_541_6);
      const a01 = 1.0 + k1 / q1 + k1 * k1;
      s1 = finalizeBiquad(
        vh + (vb * k1) / q1 + k1 * k1,
        2.0 * (k1 * k1 - vh),
        vh - (vb * k1) / q1 + k1 * k1,
        a01,
        2.0 * (k1 * k1 - 1.0),
        1.0 - k1 / q1 + k1 * k1,
      );

      const f02 = 38.135_470_876_024_44;
      const q2 = 0.500_327_037_323_877_3;
      const k2 = Math.tan((Math.PI * f02) / sr);
      const a02 = 1.0 + k2 / q2 + k2 * k2;
      s2 = finalizeBiquad(
        1.0,
        -2.0,
        1.0,
        a02,
        2.0 * (k2 * k2 - 1.0),
        1.0 - k2 / q2 + k2 * k2,
      );
    }

    this._sampleRateHz = sr;
    this._stage1 = s1;
    this._stage2 = s2;
    this._s1State = [];
    this._s2State = [];
    for (let c = 0; c < ch; c++) {
      this._s1State.push(new BiquadState());
      this._s2State.push(new BiquadState());
    }
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this._sampleRateHz;
  }

  /** Normalized Stage 1 high-shelf biquad coefficients. */
  stage1Coeffs(): BiquadCoeffs {
    return this._stage1;
  }

  /** Normalized Stage 2 RLB high-pass biquad coefficients. */
  stage2Coeffs(): BiquadCoeffs {
    return this._stage2;
  }

  /** Reset internal filter delay memory across all channels. */
  reset(): void {
    for (const st of this._s1State) st.reset();
    for (const st of this._s2State) st.reset();
  }

  /** Filter one sample on `channel` (atomic on error). */
  processSample(channel: number, x: number): number {
    const ch = validateSignedSafeInt("channel", channel);
    if (ch < 0 || ch >= this._s1State.length) {
      throw SpectralEditorError.shapeMismatch(
        `channel index ${ch} out of bounds for ${this._s1State.length} channel(s)`,
      );
    }
    const cleanX = canonicalizeSample("sample", x);
    const s1 = this._s1State[ch].clone();
    const s2 = this._s2State[ch].clone();
    const mid = s1.processSample(this._stage1, cleanX);
    const rawOut = s2.processSample(this._stage2, mid);
    const out = finishOutputSample(rawOut);
    this._s1State[ch] = s1;
    this._s2State[ch] = s2;
    return out;
  }
}

function measureTruePeak4xValidated(
  cleanBlock: readonly Float64Array[],
  frames: number,
  budget: WorkBudget,
): number {
  let maxTp = 0.0;
  const p1 = TRUE_PEAK_4X_PHASES[1];
  const p2 = TRUE_PEAK_4X_PHASES[2];
  const p3 = TRUE_PEAK_4X_PHASES[3];
  const [p1_0, p1_1, p1_2, p1_3, p1_4, p1_5, p1_6, p1_7, p1_8, p1_9, p1_10, p1_11] = p1;
  const [p2_0, p2_1, p2_2, p2_3, p2_4, p2_5, p2_6, p2_7, p2_8, p2_9, p2_10, p2_11] = p2;
  const [p3_0, p3_1, p3_2, p3_3, p3_4, p3_5, p3_6, p3_7, p3_8, p3_9, p3_10, p3_11] = p3;
  const lastIdx = frames - 1;
  const interiorEnd = Math.max(5, frames - 6);

  for (const ch of cleanBlock) {
    budget.charge(frames * 4);
    const edge1End = Math.min(5, frames);
    for (let i = 0; i < edge1End; i++) {
      const direct = Math.abs(ch[i]);
      if (direct > maxTp) maxTp = direct;
      for (const phase of [p1, p2, p3]) {
        let acc = 0.0;
        for (let tIdx = 0; tIdx < 12; tIdx++) {
          let srcIdx = i + tIdx - 5;
          if (srcIdx < 0) srcIdx = 0;
          else if (srcIdx > lastIdx) srcIdx = lastIdx;
          acc += ch[srcIdx] * phase[tIdx];
        }
        if (!Number.isFinite(acc)) {
          throw SpectralEditorError.nonFiniteOutput();
        }
        const mag = Math.abs(acc);
        if (mag > maxTp) maxTp = mag;
      }
    }

    for (let i = 5; i < interiorEnd; i++) {
      const x0 = ch[i - 5];
      const x1 = ch[i - 4];
      const x2 = ch[i - 3];
      const x3 = ch[i - 2];
      const x4 = ch[i - 1];
      const x5 = ch[i];
      const x6 = ch[i + 1];
      const x7 = ch[i + 2];
      const x8 = ch[i + 3];
      const x9 = ch[i + 4];
      const x10 = ch[i + 5];
      const x11 = ch[i + 6];
      const direct = Math.abs(x5);
      if (direct > maxTp) maxTp = direct;
      const a1 =
        x0 * p1_0 + x1 * p1_1 + x2 * p1_2 + x3 * p1_3 +
        x4 * p1_4 + x5 * p1_5 + x6 * p1_6 + x7 * p1_7 +
        x8 * p1_8 + x9 * p1_9 + x10 * p1_10 + x11 * p1_11;
      const a2 =
        x0 * p2_0 + x1 * p2_1 + x2 * p2_2 + x3 * p2_3 +
        x4 * p2_4 + x5 * p2_5 + x6 * p2_6 + x7 * p2_7 +
        x8 * p2_8 + x9 * p2_9 + x10 * p2_10 + x11 * p2_11;
      const a3 =
        x0 * p3_0 + x1 * p3_1 + x2 * p3_2 + x3 * p3_3 +
        x4 * p3_4 + x5 * p3_5 + x6 * p3_6 + x7 * p3_7 +
        x8 * p3_8 + x9 * p3_9 + x10 * p3_10 + x11 * p3_11;
      if (!Number.isFinite(a1) || !Number.isFinite(a2) || !Number.isFinite(a3)) {
        throw SpectralEditorError.nonFiniteOutput();
      }
      maxTp = Math.max(maxTp, Math.abs(a1), Math.abs(a2), Math.abs(a3));
    }

    for (let i = interiorEnd; i < frames; i++) {
      const direct = Math.abs(ch[i]);
      if (direct > maxTp) maxTp = direct;
      for (const phase of [p1, p2, p3]) {
        let acc = 0.0;
        for (let tIdx = 0; tIdx < 12; tIdx++) {
          let srcIdx = i + tIdx - 5;
          if (srcIdx < 0) srcIdx = 0;
          else if (srcIdx > lastIdx) srcIdx = lastIdx;
          acc += ch[srcIdx] * phase[tIdx];
        }
        if (!Number.isFinite(acc)) {
          throw SpectralEditorError.nonFiniteOutput();
        }
        const mag = Math.abs(acc);
        if (mag > maxTp) maxTp = mag;
      }
    }
  }
  return flushDenormalUnchecked(maxTp);
}

/** Measure 4x oversampled polyphase True-Peak linear amplitude. */
export function measureTruePeak4x(
  channels: readonly (Float64Array | readonly number[])[],
): number {
  return measureTruePeak4xWithBudget(channels, new WorkBudget());
}

/** `measureTruePeak4x` with an explicit `WorkBudget`. */
export function measureTruePeak4xWithBudget(
  channels: readonly (Float64Array | readonly number[])[],
  budget: WorkBudget,
): number {
  assertWorkBudget(budget);
  const { channels: cleanBlock, frames } = validateAudioBlockWithBudget(
    channels,
    MIN_CHANNELS,
    MAX_CHANNELS,
    budget,
  );
  return measureTruePeak4xValidated(cleanBlock, frames, budget);
}

function powerToLufs(power: number): number | null {
  if (!Number.isFinite(power) || power <= SUBNORMAL_THRESHOLD) {
    return null;
  }
  const lufs = LUFS_OFFSET + 10.0 * Math.log10(power);
  if (!Number.isFinite(lufs)) return null;
  return flushDenormalUnchecked(lufs);
}

function percentileLinear(sortedVals: readonly number[], q: number): number {
  const n = sortedVals.length;
  if (n === 0) return 0.0;
  if (n === 1) return sortedVals[0];
  const pos = q * (n - 1);
  const lo = Math.trunc(Math.floor(pos));
  const hi = Math.min(lo + 1, n - 1);
  const frac = pos - lo;
  return sortedVals[lo] * (1.0 - frac) + sortedVals[hi] * frac;
}

function computeLraLu(
  powers: readonly number[],
  lufs: readonly (number | null)[],
): number {
  let absSum = 0.0;
  let absComp = 0.0;
  let absCount = 0;
  for (let i = 0; i < powers.length; i++) {
    const lOpt = lufs[i];
    if (lOpt !== null && lOpt > ABSOLUTE_GATE_LUFS) {
      [absSum, absComp] = neumaierAdd(absSum, absComp, powers[i]);
      absCount += 1;
    }
  }
  if (absCount < 2) return 0.0;
  const pAvg = (absSum + absComp) / absCount;
  const avgLufs = powerToLufs(pAvg);
  if (avgLufs === null) return 0.0;
  const relGate = avgLufs + LRA_REL_GATE_LU;
  const gated: number[] = [];
  for (const lVal of lufs) {
    if (lVal !== null && lVal > ABSOLUTE_GATE_LUFS && lVal >= relGate) {
      gated.push(lVal);
    }
  }
  if (gated.length < 2) return 0.0;
  gated.sort((a, b) => a - b);
  const p10 = percentileLinear(gated, 0.1);
  const p95 = percentileLinear(gated, 0.95);
  return flushDenormalUnchecked(Math.max(0.0, p95 - p10));
}

function validateLoudnessConfig(
  config?: LoudnessConfig | LoudnessConfigInit | null,
): LoudnessConfig {
  if (config === undefined || config === null) {
    return new LoudnessConfig();
  }
  if (config instanceof LoudnessConfig && validLoudnessConfigs.has(config)) {
    return config;
  }
  return new LoudnessConfig(config);
}

function measureLoudnessValidated(
  cleanBlock: readonly Float64Array[],
  frames: number,
  config: LoudnessConfig,
  budget: WorkBudget,
): LoudnessReport {
  const sr = config.sampleRateHz;
  const nCh = cleanBlock.length;
  const weights = resolveChannelWeights(nCh, config.channelWeights);
  const kFilter = new KWeightingFilter(sr, nCh);

  const truePeakLinear = measureTruePeak4xValidated(cleanBlock, frames, budget);
  const truePeakDbtp =
    truePeakLinear > SUBNORMAL_THRESHOLD
      ? flushDenormalUnchecked(20.0 * Math.log10(truePeakLinear))
      : null;

  const stepFrames = Math.max(1, Math.trunc(Math.round(0.1 * sr)));
  const numSubblocks = Math.floor((frames + stepFrames - 1) / stepFrames);
  const subblockWeightedSq = new Float64Array(numSubblocks);
  const subblockLen = new Int32Array(numSubblocks);

  const c1 = kFilter.stage1Coeffs();
  const c2 = kFilter.stage2Coeffs();
  const { b0: b0_1, b1: b1_1, b2: b2_1, a1: a1_1, a2: a2_1 } = c1;
  const { b0: b0_2, b1: b1_2, b2: b2_2, a1: a1_2, a2: a2_2 } = c2;

  for (let cIdx = 0; cIdx < nCh; cIdx++) {
    const ch = cleanBlock[cIdx];
    const gC = weights[cIdx];
    budget.charge(frames);
    let sbIdx = 0;
    let sbCount = 0;
    let sbSum = 0.0;
    let sbComp = 0.0;
    let z1_1 = 0.0;
    let z2_1 = 0.0;
    let z1_2 = 0.0;
    let z2_2 = 0.0;

    for (let i = 0; i < frames; i++) {
      const s = ch[i];
      const mid = b0_1 * s + z1_1;
      z1_1 = b1_1 * s - a1_1 * mid + z2_1;
      z2_1 = b2_1 * s - a2_1 * mid;
      if (Math.abs(z1_1) < SUBNORMAL_THRESHOLD) z1_1 = 0.0;
      if (Math.abs(z2_1) < SUBNORMAL_THRESHOLD) z2_1 = 0.0;
      const y = b0_2 * mid + z1_2;
      z1_2 = b1_2 * mid - a1_2 * y + z2_2;
      z2_2 = b2_2 * mid - a2_2 * y;
      if (Math.abs(z1_2) < SUBNORMAL_THRESHOLD) z1_2 = 0.0;
      if (Math.abs(z2_2) < SUBNORMAL_THRESHOLD) z2_2 = 0.0;
      if (!Number.isFinite(y)) {
        throw SpectralEditorError.nonFiniteOutput();
      }
      [sbSum, sbComp] = neumaierAdd(sbSum, sbComp, y * y);
      sbCount += 1;
      if (sbCount === stepFrames) {
        subblockWeightedSq[sbIdx] += gC * Math.max(0.0, sbSum + sbComp);
        if (cIdx === 0) subblockLen[sbIdx] = sbCount;
        sbIdx += 1;
        sbCount = 0;
        sbSum = 0.0;
        sbComp = 0.0;
      }
    }
    if (sbCount > 0) {
      subblockWeightedSq[sbIdx] += gC * Math.max(0.0, sbSum + sbComp);
      if (cIdx === 0) subblockLen[sbIdx] = sbCount;
    }
  }

  const momentaryPowers: number[] = [];
  const momentaryLufs: Array<number | null> = [];
  let momentaryMaxLufs: number | null = null;

  if (frames < stepFrames * 4) {
    let totalSq = 0.0;
    for (let i = 0; i < numSubblocks; i++) totalSq += subblockWeightedSq[i];
    const p = totalSq / frames;
    const lVal = powerToLufs(p);
    momentaryPowers.push(p);
    momentaryLufs.push(lVal);
    momentaryMaxLufs = lVal;
  } else {
    const fullSubblocks = Math.floor(frames / stepFrames);
    const nBlocks = Math.max(0, fullSubblocks - 3);
    budget.charge(nBlocks);
    for (let b = 0; b < nBlocks; b++) {
      const sumSq =
        subblockWeightedSq[b] +
        subblockWeightedSq[b + 1] +
        subblockWeightedSq[b + 2] +
        subblockWeightedSq[b + 3];
      const blkLen =
        subblockLen[b] +
        subblockLen[b + 1] +
        subblockLen[b + 2] +
        subblockLen[b + 3];
      const p = sumSq / Math.max(1, blkLen);
      const lVal = powerToLufs(p);
      if (lVal !== null) {
        momentaryMaxLufs =
          momentaryMaxLufs === null ? lVal : Math.max(momentaryMaxLufs, lVal);
      }
      momentaryPowers.push(p);
      momentaryLufs.push(lVal);
    }
  }

  let absSum = 0.0;
  let absComp = 0.0;
  let absCount = 0;
  for (let i = 0; i < momentaryPowers.length; i++) {
    const lOpt = momentaryLufs[i];
    if (lOpt !== null && lOpt > ABSOLUTE_GATE_LUFS) {
      [absSum, absComp] = neumaierAdd(absSum, absComp, momentaryPowers[i]);
      absCount += 1;
    }
  }

  let integratedLufs: number | null = null;
  if (absCount > 0) {
    const pAbs = (absSum + absComp) / absCount;
    const avgAbs = powerToLufs(pAbs);
    if (avgAbs !== null) {
      const relGate = avgAbs + INTEGRATED_REL_GATE_LU;
      let relSum = 0.0;
      let relComp = 0.0;
      let relCount = 0;
      for (let i = 0; i < momentaryPowers.length; i++) {
        const lOpt = momentaryLufs[i];
        if (lOpt !== null && lOpt > ABSOLUTE_GATE_LUFS && lOpt > relGate) {
          [relSum, relComp] = neumaierAdd(relSum, relComp, momentaryPowers[i]);
          relCount += 1;
        }
      }
      integratedLufs =
        relCount === 0 ? null : powerToLufs((relSum + relComp) / relCount);
    }
  }

  const fullSubblocks = Math.floor(frames / stepFrames);
  const shortTermPowers: number[] = [];
  const shortTermLufs: Array<number | null> = [];
  let shortTermMaxLufs: number | null = null;

  if (fullSubblocks >= 30) {
    const nSt = fullSubblocks - 29;
    budget.charge(nSt);
    let winSq = 0.0;
    let winLen = 0;
    for (let i = 0; i < 30; i++) {
      winSq += subblockWeightedSq[i];
      winLen += subblockLen[i];
    }
    for (let b = 0; b < nSt; b++) {
      const p = Math.max(0.0, winSq) / Math.max(1, winLen);
      const lVal = powerToLufs(p);
      if (lVal !== null) {
        shortTermMaxLufs =
          shortTermMaxLufs === null ? lVal : Math.max(shortTermMaxLufs, lVal);
      }
      shortTermPowers.push(p);
      shortTermLufs.push(lVal);
      if (b + 30 < fullSubblocks) {
        winSq = Math.max(
          0.0,
          winSq - subblockWeightedSq[b] + subblockWeightedSq[b + 30],
        );
        winLen = winLen - subblockLen[b] + subblockLen[b + 30];
      }
    }
  }

  const lraLu = computeLraLu(shortTermPowers, shortTermLufs);

  return new LoudnessReport({
    integratedLufs,
    momentaryMaxLufs,
    shortTermMaxLufs,
    momentaryLufs,
    shortTermLufs,
    lraLu,
    truePeakLinear,
    truePeakDbtp,
  });
}

/** Measure BS.1770-4 Momentary, Short-Term, Integrated LUFS, LRA, & 4x True-Peak. */
export function measureLoudness(
  channels: readonly (Float64Array | readonly number[])[],
  config?: LoudnessConfig | LoudnessConfigInit | null,
): LoudnessReport {
  return measureLoudnessWithBudget(channels, config, new WorkBudget());
}

/** `measureLoudness` with an explicit `WorkBudget`. */
export function measureLoudnessWithBudget(
  channels: readonly (Float64Array | readonly number[])[],
  config: LoudnessConfig | LoudnessConfigInit | null | undefined,
  budget: WorkBudget,
): LoudnessReport {
  assertWorkBudget(budget);
  const cfg = validateLoudnessConfig(config);
  const { channels: cleanBlock, frames } = validateAudioBlockWithBudget(
    channels,
    MIN_CHANNELS,
    MAX_CHANNELS,
    budget,
  );
  return measureLoudnessValidated(cleanBlock, frames, cfg, budget);
}

function normalizeLufsValidated(
  cleanBlock: readonly Float64Array[],
  frames: number,
  config: LoudnessConfig,
  targetLufs: number,
  truePeakCeilingDbtp: number,
  budget: WorkBudget,
): Float64Array[] {
  const target = validateFiniteRange("target_lufs", targetLufs, MIN_LUFS, MAX_LUFS);
  const ceilingDb = validateFiniteRange(
    "true_peak_ceiling_dbtp",
    truePeakCeilingDbtp,
    MIN_TRUE_PEAK_DBTP,
    MAX_TRUE_PEAK_DBTP,
  );

  const report = measureLoudnessValidated(cleanBlock, frames, config, budget);
  if (report.integratedLufs === null) {
    throw SpectralEditorError.insufficientSignal(
      "signal is below -70.0 LKFS BS.1770-4 absolute gate",
    );
  }

  const desiredGain = dbToLinear(target - report.integratedLufs);
  const ceilingLin = dbToLinear(ceilingDb);
  const appliedGain =
    report.truePeakLinear > SUBNORMAL_THRESHOLD
      ? Math.min(desiredGain, ceilingLin / report.truePeakLinear)
      : desiredGain;

  budget.charge(cleanBlock.length * frames);
  const out: Float64Array[] = [];
  for (const ch of cleanBlock) {
    const buf = new Float64Array(frames);
    for (let i = 0; i < frames; i++) {
      buf[i] = finishOutputSample(ch[i] * appliedGain);
    }
    out.push(buf);
  }
  return out;
}

/** Normalize audio to `targetLufs` bounded by `truePeakCeilingDbtp`. */
export function normalizeLufs(
  channels: readonly (Float64Array | readonly number[])[],
  config?: LoudnessConfig | LoudnessConfigInit | null,
  targetLufs = -14.0,
  truePeakCeilingDbtp = -1.0,
): Float64Array[] {
  return normalizeLufsWithBudget(
    channels,
    config,
    targetLufs,
    truePeakCeilingDbtp,
    new WorkBudget(),
  );
}

/** `normalizeLufs` with an explicit `WorkBudget`. */
export function normalizeLufsWithBudget(
  channels: readonly (Float64Array | readonly number[])[],
  config: LoudnessConfig | LoudnessConfigInit | null | undefined,
  targetLufs: number,
  truePeakCeilingDbtp: number,
  budget: WorkBudget,
): Float64Array[] {
  assertWorkBudget(budget);
  const cfg = validateLoudnessConfig(config);
  const { channels: cleanBlock, frames } = validateAudioBlockWithBudget(
    channels,
    MIN_CHANNELS,
    MAX_CHANNELS,
    budget,
  );
  return normalizeLufsValidated(
    cleanBlock,
    frames,
    cfg,
    targetLufs,
    truePeakCeilingDbtp,
    budget,
  );
}

/** In-place loudness normalization to `targetLufs` with atomic rollback on error. */
export function normalizeLufsInplace(
  channels: Float64Array[],
  config?: LoudnessConfig | LoudnessConfigInit | null,
  targetLufs = -14.0,
  truePeakCeilingDbtp = -1.0,
  budget?: WorkBudget,
): LoudnessReport {
  const b = budget === undefined ? new WorkBudget() : assertWorkBudget(budget);
  const cfg = validateLoudnessConfig(config);
  const { targets, clean, frames } = validateMutableAudioBlockWithBudget(
    channels,
    MIN_CHANNELS,
    MAX_CHANNELS,
    b,
  );
  const staged = normalizeLufsValidated(
    clean,
    frames,
    cfg,
    targetLufs,
    truePeakCeilingDbtp,
    b,
  );
  const postReport = measureLoudnessValidated(staged, frames, cfg, b);
  writeBackBlockInplace(targets, staged);
  return postReport;
}
