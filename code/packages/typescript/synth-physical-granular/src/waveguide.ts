/**
 * Extended Karplus-Strong plucked-string and bidirectional digital waveguide
 * physical models (`SYN03`).
 *
 * Both models provide:
 * - Selectable fractional delay tuning: 1st-order `ThiranAllpass` (exact
 *   sample-by-sample Lyapunov energy passivity) or 4-point centered
 *   `LagrangeCubic` (smooth *meend* pitch glides).
 * - Bridge 1-pole lowpass damping with strict `|g| < 1.0` (`MAX_BRIDGE_GAIN = 0.999_999`)
 *   and proved passive energy decay via `totalEnergySq()`.
 * - Pick-position comb filtering (`pickPosition in 0.0..=1.0`).
 * - Continuous pitch-bend / *meend* frequency glides (`setFrequency`,
 *   `setPitchBendSemitones`, and per-sample `processBlockWithFreq`).
 * - Strict transactional `processBlock` atomicity and FTZ (`1e-30`).
 */

import {
  RingDelayLine,
  ScaledSqAccum,
  SplitMix64,
  StagedDelayView,
  float64BuffersAlias,
  flushCoeff,
  lowpassPoleFromHz,
  readOwn,
  validateBlockFrames,
  validateFloat64Buffer,
  validatePlainObject,
  validateSeedU64,
  validateSliceFinite,
} from "./_internal.js";
import {
  CheckedOverflowError,
  InvalidInputError,
  LimitExceededError,
  MAX_GLIDE_MS,
  MAX_PLUCK_AMPLITUDE,
  MAX_STRING_DELAY_SAMPLES,
  NYQUIST_GUARD_RATIO,
  NonFiniteOutputError,
  OutOfRangeError,
  ShapeMismatchError,
  flushDenormal,
  msToSamplesChecked,
  safeFormatValue,
  validateBridgeGain,
  validateNyquistFreq,
  validateRange,
  validateSampleRate,
} from "./error.js";

const TWO_PI = 2.0 * Math.PI;
const MAX_SEMITONE_BEND = 48.0;

/** Fractional delay interpolation/filtering mode for string waveguides. */
export const FractionalDelayMode = Object.freeze({
  /**
   * 1st-order Thiran allpass filter (`|c| <= 1/3 < 1`), guaranteeing exact
   * sample-by-sample Lyapunov energy passivity at fixed frequency.
   */
  ThiranAllpass: "ThiranAllpass",
  /**
   * 4-point centered cubic Lagrange interpolation, optimized for artifact-free
   * continuous *meend* / pitch-bend glides across integer delay boundaries.
   */
  LagrangeCubic: "LagrangeCubic",
} as const);

export type FractionalDelayMode = (typeof FractionalDelayMode)[keyof typeof FractionalDelayMode];

const VALID_FRACTIONAL_MODES = new Set<string>(Object.values(FractionalDelayMode));

/** Configuration for `KarplusStrongString`. */
export interface KarplusStrongConfig {
  /** Fundamental pitch in Hertz (`minFrequencyHz <= f < 0.495 * sampleRateHz`). */
  frequencyHz: number;
  /** Optional lower pitch bound for delay-line allocation during pitch bends. */
  minFrequencyHz?: number | null;
  /** Bridge loop damping gain (`|dampingGain| < 1.0`). */
  dampingGain: number;
  /** Normalized bridge brightness (`0.0` = dark lowpass, `1.0` = bright/unfiltered). */
  brightness: number;
  /** Optional explicit 1-pole bridge lowpass cutoff in Hz (`< 0.495 * sampleRateHz`). */
  bridgeCutoffHz?: number | null;
  /** Normalized pluck/pick position (`0.0..=1.0`), shaping comb notches. */
  pickPosition: number;
  /** Fractional delay tuning mode (`ThiranAllpass` or `LagrangeCubic`). */
  fractionalMode: FractionalDelayMode;
  /** Default portamento / *meend* glide duration in milliseconds (`0.0..=10_000.0`). */
  glideMs: number;
}

/** Return a fresh default `KarplusStrongConfig`. */
export function defaultKarplusStrongConfig(): KarplusStrongConfig {
  return {
    frequencyHz: 220.0,
    minFrequencyHz: null,
    dampingGain: 0.996,
    brightness: 0.5,
    bridgeCutoffHz: null,
    pickPosition: 0.25,
    fractionalMode: FractionalDelayMode.ThiranAllpass,
    glideMs: 0.0,
  };
}

/** Configuration for `BidirectionalWaveguide`. */
export interface BidirectionalWaveguideConfig {
  /** Fundamental pitch in Hertz (`minFrequencyHz <= f < 0.495 * sampleRateHz`). */
  frequencyHz: number;
  /** Optional lower pitch bound for delay-line allocation during pitch bends. */
  minFrequencyHz?: number | null;
  /** Bridge reflection damping gain (`|bridgeDampingGain| < 1.0`). */
  bridgeDampingGain: number;
  /** Nut reflection gain (`|nutReflectionGain| <= 1.0`, default `-1.0` rigid clamp). */
  nutReflectionGain: number;
  /** Normalized bridge brightness (`0.0..=1.0`). */
  brightness: number;
  /** Optional explicit 1-pole bridge lowpass cutoff in Hz (`< 0.495 * sampleRateHz`). */
  bridgeCutoffHz?: number | null;
  /** Normalized pluck/excitation position along the waveguide (`0.0..=1.0`). */
  pickPosition: number;
  /** Normalized pickup observation position along the waveguide (`0.0..=1.0`). */
  pickupPosition: number;
  /** Fractional delay tuning mode (`ThiranAllpass` or `LagrangeCubic`). */
  fractionalMode: FractionalDelayMode;
  /** Default portamento / *meend* glide duration in milliseconds (`0.0..=10_000.0`). */
  glideMs: number;
}

