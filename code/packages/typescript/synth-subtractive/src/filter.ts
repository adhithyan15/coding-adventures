/**
 * Resonant Zero-Delay-Feedback State Variable Filter (`ZdfSvfFilter`) and
 * 24 dB/oct 4-Pole ZDF Ladder Filter (`LadderFilter`) with `tanh` nonlinear
 * saturation, bounded cutoff (`20.0..=0.45 * sr`), proved stability on all
 * finite inputs, and FTZ denormal hygiene (`1e-30`).
 */

import {
  finalizeEnergySq,
  flushCoeff,
  ladderInternals,
  readOwn,
  safeTanh,
  safeTanhScaled,
  svfInternals,
  validateConfigObject,
  validateEnumValue,
  validateFilterInPlace,
  validateFilterInputOutput,
} from "./_internal.js";
import {
  FILTER_NYQUIST_RATIO,
  MAX_FILTER_DRIVE,
  MAX_LADDER_RESONANCE,
  MAX_SVF_RESONANCE,
  MIN_CUTOFF_HZ,
  MIN_FILTER_DRIVE,
  flushDenormal,
  validateFilterCutoff,
  validateRange,
  validateSampleRate,
} from "./error.js";

/** Filter response mode shared by `ZdfSvfFilter` and `LadderFilter`. */
export const FilterMode = Object.freeze({
  /** Low-pass response (12 dB/oct SVF, 24 dB/oct Ladder). */
  Lowpass: "Lowpass",
  /** High-pass response (12 dB/oct SVF, 24 dB/oct Ladder). */
  Highpass: "Highpass",
  /** Band-pass response (6 dB/oct per skirt SVF, 12 dB/oct per skirt Ladder). */
  Bandpass: "Bandpass",
  /** Band-reject / notch response. */
  Notch: "Notch",
} as const);

export type FilterMode = (typeof FilterMode)[keyof typeof FilterMode];

const VALID_FILTER_MODES = new Set<string>(Object.values(FilterMode));

/** Configuration for `ZdfSvfFilter`. */
export interface ZdfSvfConfig {
  /** Selected filter response mode. */
  mode: FilterMode;
  /** Cutoff frequency in Hertz (`20.0..=0.45 * sr`). */
  cutoffHz: number;
  /** Normalized resonance (`0.0..=0.995`, corresponding to damping `k >= 0.01`). */
  resonance: number;
  /** Nonlinear `tanh` input saturation drive (`0.1..=10.0`). */
  drive: number;
}

/** Return a fresh default `ZdfSvfConfig`. */
export function defaultZdfSvfConfig(): ZdfSvfConfig {
  return {
    mode: FilterMode.Lowpass,
    cutoffHz: 1_000.0,
    resonance: 0.25,
    drive: 1.0,
  };
}

function validateSvfConfig(sr: number, config: unknown): ZdfSvfConfig {
  validateConfigObject("ZdfSvfConfig", config);
  const obj = config as object;
  const mode = validateEnumValue<FilterMode>(
    "mode",
    readOwn(obj, "mode"),
    VALID_FILTER_MODES,
  );
  const cutoffHz = validateFilterCutoff(readOwn(obj, "cutoffHz"), sr);
  const resonance = validateRange("resonance", readOwn(obj, "resonance"), 0.0, MAX_SVF_RESONANCE);
  const drive = validateRange("drive", readOwn(obj, "drive"), MIN_FILTER_DRIVE, MAX_FILTER_DRIVE);
  return { mode, cutoffHz, resonance, drive };
}

/**
 * Zero-Delay-Feedback Trapezoidal State Variable Filter (`ZdfSvfFilter`).
 */
export class ZdfSvfFilter {
  #sampleRateHz: number;
  #config: ZdfSvfConfig;
  #g: number;
  #k: number;
  #a1: number;
  #a2: number;
  #a3: number;
  #ic1eq: number;
  #ic2eq: number;

