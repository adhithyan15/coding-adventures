/**
 * Brickwall Lookahead True-Peak Limiter (`DAW05`).
 *
 * ## Literate Design Overview
 *
 * Enforces strict ceiling compliance across both exact samples and 4x polyphase
 * interpolated inter-sample peaks (`post.truePeak <= ceilingLinear + 1e-9`):
 *
 * ```
 *   x[n] ─► [4x polyphase true-peak] ─► reqGain = min(1, ceiling / tp) ─► [monotonic deque min]
 *        │                                                                      │
 *        └─► [lookahead delay line (0..=50 ms)] ──► u[n] * clamp_gain ◄── [envelope + closed-form clamp]
 * ```
 *
 * 1. **Lookahead 4x True-Peak Detector**: Evaluates incoming 4-tap polyphase
 *    windows and maintains a bounded monotonic `RingDeque` sliding-window minimum
 *    of required gain over `lookaheadFrames` (`lookaheadMs in [0.0, 50.0]`).
 * 2. **Envelope Follower**: Tracks downward immediately to stay `<= targetGain`
 *    and recovers exponentially according to `releaseMs`.
 * 3. **Closed-Form Per-Frame Ceiling Enforcement**: Solves `|a + b * g| <= ceiling`
 *    across all 3 fractional polyphase rows and all boundary windows (`[h0, h1, h2, y]`,
 *    `[h1, h2, y, 0]`, `[h2, y, 0, 0]`, and block-start `[0, h2, y, 0]` /
 *    `[0, h1, h2, y]`), eliminating inter-sample overshoot escapes.
 */

import {
  MAX_CEILING_DB,
  MAX_CHANNELS,
  MAX_LOOKAHEAD_MS,
  MAX_RELEASE_MS,
  MIN_CEILING_DB,
  OutOfRangeError,
  TRUE_PEAK_PHASES,
  dbToLinear,
  evalPolyphaseWindowSaturating,
  flushDenormalUnchecked,
  msToSamples,
  readOwn,
  timeConstantCoeff,
  validateBoolean,
  validateChannels,
  validateConfigObject,
  validateMutableAudioBlock,
  validateRange,
  validateSampleRate,
} from "./error.js";

/** Configuration for `LookaheadLimiter`. */
export interface LookaheadLimiterConfig {
  /** Brickwall ceiling in dBFS (`[-60.0, 0.0]`, e.g. `-1.0` dBTP). */
  ceilingDb: number;
  /** Lookahead delay in milliseconds (`0.0..=50.0`). */
  lookaheadMs: number;
  /** Gain-recovery release time constant in milliseconds (`0.0..=10000.0`). */
  releaseMs: number;
  /** Link gain reduction across channels (`true` preserves stereo image). */
  linkChannels: boolean;
}

/** Return a fresh default `LookaheadLimiterConfig`. */
export function defaultLookaheadLimiterConfig(): LookaheadLimiterConfig {
  return {
    ceilingDb: -1.0,
    lookaheadMs: 5.0,
    releaseMs: 50.0,
    linkChannels: true,
  };
}

/** Telemetry returned by `LookaheadLimiter.processBlock`. */
export interface LimiterTelemetry {
  /** Maximum 4x true-peak amplitude observed on the input block. */
  readonly inputTruePeak: number;
  /** Maximum sample amplitude emitted at the output (`<= ceilingLinear`). */
  readonly outputPeak: number;
  /** Minimum linear gain applied during the block (`<= 1.0`). */
  readonly minGainApplied: number;
  /** Number of samples constrained below unity gain. */
  readonly limitedSamples: number;
}

/**
 * Bounded O(1)-per-operation circular deque for monotonic sliding-window minimum.
 * Avoids JS `Array.shift()` O(N) penalties and zero-allocates during `processBlock`.
 */
class RingDeque {
  readonly #cap: number;
  readonly #idxBuf: Float64Array;
  readonly #gainBuf: Float64Array;
  #head = 0;
  #len = 0;

  constructor(cap: number) {
    this.#cap = Math.max(2, cap);
    this.#idxBuf = new Float64Array(this.#cap);
    this.#gainBuf = new Float64Array(this.#cap);
  }

