/**
 * 4-Band Linkwitz-Riley (LR4) Multiband Compressor and 4x True-Peak Lookahead
 * Brickwall Limiter (`AUD05`).
 *
 * ## Phase-Aligned 4-Band LR4 Crossover Topology
 *
 * Each crossover frequency `f_c` is realized as a 4th-order Linkwitz-Riley
 * (`LP_2^2`, `HP_2^2`) pair constructed from cascaded 2nd-order Butterworth
 * DFII-T biquads (`Q = 1/sqrt(2)`). Because `LP_4(z) + HP_4(z) = A_c(z)` is
 * an exact 2nd-order discrete all-pass sharing the Butterworth denominator,
 * splitting at `f_1` first and compensating each branch with the opposite
 * outer crossover's all-pass yields:
 *
 * ```
 * input ──► LP4(f1) ──► AP(f2) ──┬──► LP4(f0) ──► Band 0 (Low)
 *       │                        └──► HP4(f0) ──► Band 1 (Mid1)
 *       └──► HP4(f1) ──► AP(f0) ──┬──► LP4(f2) ──► Band 2 (Mid2)
 *                                 └──► HP4(f2) ──► Band 3 (High)
 * ```
 *
 * Summing all 4 bands produces `A_0(z) * A_1(z) * A_2(z)`, an exact all-pass
 * response with `|H_sum(e^{jw})| == 1.0` across `[0, Nyquist]`.
 *
 * ## 4x Polyphase True-Peak Lookahead Brickwall Limiter
 *
 * `LookaheadLimiter` enforces strict brickwall ceiling compliance across both
 * sample peaks and 4x ITU-R BS.1770-4 polyphase interpolated inter-sample peaks
 * using an `O(1)` ring-buffer monotonic sliding-min lookahead window and a
 * closed-form boundary constraint solver.
 */

import {
  BiquadCoeffs,
  BiquadState,
  MIN_GAIN_DB,
  MasteringError,
  MutableAudioChannel,
  ReadonlyAudioChannel,
  SUBNORMAL_THRESHOLD,
  WorkBudget,
  assertPlainRecord,
  assertWorkBudget,
  canonicalizeSample,
  checkAndChargeBlockBudget,
  dbToLinear,
  finalizeBiquad,
  flushDenormalUnchecked,
  isPlainArray,
  linearToDbFloored,
  msToSamples,
  readOwnProp,
  snapshotMutableBlock,
  snapshotPlainArrayElements,
  snapshotReadonlyBlock,
  timeConstantCoeff,
  validateChannels,
  validateFinite,
  validateMutableBlockShape,
  validatePositiveNonzero,
  validateRange,
  validateReadonlyBlockShape,
  validateSafeInt,
  validateSampleRate,
  writeBackBlockInplace,
} from "./error.js";

export const NUM_MULTIBAND_BANDS = 4;
export const MIN_CROSSOVER_HZ = 20.0;
export const MAX_CROSSOVER_NYQUIST_RATIO = 0.45;
export const MIN_BAND_RATIO = 1.0;
export const MAX_BAND_RATIO = 20.0;
export const MIN_THRESHOLD_DB = -120.0;
export const MAX_THRESHOLD_DB = 24.0;
export const MAX_ATTACK_MS = 5_000.0;
export const MAX_RELEASE_MS = 10_000.0;
export const MIN_MAKEUP_DB = -36.0;
export const MAX_MAKEUP_DB = 36.0;
export const MAX_KNEE_DB = 48.0;
export const MIN_CEILING_DB = -60.0;
export const MAX_CEILING_DB = 0.0;
export const MAX_LIMITER_LOOKAHEAD_MS = 50.0;
const LIMITER_CHUNK_FRAMES = 65_536;

/** ITU-R BS.1770-4 4x polyphase FIR phase coefficients (phases 1/4, 2/4, 3/4). */
export const TRUE_PEAK_PHASES: readonly (readonly [
  number,
  number,
  number,
  number,
])[] = Object.freeze([
  Object.freeze([-0.0703125, 0.8671875, 0.2265625, -0.0234375] as const),
  Object.freeze([-0.0625, 0.5625, 0.5625, -0.0625] as const),
  Object.freeze([-0.0234375, 0.2265625, 0.8671875, -0.0703125] as const),
]);

function evalPolyphaseWindowSaturating(
  w0: number,
  w1: number,
  w2: number,
  w3: number,
): number {
  const scale = Math.max(
    Math.abs(w0),
    Math.abs(w1),
    Math.abs(w2),
    Math.abs(w3),
  );
  if (scale === 0.0) return 0.0;
  const denom = scale > 1.0e150 ? scale : 1.0;
  const x0 = w0 / denom;
  const x1 = w1 / denom;
  const x2 = w2 / denom;
  const x3 = w3 / denom;
  let peak = 0.0;
  for (let p = 0; p < TRUE_PEAK_PHASES.length; p++) {
    const phase = TRUE_PEAK_PHASES[p];
    const interp =
      (phase[0] * x0 + phase[1] * x1 + phase[2] * x2 + phase[3] * x3) * denom;
    const ia = Number.isFinite(interp)
      ? Math.abs(interp)
      : Number.POSITIVE_INFINITY;
    if (ia > peak) {
      peak = ia;
    }
  }
  return peak;
}

/** Measure exact 4x polyphase true-peak amplitude across channels. */
export function measureTruePeak(
  channels: readonly ReadonlyAudioChannel[],
): number {
  const shape = validateReadonlyBlockShape(null, null, channels);
  const cleanChannels = snapshotReadonlyBlock(shape.rawChannels, shape.frames);
  const frames = shape.frames;
  let peak = 0.0;
  for (let c = 0; c < shape.channels; c++) {
    const ch = cleanChannels[c];
    for (let i = 0; i < frames; i++) {
      const a = Math.abs(ch[i]);
      if (a > peak) peak = a;
    }
    if (frames >= 2) {
      for (let i = 0; i < frames; i++) {
        const s0 = i === 0 ? 0.0 : ch[i - 1];
        const s1 = ch[i];
        const s2 = i + 1 < frames ? ch[i + 1] : 0.0;
        const s3 = i + 2 < frames ? ch[i + 2] : 0.0;
        const tp = evalPolyphaseWindowSaturating(s0, s1, s2, s3);
        if (tp > peak) peak = tp;
      }
    }
  }
  return flushDenormalUnchecked(peak);
}

/** Fixed-capacity `O(1)` ring-buffer monotonic deque avoiding `Array.shift()`. */
class MinGainDeque {
  private readonly _idxRing: Float64Array;
  private readonly _gainRing: Float64Array;
  private readonly _mask: number;
  private _head = 0;
  private _len = 0;

  constructor(maxWindowEntries: number) {
    let cap = 16;
    const needed = maxWindowEntries + 2;
    while (cap < needed) {
      cap <<= 1;
    }
    this._idxRing = new Float64Array(cap);
    this._gainRing = new Float64Array(cap);
    this._mask = cap - 1;
  }

  clear(): void {
    this._head = 0;
    this._len = 0;
  }

