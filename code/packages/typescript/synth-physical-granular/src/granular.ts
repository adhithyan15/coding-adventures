/**
 * Granular cloud synthesizer (`GranularSynth`, `GrainWindow`, `GrainInterpolation`)
 * for `SYN03`.
 *
 * Features:
 * - Bounded grain pool (`MAX_GRAINS = 128`) and bounded mono source buffer
 *   (`MAX_SOURCE_SAMPLES = 16_777_216`) (**CWE-400**).
 * - Selectable `GrainWindow` (`Hann`, `Tukey`, `Gaussian`) and
 *   `GrainInterpolation` (`Linear`, overflow-safe 4-point `CubicHermite`).
 * - Deterministic `SplitMix64` position, pitch, and stereo pan spray.
 * - Equal-power stereo output with overlap normalization (`max(windowSum, 1.0)`),
 *   FTZ denormal flushing (`1e-30`), and strict transactional `renderBlock`.
 */

import {
  SplitMix64,
  convexMix,
  float64BuffersAlias,
  flushCoeff,
  hermiteInterp,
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
  MAX_GRAINS,
  MAX_GRAIN_DENSITY_HZ,
  MAX_GRAIN_DURATION_MS,
  MAX_GRAIN_GAIN,
  MAX_PITCH_RATIO,
  MAX_PITCH_SPRAY_SEMITONES,
  MAX_SOURCE_SAMPLES,
  MIN_GRAIN_DURATION_MS,
  MIN_PITCH_RATIO,
  NonFiniteInputError,
  NonFiniteOutputError,
  OutOfRangeError,
  ShapeMismatchError,
  ZeroDimensionError,
  flushDenormal,
  safeFormatValue,
  validateFinite,
  validatePositiveBounded,
  validateRange,
  validateSampleRate,
} from "./error.js";

const TWO_PI = 2.0 * Math.PI;
const MIN_GAUSSIAN_SIGMA = 0.05;
const MAX_GAUSSIAN_SIGMA = 1.0;

/** Grain envelope window variant tag. */
export const GrainWindowType = Object.freeze({
  Hann: "Hann",
  Tukey: "Tukey",
  Gaussian: "Gaussian",
} as const);

export type GrainWindowType = (typeof GrainWindowType)[keyof typeof GrainWindowType];

/** Window envelope shape applied to each grain in `GranularSynth`. */
export type GrainWindow =
  | { readonly kind: "Hann" }
  | { readonly kind: "Tukey"; readonly alpha: number }
  | { readonly kind: "Gaussian"; readonly sigma: number };

const HANN_WINDOW: GrainWindow = Object.freeze({ kind: GrainWindowType.Hann });

/** Construct and validate `GrainWindow` instances. */
export const GrainWindow = Object.freeze({
  /** Raised-cosine Hann window (`0.5 * (1 - cos(2*pi*u))`). */
  Hann: HANN_WINDOW,
  /** Tapered-cosine Tukey window with taper ratio `alpha in [0.0, 1.0]`. */
  tukey(alpha: number): GrainWindow {
    const a = validateRange("tukey_alpha", alpha, 0.0, 1.0);
    return Object.freeze({ kind: GrainWindowType.Tukey, alpha: a });
  },
  /** Gaussian bell window with normalized width `sigma in [0.05, 1.0]`. */
  gaussian(sigma: number): GrainWindow {
    const s = validatePositiveBounded(
      "gaussian_sigma",
      sigma,
      MIN_GAUSSIAN_SIGMA,
      MAX_GAUSSIAN_SIGMA,
    );
    return Object.freeze({ kind: GrainWindowType.Gaussian, sigma: s });
  },
});

/** Validate a `GrainWindow` specification and return a frozen canonical copy (**CWE-20 / CWE-369 / CWE-1321**). */
export function validateGrainWindow(window: unknown): GrainWindow {
  const obj = validatePlainObject("GrainWindow", window);
  const kind = readOwn(obj, "kind");
  if (kind === GrainWindowType.Hann) {
    return HANN_WINDOW;
  }
  if (kind === GrainWindowType.Tukey) {
    const alpha = validateRange("tukey_alpha", readOwn(obj, "alpha"), 0.0, 1.0);
    return Object.freeze({ kind: GrainWindowType.Tukey, alpha });
  }
  if (kind === GrainWindowType.Gaussian) {
    const sigma = validatePositiveBounded(
      "gaussian_sigma",
      readOwn(obj, "sigma"),
      MIN_GAUSSIAN_SIGMA,
      MAX_GAUSSIAN_SIGMA,
    );
    return Object.freeze({ kind: GrainWindowType.Gaussian, sigma });
  }
  throw new InvalidInputError(`invalid GrainWindow kind: ${safeFormatValue(kind)}`);
}