/** Return a fresh default `BidirectionalWaveguideConfig`. */
export function defaultBidirectionalWaveguideConfig(): BidirectionalWaveguideConfig {
  return {
    frequencyHz: 220.0,
    minFrequencyHz: null,
    bridgeDampingGain: 0.995,
    nutReflectionGain: -1.0,
    brightness: 0.6,
    bridgeCutoffHz: null,
    pickPosition: 0.25,
    pickupPosition: 0.15,
    fractionalMode: FractionalDelayMode.ThiranAllpass,
    glideMs: 0.0,
  };
}

interface TuningState {
  activeIntDelay: number;
  fracDelay: number;
  thiranC: number;
  totalDelaySamples: number;
}

interface BiTuningState {
  rightInt: number;
  leftInt: number;
  leftFrac: number;
  dTarget: number;
  thiranC: number;
  totalDelaySamples: number;
}

function validateFractionalMode(rawMode: unknown): FractionalDelayMode {
  if (typeof rawMode !== "string" || !VALID_FRACTIONAL_MODES.has(rawMode)) {
    throw new InvalidInputError(`invalid FractionalDelayMode: ${safeFormatValue(rawMode)}`);
  }
  return rawMode as FractionalDelayMode;
}

function resolveMinFreq(
  sampleRateHz: number,
  initialFreqHz: unknown,
  minFrequencyHz: unknown,
): { minFreq: number; maxDelaySamples: number; validatedFreqHz: number } {
  const hardFloor = Math.max(sampleRateHz / MAX_STRING_DELAY_SAMPLES, 1.0e-5);
  const maxHz = NYQUIST_GUARD_RATIO * sampleRateHz;
  const freq = validateNyquistFreq("frequency_hz", initialFreqHz, sampleRateHz, hardFloor);

  let minFreq: number;
  if (minFrequencyHz !== null && minFrequencyHz !== undefined) {
    const minF = validateNyquistFreq("min_frequency_hz", minFrequencyHz, sampleRateHz, hardFloor);
    if (minF > freq) {
      throw new OutOfRangeError(
        "min_frequency_hz",
        `${minF} must be <= frequency_hz (${freq})`,
      );
    }
    minFreq = minF;
  } else {
    const candidate = Math.max(
      Math.min(10.0, freq * 0.5, 0.25 * sampleRateHz),
      hardFloor,
    );
    minFreq = Math.min(candidate, maxHz * 0.99);
  }

  const rawMax = Math.ceil(sampleRateHz / minFreq);
  if (!Number.isFinite(rawMax) || !Number.isSafeInteger(rawMax)) {
    throw new CheckedOverflowError("max_delay_samples");
  }
  const maxDelaySamples = Math.max(rawMax, 4);
  if (maxDelaySamples > MAX_STRING_DELAY_SAMPLES) {
    throw new LimitExceededError(
      "MAX_STRING_DELAY_SAMPLES",
      maxDelaySamples,
      MAX_STRING_DELAY_SAMPLES,
    );
  }
  return { minFreq, maxDelaySamples, validatedFreqHz: freq };
}

function resolveLowpassPole(
  sampleRateHz: number,
  brightness: unknown,
  bridgeCutoffHz: unknown,
): number {
  const bright = validateRange("brightness", brightness, 0.0, 1.0);
  if (bridgeCutoffHz !== null && bridgeCutoffHz !== undefined) {
    const minHz = Math.max(1.0e-6 * sampleRateHz, 1.0e-4);
    const hz = validateNyquistFreq("bridge_cutoff_hz", bridgeCutoffHz, sampleRateHz, minHz);
    return lowpassPoleFromHz(hz, sampleRateHz);
  }
  return flushCoeff((1.0 - bright) * 0.90);
}

function computeLpGroupDelay(freqHz: number, sampleRateHz: number, lpPole: number): number {
  const omega = (TWO_PI * freqHz) / sampleRateHz;
  if (lpPole > 0.0 && omega > 1.0e-9) {
    const phase = Math.atan2(lpPole * Math.sin(omega), 1.0 - lpPole * Math.cos(omega));
    return Math.max(phase / omega, 0.0);
  }
  if (lpPole > 0.0) {
    return lpPole / (1.0 - lpPole);
  }
  return 0.0;
}

function computeKsTuning(
  sampleRateHz: number,
  freqHz: number,
  lpPole: number,
  maxDelaySamples: number,
): TuningState {
  const period = sampleRateHz / freqHz;
  const dLp = computeLpGroupDelay(freqHz, sampleRateHz, lpPole);
  const dTarget = Math.max(1.5, Math.min(maxDelaySamples, period - dLp));
  const dInt = Math.max(1, Math.min(maxDelaySamples, Math.floor(dTarget - 0.5)));
  const delta = Math.max(0.5, Math.min(1.5, dTarget - dInt));
  const thiranC = flushCoeff((1.0 - delta) / (1.0 + delta));
  return {
    activeIntDelay: dInt,
    fracDelay: dTarget,
    thiranC,
    totalDelaySamples: period,
  };
}