  clone(): MinGainDeque {
    const copy = new MinGainDeque(this._mask - 1);
    copy._idxRing.set(this._idxRing);
    copy._gainRing.set(this._gainRing);
    copy._head = this._head;
    copy._len = this._len;
    return copy;
  }

  equals(other: MinGainDeque): boolean {
    if (this._len !== other._len) return false;
    for (let i = 0; i < this._len; i++) {
      const aPos = (this._head + i) & this._mask;
      const bPos = (other._head + i) & other._mask;
      if (
        this._idxRing[aPos] !== other._idxRing[bPos] ||
        this._gainRing[aPos] !== other._gainRing[bPos]
      ) {
        return false;
      }
    }
    return true;
  }

  pushAndMin(
    sampleIdx: number,
    lookaheadFrames: number,
    reqGain: number,
  ): number {
    if (lookaheadFrames === 0) {
      return reqGain;
    }
    while (this._len > 0) {
      const backPos = (this._head + this._len - 1) & this._mask;
      if (this._gainRing[backPos] >= reqGain) {
        this._len -= 1;
      } else {
        break;
      }
    }
    const writePos = (this._head + this._len) & this._mask;
    this._idxRing[writePos] = sampleIdx;
    this._gainRing[writePos] = reqGain;
    this._len += 1;

    const start = Math.max(0, sampleIdx - lookaheadFrames);
    while (this._len > 0 && this._idxRing[this._head] < start) {
      this._head = (this._head + 1) & this._mask;
      this._len -= 1;
    }
    return this._len > 0 ? this._gainRing[this._head] : 1.0;
  }
}

function updateLimiterEnvelope(
  envelope: number,
  targetGain: number,
  releaseCoeff: number,
): number {
  const nextEnv =
    targetGain <= envelope
      ? targetGain
      : Math.min(1.0, targetGain + releaseCoeff * (envelope - targetGain));
  return Math.max(0.0, Math.min(1.0, nextEnv));
}

function constrainTruePeakGain(
  a: number,
  b: number,
  ceiling: number,
): number {
  if (b === 0.0) return 1.0;
  if (Math.abs(a) > ceiling) return 0.0;
  const raw = b > 0.0 ? (ceiling - a) / b : (-ceiling - a) / b;
  if (Number.isFinite(raw)) {
    return Math.max(0.0, Math.min(1.0, raw));
  }
  return 1.0;
}

function closedFormChannelGain(
  u: number,
  outHist: Float64Array,
  ceiling: number,
  frameIdx: number,
  initialGain: number,
): number {
  const absU = Math.abs(u);
  if (absU === 0.0) return initialGain;
  let g = Math.min(initialGain, Math.max(0.0, Math.min(1.0, ceiling / absU)));
  const h0 = outHist[0];
  const h1 = outHist[1];
  const h2 = outHist[2];
  for (let p = 0; p < TRUE_PEAK_PHASES.length; p++) {
    const ph = TRUE_PEAK_PHASES[p];
    const c0 = ph[0];
    const c1 = ph[1];
    const c2 = ph[2];
    const c3 = ph[3];
    g = Math.min(
      g,
      constrainTruePeakGain(c0 * h0 + c1 * h1 + c2 * h2, c3 * u, ceiling),
    );
    g = Math.min(
      g,
      constrainTruePeakGain(c0 * h1 + c1 * h2, c2 * u, ceiling),
    );
    g = Math.min(g, constrainTruePeakGain(c0 * h2, c1 * u, ceiling));
    if (frameIdx === 1) {
      g = Math.min(g, constrainTruePeakGain(c1 * h2, c2 * u, ceiling));
    } else if (frameIdx === 2) {
      g = Math.min(
        g,
        constrainTruePeakGain(c1 * h1 + c2 * h2, c3 * u, ceiling),
      );
    }
  }
  return Math.max(0.0, Math.min(1.0, g));
}

/** Partial or full options for `LookaheadLimiterConfig`. */
export interface LookaheadLimiterConfigOptions {
  readonly ceilingDb?: number;
  readonly lookaheadMs?: number;
  readonly releaseMs?: number;
  readonly linkChannels?: boolean;
}

const validLookaheadLimiterConfigs = new WeakSet<LookaheadLimiterConfig>();

/** Validated, frozen configuration for `LookaheadLimiter`. */
export class LookaheadLimiterConfig {
  readonly ceilingDb: number;
  readonly lookaheadMs: number;
  readonly releaseMs: number;
  readonly linkChannels: boolean;

  constructor(options: LookaheadLimiterConfigOptions = {}) {
    const rec = assertPlainRecord(
      options,
      "config",
      "must be a LookaheadLimiterConfig",
      (v) =>
        v instanceof LookaheadLimiterConfig &&
        validLookaheadLimiterConfigs.has(v),
    );
    const rawCeil = readOwnProp(rec, "ceilingDb");
    const rawLa = readOwnProp(rec, "lookaheadMs");
    const rawRel = readOwnProp(rec, "releaseMs");
    const rawLink = readOwnProp(rec, "linkChannels");

    const linkChannels = rawLink === undefined ? true : rawLink;
    if (typeof linkChannels !== "boolean") {
      throw MasteringError.outOfRange("link_channels", "must be a boolean");
    }
    this.ceilingDb = validateRange(
      "ceiling_db",
      rawCeil === undefined ? -1.0 : rawCeil,
      MIN_CEILING_DB,
      MAX_CEILING_DB,
    );
    this.lookaheadMs = validateRange(
      "lookahead_ms",
      rawLa === undefined ? 5.0 : rawLa,
      0.0,
      MAX_LIMITER_LOOKAHEAD_MS,
    );
    this.releaseMs = validateRange(
      "release_ms",
      rawRel === undefined ? 50.0 : rawRel,
      0.0,
      MAX_RELEASE_MS,
    );
    this.linkChannels = linkChannels;
    Object.freeze(this);
    validLookaheadLimiterConfigs.add(this);
  }
}

/** Frozen telemetry returned by `LookaheadLimiter.processBlock`. */
export class LimiterTelemetry {
  readonly inputTruePeak: number;
  readonly outputPeak: number;
  readonly minGainApplied: number;
  readonly limitedSamples: number;

  constructor(
    inputTruePeak: number,
    outputPeak: number,
    minGainApplied: number,
    limitedSamples: number,
  ) {
    this.inputTruePeak = validateFinite("input_true_peak", inputTruePeak);
    this.outputPeak = validateFinite("output_peak", outputPeak);
    this.minGainApplied = validateFinite("min_gain_applied", minGainApplied);
    this.limitedSamples = validateSafeInt("limited_samples", limitedSamples);
    Object.freeze(this);
  }
}

function validateLimiterConfig(
  sr: number,
  config: unknown,
): {
  readonly cleanCfg: LookaheadLimiterConfig;
  readonly ceilingLinear: number;
  readonly lookaheadFrames: number;
  readonly releaseCoeff: number;
} {
  const cleanCfg =
    config instanceof LookaheadLimiterConfig &&
    validLookaheadLimiterConfigs.has(config)
      ? config
      : new LookaheadLimiterConfig(config as LookaheadLimiterConfigOptions);
  const ceilingLinear = dbToLinear(cleanCfg.ceilingDb);
  if (!(ceilingLinear > 0.0 && ceilingLinear <= 1.0)) {
    throw MasteringError.outOfRange(
      "ceiling_db",
      `linear ceiling ${ceilingLinear} out of (0.0, 1.0]`,
    );
  }
  const lookaheadFrames = msToSamples(
    "lookahead_ms",
    cleanCfg.lookaheadMs,
    MAX_LIMITER_LOOKAHEAD_MS,
    sr,
  );
  const releaseCoeff = timeConstantCoeff(cleanCfg.releaseMs, sr);
  return { cleanCfg, ceilingLinear, lookaheadFrames, releaseCoeff };
}