function evalGrainWindowInternal(win: GrainWindow, uRaw: number): number {
  const u = Math.max(0.0, Math.min(1.0, uRaw));
  let w: number;
  if (win.kind === GrainWindowType.Hann) {
    w = 0.5 * (1.0 - Math.cos(TWO_PI * u));
  } else if (win.kind === GrainWindowType.Tukey) {
    const alpha = win.alpha;
    if (alpha <= 0.0) {
      w = 1.0;
    } else if (u < 0.5 * alpha) {
      w = 0.5 * (1.0 - Math.cos((TWO_PI * u) / alpha));
    } else if (u <= 1.0 - 0.5 * alpha) {
      w = 1.0;
    } else {
      w = 0.5 * (1.0 - Math.cos((TWO_PI * (1.0 - u)) / alpha));
    }
  } else {
    const z = (u - 0.5) / win.sigma;
    w = Math.exp(-0.5 * z * z);
  }
  return flushCoeff(Math.max(0.0, Math.min(1.0, w)));
}

/** Evaluate a validated `GrainWindow` in `[0.0, 1.0]` at normalized phase `u in [0.0, 1.0]`. */
export function evalGrainWindow(window: GrainWindow, u: number): number {
  const validatedWin = validateGrainWindow(window);
  const phase = validateFinite("u", u);
  return evalGrainWindowInternal(validatedWin, phase);
}

/** Source waveform interpolation mode for grain playback. */
export const GrainInterpolation = Object.freeze({
  /** Linear interpolation between adjacent samples. */
  Linear: "Linear",
  /** Overflow-safe 4-point Catmull-Rom cubic Hermite interpolation. */
  CubicHermite: "CubicHermite",
} as const);

export type GrainInterpolation = (typeof GrainInterpolation)[keyof typeof GrainInterpolation];

const VALID_INTERPOLATIONS = new Set<string>(Object.values(GrainInterpolation));

/** Configuration for `GranularSynth`. */
export interface GranularConfig {
  /** Grain envelope window shape (`Hann`, `Tukey`, `Gaussian`). */
  window: GrainWindow;
  /** Source interpolation mode (`Linear` or `CubicHermite`). */
  interpolation: GrainInterpolation;
  /** Normalized center read position in source buffer (`0.0..=1.0`). */
  position: number;
  /** Grain duration in milliseconds (`0.1..=10_000.0`). */
  grainDurationMs: number;
  /** Grain spawn rate in Hertz (`0.0..=2_000.0`). */
  densityHz: number;
  /** Base grain playback pitch ratio (`0.0625..=16.0`). */
  pitchRatio: number;
  /** Symmetric normalized source position spray (`0.0..=1.0`). */
  positionSpray: number;
  /** Symmetric pitch spray in semitones (`0.0..=24.0`). */
  pitchSpraySemitones: number;
  /** Center stereo pan (`-1.0` = hard left, `0.0` = center, `+1.0` = hard right). */
  pan: number;
  /** Symmetric stereo pan spray (`0.0..=1.0`). */
  panSpray: number;
  /** Master grain gain (`0.0..=4.0`). */
  gain: number;
  /** Maximum active simultaneous grains (`1..=MAX_GRAINS`). */
  maxGrains: number;
  /** Deterministic `SplitMix64` PRNG seed for spray/pitch/pan jitter (`uint64`). */
  seed: bigint | number;
}

/** Return a fresh default `GranularConfig`. */
export function defaultGranularConfig(): GranularConfig {
  return {
    window: GrainWindow.Hann,
    interpolation: GrainInterpolation.CubicHermite,
    position: 0.5,
    grainDurationMs: 40.0,
    densityHz: 40.0,
    pitchRatio: 1.0,
    positionSpray: 0.05,
    pitchSpraySemitones: 0.0,
    pan: 0.0,
    panSpray: 0.1,
    gain: 1.0,
    maxGrains: MAX_GRAINS,
    seed: 0x5eed_c10d_0000_0001n,
  };
}