function computeBiTuning(
  sampleRateHz: number,
  freqHz: number,
  lpPole: number,
  maxHalfDelay: number,
): BiTuningState {
  const period = sampleRateHz / freqHz;
  const dLp = computeLpGroupDelay(freqHz, sampleRateHz, lpPole);
  const dTarget = Math.max(1.5, Math.min(maxHalfDelay * 2, period - dLp));
  const rightInt = Math.max(1, Math.min(maxHalfDelay, Math.floor(dTarget * 0.5)));
  const leftTotal = Math.max(0.5, Math.min(maxHalfDelay, dTarget - rightInt));
  const leftInt = leftTotal >= 1.5 ? Math.min(maxHalfDelay, Math.floor(leftTotal - 0.5)) : 0;
  const delta = Math.max(0.5, Math.min(1.5, leftTotal - leftInt));
  const thiranC = flushCoeff((1.0 - delta) / (1.0 + delta));
  return {
    rightInt,
    leftInt,
    leftFrac: leftTotal,
    dTarget,
    thiranC,
    totalDelaySamples: period,
  };
}

function buildCombPluckBurst(
  len: number,
  amplitude: number,
  pickPosition: number,
  delaySamples: number,
  seed: bigint,
): Float64Array {
  const n = Math.max(len, 2);
  const rng = new SplitMix64(seed);
  const raw = new Float64Array(n);
  let sum = 0.0;
  for (let i = 0; i < n; i++) {
    const v = rng.nextBipolar();
    raw[i] = v;
    sum += v;
  }
  const mean = sum / n;
  for (let i = 0; i < n; i++) {
    raw[i] -= mean;
  }

  const pickDelay = Math.min(Math.round(pickPosition * delaySamples), n);
  const out = new Float64Array(n);
  for (let i = 0; i < n; i++) {
    const combed =
      pickDelay > 0 && pickDelay < n
        ? 0.5 * (raw[i] - raw[(i + n - pickDelay) % n])
        : raw[i];
    out[i] = flushCoeff(combed * amplitude);
  }
  return out;
}

function validateOptionalExcitation(
  excitation: Float64Array | null | undefined,
  frames: number,
  output: Float64Array,
): Float64Array | null {
  if (excitation === null || excitation === undefined) {
    return null;
  }
  const exc = validateFloat64Buffer("excitation", excitation);
  if (exc.length !== frames) {
    throw new ShapeMismatchError(`excitation len ${exc.length} != output len ${frames}`);
  }
  if (frames > 0 && float64BuffersAlias(exc, output)) {
    throw new ShapeMismatchError("excitation and output buffers must not alias or overlap");
  }
  validateSliceFinite("excitation", exc);
  return exc;
}

/** Extended Karplus-Strong plucked-string physical model (`SYN03`). */
export class KarplusStrongString {
  readonly #sampleRateHz: number;
  readonly #minFrequencyHz: number;
  #currentFreqHz: number;
  #targetFreqHz: number;
  #glideRatio: number;
  #glideRemaining: number;
  #dampingGain: number;
  #lpPole: number;
  #pickPosition: number;
  readonly #fractionalMode: FractionalDelayMode;
  #delay: RingDelayLine;
  #tuning: TuningState;
  #apState = 0.0;
  #lpState = 0.0;
  #pickHistory: RingDelayLine;

  /** Construct a `KarplusStrongString` at `sampleRateHz`. */
  constructor(sampleRateHz: number, config: KarplusStrongConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validatePlainObject("KarplusStrongConfig", config);
    const { minFreq, maxDelaySamples, validatedFreqHz } = resolveMinFreq(
      sr,
      readOwn(cfg, "frequencyHz"),
      readOwn(cfg, "minFrequencyHz"),
    );
    const dampingGain = validateBridgeGain("damping_gain", readOwn(cfg, "dampingGain"));
    const lpPole = resolveLowpassPole(
      sr,
      readOwn(cfg, "brightness"),
      readOwn(cfg, "bridgeCutoffHz"),
    );
    const pickPosition = validateRange("pick_position", readOwn(cfg, "pickPosition"), 0.0, 1.0);
    const fractionalMode = validateFractionalMode(readOwn(cfg, "fractionalMode"));
    const rawGlideMs = readOwn(cfg, "glideMs");
    msToSamplesChecked("glide_ms", rawGlideMs, sr, Number.MAX_SAFE_INTEGER);
    validateRange("glide_ms", rawGlideMs, 0.0, MAX_GLIDE_MS);

    this.#sampleRateHz = sr;
    this.#minFrequencyHz = minFreq;
    this.#currentFreqHz = validatedFreqHz;
    this.#targetFreqHz = validatedFreqHz;
    this.#glideRatio = 1.0;
    this.#glideRemaining = 0;
    this.#dampingGain = dampingGain;
    this.#lpPole = lpPole;
    this.#pickPosition = pickPosition;
    this.#fractionalMode = fractionalMode;
    this.#delay = new RingDelayLine(maxDelaySamples);
    this.#pickHistory = new RingDelayLine(maxDelaySamples);
    this.#tuning = computeKsTuning(sr, validatedFreqHz, lpPole, maxDelaySamples);
    Object.freeze(this);
  }

  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  get frequencyHz(): number {
    return this.#currentFreqHz;
  }

  get targetFrequencyHz(): number {
    return this.#targetFreqHz;
  }

  get minFrequencyHz(): number {
    return this.#minFrequencyHz;
  }

  get bridgeGain(): number {
    return this.#dampingGain;
  }

  get lowpassPole(): number {
    return this.#lpPole;
  }

  get thiranCoeff(): number {
    return this.#tuning.thiranC;
  }