const validLookaheadLimiters = new WeakSet<LookaheadLimiter>();

/** Self-contained 4x true-peak brickwall lookahead limiter (`AUD05`). */
export class LookaheadLimiter {
  private readonly _sampleRateHz: number;
  private readonly _channels: number;
  private readonly _config: LookaheadLimiterConfig;
  private readonly _ceilingLinear: number;
  private readonly _lookaheadFrames: number;
  private readonly _releaseCoeff: number;
  private _delayLines: Float64Array[];
  private _delayPos = 0;
  private _inTpHist: Float64Array[];
  private _outTpHist: Float64Array[];
  private _gainWindows: MinGainDeque[];
  private _gainEnvelopes: Float64Array;
  private _sampleCounter = 0;

  constructor(
    sampleRateHz: number,
    channels: number,
    config: LookaheadLimiterConfig | LookaheadLimiterConfigOptions = {},
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const validated = validateLimiterConfig(sr, config);
    const windowSlots = validated.cleanCfg.linkChannels ? 1 : ch;
    this._sampleRateHz = sr;
    this._channels = ch;
    this._config = validated.cleanCfg;
    this._ceilingLinear = validated.ceilingLinear;
    this._lookaheadFrames = validated.lookaheadFrames;
    this._releaseCoeff = validated.releaseCoeff;
    this._delayLines = [];
    if (validated.lookaheadFrames > 0) {
      for (let c = 0; c < ch; c++) {
        this._delayLines.push(new Float64Array(validated.lookaheadFrames));
      }
    }
    this._inTpHist = [];
    this._outTpHist = [];
    for (let c = 0; c < ch; c++) {
      this._inTpHist.push(new Float64Array(3));
      this._outTpHist.push(new Float64Array(3));
    }
    this._gainWindows = [];
    for (let w = 0; w < windowSlots; w++) {
      this._gainWindows.push(new MinGainDeque(validated.lookaheadFrames));
    }
    this._gainEnvelopes = new Float64Array(windowSlots).fill(1.0);
    validLookaheadLimiters.add(this);
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this._sampleRateHz;
  }

  /** Configured channel count. */
  channels(): number {
    return this._channels;
  }

  /** Linear ceiling amplitude in `(0.0, 1.0]`. */
  ceilingLinear(): number {
    return this._ceilingLinear;
  }

  /** Lookahead delay in sample frames. */
  lookaheadFrames(): number {
    return this._lookaheadFrames;
  }

  /** Current validated, frozen limiter configuration. */
  config(): LookaheadLimiterConfig {
    return this._config;
  }

  /** Return a deep independent copy of this limiter. */
  clone(): LookaheadLimiter {
    const copy = new LookaheadLimiter(
      this._sampleRateHz,
      this._channels,
      this._config,
    );
    copy._delayLines = this._delayLines.map((line) => new Float64Array(line));
    copy._delayPos = this._delayPos;
    copy._inTpHist = this._inTpHist.map((h) => new Float64Array(h));
    copy._outTpHist = this._outTpHist.map((h) => new Float64Array(h));
    copy._gainWindows = this._gainWindows.map((w) => w.clone());
    copy._gainEnvelopes = new Float64Array(this._gainEnvelopes);
    copy._sampleCounter = this._sampleCounter;
    return copy;
  }

  /** Reset delay lines, polyphase history, and gain envelopes. */
  reset(): void {
    for (let c = 0; c < this._delayLines.length; c++) {
      this._delayLines[c].fill(0.0);
    }
    this._delayPos = 0;
    for (let c = 0; c < this._channels; c++) {
      this._inTpHist[c].fill(0.0);
      this._outTpHist[c].fill(0.0);
    }
    for (let w = 0; w < this._gainWindows.length; w++) {
      this._gainWindows[w].clear();
    }
    this._gainEnvelopes.fill(1.0);
    this._sampleCounter = 0;
  }

  /** Structural equality check. */
  equals(other: unknown): boolean {
    if (
      !(this instanceof LookaheadLimiter) ||
      !validLookaheadLimiters.has(this) ||
      !(other instanceof LookaheadLimiter) ||
      !validLookaheadLimiters.has(other)
    ) {
      return false;
    }
    if (
      this._sampleRateHz !== other._sampleRateHz ||
      this._channels !== other._channels ||
      this._config.ceilingDb !== other._config.ceilingDb ||
      this._config.lookaheadMs !== other._config.lookaheadMs ||
      this._config.releaseMs !== other._config.releaseMs ||
      this._config.linkChannels !== other._config.linkChannels ||
      this._delayPos !== other._delayPos ||
      this._sampleCounter !== other._sampleCounter
    ) {
      return false;
    }
    for (let c = 0; c < this._delayLines.length; c++) {
      const a = this._delayLines[c];
      const b = other._delayLines[c];
      for (let i = 0; i < a.length; i++) {
        if (a[i] !== b[i]) return false;
      }
    }
    for (let c = 0; c < this._channels; c++) {
      for (let i = 0; i < 3; i++) {
        if (
          this._inTpHist[c][i] !== other._inTpHist[c][i] ||
          this._outTpHist[c][i] !== other._outTpHist[c][i]
        ) {
          return false;
        }
      }
    }
    for (let w = 0; w < this._gainWindows.length; w++) {
      if (
        !this._gainWindows[w].equals(other._gainWindows[w]) ||
        this._gainEnvelopes[w] !== other._gainEnvelopes[w]
      ) {
        return false;
      }
    }
    return true;
  }

  /** Process planar audio slices in-place through the brickwall limiter. */
  processBlock(channels: readonly MutableAudioChannel[]): LimiterTelemetry {
    return this.processBlockWithBudget(channels, WorkBudget.defaultMax());
  }

  /** Process planar audio slices in-place against an explicit `WorkBudget`. */
  processBlockWithBudget(
    channels: readonly MutableAudioChannel[],
    budget: WorkBudget,
  ): LimiterTelemetry {
    assertWorkBudget(budget);
    const shape = validateMutableBlockShape(this._channels, channels);
    const frames = shape.frames;
    const upfront = BigInt(this._channels) * BigInt(frames);
    checkAndChargeBlockBudget(budget, this._channels, frames, upfront);

    const { staged, originals } = snapshotMutableBlock(
      shape.rawChannels,
      frames,
    );
    const trial = this.clone();
    const tel = trial.processStaged(staged, frames, budget);
    writeBackBlockInplace(shape.rawChannels, staged, originals);

    this._delayLines = trial._delayLines;
    this._delayPos = trial._delayPos;
    this._inTpHist = trial._inTpHist;
    this._outTpHist = trial._outTpHist;
    this._gainWindows = trial._gainWindows;
    this._gainEnvelopes = trial._gainEnvelopes;
    this._sampleCounter = trial._sampleCounter;
    return tel;
  }