interface ValidatedGranularConfig {
  readonly window: GrainWindow;
  readonly interpolation: GrainInterpolation;
  readonly position: number;
  readonly grainDurationMs: number;
  readonly densityHz: number;
  readonly pitchRatio: number;
  readonly positionSpray: number;
  readonly pitchSpraySemitones: number;
  readonly pan: number;
  readonly panSpray: number;
  readonly gain: number;
  readonly maxGrains: number;
  readonly seed: bigint;
}

interface ActiveGrain {
  readPos: number;
  readonly pitchRatio: number;
  age: number;
  readonly durationSamples: number;
  readonly leftGain: number;
  readonly rightGain: number;
}

function validateSource(source: unknown): Float64Array {
  const buf = validateFloat64Buffer("source", source);
  if (buf.length === 0) {
    throw new ZeroDimensionError("source");
  }
  if (buf.length > MAX_SOURCE_SAMPLES) {
    throw new LimitExceededError("MAX_SOURCE_SAMPLES", buf.length, MAX_SOURCE_SAMPLES);
  }
  validateSliceFinite("source", buf);
  const clean = new Float64Array(buf.length);
  for (let i = 0; i < buf.length; i++) {
    clean[i] = flushCoeff(buf[i]);
  }
  return clean;
}

function validateGranularConfig(
  sampleRateHz: number,
  rawConfig: unknown,
): { config: ValidatedGranularConfig; grainDurationSamples: number } {
  const cfg = validatePlainObject("GranularConfig", rawConfig);
  const window = validateGrainWindow(readOwn(cfg, "window"));

  const rawInterp = readOwn(cfg, "interpolation");
  if (typeof rawInterp !== "string" || !VALID_INTERPOLATIONS.has(rawInterp)) {
    throw new InvalidInputError(`invalid GrainInterpolation: ${safeFormatValue(rawInterp)}`);
  }
  const interpolation = rawInterp as GrainInterpolation;

  const position = validateRange("position", readOwn(cfg, "position"), 0.0, 1.0);
  const grainDurationMs = validatePositiveBounded(
    "grain_duration_ms",
    readOwn(cfg, "grainDurationMs"),
    MIN_GRAIN_DURATION_MS,
    MAX_GRAIN_DURATION_MS,
  );
  const densityHz = validateRange("density_hz", readOwn(cfg, "densityHz"), 0.0, MAX_GRAIN_DENSITY_HZ);
  const pitchRatio = validatePositiveBounded(
    "pitch_ratio",
    readOwn(cfg, "pitchRatio"),
    MIN_PITCH_RATIO,
    MAX_PITCH_RATIO,
  );
  const positionSpray = validateRange("position_spray", readOwn(cfg, "positionSpray"), 0.0, 1.0);
  const pitchSpraySemitones = validateRange(
    "pitch_spray_semitones",
    readOwn(cfg, "pitchSpraySemitones"),
    0.0,
    MAX_PITCH_SPRAY_SEMITONES,
  );
  const pan = validateRange("pan", readOwn(cfg, "pan"), -1.0, 1.0);
  const panSpray = validateRange("pan_spray", readOwn(cfg, "panSpray"), 0.0, 1.0);
  const gain = validateRange("gain", readOwn(cfg, "gain"), 0.0, MAX_GRAIN_GAIN);

  const rawMaxGrains = readOwn(cfg, "maxGrains");
  if (typeof rawMaxGrains !== "number") {
    throw new InvalidInputError(
      `parameter 'max_grains' must be a safe integer; got ${safeFormatValue(rawMaxGrains)}`,
    );
  }
  if (!Number.isFinite(rawMaxGrains)) {
    throw new NonFiniteInputError("max_grains");
  }
  if (!Number.isSafeInteger(rawMaxGrains)) {
    throw new OutOfRangeError("max_grains", `must be a safe integer, got ${rawMaxGrains}`);
  }
  if (rawMaxGrains === 0) {
    throw new ZeroDimensionError("max_grains");
  }
  if (rawMaxGrains < 0) {
    throw new OutOfRangeError("max_grains", `must be >= 1, got ${rawMaxGrains}`);
  }
  if (rawMaxGrains > MAX_GRAINS) {
    throw new LimitExceededError("MAX_GRAINS", rawMaxGrains, MAX_GRAINS);
  }

  const seed = validateSeedU64("seed", readOwn(cfg, "seed"));

  const rawDur = Math.round((grainDurationMs * 0.001) * sampleRateHz);
  if (!Number.isFinite(rawDur) || !Number.isSafeInteger(rawDur)) {
    throw new CheckedOverflowError("grain_duration_samples");
  }
  const grainDurationSamples = Math.max(rawDur, 1);

  return {
    config: {
      window,
      interpolation,
      position,
      grainDurationMs,
      densityHz,
      pitchRatio,
      positionSpray,
      pitchSpraySemitones,
      pan,
      panSpray,
      gain,
      maxGrains: rawMaxGrains,
      seed,
    },
    grainDurationSamples,
  };
}