  /** Deep-clone this `KarplusStrongString` including delay memory and filter states. */
  clone(): KarplusStrongString {
    const copy = new KarplusStrongString(this.#sampleRateHz, {
      frequencyHz: this.#currentFreqHz,
      minFrequencyHz: this.#minFrequencyHz,
      dampingGain: this.#dampingGain,
      brightness: 1.0,
      bridgeCutoffHz: null,
      pickPosition: this.#pickPosition,
      fractionalMode: this.#fractionalMode,
      glideMs: 0.0,
    });
    copy.#copyFrom(this);
    return copy;
  }

  #copyFrom(src: KarplusStrongString): void {
    this.#currentFreqHz = src.#currentFreqHz;
    this.#targetFreqHz = src.#targetFreqHz;
    this.#glideRatio = src.#glideRatio;
    this.#glideRemaining = src.#glideRemaining;
    this.#dampingGain = src.#dampingGain;
    this.#lpPole = src.#lpPole;
    this.#pickPosition = src.#pickPosition;
    this.#delay = src.#delay.clone();
    this.#pickHistory = src.#pickHistory.clone();
    this.#tuning = { ...src.#tuning };
    this.#apState = src.#apState;
    this.#lpState = src.#lpState;
  }

  /** Reset delay memory and filter states to zero. */
  reset(): void {
    this.#delay.reset();
    this.#pickHistory.reset();
    this.#apState = 0.0;
    this.#lpState = 0.0;
  }

  /** Set a new target frequency with optional continuous *meend* glide duration (`glideMs`). */
  setFrequency(freqHz: number, glideMs: number): void {
    const freq = validateNyquistFreq(
      "frequency_hz",
      freqHz,
      this.#sampleRateHz,
      this.#minFrequencyHz,
    );
    const ms = validateRange("glide_ms", glideMs, 0.0, MAX_GLIDE_MS);
    const glideSamples = msToSamplesChecked(
      "glide_ms",
      ms,
      this.#sampleRateHz,
      Number.MAX_SAFE_INTEGER,
    );
    this.#targetFreqHz = freq;
    if (glideSamples === 0) {
      this.#currentFreqHz = freq;
      this.#glideRatio = 1.0;
      this.#glideRemaining = 0;
      this.#tuning = computeKsTuning(
        this.#sampleRateHz,
        freq,
        this.#lpPole,
        this.#delay.maxDelaySamples,
      );
    } else {
      this.#glideRatio = Math.pow(freq / this.#currentFreqHz, 1.0 / glideSamples);
      this.#glideRemaining = glideSamples;
    }
  }

  /** Apply continuous pitch bend in semitones relative to `baseFreqHz`. */
  setPitchBendSemitones(baseFreqHz: number, semitones: number, glideMs: number): void {
    const base = validateNyquistFreq(
      "base_freq_hz",
      baseFreqHz,
      this.#sampleRateHz,
      this.#minFrequencyHz,
    );
    const st = validateRange("semitones", semitones, -MAX_SEMITONE_BEND, MAX_SEMITONE_BEND);
    const bent = base * Math.pow(2.0, st / 12.0);
    if (!Number.isFinite(bent)) {
      throw new NonFiniteOutputError();
    }
    this.setFrequency(bent, glideMs);
  }

  /** Update the pick-position comb filter (`0.0..=1.0`). */
  setPickPosition(pickPosition: number): void {
    this.#pickPosition = validateRange("pick_position", pickPosition, 0.0, 1.0);
  }

  /** Update bridge damping gain (`|dampingGain| < 1.0`). */
  setDampingGain(dampingGain: number): void {
    this.#dampingGain = validateBridgeGain("damping_gain", dampingGain);
  }

  /** Pluck the string with a deterministic `SplitMix64` burst shaped by the pick-position comb. */
  pluck(amplitude: number, seed: bigint | number): void {
    const amp = validateRange("amplitude", amplitude, -MAX_PLUCK_AMPLITUDE, MAX_PLUCK_AMPLITUDE);
    const seedU64 = validateSeedU64("seed", seed);
    const burst = buildCombPluckBurst(
      this.#tuning.activeIntDelay,
      amp,
      this.#pickPosition,
      this.#tuning.totalDelaySamples,
      seedU64,
    );
    this.#apState = 0.0;
    this.#lpState = 0.0;
    for (let i = 0; i < burst.length; i++) {
      this.#delay.push(burst[i]);
    }
  }

  /** Inject an external excitation `Float64Array` through the pick-position comb filter (transactional). */
  pluckWithExcitation(excitation: Float64Array): void {
    const exc = validateFloat64Buffer("excitation", excitation);
    const frames = validateBlockFrames(exc.length);
    validateSliceFinite("excitation", exc);
    if (frames === 0) {
      return;
    }
    const maxD = this.#delay.maxDelaySamples;
    const delayView = new StagedDelayView(this.#delay, frames);
    const pickView = new StagedDelayView(this.#pickHistory, frames);
    const pickDelay = Math.min(
      Math.round(this.#pickPosition * this.#tuning.totalDelaySamples),
      maxD,
    );
    for (let i = 0; i < frames; i++) {
      const x = flushDenormal(exc[i]);
      pickView.push(x);
      const combed =
        pickDelay > 0 ? 0.5 * x - 0.5 * pickView.readInt(pickDelay + 1) : x;
      const prev = delayView.readInt(1);
      delayView.push(prev + combed);
    }
    this.#delay.commit(delayView.buffer, delayView.count);
    this.#pickHistory.commit(pickView.buffer, pickView.count);
  }

  /**
   * Render `output.length` frames, optionally injecting `excitation` through the
   * pick-position comb filter. Strictly transactional on error.
   */
  processBlock(excitation: Float64Array | null, output: Float64Array): void {
    const out = validateFloat64Buffer("output", output);
    const frames = validateBlockFrames(out.length);
    const exc = validateOptionalExcitation(excitation, frames, out);
    if (frames === 0) {
      return;
    }
    this.#processStaged(exc, null, out);
  }

  /**
   * Render `output.length` frames with a per-sample frequency curve (*meend* / pitch bend).
   * Strictly transactional on error.
   */
  processBlockWithFreq(
    freqHzCurve: Float64Array,
    excitation: Float64Array | null,
    output: Float64Array,
  ): void {
    const out = validateFloat64Buffer("output", output);
    const frames = validateBlockFrames(out.length);
    const curve = validateFloat64Buffer("freq_hz_curve", freqHzCurve);
    if (curve.length !== frames) {
      throw new ShapeMismatchError(`freq_hz_curve len ${curve.length} != output len ${frames}`);
    }
    if (frames > 0 && float64BuffersAlias(curve, out)) {
      throw new ShapeMismatchError("freq_hz_curve and output buffers must not alias or overlap");
    }
    for (let i = 0; i < frames; i++) {
      validateNyquistFreq(
        "freq_hz_curve",
        curve[i],
        this.#sampleRateHz,
        this.#minFrequencyHz,
      );
    }
    const exc = validateOptionalExcitation(excitation, frames, out);
    if (frames === 0) {
      return;
    }
    this.#processStaged(exc, curve, out);
  }

  #processStaged(
    excitation: Float64Array | null,
    freqCurve: Float64Array | null,
    output: Float64Array,
  ): void {
    const frames = output.length;
    const outStaged = new Float64Array(frames);
    const delayView = new StagedDelayView(this.#delay, frames);
    const pickView = new StagedDelayView(this.#pickHistory, frames);

    let apState = this.#apState;
    let lpState = this.#lpState;
    let currentFreqHz = this.#currentFreqHz;
    let targetFreqHz = this.#targetFreqHz;
    let glideRemaining = this.#glideRemaining;
    let tuning = this.#tuning;
    const maxD = this.#delay.maxDelaySamples;
    const nyquistCap = NYQUIST_GUARD_RATIO * this.#sampleRateHz;

    for (let i = 0; i < frames; i++) {
      if (freqCurve !== null) {
        currentFreqHz = freqCurve[i];
        targetFreqHz = freqCurve[i];
        glideRemaining = 0;
        tuning = computeKsTuning(this.#sampleRateHz, currentFreqHz, this.#lpPole, maxD);
      } else if (glideRemaining > 0) {
        glideRemaining -= 1;
        currentFreqHz =
          glideRemaining === 0
            ? targetFreqHz
            : Math.max(
                this.#minFrequencyHz,
                Math.min(nyquistCap, currentFreqHz * this.#glideRatio),
              );
        tuning = computeKsTuning(this.#sampleRateHz, currentFreqHz, this.#lpPole, maxD);
      }

      let excCombed = 0.0;
      if (excitation !== null) {
        const rawExc = flushDenormal(excitation[i]);
        pickView.push(rawExc);
        const pickD = Math.min(Math.round(this.#pickPosition * tuning.totalDelaySamples), maxD);
        excCombed =
          pickD > 0
            ? flushDenormal(0.5 * rawExc - 0.5 * pickView.readInt(pickD + 1))
            : rawExc;
      }

      let yAp: number;
      if (this.#fractionalMode === FractionalDelayMode.ThiranAllpass) {
        const xD = delayView.readInt(tuning.activeIntDelay);
        const w = flushDenormal(xD - tuning.thiranC * apState);
        const y = flushDenormal(tuning.thiranC * w + apState);
        apState = w;
        yAp = y;
      } else {
        yAp = delayView.readLagrangeCubic(tuning.fracDelay);
      }

      const lpNext =
        this.#lpPole > 0.0
          ? flushDenormal((1.0 - this.#lpPole) * yAp + this.#lpPole * lpState)
          : yAp;
      lpState = lpNext;

      const fb = flushDenormal(this.#dampingGain * lpNext);
      const nextIn = flushDenormal(fb + excCombed);
      delayView.push(nextIn);
      outStaged[i] = yAp;
    }

    this.#delay.commit(delayView.buffer, delayView.count);
    this.#pickHistory.commit(pickView.buffer, pickView.count);
    this.#apState = apState;
    this.#lpState = lpState;
    this.#currentFreqHz = currentFreqHz;
    this.#targetFreqHz = targetFreqHz;
    this.#glideRemaining = glideRemaining;
    if (glideRemaining === 0) {
      this.#glideRatio = 1.0;
    }
    this.#tuning = tuning;
    output.set(outStaged);
  }

  /**
   * Return the total Lyapunov energy squared stored in the active delay window,
   * Thiran allpass state, and bridge lowpass state.
   */
  totalEnergySq(): number {
    const acc = new ScaledSqAccum();
    const activeWindow =
      this.#fractionalMode === FractionalDelayMode.ThiranAllpass
        ? this.#tuning.activeIntDelay
        : Math.floor(this.#tuning.fracDelay) + 2;
    this.#delay.accumulateEnergy(activeWindow, acc);
    if (this.#fractionalMode === FractionalDelayMode.ThiranAllpass) {
      const wAp = 1.0 - this.#tuning.thiranC * this.#tuning.thiranC;
      acc.addWeightedSq(wAp, this.#apState);
    }
    if (this.#lpPole > 0.0) {
      const wLp = this.#lpPole / (1.0 - this.#lpPole);
      acc.addWeightedSq(wLp, this.#lpState);
    }
    return acc.finish();
  }
}

/**
 * Bidirectional digital waveguide modeling coupled right-going and left-going
 * traveling waves with nut/bridge reflections (`SYN03`).
 */
export class BidirectionalWaveguide {
  readonly #sampleRateHz: number;
  readonly #minFrequencyHz: number;
  #currentFreqHz: number;
  #targetFreqHz: number;
  #glideRatio: number;
  #glideRemaining: number;
  readonly #bridgeDampingGain: number;
  readonly #nutReflectionGain: number;
  #lpPole: number;
  readonly #pickPosition: number;
  readonly #pickupPosition: number;
  readonly #fractionalMode: FractionalDelayMode;
  #rightLine: RingDelayLine;
  #leftLine: RingDelayLine;
  #pickHistory: RingDelayLine;
  #tuning: BiTuningState;
  #apState = 0.0;
  #lpState = 0.0;

  /** Construct a `BidirectionalWaveguide` at `sampleRateHz`. */
  constructor(sampleRateHz: number, config: BidirectionalWaveguideConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validatePlainObject("BidirectionalWaveguideConfig", config);
    const { minFreq, maxDelaySamples: maxTotalDelay, validatedFreqHz } = resolveMinFreq(
      sr,
      readOwn(cfg, "frequencyHz"),
      readOwn(cfg, "minFrequencyHz"),
    );
    const bridgeDampingGain = validateBridgeGain(
      "bridge_damping_gain",
      readOwn(cfg, "bridgeDampingGain"),
    );
    const nutReflectionGain = flushCoeff(
      validateRange("nut_reflection_gain", readOwn(cfg, "nutReflectionGain"), -1.0, 1.0),
    );
    const lpPole = resolveLowpassPole(
      sr,
      readOwn(cfg, "brightness"),
      readOwn(cfg, "bridgeCutoffHz"),
    );
    const pickPosition = validateRange("pick_position", readOwn(cfg, "pickPosition"), 0.0, 1.0);
    const pickupPosition = validateRange(
      "pickup_position",
      readOwn(cfg, "pickupPosition"),
      0.0,
      1.0,
    );
    const fractionalMode = validateFractionalMode(readOwn(cfg, "fractionalMode"));
    const rawGlideMs = readOwn(cfg, "glideMs");
    msToSamplesChecked("glide_ms", rawGlideMs, sr, Number.MAX_SAFE_INTEGER);
    validateRange("glide_ms", rawGlideMs, 0.0, MAX_GLIDE_MS);

    const maxHalfDelay = Math.max(Math.ceil(maxTotalDelay / 2), 4);
    this.#sampleRateHz = sr;
    this.#minFrequencyHz = minFreq;
    this.#currentFreqHz = validatedFreqHz;
    this.#targetFreqHz = validatedFreqHz;
    this.#glideRatio = 1.0;
    this.#glideRemaining = 0;
    this.#bridgeDampingGain = bridgeDampingGain;
    this.#nutReflectionGain = nutReflectionGain;
    this.#lpPole = lpPole;
    this.#pickPosition = pickPosition;
    this.#pickupPosition = pickupPosition;
    this.#fractionalMode = fractionalMode;
    this.#rightLine = new RingDelayLine(maxHalfDelay);
    this.#leftLine = new RingDelayLine(maxHalfDelay);
    this.#pickHistory = new RingDelayLine(maxTotalDelay);
    this.#tuning = computeBiTuning(sr, validatedFreqHz, lpPole, maxHalfDelay);
    Object.freeze(this);
  }

  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  get frequencyHz(): number {
    return this.#currentFreqHz;
  }

  get targetFrequencyHz(): number {
    return this.#targetFreqHz;
  }

  get minFrequencyHz(): number {
    return this.#minFrequencyHz;
  }

  get bridgeGain(): number {
    return this.#bridgeDampingGain;
  }

  get nutReflectionGain(): number {
    return this.#nutReflectionGain;
  }

  get lowpassPole(): number {
    return this.#lpPole;
  }

  get thiranCoeff(): number {
    return this.#tuning.thiranC;
  }

  /** Deep-clone this `BidirectionalWaveguide` including traveling-wave delay lines and filter states. */
  clone(): BidirectionalWaveguide {
    const copy = new BidirectionalWaveguide(this.#sampleRateHz, {
      frequencyHz: this.#currentFreqHz,
      minFrequencyHz: this.#minFrequencyHz,
      bridgeDampingGain: this.#bridgeDampingGain,
      nutReflectionGain: this.#nutReflectionGain,
      brightness: 1.0,
      bridgeCutoffHz: null,
      pickPosition: this.#pickPosition,
      pickupPosition: this.#pickupPosition,
      fractionalMode: this.#fractionalMode,
      glideMs: 0.0,
    });
    copy.#copyFrom(this);
    return copy;
  }

  #copyFrom(src: BidirectionalWaveguide): void {
    this.#currentFreqHz = src.#currentFreqHz;
    this.#targetFreqHz = src.#targetFreqHz;
    this.#glideRatio = src.#glideRatio;
    this.#glideRemaining = src.#glideRemaining;
    this.#lpPole = src.#lpPole;
    this.#rightLine = src.#rightLine.clone();
    this.#leftLine = src.#leftLine.clone();
    this.#pickHistory = src.#pickHistory.clone();
    this.#tuning = { ...src.#tuning };
    this.#apState = src.#apState;
    this.#lpState = src.#lpState;
  }

  /** Reset both traveling-wave delay lines and filter states to zero. */
  reset(): void {
    this.#rightLine.reset();
    this.#leftLine.reset();
    this.#pickHistory.reset();
    this.#apState = 0.0;
    this.#lpState = 0.0;
  }

  /** Set a new target frequency with optional continuous *meend* glide duration (`glideMs`). */
  setFrequency(freqHz: number, glideMs: number): void {
    const freq = validateNyquistFreq(
      "frequency_hz",
      freqHz,
      this.#sampleRateHz,
      this.#minFrequencyHz,
    );
    const ms = validateRange("glide_ms", glideMs, 0.0, MAX_GLIDE_MS);
    const glideSamples = msToSamplesChecked(
      "glide_ms",
      ms,
      this.#sampleRateHz,
      Number.MAX_SAFE_INTEGER,
    );
    this.#targetFreqHz = freq;
    if (glideSamples === 0) {
      this.#currentFreqHz = freq;
      this.#glideRatio = 1.0;
      this.#glideRemaining = 0;
      this.#tuning = computeBiTuning(
        this.#sampleRateHz,
        freq,
        this.#lpPole,
        this.#rightLine.maxDelaySamples,
      );
    } else {
      this.#glideRatio = Math.pow(freq / this.#currentFreqHz, 1.0 / glideSamples);
      this.#glideRemaining = glideSamples;
    }
  }

  /** Apply continuous pitch bend in semitones relative to `baseFreqHz`. */
  setPitchBendSemitones(baseFreqHz: number, semitones: number, glideMs: number): void {
    const base = validateNyquistFreq(
      "base_freq_hz",
      baseFreqHz,
      this.#sampleRateHz,
      this.#minFrequencyHz,
    );
    const st = validateRange("semitones", semitones, -MAX_SEMITONE_BEND, MAX_SEMITONE_BEND);
    const bent = base * Math.pow(2.0, st / 12.0);
    if (!Number.isFinite(bent)) {
      throw new NonFiniteOutputError();
    }
    this.setFrequency(bent, glideMs);
  }

  /** Pluck the waveguide with a pick-position-shaped traveling-wave excitation. */
  pluck(amplitude: number, seed: bigint | number): void {
    const amp = validateRange("amplitude", amplitude, -MAX_PLUCK_AMPLITUDE, MAX_PLUCK_AMPLITUDE);
    const seedU64 = validateSeedU64("seed", seed);
    const rLen = Math.max(this.#tuning.rightInt, 1);
    const lLen = this.#tuning.leftInt;
    const totalLen = Math.max(rLen + lLen, 2);
    const burst = buildCombPluckBurst(
      totalLen,
      0.5 * amp,
      this.#pickPosition,
      this.#tuning.totalDelaySamples,
      seedU64,
    );
    this.#apState = 0.0;
    this.#lpState = 0.0;
    this.#rightLine.reset();
    this.#leftLine.reset();
    for (let i = 0; i < rLen; i++) {
      this.#rightLine.push(burst[i]);
    }
    for (let i = 0; i < lLen; i++) {
      this.#leftLine.push(-burst[rLen + i]);
    }
  }

  /** Render `output.length` frames, optionally injecting `excitation`. Strictly transactional on error. */
  processBlock(excitation: Float64Array | null, output: Float64Array): void {
    const out = validateFloat64Buffer("output", output);
    const frames = validateBlockFrames(out.length);
    const exc = validateOptionalExcitation(excitation, frames, out);
    if (frames === 0) {
      return;
    }
    this.#processStaged(exc, null, out);
  }

  /**
   * Render `output.length` frames with a per-sample frequency curve (*meend* / pitch bend).
   * Strictly transactional on error.
   */
  processBlockWithFreq(
    freqHzCurve: Float64Array,
    excitation: Float64Array | null,
    output: Float64Array,
  ): void {
    const out = validateFloat64Buffer("output", output);
    const frames = validateBlockFrames(out.length);
    const curve = validateFloat64Buffer("freq_hz_curve", freqHzCurve);
    if (curve.length !== frames) {
      throw new ShapeMismatchError(`freq_hz_curve len ${curve.length} != output len ${frames}`);
    }
    if (frames > 0 && float64BuffersAlias(curve, out)) {
      throw new ShapeMismatchError("freq_hz_curve and output buffers must not alias or overlap");
    }
    for (let i = 0; i < frames; i++) {
      validateNyquistFreq(
        "freq_hz_curve",
        curve[i],
        this.#sampleRateHz,
        this.#minFrequencyHz,
      );
    }
    const exc = validateOptionalExcitation(excitation, frames, out);
    if (frames === 0) {
      return;
    }
    this.#processStaged(exc, curve, out);
  }

  #processStaged(
    excitation: Float64Array | null,
    freqCurve: Float64Array | null,
    output: Float64Array,
  ): void {
    const frames = output.length;
    const outStaged = new Float64Array(frames);
    const rightView = new StagedDelayView(this.#rightLine, frames);
    const leftView = new StagedDelayView(this.#leftLine, frames);
    const pickView = new StagedDelayView(this.#pickHistory, frames);

    let apState = this.#apState;
    let lpState = this.#lpState;
    let currentFreqHz = this.#currentFreqHz;
    let targetFreqHz = this.#targetFreqHz;
    let glideRemaining = this.#glideRemaining;
    let tuning = this.#tuning;
    const maxHalf = this.#rightLine.maxDelaySamples;
    const maxPick = this.#pickHistory.maxDelaySamples;
    const nyquistCap = NYQUIST_GUARD_RATIO * this.#sampleRateHz;

    for (let i = 0; i < frames; i++) {
      if (freqCurve !== null) {
        currentFreqHz = freqCurve[i];
        targetFreqHz = freqCurve[i];
        glideRemaining = 0;
        tuning = computeBiTuning(this.#sampleRateHz, currentFreqHz, this.#lpPole, maxHalf);
      } else if (glideRemaining > 0) {
        glideRemaining -= 1;
        currentFreqHz =
          glideRemaining === 0
            ? targetFreqHz
            : Math.max(
                this.#minFrequencyHz,
                Math.min(nyquistCap, currentFreqHz * this.#glideRatio),
              );
        tuning = computeBiTuning(this.#sampleRateHz, currentFreqHz, this.#lpPole, maxHalf);
      }

      let exc = 0.0;
      if (excitation !== null) {
        const rawExc = flushDenormal(excitation[i]);
        pickView.push(rawExc);
        const pickD = Math.min(Math.round(this.#pickPosition * tuning.totalDelaySamples), maxPick);
        exc =
          pickD > 0
            ? flushDenormal(0.5 * rawExc - 0.5 * pickView.readInt(pickD + 1))
            : rawExc;
      }

      const xR = rightView.readInt(tuning.rightInt);
      let yAp: number;
      if (this.#fractionalMode === FractionalDelayMode.ThiranAllpass) {
        const w = flushDenormal(xR - tuning.thiranC * apState);
        const y = flushDenormal(tuning.thiranC * w + apState);
        apState = w;
        yAp = y;
      } else {
        yAp =
          tuning.leftInt >= 1
            ? xR
            : rightView.readLagrangeCubic(tuning.dTarget);
      }

      const lpNext =
        this.#lpPole > 0.0
          ? flushDenormal((1.0 - this.#lpPole) * yAp + this.#lpPole * lpState)
          : yAp;
      lpState = lpNext;

      const bridgeReflected = flushDenormal(-this.#bridgeDampingGain * lpNext);

      let xL: number;
      if (tuning.leftInt > 0) {
        xL =
          this.#fractionalMode === FractionalDelayMode.ThiranAllpass
            ? leftView.readInt(tuning.leftInt)
            : leftView.readLagrangeCubic(tuning.leftFrac);
      } else {
        xL = bridgeReflected;
      }

      const nutReflected = flushDenormal(this.#nutReflectionGain * xL);
      const rightIn = flushDenormal(nutReflected + 0.5 * exc);
      const leftIn = flushDenormal(bridgeReflected + 0.5 * exc);

      const pickupRTap = Math.max(
        1,
        Math.min(tuning.rightInt, Math.round(this.#pickupPosition * tuning.rightInt)),
      );
      const pickupR = rightView.readInt(pickupRTap);
      let pickupL: number;
      if (tuning.leftInt > 0) {
        const lTap = Math.max(
          1,
          Math.min(tuning.leftInt, Math.round((1.0 - this.#pickupPosition) * tuning.leftInt)),
        );
        pickupL = leftView.readInt(lTap);
      } else {
        pickupL = bridgeReflected;
      }
      const outSample = flushDenormal(pickupR + pickupL);

      rightView.push(rightIn);
      if (tuning.leftInt > 0) {
        leftView.push(leftIn);
      } else {
        leftView.push(0.0);
      }
      outStaged[i] = outSample;
    }

    this.#rightLine.commit(rightView.buffer, rightView.count);
    this.#leftLine.commit(leftView.buffer, leftView.count);
    this.#pickHistory.commit(pickView.buffer, pickView.count);
    this.#apState = apState;
    this.#lpState = lpState;
    this.#currentFreqHz = currentFreqHz;
    this.#targetFreqHz = targetFreqHz;
    this.#glideRemaining = glideRemaining;
    if (glideRemaining === 0) {
      this.#glideRatio = 1.0;
    }
    this.#tuning = tuning;
    output.set(outStaged);
  }

  /**
   * Return the total Lyapunov energy squared stored across both waveguides,
   * the Thiran allpass state, and the bridge lowpass state.
   */
  totalEnergySq(): number {
    const acc = new ScaledSqAccum();
    let rightWindow: number;
    if (this.#fractionalMode === FractionalDelayMode.ThiranAllpass) {
      rightWindow = this.#tuning.rightInt;
    } else {
      rightWindow =
        this.#tuning.leftInt > 0
          ? this.#tuning.rightInt
          : Math.floor(this.#tuning.dTarget) + 2;
    }
    this.#rightLine.accumulateEnergy(rightWindow, acc);

    let leftWindow: number;
    if (this.#fractionalMode === FractionalDelayMode.ThiranAllpass) {
      leftWindow = this.#tuning.leftInt;
    } else {
      leftWindow =
        this.#tuning.leftInt > 0 ? Math.floor(this.#tuning.leftFrac) + 2 : 0;
    }
    if (leftWindow > 0) {
      this.#leftLine.accumulateEnergy(leftWindow, acc);
    }
    if (this.#fractionalMode === FractionalDelayMode.ThiranAllpass) {
      const wAp = 1.0 - this.#tuning.thiranC * this.#tuning.thiranC;
      acc.addWeightedSq(wAp, this.#apState);
    }
    if (this.#lpPole > 0.0) {
      const wLp = this.#lpPole / (1.0 - this.#lpPole);
      acc.addWeightedSq(wLp, this.#lpState);
    }
    return acc.finish();
  }
}