  /** Internal staged limiter pass operating on pre-validated `Float64Array[]`. */
  processStaged(
    channels: readonly Float64Array[],
    frames: number,
    budget?: WorkBudget,
    offset = 0,
  ): LimiterTelemetry {
    let inputTruePeak = 0.0;
    let outputPeak = 0.0;
    let minGainApplied = 1.0;
    let limitedSamples = 0;
    const ceiling = this._ceilingLinear;
    const numCh = this._channels;
    const laFrames = this._lookaheadFrames;
    const linked = this._config.linkChannels;
    const chTp = new Float64Array(numCh);
    const outSamples = new Float64Array(numCh);

    for (let f = 0; f < frames; f++) {
      if (budget !== undefined) {
        budget.charge(numCh);
      }
      const idx = offset + f;
      let frameTp = 0.0;
      for (let ch = 0; ch < numCh; ch++) {
        const s = flushDenormalUnchecked(channels[ch][idx]);
        const hist = this._inTpHist[ch];
        const h0 = hist[0];
        const h1 = hist[1];
        const h2 = hist[2];
        let tp = Math.abs(s);
        tp = Math.max(tp, evalPolyphaseWindowSaturating(h0, h1, h2, s));
        tp = Math.max(tp, evalPolyphaseWindowSaturating(h1, h2, s, 0.0));
        if (f === 1) {
          tp = Math.max(tp, evalPolyphaseWindowSaturating(0.0, h2, s, 0.0));
        } else if (f === 2) {
          tp = Math.max(tp, evalPolyphaseWindowSaturating(0.0, h1, h2, s));
        }
        hist[0] = h1;
        hist[1] = h2;
        hist[2] = s;
        chTp[ch] = tp;
        if (tp > frameTp) frameTp = tp;
      }

      if (frameTp > inputTruePeak) inputTruePeak = frameTp;

      for (let ch = 0; ch < numCh; ch++) {
        const inS = flushDenormalUnchecked(channels[ch][idx]);
        if (laFrames > 0) {
          const line = this._delayLines[ch];
          const delayed = line[this._delayPos];
          line[this._delayPos] = inS;
          outSamples[ch] = delayed;
        } else {
          outSamples[ch] = inS;
        }
      }

      if (linked) {
        const reqGain =
          frameTp > ceiling
            ? Math.max(0.0, Math.min(1.0, ceiling / frameTp))
            : 1.0;
        const targetGain = this._gainWindows[0].pushAndMin(
          this._sampleCounter,
          laFrames,
          reqGain,
        );
        const env = updateLimiterEnvelope(
          this._gainEnvelopes[0],
          targetGain,
          this._releaseCoeff,
        );
        this._gainEnvelopes[0] = env;

        let gFrame = env;
        for (let ch = 0; ch < numCh; ch++) {
          gFrame = Math.min(
            gFrame,
            closedFormChannelGain(
              outSamples[ch],
              this._outTpHist[ch],
              ceiling,
              f,
              gFrame,
            ),
          );
        }
        gFrame = Math.max(0.0, Math.min(1.0, gFrame));
        if (gFrame < minGainApplied) minGainApplied = gFrame;

        for (let ch = 0; ch < numCh; ch++) {
          const u = outSamples[ch];
          if (gFrame < 1.0 && Math.abs(u) > 0.0) limitedSamples += 1;
          const scaled = Math.max(-ceiling, Math.min(ceiling, u * gFrame));
          const clean = flushDenormalUnchecked(scaled);
          channels[ch][idx] = clean;
          const oh = this._outTpHist[ch];
          oh[0] = oh[1];
          oh[1] = oh[2];
          oh[2] = clean;
          const a = Math.abs(clean);
          if (a > outputPeak) outputPeak = a;
        }
      } else {
        for (let ch = 0; ch < numCh; ch++) {
          const u = outSamples[ch];
          const reqGain =
            chTp[ch] > ceiling
              ? Math.max(0.0, Math.min(1.0, ceiling / chTp[ch]))
              : 1.0;
          const targetGain = this._gainWindows[ch].pushAndMin(
            this._sampleCounter,
            laFrames,
            reqGain,
          );
          const env = updateLimiterEnvelope(
            this._gainEnvelopes[ch],
            targetGain,
            this._releaseCoeff,
          );
          this._gainEnvelopes[ch] = env;
          let gCh = closedFormChannelGain(
            u,
            this._outTpHist[ch],
            ceiling,
            f,
            env,
          );
          gCh = Math.max(0.0, Math.min(1.0, gCh));
          if (gCh < minGainApplied) minGainApplied = gCh;
          if (gCh < 1.0 && Math.abs(u) > 0.0) limitedSamples += 1;
          const scaled = Math.max(-ceiling, Math.min(ceiling, u * gCh));
          const clean = flushDenormalUnchecked(scaled);
          channels[ch][idx] = clean;
          const oh = this._outTpHist[ch];
          oh[0] = oh[1];
          oh[1] = oh[2];
          oh[2] = clean;
          const a = Math.abs(clean);
          if (a > outputPeak) outputPeak = a;
        }
      }

      if (laFrames > 0) {
        this._delayPos = (this._delayPos + 1) % laFrames;
      }
      this._sampleCounter += 1;
    }

    return new LimiterTelemetry(
      flushDenormalUnchecked(inputTruePeak),
      flushDenormalUnchecked(outputPeak),
      flushDenormalUnchecked(minGainApplied),
      limitedSamples,
    );
  }
}

/** Design Butterworth 2nd-order LP/HP/AP sharing Jury-checked poles (`|p| < 1.0`). */
export function designButterworthTrio(
  sampleRateHz: number,
  freqHz: number,
): readonly [BiquadCoeffs, BiquadCoeffs, BiquadCoeffs] {
  const sr = validateSampleRate(sampleRateHz);
  const f = validatePositiveNonzero(
    "freq_hz",
    freqHz,
    SUBNORMAL_THRESHOLD,
    MAX_CROSSOVER_NYQUIST_RATIO * sr,
  );
  const k = Math.tan((Math.PI * f) / sr);
  if (!Number.isFinite(k) || k <= 0.0) {
    throw MasteringError.unstableFilter(
      "non-positive bilinear pre-warp tangent",
    );
  }
  const k2 = k * k;
  const sqrt2K = Math.SQRT2 * k;
  const a0 = 1.0 + sqrt2K + k2;
  if (!Number.isFinite(a0) || a0 === 0.0) {
    throw MasteringError.zeroDivision("a0");
  }
  const a1 = 2.0 * (k2 - 1.0);
  const a2 = 1.0 - sqrt2K + k2;

  const lp = finalizeBiquad(k2, 2.0 * k2, k2, a0, a1, a2);
  const hp = finalizeBiquad(1.0, -2.0, 1.0, a0, a1, a2);
  const ap = finalizeBiquad(a2, a1, a0, a0, a1, a2);
  return Object.freeze([lp, hp, ap] as const);
}