function equalPowerPan(pan: number, gain: number): [number, number] {
  const clamped = Math.max(-1.0, Math.min(1.0, pan));
  const theta = (clamped + 1.0) * 0.25 * Math.PI;
  return [flushCoeff(gain * Math.cos(theta)), flushCoeff(gain * Math.sin(theta))];
}

function spawnGrainFromRng(
  config: ValidatedGranularConfig,
  sourceLen: number,
  durationSamples: number,
  rng: SplitMix64,
): ActiveGrain {
  const normPos = Math.max(
    0.0,
    Math.min(1.0, config.position + rng.nextBipolar() * config.positionSpray),
  );
  const readPos = normPos * Math.max(0, sourceLen - 1);
  const pitchSt = rng.nextBipolar() * config.pitchSpraySemitones;
  const grainPitch = Math.max(
    MIN_PITCH_RATIO * 0.25,
    Math.min(MAX_PITCH_RATIO * 4.0, config.pitchRatio * Math.pow(2.0, pitchSt / 12.0)),
  );
  const grainPan = Math.max(
    -1.0,
    Math.min(1.0, config.pan + rng.nextBipolar() * config.panSpray),
  );
  const [leftGain, rightGain] = equalPowerPan(grainPan, config.gain);
  return {
    readPos,
    pitchRatio: grainPitch,
    age: 0,
    durationSamples,
    leftGain,
    rightGain,
  };
}

function readSourceInterpolated(
  source: Float64Array,
  pos: number,
  interp: GrainInterpolation,
): number {
  const last = source.length - 1;
  if (last === 0) {
    return flushDenormal(source[0]);
  }
  const clamped = Math.max(0.0, Math.min(last, pos));
  const idx = Math.floor(clamped);
  const frac = clamped - idx;
  if (frac === 0.0) {
    return flushDenormal(source[idx]);
  }
  if (interp === GrainInterpolation.Linear) {
    const y0 = source[idx];
    const y1 = source[Math.min(idx + 1, last)];
    return convexMix(y0, y1, frac);
  }
  const ym1 = source[idx > 0 ? idx - 1 : 0];
  const y0 = source[idx];
  const y1 = source[Math.min(idx + 1, last)];
  const y2 = source[Math.min(idx + 2, last)];
  return hermiteInterp(ym1, y0, y1, y2, frac);
}

function scaleBackExtreme(scaled: number, absW: number): number {
  if (!Number.isFinite(scaled)) {
    throw new NonFiniteOutputError();
  }
  const quarterMax = Number.MAX_VALUE * 0.25;
  if (Math.abs(scaled) > quarterMax) {
    if (absW <= 1.0 + 1.0e-12) {
      return flushDenormal(scaled >= 0.0 ? Number.MAX_VALUE : -Number.MAX_VALUE);
    }
    throw new NonFiniteOutputError();
  }
  return flushDenormal(scaled * 4.0);
}

/**
 * Stereo granular cloud synthesizer with bounded scheduler (`MAX_GRAINS = 128`)
 * and deterministic `SplitMix64` jitter (`SYN03`).
 */
export class GranularSynth {
  readonly #sampleRateHz: number;
  #source: Float64Array;
  #config: ValidatedGranularConfig;
  #grainDurationSamples: number;
  #grains: ActiveGrain[];
  #rng: SplitMix64;
  #spawnPhase: number;