  constructor(sampleRateHz: number, config: ZdfSvfConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const validCfg = validateSvfConfig(sr, config);

    this.#sampleRateHz = sr;
    this.#config = validCfg;
    this.#g = 0.0;
    this.#k = 0.0;
    this.#a1 = 0.0;
    this.#a2 = 0.0;
    this.#a3 = 0.0;
    this.#ic1eq = 0.0;
    this.#ic2eq = 0.0;
    this.#recomputeCoeffs();
    svfInternals.set(this, (cutoffHz: number) => this.#setCutoffClamped(cutoffHz));
  }

  /** Returns the configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Returns a frozen copy of the filter configuration. */
  get config(): ZdfSvfConfig {
    return Object.freeze({ ...this.#config });
  }

  /** Returns the stored normalized integrator gain `g` (guaranteed `0.0` or `>= 1e-30`). */
  get gCoeff(): number {
    return this.#g;
  }

  /** Resets integrator state to zero. */
  reset(): void {
    this.#ic1eq = 0.0;
    this.#ic2eq = 0.0;
  }

  /** Returns a deep copy of this filter including integrator states. */
  clone(): ZdfSvfFilter {
    const copy = new ZdfSvfFilter(this.#sampleRateHz, this.#config);
    copy.#ic1eq = this.#ic1eq;
    copy.#ic2eq = this.#ic2eq;
    return copy;
  }

  #commitFrom(staged: ZdfSvfFilter): void {
    this.#ic1eq = staged.#ic1eq;
    this.#ic2eq = staged.#ic2eq;
  }

  /** Updates filter cutoff, resonance, and drive (**CWE-20**). */
  setParams(cutoffHz: number, resonance: number, drive: number): void {
    const fc = validateFilterCutoff(cutoffHz, this.#sampleRateHz);
    const res = validateRange("resonance", resonance, 0.0, MAX_SVF_RESONANCE);
    const drv = validateRange("drive", drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE);
    this.#config.cutoffHz = fc;
    this.#config.resonance = res;
    this.#config.drive = drv;
    this.#recomputeCoeffs();
  }

  /** Updates filter cutoff frequency in Hertz (`20.0..=0.45 * sr`). */
  setCutoff(cutoffHz: number): void {
    this.#config.cutoffHz = validateFilterCutoff(cutoffHz, this.#sampleRateHz);
    this.#recomputeCoeffs();
  }

  #setCutoffClamped(cutoffHz: number): void {
    const maxHz = Math.max(FILTER_NYQUIST_RATIO * this.#sampleRateHz, MIN_CUTOFF_HZ);
    const fc = Number.isFinite(cutoffHz)
      ? Math.max(MIN_CUTOFF_HZ, Math.min(maxHz, cutoffHz))
      : this.#config.cutoffHz;
    if (Math.abs(fc - this.#config.cutoffHz) > 1.0e-9) {
      this.#config.cutoffHz = fc;
      this.#recomputeCoeffs();
    }
  }

  /** Changes filter output mode without resetting integrator state. */
  setMode(mode: FilterMode): void {
    this.#config.mode = validateEnumValue<FilterMode>("mode", mode, VALID_FILTER_MODES);
  }

  #recomputeCoeffs(): void {
    const g = Math.tan((Math.PI * this.#config.cutoffHz) / this.#sampleRateHz);
    const k = 2.0 * (1.0 - this.#config.resonance);
    const a1 = 1.0 / (1.0 + g * (g + k));
    const a2 = g * a1;
    const a3 = g * a2;
    this.#g = flushCoeff(g);
    this.#k = flushCoeff(k);
    this.#a1 = flushCoeff(a1);
    this.#a2 = flushCoeff(a2);
    this.#a3 = flushCoeff(a3);
  }

  /** Returns stored Lyapunov state energy `ic1eq^2 + ic2eq^2`, clamped and FTZ-flushed. */
  totalEnergySq(): number {
    return finalizeEnergySq(this.#ic1eq * this.#ic1eq + this.#ic2eq * this.#ic2eq);
  }

  /** Processes a single sample with `tanh` input saturation and FTZ flushing. */
  processSample(x: number): number {
    const xIn = safeTanhScaled(x, this.#config.drive);
    const v3 = xIn - this.#ic2eq;
    const v1 = this.#a1 * this.#ic1eq + this.#a2 * v3;
    const v2 = this.#ic2eq + this.#a2 * this.#ic1eq + this.#a3 * v3;

    const nextIc1 = flushDenormal(2.0 * v1 - this.#ic1eq);
    const nextIc2 = flushDenormal(2.0 * v2 - this.#ic2eq);

    let y: number;
    switch (this.#config.mode) {
      case FilterMode.Lowpass:
        y = v2;
        break;
      case FilterMode.Bandpass:
        y = v1;
        break;
      case FilterMode.Highpass:
        y = xIn - this.#k * v1 - v2;
        break;
      case FilterMode.Notch:
        y = xIn - this.#k * v1;
        break;
    }
    const cleanY = flushDenormal(y);
    this.#ic1eq = nextIc1;
    this.#ic2eq = nextIc2;
    return cleanY;
  }

  /** Processes `input` into `output` transactionally: never mutates `output` or `this` on error. */
  processBlock(input: Float64Array, output: Float64Array): void {
    const frames = validateFilterInputOutput(input, output);
    if (frames === 0) {
      return;
    }
    const staged = this.clone();
    const out = new Float64Array(frames);
    for (let i = 0; i < frames; i++) {
      out[i] = staged.processSample(input[i]);
    }
    this.#commitFrom(staged);
    output.set(out);
  }

  /** Processes a block in-place transactionally: never mutates `buf` or `this` on error. */
  processBlockInPlace(buf: Float64Array): void {
    const frames = validateFilterInPlace(buf);
    if (frames === 0) {
      return;
    }
    const staged = this.clone();
    const out = new Float64Array(frames);
    for (let i = 0; i < frames; i++) {
      out[i] = staged.processSample(buf[i]);
    }
    this.#commitFrom(staged);
    buf.set(out);
  }
}

/** Configuration for `LadderFilter` (24 dB/oct 4-pole ZDF resonant ladder). */
export interface LadderFilterConfig {
  /** Selected filter response mode. */
  mode: FilterMode;
  /** Cutoff frequency in Hertz (`20.0..=0.45 * sr`). */
  cutoffHz: number;
  /** Normalized resonance (`0.0..=0.99`, mapped to `k = 4 * resonance <= 3.96 < 4.0`). */
  resonance: number;
  /** Nonlinear `tanh` saturation drive (`0.1..=10.0`). */
  drive: number;
}

/** Return a fresh default `LadderFilterConfig`. */
export function defaultLadderFilterConfig(): LadderFilterConfig {
  return {
    mode: FilterMode.Lowpass,
    cutoffHz: 1_000.0,
    resonance: 0.25,
    drive: 1.0,
  };
}

function validateLadderConfig(sr: number, config: unknown): LadderFilterConfig {
  validateConfigObject("LadderFilterConfig", config);
  const obj = config as object;
  const mode = validateEnumValue<FilterMode>(
    "mode",
    readOwn(obj, "mode"),
    VALID_FILTER_MODES,
  );
  const cutoffHz = validateFilterCutoff(readOwn(obj, "cutoffHz"), sr);
  const resonance = validateRange(
    "resonance",
    readOwn(obj, "resonance"),
    0.0,
    MAX_LADDER_RESONANCE,
  );
  const drive = validateRange("drive", readOwn(obj, "drive"), MIN_FILTER_DRIVE, MAX_FILTER_DRIVE);
  return { mode, cutoffHz, resonance, drive };
}

/**
 * 24 dB/oct 4-Pole Zero-Delay-Feedback Nonlinear Ladder Filter (`LadderFilter`).
 */
export class LadderFilter {
  #sampleRateHz: number;
  #config: LadderFilterConfig;
  #g: number;
  #bigG: number;
  #h: number;
  #k: number;
  #s: Float64Array;

  constructor(sampleRateHz: number, config: LadderFilterConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const validCfg = validateLadderConfig(sr, config);

    this.#sampleRateHz = sr;
    this.#config = validCfg;
    this.#g = 0.0;
    this.#bigG = 0.0;
    this.#h = 0.0;
    this.#k = 0.0;
    this.#s = new Float64Array(4);
    this.#recomputeCoeffs();
    ladderInternals.set(this, (cutoffHz: number) => this.#setCutoffClamped(cutoffHz));
  }

  /** Returns the configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Returns a frozen copy of the filter configuration. */
  get config(): LadderFilterConfig {
    return Object.freeze({ ...this.#config });
  }

  /** Returns the stored normalized integrator gain `g` (guaranteed `0.0` or `>= 1e-30`). */
  get gCoeff(): number {
    return this.#g;
  }

  /** Resets all 4 integrator states to zero. */
  reset(): void {
    this.#s.fill(0.0);
  }

  /** Returns a deep copy of this filter including all 4 integrator states. */
  clone(): LadderFilter {
    const copy = new LadderFilter(this.#sampleRateHz, this.#config);
    copy.#s.set(this.#s);
    return copy;
  }

  #commitFrom(staged: LadderFilter): void {
    this.#s.set(staged.#s);
  }

  /** Updates cutoff, resonance, and drive (**CWE-20**). */
  setParams(cutoffHz: number, resonance: number, drive: number): void {
    const fc = validateFilterCutoff(cutoffHz, this.#sampleRateHz);
    const res = validateRange("resonance", resonance, 0.0, MAX_LADDER_RESONANCE);
    const drv = validateRange("drive", drive, MIN_FILTER_DRIVE, MAX_FILTER_DRIVE);
    this.#config.cutoffHz = fc;
    this.#config.resonance = res;
    this.#config.drive = drv;
    this.#recomputeCoeffs();
  }

  /** Updates filter cutoff frequency in Hertz (`20.0..=0.45 * sr`). */
  setCutoff(cutoffHz: number): void {
    this.#config.cutoffHz = validateFilterCutoff(cutoffHz, this.#sampleRateHz);
    this.#recomputeCoeffs();
  }

  #setCutoffClamped(cutoffHz: number): void {
    const maxHz = Math.max(FILTER_NYQUIST_RATIO * this.#sampleRateHz, MIN_CUTOFF_HZ);
    const fc = Number.isFinite(cutoffHz)
      ? Math.max(MIN_CUTOFF_HZ, Math.min(maxHz, cutoffHz))
      : this.#config.cutoffHz;
    if (Math.abs(fc - this.#config.cutoffHz) > 1.0e-9) {
      this.#config.cutoffHz = fc;
      this.#recomputeCoeffs();
    }
  }

  /** Changes filter output mode without resetting state. */
  setMode(mode: FilterMode): void {
    this.#config.mode = validateEnumValue<FilterMode>("mode", mode, VALID_FILTER_MODES);
  }

  #recomputeCoeffs(): void {
    const g = Math.tan((Math.PI * this.#config.cutoffHz) / this.#sampleRateHz);
    const h = 1.0 / (1.0 + g);
    const bigG = g * h;
    const k = 4.0 * this.#config.resonance;
    this.#g = flushCoeff(g);
    this.#bigG = flushCoeff(bigG);
    this.#h = flushCoeff(h);
    this.#k = flushCoeff(k);
  }

  /** Returns summed squared state energy `sum_i s[i]^2`, clamped and FTZ-flushed. */
  totalEnergySq(): number {
    const s = this.#s;
    const sum = s[0] * s[0] + s[1] * s[1] + s[2] * s[2] + s[3] * s[3];
    return finalizeEnergySq(sum);
  }

  /** Processes a single sample with `tanh` nonlinear saturation and FTZ flushing. */
  processSample(x: number): number {
    const xIn = safeTanhScaled(x, this.#config.drive);
    const g1 = this.#bigG;
    const g2 = g1 * g1;
    const g3 = g2 * g1;
    const g4 = g2 * g2;

    const s = this.#s;
    const sSum = this.#h * (g3 * s[0] + g2 * s[1] + g1 * s[2] + s[3]);
    const u0 = (xIn - this.#k * sSum) / (1.0 + this.#k * g4);
    const u0Sat = 2.0 * safeTanh(0.5 * u0);

    const v1 = (u0Sat - s[0]) * g1;
    const y1 = v1 + s[0];
    const nextS0 = flushDenormal(y1 + v1);

    const v2 = (y1 - s[1]) * g1;
    const y2 = v2 + s[1];
    const nextS1 = flushDenormal(y2 + v2);

    const v3 = (y2 - s[2]) * g1;
    const y3 = v3 + s[2];
    const nextS2 = flushDenormal(y3 + v3);

    const v4 = (y3 - s[3]) * g1;
    const y4 = v4 + s[3];
    const nextS3 = flushDenormal(y4 + v4);

    let out: number;
    switch (this.#config.mode) {
      case FilterMode.Lowpass:
        out = y4;
        break;
      case FilterMode.Highpass:
        out = u0Sat - 4.0 * y1 + 6.0 * y2 - 4.0 * y3 + y4;
        break;
      case FilterMode.Bandpass:
        out = 4.0 * (y2 - 2.0 * y3 + y4);
        break;
      case FilterMode.Notch:
        out = u0Sat - 4.0 * y1 + 8.0 * y2 - 8.0 * y3 + 4.0 * y4;
        break;
    }
    const cleanOut = flushDenormal(out);
    s[0] = nextS0;
    s[1] = nextS1;
    s[2] = nextS2;
    s[3] = nextS3;
    return cleanOut;
  }

  /** Processes `input` into `output` transactionally: never mutates `output` or `this` on error. */
  processBlock(input: Float64Array, output: Float64Array): void {
    const frames = validateFilterInputOutput(input, output);
    if (frames === 0) {
      return;
    }
    const staged = this.clone();
    const out = new Float64Array(frames);
    for (let i = 0; i < frames; i++) {
      out[i] = staged.processSample(input[i]);
    }
    this.#commitFrom(staged);
    output.set(out);
  }

  /** Processes a block in-place transactionally: never mutates `buf` or `this` on error. */
  processBlockInPlace(buf: Float64Array): void {
    const frames = validateFilterInPlace(buf);
    if (frames === 0) {
      return;
    }
    const staged = this.clone();
    const out = new Float64Array(frames);
    for (let i = 0; i < frames; i++) {
      out[i] = staged.processSample(buf[i]);
    }
    this.#commitFrom(staged);
    buf.set(out);
  }
}