type BiquadTrio = readonly [BiquadCoeffs, BiquadCoeffs, BiquadCoeffs];

class Lr4ChannelState {
  lpF1: [BiquadState, BiquadState] = [new BiquadState(), new BiquadState()];
  hpF1: [BiquadState, BiquadState] = [new BiquadState(), new BiquadState()];
  apF2: BiquadState = new BiquadState();
  apF0: BiquadState = new BiquadState();
  lpF0: [BiquadState, BiquadState] = [new BiquadState(), new BiquadState()];
  hpF0: [BiquadState, BiquadState] = [new BiquadState(), new BiquadState()];
  lpF2: [BiquadState, BiquadState] = [new BiquadState(), new BiquadState()];
  hpF2: [BiquadState, BiquadState] = [new BiquadState(), new BiquadState()];

  reset(): void {
    this.lpF1[0].reset();
    this.lpF1[1].reset();
    this.hpF1[0].reset();
    this.hpF1[1].reset();
    this.apF2.reset();
    this.apF0.reset();
    this.lpF0[0].reset();
    this.lpF0[1].reset();
    this.hpF0[0].reset();
    this.hpF0[1].reset();
    this.lpF2[0].reset();
    this.lpF2[1].reset();
    this.hpF2[0].reset();
    this.hpF2[1].reset();
  }

  clone(): Lr4ChannelState {
    const st = new Lr4ChannelState();
    st.lpF1 = [this.lpF1[0].clone(), this.lpF1[1].clone()];
    st.hpF1 = [this.hpF1[0].clone(), this.hpF1[1].clone()];
    st.apF2 = this.apF2.clone();
    st.apF0 = this.apF0.clone();
    st.lpF0 = [this.lpF0[0].clone(), this.lpF0[1].clone()];
    st.hpF0 = [this.hpF0[0].clone(), this.hpF0[1].clone()];
    st.lpF2 = [this.lpF2[0].clone(), this.lpF2[1].clone()];
    st.hpF2 = [this.hpF2[0].clone(), this.hpF2[1].clone()];
    return st;
  }

  equals(other: Lr4ChannelState): boolean {
    return (
      this.lpF1[0].equals(other.lpF1[0]) &&
      this.lpF1[1].equals(other.lpF1[1]) &&
      this.hpF1[0].equals(other.hpF1[0]) &&
      this.hpF1[1].equals(other.hpF1[1]) &&
      this.apF2.equals(other.apF2) &&
      this.apF0.equals(other.apF0) &&
      this.lpF0[0].equals(other.lpF0[0]) &&
      this.lpF0[1].equals(other.lpF0[1]) &&
      this.hpF0[0].equals(other.hpF0[0]) &&
      this.hpF0[1].equals(other.hpF0[1]) &&
      this.lpF2[0].equals(other.lpF2[0]) &&
      this.lpF2[1].equals(other.lpF2[1]) &&
      this.hpF2[0].equals(other.hpF2[0]) &&
      this.hpF2[1].equals(other.hpF2[1])
    );
  }

  split4Bands(
    x: number,
    c0: BiquadTrio,
    c1: BiquadTrio,
    c2: BiquadTrio,
    out: Float64Array,
    baseIdx: number,
  ): void {
    const lowMid1 = this.lpF1[0].processTrusted(c1[0], x);
    const lowMidRaw = this.lpF1[1].processTrusted(c1[0], lowMid1);
    const lowMid = this.apF2.processTrusted(c2[2], lowMidRaw);

    const midHigh1 = this.hpF1[0].processTrusted(c1[1], x);
    const midHighRaw = this.hpF1[1].processTrusted(c1[1], midHigh1);
    const midHigh = this.apF0.processTrusted(c0[2], midHighRaw);

    out[baseIdx] = this.lpF0[1].processTrusted(
      c0[0],
      this.lpF0[0].processTrusted(c0[0], lowMid),
    );
    out[baseIdx + 1] = this.hpF0[1].processTrusted(
      c0[1],
      this.hpF0[0].processTrusted(c0[1], lowMid),
    );
    out[baseIdx + 2] = this.lpF2[1].processTrusted(
      c2[0],
      this.lpF2[0].processTrusted(c2[0], midHigh),
    );
    out[baseIdx + 3] = this.hpF2[1].processTrusted(
      c2[1],
      this.hpF2[0].processTrusted(c2[1], midHigh),
    );
  }
}

/** Partial or full options for `BandCompressorConfig`. */
export interface BandCompressorConfigOptions {
  readonly thresholdDb?: number;
  readonly ratio?: number;
  readonly attackMs?: number;
  readonly releaseMs?: number;
  readonly makeupDb?: number;
  readonly kneeDb?: number;
  readonly solo?: boolean;
  readonly bypass?: boolean;
}

const validBandCompressorConfigs = new WeakSet<BandCompressorConfig>();

/** Validated, frozen configuration for one band in `MultibandCompressor`. */
export class BandCompressorConfig {
  readonly thresholdDb: number;
  readonly ratio: number;
  readonly attackMs: number;
  readonly releaseMs: number;
  readonly makeupDb: number;
  readonly kneeDb: number;
  readonly solo: boolean;
  readonly bypass: boolean;

  constructor(options: BandCompressorConfigOptions = {}) {
    const rec = assertPlainRecord(
      options,
      "band",
      "must be a BandCompressorConfig",
      (v) =>
        v instanceof BandCompressorConfig && validBandCompressorConfigs.has(v),
    );
    const rawThresh = readOwnProp(rec, "thresholdDb");
    const rawRatio = readOwnProp(rec, "ratio");
    const rawAtk = readOwnProp(rec, "attackMs");
    const rawRel = readOwnProp(rec, "releaseMs");
    const rawMakeup = readOwnProp(rec, "makeupDb");
    const rawKnee = readOwnProp(rec, "kneeDb");
    const rawSolo = readOwnProp(rec, "solo");
    const rawBypass = readOwnProp(rec, "bypass");

    const solo = rawSolo === undefined ? false : rawSolo;
    const bypass = rawBypass === undefined ? false : rawBypass;
    if (typeof solo !== "boolean" || typeof bypass !== "boolean") {
      throw MasteringError.outOfRange(
        "bands",
        "solo and bypass must be booleans",
      );
    }

    this.thresholdDb = validateRange(
      "threshold_db",
      rawThresh === undefined ? -18.0 : rawThresh,
      MIN_THRESHOLD_DB,
      MAX_THRESHOLD_DB,
    );
    this.ratio = validatePositiveNonzero(
      "ratio",
      rawRatio === undefined ? 3.0 : rawRatio,
      MIN_BAND_RATIO,
      MAX_BAND_RATIO,
    );
    this.attackMs = validatePositiveNonzero(
      "attack_ms",
      rawAtk === undefined ? 10.0 : rawAtk,
      SUBNORMAL_THRESHOLD,
      MAX_ATTACK_MS,
    );
    this.releaseMs = validatePositiveNonzero(
      "release_ms",
      rawRel === undefined ? 100.0 : rawRel,
      SUBNORMAL_THRESHOLD,
      MAX_RELEASE_MS,
    );
    this.makeupDb = validateRange(
      "makeup_db",
      rawMakeup === undefined ? 0.0 : rawMakeup,
      MIN_MAKEUP_DB,
      MAX_MAKEUP_DB,
    );
    this.kneeDb = validateRange(
      "knee_db",
      rawKnee === undefined ? 4.0 : rawKnee,
      0.0,
      MAX_KNEE_DB,
    );
    this.solo = solo;
    this.bypass = bypass;
    Object.freeze(this);
    validBandCompressorConfigs.add(this);
  }
}