  /** Construct a `GranularSynth` with a validated mono `Float64Array` source buffer. */
  constructor(sampleRateHz: number, source: Float64Array, config: GranularConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const cleanSource = validateSource(source);
    const { config: validatedCfg, grainDurationSamples } = validateGranularConfig(sr, config);

    this.#sampleRateHz = sr;
    this.#source = cleanSource;
    this.#config = validatedCfg;
    this.#grainDurationSamples = grainDurationSamples;
    this.#grains = [];
    this.#rng = new SplitMix64(validatedCfg.seed);
    this.#spawnPhase = 1.0; // trigger immediately on first frame when densityHz > 0
    Object.freeze(this);
  }

  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  get sourceLength(): number {
    return this.#source.length;
  }

  get activeGrainCount(): number {
    return this.#grains.length;
  }

  /** Return a frozen defensive copy of the active `GranularConfig`. */
  get config(): GranularConfig {
    return Object.freeze({
      ...this.#config,
      window: Object.freeze({ ...this.#config.window }),
    });
  }

  /** Deep-clone this `GranularSynth` including active grains, RNG state, and source buffer. */
  clone(): GranularSynth {
    const copy = new GranularSynth(this.#sampleRateHz, new Float64Array([0.0]), this.config);
    copy.#copyFrom(this);
    return copy;
  }

  #copyFrom(src: GranularSynth): void {
    this.#source = new Float64Array(src.#source);
    this.#config = src.#config;
    this.#grainDurationSamples = src.#grainDurationSamples;
    this.#grains = src.#grains.map((g) => ({ ...g }));
    this.#rng = src.#rng.clone();
    this.#spawnPhase = src.#spawnPhase;
  }

  /** Atomically replace the mono source buffer, resetting active grains. */
  setSource(source: Float64Array): void {
    const cleanSource = validateSource(source);
    this.#source = cleanSource;
    this.#grains = [];
  }

  /** Atomically update granular configuration without losing valid state on error. */
  setConfig(config: GranularConfig): void {
    const { config: validatedCfg, grainDurationSamples } = validateGranularConfig(
      this.#sampleRateHz,
      config,
    );
    this.#config = validatedCfg;
    this.#grainDurationSamples = grainDurationSamples;
    if (this.#grains.length > validatedCfg.maxGrains) {
      this.#grains.length = validatedCfg.maxGrains;
    }
  }

  /** Reset active grains and re-seed the deterministic `SplitMix64` generator. */
  reset(): void {
    this.#grains = [];
    this.#rng = new SplitMix64(this.#config.seed);
    this.#spawnPhase = 1.0;
  }

  /** Manually schedule a single grain into the bounded pool (`<= maxGrains`). */
  triggerGrain(position: number, pitchRatio: number, pan: number, gain: number): void {
    const pos = validateRange("position", position, 0.0, 1.0);
    const pitch = validatePositiveBounded("pitch_ratio", pitchRatio, MIN_PITCH_RATIO, MAX_PITCH_RATIO);
    const p = validateRange("pan", pan, -1.0, 1.0);
    const g = validateRange("gain", gain, 0.0, MAX_GRAIN_GAIN);
    if (this.#grains.length >= this.#config.maxGrains) {
      throw new LimitExceededError("MAX_GRAINS", this.#grains.length + 1, this.#config.maxGrains);
    }
    const readPos = pos * Math.max(0, this.#source.length - 1);
    const [leftGain, rightGain] = equalPowerPan(p, g);
    this.#grains.push({
      readPos,
      pitchRatio: pitch,
      age: 0,
      durationSamples: this.#grainDurationSamples,
      leftGain,
      rightGain,
    });
  }

  /**
   * Render `left.length` stereo frames with overlap normalization and FTZ.
   * Strictly transactional: never mutates `left`, `right`, or `this` on error.
   */
  renderBlock(left: Float64Array, right: Float64Array): void {
    const lBuf = validateFloat64Buffer("left", left);
    const rBuf = validateFloat64Buffer("right", right);
    if (lBuf.length !== rBuf.length) {
      throw new ShapeMismatchError(`left len ${lBuf.length} != right len ${rBuf.length}`);
    }
    const frames = validateBlockFrames(lBuf.length);
    if (frames > 0 && float64BuffersAlias(lBuf, rBuf)) {
      throw new ShapeMismatchError("left and right buffers must not alias or overlap");
    }
    if (frames === 0) {
      return;
    }

    let grains: ActiveGrain[] = this.#grains.map((g) => ({ ...g }));
    const rng = this.#rng.clone();
    let spawnPhase = this.#spawnPhase;
    const outL = new Float64Array(frames);
    const outR = new Float64Array(frames);
    const phaseInc = this.#config.densityHz / this.#sampleRateHz;
    const sourceLen = this.#source.length;

    const contribW = new Float64Array(this.#config.maxGrains);
    const contribS = new Float64Array(this.#config.maxGrains);
    const contribLg = new Float64Array(this.#config.maxGrains);
    const contribRg = new Float64Array(this.#config.maxGrains);

    for (let f = 0; f < frames; f++) {
      if (this.#config.densityHz > 0.0) {
        spawnPhase += phaseInc;
        let spawnedThisFrame = 0;
        while (spawnPhase >= 1.0 && spawnedThisFrame < this.#config.maxGrains) {
          spawnPhase -= 1.0;
          spawnedThisFrame += 1;
          if (grains.length < this.#config.maxGrains) {
            grains.push(
              spawnGrainFromRng(this.#config, sourceLen, this.#grainDurationSamples, rng),
            );
          } else {
            spawnPhase = spawnPhase - Math.trunc(spawnPhase);
            break;
          }
        }
        if (spawnPhase >= 1.0) {
          spawnPhase = spawnPhase - Math.trunc(spawnPhase);
        }
      }

      let contribCount = 0;
      let windowSum = 0.0;
      let anyExtreme = false;

      for (let i = 0; i < grains.length; i++) {
        const g = grains[i];
        const u = g.durationSamples > 1 ? g.age / (g.durationSamples - 1) : 0.5;
        const w = evalGrainWindowInternal(this.#config.window, u);
        if (w > 0.0) {
          const s = readSourceInterpolated(
            this.#source,
            g.readPos,
            this.#config.interpolation,
          );
          if (Math.abs(s) > 1.0e290) {
            anyExtreme = true;
          }
          windowSum += w;
          contribW[contribCount] = w;
          contribS[contribCount] = s;
          contribLg[contribCount] = g.leftGain;
          contribRg[contribCount] = g.rightGain;
          contribCount += 1;
        }
        g.age += 1;
        g.readPos += g.pitchRatio;
      }

      const surviving: ActiveGrain[] = [];
      for (let i = 0; i < grains.length; i++) {
        if (grains[i].age < grains[i].durationSamples) {
          surviving.push(grains[i]);
        }
      }
      grains = surviving;

      const norm = windowSum > 1.0 ? windowSum : 1.0;
      let sumL = 0.0;
      let sumR = 0.0;
      if (anyExtreme) {
        let slScaled = 0.0;
        let srScaled = 0.0;
        let absWeightL = 0.0;
        let absWeightR = 0.0;
        for (let i = 0; i < contribCount; i++) {
          const weight = contribW[i] / norm;
          const wl = weight * contribLg[i];
          const wr = weight * contribRg[i];
          const s = contribS[i];
          absWeightL += Math.abs(wl);
          absWeightR += Math.abs(wr);
          slScaled += wl * (s * 0.25);
          srScaled += wr * (s * 0.25);
        }
        sumL = scaleBackExtreme(slScaled, absWeightL);
        sumR = scaleBackExtreme(srScaled, absWeightR);
      } else {
        for (let i = 0; i < contribCount; i++) {
          const weight = contribW[i] / norm;
          const s = contribS[i];
          sumL = flushDenormal(sumL + weight * contribLg[i] * s);
          sumR = flushDenormal(sumR + weight * contribRg[i] * s);
        }
      }
      outL[f] = sumL;
      outR[f] = sumR;
    }

    this.#grains = grains;
    this.#rng = rng;
    this.#spawnPhase = spawnPhase;
    lBuf.set(outL);
    rBuf.set(outR);
  }

  /** Convenience stereo `[left, right]` wrapper over `renderBlock`. */
  renderStereo(channels: Float64Array[]): void {
    if (!Array.isArray(channels)) {
      throw new InvalidInputError(
        `channels must be an array of 2 Float64Array buffers; got ${safeFormatValue(channels)}`,
      );
    }
    if (channels.length !== 2) {
      throw new ShapeMismatchError(`expected 2 stereo channels, got ${channels.length}`);
    }
    const left = readOwn(channels, "0") as Float64Array;
    const right = readOwn(channels, "1") as Float64Array;
    this.renderBlock(left, right);
  }
}