  get isEmpty(): boolean {
    return this.#len === 0;
  }

  frontIdx(): number {
    return this.#idxBuf[this.#head];
  }

  frontGain(): number {
    return this.#gainBuf[this.#head];
  }

  backGain(): number {
    const pos = (this.#head + this.#len - 1) % this.#cap;
    return this.#gainBuf[pos];
  }

  pushBack(sampleIdx: number, gain: number): void {
    const pos = (this.#head + this.#len) % this.#cap;
    this.#idxBuf[pos] = sampleIdx;
    this.#gainBuf[pos] = gain;
    this.#len += 1;
  }

  popBack(): void {
    if (this.#len > 0) {
      this.#len -= 1;
    }
  }

  popFront(): void {
    if (this.#len > 0) {
      this.#head = (this.#head + 1) % this.#cap;
      this.#len -= 1;
    }
  }

  clear(): void {
    this.#head = 0;
    this.#len = 0;
  }

  clone(): RingDeque {
    const copy = new RingDeque(this.#cap);
    copy.#idxBuf.set(this.#idxBuf);
    copy.#gainBuf.set(this.#gainBuf);
    copy.#head = this.#head;
    copy.#len = this.#len;
    return copy;
  }
}

interface ValidatedLimiter {
  config: LookaheadLimiterConfig;
  ceilingLinear: number;
  lookaheadFrames: number;
  releaseCoeff: number;
}

function validateLimiterConfig(
  sampleRateHz: number,
  rawConfig: unknown,
): ValidatedLimiter {
  validateConfigObject("LookaheadLimiterConfig", rawConfig);
  const cfg = rawConfig as object;

  const ceilingDb = validateRange(
    "ceiling_db",
    readOwn(cfg, "ceilingDb"),
    MIN_CEILING_DB,
    MAX_CEILING_DB,
  );
  const lookaheadMs = validateRange(
    "lookahead_ms",
    readOwn(cfg, "lookaheadMs"),
    0.0,
    MAX_LOOKAHEAD_MS,
  );
  const releaseMs = validateRange(
    "release_ms",
    readOwn(cfg, "releaseMs"),
    0.0,
    MAX_RELEASE_MS,
  );
  const linkChannels = validateBoolean("link_channels", readOwn(cfg, "linkChannels"));

  const ceilingLinear = dbToLinear(ceilingDb);
  if (!(0.0 < ceilingLinear && ceilingLinear <= 1.0)) {
    throw new OutOfRangeError(
      "ceiling_db",
      `linear ceiling ${ceilingLinear} out of (0.0, 1.0]`,
    );
  }
  const lookaheadFrames = msToSamples("lookahead_ms", lookaheadMs, MAX_LOOKAHEAD_MS, sampleRateHz);
  const releaseCoeff = timeConstantCoeff(releaseMs, sampleRateHz);

  return {
    config: {
      ceilingDb,
      lookaheadMs,
      releaseMs,
      linkChannels,
    },
    ceilingLinear,
    lookaheadFrames,
    releaseCoeff,
  };
}

function clamp01(x: number): number {
  if (x <= 0.0) return 0.0;
  if (x >= 1.0) return 1.0;
  return x;
}

function clampRange(x: number, lo: number, hi: number): number {
  if (x <= lo) return lo;
  if (x >= hi) return hi;
  return x;
}

function pushSlidingMin(
  window: RingDeque,
  sampleIdx: number,
  lookaheadFrames: number,
  reqGain: number,
): number {
  if (lookaheadFrames === 0) {
    return reqGain;
  }
  while (!window.isEmpty && window.backGain() >= reqGain) {
    window.popBack();
  }
  window.pushBack(sampleIdx, reqGain);
  const start = Math.max(0, sampleIdx - lookaheadFrames);
  while (!window.isEmpty && window.frontIdx() < start) {
    window.popFront();
  }
  return window.isEmpty ? 1.0 : window.frontGain();
}

function updateLimiterEnvelope(
  envelopes: Float64Array,
  slot: number,
  targetGain: number,
  releaseCoeff: number,
): number {
  let env = envelopes[slot];
  if (targetGain <= env) {
    // Immediate attack clamping ensures envelope never exceeds lookahead minimum.
    env = targetGain;
  } else {
    env = Math.min(targetGain + releaseCoeff * (env - targetGain), 1.0);
  }
  env = clamp01(env);
  envelopes[slot] = env;
  return env;
}

/** Closed-form maximum `g in [0.0, 1.0]` such that `|a + b * g| <= ceiling`. */
function constrainTruePeakGain(a: number, b: number, ceiling: number): number {
  if (b === 0.0) {
    return 1.0;
  }
  if (Math.abs(a) > ceiling) {
    return 0.0;
  }
  const raw = b > 0.0 ? (ceiling - a) / b : (-ceiling - a) / b;
  return Number.isFinite(raw) ? clamp01(raw) : 1.0;
}

/**
 * Closed-form maximum gain `g in [0.0, initialGain]` guaranteeing `|u * g| <= ceiling`
 * and every active 4x polyphase FIR tap remains `<= ceiling`.
 */
function closedFormChannelGain(
  u: number,
  h0: number,
  h1: number,
  h2: number,
  ceiling: number,
  frameIdx: number,
  initialGain: number,
): number {
  const absU = Math.abs(u);
  if (absU === 0.0) {
    return initialGain;
  }
  let g = Math.min(initialGain, clamp01(ceiling / absU));
  for (let p = 0; p < 3; p++) {
    const coeffs = TRUE_PEAK_PHASES[p];
    // [h0, h1, h2, y]
    g = Math.min(
      g,
      constrainTruePeakGain(coeffs[0] * h0 + coeffs[1] * h1 + coeffs[2] * h2, coeffs[3] * u, ceiling),
    );
    // [h1, h2, y, 0.0]
    g = Math.min(
      g,
      constrainTruePeakGain(coeffs[0] * h1 + coeffs[1] * h2, coeffs[2] * u, ceiling),
    );
    // [h2, y, 0.0, 0.0]
    g = Math.min(g, constrainTruePeakGain(coeffs[0] * h2, coeffs[1] * u, ceiling));
    if (frameIdx === 1) {
      // [0.0, h2, y, 0.0]
      g = Math.min(g, constrainTruePeakGain(coeffs[1] * h2, coeffs[2] * u, ceiling));
    } else if (frameIdx === 2) {
      // [0.0, h1, h2, y]
      g = Math.min(
        g,
        constrainTruePeakGain(coeffs[1] * h1 + coeffs[2] * h2, coeffs[3] * u, ceiling),
      );
    }
  }
  return clamp01(g);
}

/**
 * Brickwall Lookahead True-Peak Limiter (`DAW05`).
 */
export class LookaheadLimiter {
  readonly #sampleRateHz: number;
  readonly #channels: number;
  readonly #config: LookaheadLimiterConfig;
  readonly #ceilingLinear: number;
  readonly #lookaheadFrames: number;
  readonly #releaseCoeff: number;
  #delayLines: Float64Array[];
  #delayPos: number;
  #inTpHist: Float64Array[];
  #outTpHist: Float64Array[];
  #gainWindows: RingDeque[];
  #gainEnvelopes: Float64Array;
  #sampleCounter: number;

  /**
   * Construct a validated `LookaheadLimiter` for `channels` at `sampleRateHz`.
   */
  constructor(
    sampleRateHz: number,
    channels: number,
    config: LookaheadLimiterConfig = defaultLookaheadLimiterConfig(),
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const validated = validateLimiterConfig(sr, config);

    this.#sampleRateHz = sr;
    this.#channels = ch;
    this.#config = validated.config;
    this.#ceilingLinear = validated.ceilingLinear;
    this.#lookaheadFrames = validated.lookaheadFrames;
    this.#releaseCoeff = validated.releaseCoeff;
    this.#delayLines =
      validated.lookaheadFrames > 0
        ? Array.from({ length: ch }, () => new Float64Array(validated.lookaheadFrames))
        : [];
    this.#delayPos = 0;
    this.#inTpHist = Array.from({ length: ch }, () => new Float64Array(3));
    this.#outTpHist = Array.from({ length: ch }, () => new Float64Array(3));

    const windowSlots = validated.config.linkChannels ? 1 : ch;
    const cap = validated.lookaheadFrames + 2;
    this.#gainWindows = Array.from({ length: windowSlots }, () => new RingDeque(cap));
    this.#gainEnvelopes = new Float64Array(windowSlots);
    this.#gainEnvelopes.fill(1.0);
    this.#sampleCounter = 0;
  }

  /** Configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Configured channel count. */
  get channels(): number {
    return this.#channels;
  }

  /** Linear ceiling amplitude (`10^(ceilingDb / 20)` in `(0.0, 1.0]`). */
  get ceilingLinear(): number {
    return this.#ceilingLinear;
  }

  /** Lookahead delay in sample frames. */
  get lookaheadFrames(): number {
    return this.#lookaheadFrames;
  }

  /** Current validated configuration copy. */
  get config(): LookaheadLimiterConfig {
    return { ...this.#config };
  }

  /** Reset delay lines, history taps, and gain envelopes without reallocating. */
  reset(): void {
    for (let c = 0; c < this.#delayLines.length; c++) {
      this.#delayLines[c].fill(0.0);
    }
    this.#delayPos = 0;
    for (let c = 0; c < this.#inTpHist.length; c++) {
      this.#inTpHist[c].fill(0.0);
      this.#outTpHist[c].fill(0.0);
    }
    for (let w = 0; w < this.#gainWindows.length; w++) {
      this.#gainWindows[w].clear();
    }
    this.#gainEnvelopes.fill(1.0);
    this.#sampleCounter = 0;
  }

  /** Deep-clone this `LookaheadLimiter` including delay lines, FIR history, and envelopes. */
  clone(): LookaheadLimiter {
    const copy = new LookaheadLimiter(this.#sampleRateHz, this.#channels, this.#config);
    copy.#delayLines = this.#delayLines.map((line) => new Float64Array(line));
    copy.#delayPos = this.#delayPos;
    copy.#inTpHist = this.#inTpHist.map((h) => new Float64Array(h));
    copy.#outTpHist = this.#outTpHist.map((h) => new Float64Array(h));
    copy.#gainWindows = this.#gainWindows.map((w) => w.clone());
    copy.#gainEnvelopes.set(this.#gainEnvelopes);
    copy.#sampleCounter = this.#sampleCounter;
    return copy;
  }

  /**
   * Process `channels` in-place through the brickwall true-peak limiter.
   *
   * Transactional on error: validates channel count, aliasing, equal frame lengths
   * (`<= MAX_BLOCK_FRAMES`), and finiteness of every sample, committing state
   * and outputs only after all frames succeed.
   */
  processBlock(channels: Float64Array[]): LimiterTelemetry {
    const frames = validateMutableAudioBlock(this.#channels, channels);
    const trial = this.clone();
    const stagedOut: Float64Array[] = [];
    for (let c = 0; c < this.#channels; c++) {
      stagedOut.push(new Float64Array(channels[c]));
    }
    const tel = trial.#processBlockStaged(stagedOut, frames);
    this.#delayLines = trial.#delayLines;
    this.#delayPos = trial.#delayPos;
    this.#inTpHist = trial.#inTpHist;
    this.#outTpHist = trial.#outTpHist;
    this.#gainWindows = trial.#gainWindows;
    this.#gainEnvelopes.set(trial.#gainEnvelopes);
    this.#sampleCounter = trial.#sampleCounter;
    for (let c = 0; c < this.#channels; c++) {
      channels[c].set(stagedOut[c]);
    }
    return tel;
  }

  #processBlockStaged(channels: Float64Array[], frames: number): LimiterTelemetry {
    let inputTruePeak = 0.0;
    let outputPeak = 0.0;
    let minGainApplied = 1.0;
    let limitedSamples = 0;
    const ceiling = this.#ceilingLinear;
    const numCh = this.#channels;
    const chTp = new Float64Array(MAX_CHANNELS);
    const outSamples = new Float64Array(MAX_CHANNELS);

    for (let f = 0; f < frames; f++) {
      let frameTp = 0.0;

      for (let ch = 0; ch < numCh; ch++) {
        const hist = this.#inTpHist[ch];
        const s = flushDenormalUnchecked(channels[ch][f]);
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
        if (tp > frameTp) {
          frameTp = tp;
        }
      }

      if (frameTp > inputTruePeak) {
        inputTruePeak = frameTp;
      }

      // Pull delayed samples and push new samples into delay line.
      for (let ch = 0; ch < numCh; ch++) {
        const inS = flushDenormalUnchecked(channels[ch][f]);
        if (this.#lookaheadFrames > 0) {
          const line = this.#delayLines[ch];
          const delayed = line[this.#delayPos | 0];
          line[this.#delayPos | 0] = inS;
          outSamples[ch] = delayed;
        } else {
          outSamples[ch] = inS;
        }
      }

      if (this.#config.linkChannels) {
        const reqGain = frameTp > ceiling ? clamp01(ceiling / frameTp) : 1.0;
        const targetGain = pushSlidingMin(
          this.#gainWindows[0],
          this.#sampleCounter,
          this.#lookaheadFrames,
          reqGain,
        );
        const env = updateLimiterEnvelope(
          this.#gainEnvelopes,
          0,
          targetGain,
          this.#releaseCoeff,
        );

        let gFrame = env;
        for (let ch = 0; ch < numCh; ch++) {
          const oh = this.#outTpHist[ch];
          gFrame = Math.min(
            gFrame,
            closedFormChannelGain(outSamples[ch], oh[0], oh[1], oh[2], ceiling, f, gFrame),
          );
        }
        gFrame = clamp01(gFrame);
        if (gFrame < minGainApplied) {
          minGainApplied = gFrame;
        }

        for (let ch = 0; ch < numCh; ch++) {
          const u = outSamples[ch];
          if (gFrame < 1.0 && Math.abs(u) > 0.0) {
            limitedSamples += 1;
          }
          const scaled = clampRange(u * gFrame, -ceiling, ceiling);
          const clean = flushDenormalUnchecked(scaled);
          channels[ch][f] = clean;
          const oh = this.#outTpHist[ch];
          oh[0] = oh[1];
          oh[1] = oh[2];
          oh[2] = clean;
          const a = Math.abs(clean);
          if (a > outputPeak) {
            outputPeak = a;
          }
        }
      } else {
        for (let ch = 0; ch < numCh; ch++) {
          const u = outSamples[ch];
          const reqGain = chTp[ch] > ceiling ? clamp01(ceiling / chTp[ch]) : 1.0;
          const targetGain = pushSlidingMin(
            this.#gainWindows[ch],
            this.#sampleCounter,
            this.#lookaheadFrames,
            reqGain,
          );
          const env = updateLimiterEnvelope(
            this.#gainEnvelopes,
            ch,
            targetGain,
            this.#releaseCoeff,
          );
          const oh = this.#outTpHist[ch];
          const gCh = clamp01(
            closedFormChannelGain(u, oh[0], oh[1], oh[2], ceiling, f, env),
          );
          if (gCh < minGainApplied) {
            minGainApplied = gCh;
          }
          if (gCh < 1.0 && Math.abs(u) > 0.0) {
            limitedSamples += 1;
          }
          const scaled = clampRange(u * gCh, -ceiling, ceiling);
          const clean = flushDenormalUnchecked(scaled);
          channels[ch][f] = clean;
          oh[0] = oh[1];
          oh[1] = oh[2];
          oh[2] = clean;
          const a = Math.abs(clean);
          if (a > outputPeak) {
            outputPeak = a;
          }
        }
      }

      if (this.#lookaheadFrames > 0) {
        this.#delayPos = (this.#delayPos + 1) % this.#lookaheadFrames;
      }
      if (this.#sampleCounter < Number.MAX_SAFE_INTEGER) {
        this.#sampleCounter += 1;
      }
    }

    return Object.freeze({
      inputTruePeak: flushDenormalUnchecked(inputTruePeak),
      outputPeak: flushDenormalUnchecked(outputPeak),
      minGainApplied: flushDenormalUnchecked(minGainApplied),
      limitedSamples,
    });
  }
}