/** Partial or full options for `MultibandConfig`. */
export interface MultibandConfigOptions {
  readonly crossoverHz?: readonly [number, number, number] | readonly number[];
  readonly bands?: readonly (
    | BandCompressorConfig
    | BandCompressorConfigOptions
  )[];
  readonly ceilingDb?: number;
  readonly limiterLookaheadMs?: number;
  readonly limiterReleaseMs?: number;
}

const validMultibandConfigs = new WeakSet<MultibandConfig>();

/** Complete frozen configuration for `MultibandCompressor`. */
export class MultibandConfig {
  readonly crossoverHz: readonly [number, number, number];
  readonly bands: readonly [
    BandCompressorConfig,
    BandCompressorConfig,
    BandCompressorConfig,
    BandCompressorConfig,
  ];
  readonly ceilingDb: number;
  readonly limiterLookaheadMs: number;
  readonly limiterReleaseMs: number;

  constructor(options: MultibandConfigOptions = {}) {
    const rec = assertPlainRecord(
      options,
      "config",
      "must be a MultibandConfig",
      (v) => v instanceof MultibandConfig && validMultibandConfigs.has(v),
    );
    const rawXover = readOwnProp(rec, "crossoverHz");
    const rawBands = readOwnProp(rec, "bands");
    const rawCeil = readOwnProp(rec, "ceilingDb");
    const rawLa = readOwnProp(rec, "limiterLookaheadMs");
    const rawRel = readOwnProp(rec, "limiterReleaseMs");

    let xoverTuple: readonly [number, number, number];
    if (rawXover === undefined) {
      xoverTuple = Object.freeze([120.0, 1_000.0, 6_000.0] as const);
    } else {
      const xSnap = snapshotPlainArrayElements(
        rawXover,
        "crossover_hz",
        3,
        "CROSSOVER_HZ",
      );
      if (xSnap.length !== 3) {
        throw MasteringError.shapeMismatch(
          "crossover_hz must have 3 frequencies",
        );
      }
      xoverTuple = Object.freeze([
        validateFinite("crossover_hz", xSnap[0]),
        validateFinite("crossover_hz", xSnap[1]),
        validateFinite("crossover_hz", xSnap[2]),
      ] as const);
    }

    let bandsTuple: readonly [
      BandCompressorConfig,
      BandCompressorConfig,
      BandCompressorConfig,
      BandCompressorConfig,
    ];
    if (rawBands === undefined) {
      bandsTuple = Object.freeze([
        new BandCompressorConfig(),
        new BandCompressorConfig(),
        new BandCompressorConfig(),
        new BandCompressorConfig(),
      ] as const);
    } else {
      if (!isPlainArray(rawBands)) {
        throw MasteringError.shapeMismatch(
          "bands must be a 4-element Array",
        );
      }
      const bSnap = snapshotPlainArrayElements(
        rawBands,
        "bands",
        NUM_MULTIBAND_BANDS,
        "NUM_MULTIBAND_BANDS",
      );
      if (bSnap.length !== NUM_MULTIBAND_BANDS) {
        throw MasteringError.shapeMismatch(
          "bands must have 4 BandCompressorConfig entries",
        );
      }
      const parsed: BandCompressorConfig[] = [];
      for (let i = 0; i < NUM_MULTIBAND_BANDS; i++) {
        const entry = bSnap[i];
        parsed.push(
          entry instanceof BandCompressorConfig &&
            validBandCompressorConfigs.has(entry)
            ? entry
            : new BandCompressorConfig(entry as BandCompressorConfigOptions),
        );
      }
      bandsTuple = Object.freeze([
        parsed[0],
        parsed[1],
        parsed[2],
        parsed[3],
      ] as const);
    }

    this.crossoverHz = xoverTuple;
    this.bands = bandsTuple;
    this.ceilingDb = validateRange(
      "ceiling_db",
      rawCeil === undefined ? 0.0 : rawCeil,
      MIN_CEILING_DB,
      MAX_CEILING_DB,
    );
    this.limiterLookaheadMs = validateRange(
      "limiter_lookahead_ms",
      rawLa === undefined ? 0.0 : rawLa,
      0.0,
      MAX_LIMITER_LOOKAHEAD_MS,
    );
    this.limiterReleaseMs = validatePositiveNonzero(
      "limiter_release_ms",
      rawRel === undefined ? 50.0 : rawRel,
      SUBNORMAL_THRESHOLD,
      MAX_RELEASE_MS,
    );
    Object.freeze(this);
    validMultibandConfigs.add(this);
  }
}

/** Frozen telemetry returned by `MultibandCompressor.processBlock`. */
export class MultibandTelemetry {
  readonly bandMaxGrDb: readonly [number, number, number, number];
  readonly outputPeak: number;
  readonly limiterMinGain: number;

  constructor(
    bandMaxGrDb: readonly [number, number, number, number],
    outputPeak: number,
    limiterMinGain: number,
  ) {
    const snap = snapshotPlainArrayElements(
      bandMaxGrDb,
      "band_max_gr_db",
      NUM_MULTIBAND_BANDS,
      "NUM_MULTIBAND_BANDS",
    );
    if (snap.length !== NUM_MULTIBAND_BANDS) {
      throw MasteringError.shapeMismatch("band_max_gr_db must have 4 entries");
    }
    this.bandMaxGrDb = Object.freeze([
      validateFinite("band_max_gr_db", snap[0]),
      validateFinite("band_max_gr_db", snap[1]),
      validateFinite("band_max_gr_db", snap[2]),
      validateFinite("band_max_gr_db", snap[3]),
    ] as const);
    this.outputPeak = validateFinite("output_peak", outputPeak);
    this.limiterMinGain = validateFinite("limiter_min_gain", limiterMinGain);
    Object.freeze(this);
  }
}

class BandRuntime {
  readonly config: BandCompressorConfig;
  readonly attackCoeff: number;
  readonly releaseCoeff: number;
  readonly makeupLinear: number;
  grDb: number;

  constructor(
    config: BandCompressorConfig,
    attackCoeff: number,
    releaseCoeff: number,
    makeupLinear: number,
    grDb = 0.0,
  ) {
    this.config = config;
    this.attackCoeff = attackCoeff;
    this.releaseCoeff = releaseCoeff;
    this.makeupLinear = makeupLinear;
    this.grDb = grDb;
  }

  clone(): BandRuntime {
    return new BandRuntime(
      this.config,
      this.attackCoeff,
      this.releaseCoeff,
      this.makeupLinear,
      this.grDb,
    );
  }

  equals(other: BandRuntime): boolean {
    return (
      this.config.thresholdDb === other.config.thresholdDb &&
      this.config.ratio === other.config.ratio &&
      this.config.attackMs === other.config.attackMs &&
      this.config.releaseMs === other.config.releaseMs &&
      this.config.makeupDb === other.config.makeupDb &&
      this.config.kneeDb === other.config.kneeDb &&
      this.config.solo === other.config.solo &&
      this.config.bypass === other.config.bypass &&
      this.attackCoeff === other.attackCoeff &&
      this.releaseCoeff === other.releaseCoeff &&
      this.makeupLinear === other.makeupLinear &&
      this.grDb === other.grDb
    );
  }
}

function computeSoftKneeGrDb(
  levelDb: number,
  thresholdDb: number,
  ratio: number,
  kneeDb: number,
): number {
  if (ratio <= 1.0 || levelDb <= MIN_GAIN_DB) {
    return 0.0;
  }
  const halfKnee = 0.5 * kneeDb;
  const slope = 1.0 - 1.0 / ratio;
  const diff = levelDb - thresholdDb;
  let outDb: number;
  if (kneeDb > 0.0 && Math.abs(diff) < halfKnee) {
    const overshoot = diff + halfKnee;
    outDb = levelDb - (slope * (overshoot * overshoot)) / (2.0 * kneeDb);
  } else if (diff > 0.0) {
    outDb = thresholdDb + diff / ratio;
  } else {
    outDb = levelDb;
  }
  return flushDenormalUnchecked(Math.min(0.0, outDb - levelDb));
}

function validateMultibandConfig(
  sr: number,
  config: unknown,
): {
  readonly cleanCfg: MultibandConfig;
  readonly xoverCoeffs: readonly [BiquadTrio, BiquadTrio, BiquadTrio];
  readonly bandRuntimes: BandRuntime[];
} {
  const cleanCfg =
    config instanceof MultibandConfig && validMultibandConfigs.has(config)
      ? config
      : new MultibandConfig(config as MultibandConfigOptions);
  const maxHz = MAX_CROSSOVER_NYQUIST_RATIO * sr;
  const xover = cleanCfg.crossoverHz;
  let prev = 0.0;
  for (let idx = 0; idx < 3; idx++) {
    const f = xover[idx];
    if (f < MIN_CROSSOVER_HZ || f > maxHz) {
      throw MasteringError.outOfRange(
        "crossover_hz",
        `crossover[${idx}]=${f} Hz must be in [${MIN_CROSSOVER_HZ}, ${maxHz}]`,
      );
    }
    if (idx > 0 && f <= prev) {
      throw MasteringError.outOfRange(
        "crossover_hz",
        `crossover_hz must be strictly ascending (${prev} >= ${f})`,
      );
    }
    prev = f;
  }

  const xoverCoeffs: readonly [BiquadTrio, BiquadTrio, BiquadTrio] =
    Object.freeze([
      designButterworthTrio(sr, xover[0]),
      designButterworthTrio(sr, xover[1]),
      designButterworthTrio(sr, xover[2]),
    ] as const);

  const bandRuntimes: BandRuntime[] = [];
  for (let i = 0; i < NUM_MULTIBAND_BANDS; i++) {
    const b = cleanCfg.bands[i];
    bandRuntimes.push(
      new BandRuntime(
        b,
        timeConstantCoeff(b.attackMs, sr),
        timeConstantCoeff(b.releaseMs, sr),
        dbToLinear(b.makeupDb),
        0.0,
      ),
    );
  }
  return { cleanCfg, xoverCoeffs, bandRuntimes };
}

const validMultibandCompressors = new WeakSet<MultibandCompressor>();

/** 4-Band LR4 Multiband Compressor with master 4x true-peak limiter (`AUD05`). */
export class MultibandCompressor {
  private readonly _sampleRateHz: number;
  private readonly _channels: number;
  private _config: MultibandConfig;
  private _xoverCoeffs: readonly [BiquadTrio, BiquadTrio, BiquadTrio];
  private _xoverStates: Lr4ChannelState[];
  private _bands: BandRuntime[];
  private _limiter: LookaheadLimiter;

  constructor(
    sampleRateHz: number,
    channels: number,
    config: MultibandConfig | MultibandConfigOptions = {},
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const validated = validateMultibandConfig(sr, config);
    const limiter = new LookaheadLimiter(
      sr,
      ch,
      new LookaheadLimiterConfig({
        ceilingDb: validated.cleanCfg.ceilingDb,
        lookaheadMs: validated.cleanCfg.limiterLookaheadMs,
        releaseMs: validated.cleanCfg.limiterReleaseMs,
        linkChannels: true,
      }),
    );
    this._sampleRateHz = sr;
    this._channels = ch;
    this._config = validated.cleanCfg;
    this._xoverCoeffs = validated.xoverCoeffs;
    this._xoverStates = [];
    for (let c = 0; c < ch; c++) {
      this._xoverStates.push(new Lr4ChannelState());
    }
    this._bands = validated.bandRuntimes;
    this._limiter = limiter;
    validMultibandCompressors.add(this);
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this._sampleRateHz;
  }

  /** Configured channel count. */
  channels(): number {
    return this._channels;
  }

  /** Current validated, frozen configuration. */
  config(): MultibandConfig {
    return this._config;
  }

  /** Maximum discrete pole radius across all LR4 crossover filters (`< 1.0`). */
  maxCrossoverPoleRadius(): number {
    let maxR = 0.0;
    for (let t = 0; t < this._xoverCoeffs.length; t++) {
      const trio = this._xoverCoeffs[t];
      maxR = Math.max(
        maxR,
        trio[0].maxPoleRadius,
        trio[1].maxPoleRadius,
        trio[2].maxPoleRadius,
      );
    }
    return maxR;
  }

  /** Master safety limiter linear ceiling amplitude. */
  ceilingLinear(): number {
    return this._limiter.ceilingLinear();
  }

  /** Return an independent deep copy of this processor. */
  clone(): MultibandCompressor {
    const copy = new MultibandCompressor(
      this._sampleRateHz,
      this._channels,
      this._config,
    );
    copy._xoverStates = this._xoverStates.map((st) => st.clone());
    copy._bands = this._bands.map((b) => b.clone());
    copy._limiter = this._limiter.clone();
    return copy;
  }

  /** Structural equality comparison. */
  equals(other: unknown): boolean {
    if (
      !(this instanceof MultibandCompressor) ||
      !validMultibandCompressors.has(this) ||
      !(other instanceof MultibandCompressor) ||
      !validMultibandCompressors.has(other)
    ) {
      return false;
    }
    if (
      this._sampleRateHz !== other._sampleRateHz ||
      this._channels !== other._channels ||
      this._config.ceilingDb !== other._config.ceilingDb ||
      this._config.limiterLookaheadMs !== other._config.limiterLookaheadMs ||
      this._config.limiterReleaseMs !== other._config.limiterReleaseMs ||
      !this._limiter.equals(other._limiter)
    ) {
      return false;
    }
    for (let i = 0; i < 3; i++) {
      if (this._config.crossoverHz[i] !== other._config.crossoverHz[i]) {
        return false;
      }
    }
    for (let i = 0; i < NUM_MULTIBAND_BANDS; i++) {
      if (!this._bands[i].equals(other._bands[i])) return false;
    }
    for (let c = 0; c < this._channels; c++) {
      if (!this._xoverStates[c].equals(other._xoverStates[c])) return false;
    }
    return true;
  }

  /** Atomically replace configuration without mutating state on error. */
  setConfig(config: MultibandConfig | MultibandConfigOptions): void {
    const validated = validateMultibandConfig(this._sampleRateHz, config);
    const limCfg = new LookaheadLimiterConfig({
      ceilingDb: validated.cleanCfg.ceilingDb,
      lookaheadMs: validated.cleanCfg.limiterLookaheadMs,
      releaseMs: validated.cleanCfg.limiterReleaseMs,
      linkChannels: true,
    });
    const curLim = this._limiter.config();
    const nextLimiter =
      limCfg.ceilingDb === curLim.ceilingDb &&
      limCfg.lookaheadMs === curLim.lookaheadMs &&
      limCfg.releaseMs === curLim.releaseMs &&
      limCfg.linkChannels === curLim.linkChannels
        ? this._limiter.clone()
        : new LookaheadLimiter(this._sampleRateHz, this._channels, limCfg);

    for (let i = 0; i < NUM_MULTIBAND_BANDS; i++) {
      validated.bandRuntimes[i].grDb = this._bands[i].grDb;
    }
    this._config = validated.cleanCfg;
    this._xoverCoeffs = validated.xoverCoeffs;
    this._bands = validated.bandRuntimes;
    this._limiter = nextLimiter;
  }

  /** Reset crossover states, band envelopes, and master limiter state. */
  reset(): void {
    for (let c = 0; c < this._xoverStates.length; c++) {
      this._xoverStates[c].reset();
    }
    for (let b = 0; b < this._bands.length; b++) {
      this._bands[b].grDb = 0.0;
    }
    this._limiter.reset();
  }

  /** Process planar audio slices in-place with default `WorkBudget`. */
  processBlock(channels: readonly MutableAudioChannel[]): MultibandTelemetry {
    return this.processBlockWithBudget(channels, WorkBudget.defaultMax());
  }

  /** Process planar audio slices in-place against a shared `WorkBudget`. */
  processBlockWithBudget(
    channels: readonly MutableAudioChannel[],
    budget: WorkBudget,
  ): MultibandTelemetry {
    assertWorkBudget(budget);
    const shape = validateMutableBlockShape(this._channels, channels);
    const frames = shape.frames;
    const innerEst =
      BigInt(this._channels) * BigInt(frames) * BigInt(NUM_MULTIBAND_BANDS + 1);
    checkAndChargeBlockBudget(budget, this._channels, frames, innerEst);

    const { staged, originals } = snapshotMutableBlock(
      shape.rawChannels,
      frames,
    );
    const trial = this.clone();
    const tel = trial.processStaged(staged, frames, budget);
    writeBackBlockInplace(shape.rawChannels, staged, originals);

    this._xoverStates = trial._xoverStates;
    this._bands = trial._bands;
    this._limiter = trial._limiter;
    return tel;
  }

  private processStaged(
    channels: readonly Float64Array[],
    frames: number,
    budget: WorkBudget,
  ): MultibandTelemetry {
    let anySolo = false;
    for (let b = 0; b < NUM_MULTIBAND_BANDS; b++) {
      if (this._bands[b].config.solo) {
        anySolo = true;
        break;
      }
    }
    const bandMaxGrDb = new Float64Array(NUM_MULTIBAND_BANDS);
    const numCh = this._channels;
    const c0 = this._xoverCoeffs[0];
    const c1 = this._xoverCoeffs[1];
    const c2 = this._xoverCoeffs[2];
    const perChBands = new Float64Array(numCh * NUM_MULTIBAND_BANDS);
    const perBandGain = new Float64Array(NUM_MULTIBAND_BANDS);

    for (let frame = 0; frame < frames; frame++) {
      for (let ch = 0; ch < numCh; ch++) {
        const x = flushDenormalUnchecked(channels[ch][frame]);
        this._xoverStates[ch].split4Bands(
          x,
          c0,
          c1,
          c2,
          perChBands,
          ch * NUM_MULTIBAND_BANDS,
        );
      }

      for (let bIdx = 0; bIdx < NUM_MULTIBAND_BANDS; bIdx++) {
        budget.charge(numCh);
        const band = this._bands[bIdx];
        if (anySolo && !band.config.solo) {
          perBandGain[bIdx] = 0.0;
          continue;
        }
        if (band.config.bypass) {
          perBandGain[bIdx] = 1.0;
          continue;
        }
        let peak = 0.0;
        for (let ch = 0; ch < numCh; ch++) {
          const a = Math.abs(perChBands[ch * NUM_MULTIBAND_BANDS + bIdx]);
          if (a > peak) peak = a;
        }
        const levelDb = linearToDbFloored(peak);
        const targetGrDb = computeSoftKneeGrDb(
          levelDb,
          band.config.thresholdDb,
          band.config.ratio,
          band.config.kneeDb,
        );
        const coeff =
          targetGrDb < band.grDb ? band.attackCoeff : band.releaseCoeff;
        band.grDb = flushDenormalUnchecked(
          coeff * band.grDb + (1.0 - coeff) * targetGrDb,
        );
        if (band.grDb < bandMaxGrDb[bIdx]) {
          bandMaxGrDb[bIdx] = band.grDb;
        }
        const linGr = dbToLinear(band.grDb);
        const totalGain = linGr * band.makeupLinear;
        if (!Number.isFinite(totalGain)) {
          throw MasteringError.nonFiniteOutput();
        }
        perBandGain[bIdx] = totalGain;
      }

      for (let ch = 0; ch < numCh; ch++) {
        const base = ch * NUM_MULTIBAND_BANDS;
        const acc =
          perChBands[base] * perBandGain[0] +
          perChBands[base + 1] * perBandGain[1] +
          perChBands[base + 2] * perBandGain[2] +
          perChBands[base + 3] * perBandGain[3];
        if (!Number.isFinite(acc)) {
          throw MasteringError.nonFiniteOutput();
        }
        channels[ch][frame] = flushDenormalUnchecked(acc);
      }
    }

    let outputPeak = 0.0;
    let limiterMinGain = 1.0;
    let offset = 0;
    while (offset < frames) {
      const chunkLen = Math.min(frames - offset, LIMITER_CHUNK_FRAMES);
      const limTel = this._limiter.processStaged(
        channels,
        chunkLen,
        budget,
        offset,
      );
      if (limTel.outputPeak > outputPeak) outputPeak = limTel.outputPeak;
      if (limTel.minGainApplied < limiterMinGain) {
        limiterMinGain = limTel.minGainApplied;
      }
      offset += chunkLen;
    }

    for (let ch = 0; ch < numCh; ch++) {
      const buf = channels[ch];
      for (let i = 0; i < frames; i++) {
        buf[i] = canonicalizeSample(buf[i]);
      }
    }

    return new MultibandTelemetry(
      [bandMaxGrDb[0], bandMaxGrDb[1], bandMaxGrDb[2], bandMaxGrDb[3]],
      flushDenormalUnchecked(outputPeak),
      flushDenormalUnchecked(limiterMinGain),
    );
  }
}
