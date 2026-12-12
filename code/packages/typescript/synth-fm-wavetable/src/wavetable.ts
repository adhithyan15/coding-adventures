/**
 * Band-Limited Mip-Mapped Wavetable Synthesis Engine (`SYN02`).
 *
 * Implements:
 * - Multi-frame wavetable banks (`1..=64` frames, power-of-two `64..=4096` samples),
 * - Load-time iterative radix-2 Cooley-Tukey FFT/IFFT generating an octave-band
 *   harmonic-truncated mip-map pyramid with zero runtime FFT or heap allocation,
 * - C^0 octave-continuous Nyquist-safe mip selection and 2D morphing (`wtPos` +
 *   `Linear` or `CubicHermite` 4-point phase interpolation),
 * - Multi-voice unison (`1..=8`) with symmetric detune and constant-power stereo spread,
 * - Casio CZ-style phase distortion, O(1) sinusoidal wavefolder, and 1-pole spectral tilt.
 */

import {
  WAVETABLE_BANK_INTERNALS,
  WAVETABLE_VOICE_INTERNALS,
  clampFloat,
  flushDenormalUnchecked,
  remEuclid,
} from "./_internal.js";
import {
  FRAC_PI_2,
  InvalidInputError,
  InvalidParameterError,
  InvalidWavetableError,
  MAX_FRAMES,
  MAX_FRAME_LEN,
  MAX_UNISON,
  MAX_UNISON_DETUNE_CENTS,
  MAX_WAVEFOLD_DRIVE,
  MAX_WAVETABLE_SAMPLE,
  MIN_FRAME_LEN,
  NonFiniteInputError,
  NonFiniteOutputError,
  TAU,
  isFloat64Array,
  readOwn,
  safeFormatValue,
  validateBipolar,
  validateConfigObject,
  validateFinite,
  validateRange,
  validateSafeNonNegInt,
  validateSampleRate,
  validateUnit,
} from "./error.js";

/** Sample-axis wavetable interpolation mode. */
export const SampleInterpolation = Object.freeze({
  Linear: "Linear",
  CubicHermite: "CubicHermite",
} as const);

export type SampleInterpolation =
  (typeof SampleInterpolation)[keyof typeof SampleInterpolation];

const VALID_INTERPOLATIONS = new Set<string>(Object.values(SampleInterpolation));

function isPowerOfTwo(n: number): boolean {
  return Number.isSafeInteger(n) && n >= 1 && (n & (n - 1)) === 0;
}

function convexMixFast(a: number, b: number, t: number): number {
  const tc = clampFloat(t, 0.0, 1.0);
  return flushDenormalUnchecked((1.0 - tc) * a + tc * b);
}

/** Iterative in-place radix-2 Cooley-Tukey FFT (`n` must be a power of two). */
function fftRadix2(re: Float64Array, im: Float64Array, inverse: boolean): void {
  const n = re.length;

  // Bit-reversal permutation
  let j = 0;
  for (let i = 1; i < n; i++) {
    let bit = n >> 1;
    while ((j & bit) !== 0) {
      j ^= bit;
      bit >>= 1;
    }
    j ^= bit;
    if (i < j) {
      const tmpRe = re[i];
      re[i] = re[j];
      re[j] = tmpRe;
      const tmpIm = im[i];
      im[i] = im[j];
      im[j] = tmpIm;
    }
  }

  // Iterative butterfly stages
  const sign = inverse ? 1.0 : -1.0;
  let len = 2;
  while (len <= n) {
    const half = len >> 1;
    const angle = (sign * TAU) / len;
    const wlenRe = Math.cos(angle);
    const wlenIm = Math.sin(angle);

    let start = 0;
    while (start < n) {
      let wRe = 1.0;
      let wIm = 0.0;
      for (let k = 0; k < half; k++) {
        const uIdx = start + k;
        const vIdx = uIdx + half;
        const uRe = re[uIdx];
        const uIm = im[uIdx];
        const vRe = re[vIdx] * wRe - im[vIdx] * wIm;
        const vIm = re[vIdx] * wIm + im[vIdx] * wRe;

        re[uIdx | 0] = uRe + vRe;
        im[uIdx | 0] = uIm + vIm;
        re[vIdx | 0] = uRe - vRe;
        im[vIdx | 0] = uIm - vIm;

        const nextWRe = wRe * wlenRe - wIm * wlenIm;
        wIm = wRe * wlenIm + wIm * wlenRe;
        wRe = nextWRe;
      }
      start += len;
    }
    len <<= 1;
  }

  if (inverse) {
    const invN = 1.0 / n;
    for (let i = 0; i < n; i++) {
      re[i] *= invN;
      im[i] *= invN;
    }
  }
}

const BANK_TOKEN = Symbol("WavetableBank");

/** Precomputed band-limited mip-mapped wavetable bank. */
export class WavetableBank {
  #numFrames: number;
  #frameLen: number;
  #frameMask: number;
  #numLevels: number;
  #mipKMax: Uint32Array;
  #mipTables: Float64Array;

  constructor(
    token: symbol,
    numFrames: number,
    frameLen: number,
    mipKMax: Uint32Array,
    mipTables: Float64Array,
  ) {
    if (token !== BANK_TOKEN) {
      throw new InvalidInputError("use WavetableBank.fromFrames or preset constructors");
    }
    this.#numFrames = numFrames;
    this.#frameLen = frameLen;
    this.#frameMask = frameLen - 1;
    this.#numLevels = mipKMax.length;
    this.#mipKMax = mipKMax;
    this.#mipTables = mipTables;

    WAVETABLE_BANK_INTERNALS.set(this, {
      sampleBandlimitedUnchecked: (
        wtPos: number,
        phase: number,
        freqHz: number,
        sampleRateHz: number,
        interp: string,
      ) => this.#sampleBandlimitedInternal(wtPos, phase, freqHz, sampleRateHz, interp),
    });
  }

  /**
   * Build a mip-mapped wavetable bank from raw time-domain frames.
   *
   * Enforces `1 <= frames.length <= MAX_FRAMES (64)`, `frameLen` power-of-two in
   * `[MIN_FRAME_LEN (64), MAX_FRAME_LEN (4096)]`, identical frame lengths, and finite samples
   * with `|s| <= MAX_WAVETABLE_SAMPLE (16.0)`.
   */
  static fromFrames(frames: readonly (readonly number[] | Float64Array)[]): WavetableBank {
    if (!Array.isArray(frames)) {
      throw new InvalidWavetableError("frames must be an array");
    }
    const numFrames = frames.length;
    if (numFrames === 0 || numFrames > MAX_FRAMES) {
      throw new InvalidWavetableError("frame count must be in 1..=64");
    }

    const firstFrame = readOwn(frames, "0");
    let frameLen = 0;
    if (isFloat64Array(firstFrame)) {
      frameLen = firstFrame.length;
    } else if (Array.isArray(firstFrame) && Object.getPrototypeOf(firstFrame) === Array.prototype) {
      frameLen = firstFrame.length;
    } else {
      throw new InvalidWavetableError(`frame 0 must be an array or Float64Array`);
    }

    if (frameLen < MIN_FRAME_LEN || frameLen > MAX_FRAME_LEN || !isPowerOfTwo(frameLen)) {
      throw new InvalidWavetableError("frame_len must be a power of two in 64..=4096");
    }

    const cleanFrames: Float64Array[] = [];
    for (let f = 0; f < numFrames; f++) {
      const rawFrame = readOwn(frames, String(f));
      const isTyped = isFloat64Array(rawFrame);
      const isPlain =
        Array.isArray(rawFrame) && Object.getPrototypeOf(rawFrame) === Array.prototype;
      if (!isTyped && !isPlain) {
        throw new InvalidWavetableError(`frame ${f} must be an array or Float64Array`);
      }
      const len = isTyped ? (rawFrame as Float64Array).length : (rawFrame as unknown[]).length;
      if (len !== frameLen) {
        throw new InvalidWavetableError("all wavetable frames must have identical length");
      }
      const clean = new Float64Array(frameLen);
      for (let i = 0; i < frameLen; i++) {
        const s = isTyped
          ? (rawFrame as Float64Array)[i]
          : readOwn(rawFrame as unknown[], String(i));
        if (typeof s !== "number") {
          throw new InvalidWavetableError(`frame ${f}[${i}] must be a finite number`);
        }
        if (!Number.isFinite(s)) {
          throw new NonFiniteInputError("wavetable_sample");
        }
        if (Math.abs(s) > MAX_WAVETABLE_SAMPLE) {
          throw new InvalidWavetableError("wavetable sample magnitude exceeds MAX_WAVETABLE_SAMPLE");
        }
        clean[i] = flushDenormalUnchecked(s);
      }
      cleanFrames.push(clean);
    }

    const kList: number[] = [];
    let k = frameLen >> 1;
    while (k >= 1) {
      kList.push(k);
      if (k === 1) break;
      k >>= 1;
    }
    const mipKMax = new Uint32Array(kList);
    const numLevels = mipKMax.length;
    const totalSamples = numLevels * numFrames * frameLen;
    if (!Number.isSafeInteger(totalSamples) || totalSamples <= 0) {
      throw new InvalidWavetableError("wavetable storage overflow");
    }

    const mipTables = new Float64Array(totalSamples);
    const baseRe = new Float64Array(frameLen);
    const baseIm = new Float64Array(frameLen);
    const workRe = new Float64Array(frameLen);
    const workIm = new Float64Array(frameLen);
    const halfLen = frameLen >> 1;

    for (let frameIdx = 0; frameIdx < numFrames; frameIdx++) {
      baseRe.set(cleanFrames[frameIdx]);
      baseIm.fill(0.0);
      fftRadix2(baseRe, baseIm, false);

      for (let lvlIdx = 0; lvlIdx < numLevels; lvlIdx++) {
        const kMax = mipKMax[lvlIdx];
        workRe.fill(0.0);
        workIm.fill(0.0);

        workRe[0] = baseRe[0];
        workIm[0] = baseIm[0];

        const taperStart = kMax >= 8 ? Math.floor((kMax * 7) / 8) : kMax + 1;
        for (let bin = 1; bin <= kMax; bin++) {
          let gain: number;
          if (bin >= halfLen) {
            gain = lvlIdx === 0 ? 1.0 : 0.0;
          } else if (bin >= taperStart) {
            const span = kMax - taperStart + 1;
            const pos = (bin - taperStart) / span;
            gain = 0.5 * (1.0 + Math.cos(Math.PI * pos));
          } else {
            gain = 1.0;
          }

          workRe[bin] = baseRe[bin] * gain;
          workIm[bin] = baseIm[bin] * gain;
          const mirror = frameLen - bin;
          if (mirror !== bin) {
            workRe[mirror] = baseRe[mirror] * gain;
            workIm[mirror] = baseIm[mirror] * gain;
          }
        }

        fftRadix2(workRe, workIm, true);

        const offset = (lvlIdx * numFrames + frameIdx) * frameLen;
        for (let i = 0; i < frameLen; i++) {
          if (!Number.isFinite(workRe[i]) || !Number.isFinite(workIm[i])) {
            throw new NonFiniteOutputError();
          }
          mipTables[offset + i] = flushDenormalUnchecked(workRe[i]);
        }
      }
    }

    return new WavetableBank(BANK_TOKEN, numFrames, frameLen, mipKMax, mipTables);
  }

  /** Construct the default 4-frame bank: Sine -> Triangle -> Sawtooth -> Square. */
  static basicShapes(frameLen: number): WavetableBank {
    const len = validateSafeNonNegInt("frame_len", frameLen);
    if (len < MIN_FRAME_LEN || len > MAX_FRAME_LEN || !isPowerOfTwo(len)) {
      throw new InvalidWavetableError("frame_len must be a power of two in 64..=4096");
    }
    const sine = new Float64Array(len);
    const tri = new Float64Array(len);
    const saw = new Float64Array(len);
    const square = new Float64Array(len);

    for (let i = 0; i < len; i++) {
      const p = i / len;
      sine[i] = Math.sin(p * TAU);
      if (p < 0.25) {
        tri[i] = 4.0 * p;
      } else if (p < 0.75) {
        tri[i] = 2.0 - 4.0 * p;
      } else {
        tri[i] = 4.0 * p - 4.0;
      }
      saw[i] = 2.0 * p - 1.0;
      square[i] = p < 0.5 ? 1.0 : -1.0;
    }
    return WavetableBank.fromFrames([sine, tri, saw, square]);
  }

  /** Construct a multi-frame PWM duty-cycle sweep bank (`numFrames in 1..=64`). */
  static pwmSweep(numFrames: number, frameLen: number): WavetableBank {
    const nf = validateSafeNonNegInt("num_frames", numFrames);
    if (nf === 0 || nf > MAX_FRAMES) {
      throw new InvalidWavetableError("frame count must be in 1..=64");
    }
    const len = validateSafeNonNegInt("frame_len", frameLen);
    if (len < MIN_FRAME_LEN || len > MAX_FRAME_LEN || !isPowerOfTwo(len)) {
      throw new InvalidWavetableError("frame_len must be a power of two in 64..=4096");
    }
    const frames: Float64Array[] = [];
    for (let f = 0; f < nf; f++) {
      const t = nf === 1 ? 0.0 : f / (nf - 1);
      const duty = 0.5 - 0.45 * t;
      const frame = new Float64Array(len);
      for (let i = 0; i < len; i++) {
        const p = i / len;
        frame[i] = p < duty ? 1.0 : -1.0;
      }
      frames.push(frame);
    }
    return WavetableBank.fromFrames(frames);
  }

  /** Construct an evolving harmonic additive morph bank (`numFrames in 1..=64`). */
  static harmonicMorph(numFrames: number, frameLen: number): WavetableBank {
    const nf = validateSafeNonNegInt("num_frames", numFrames);
    if (nf === 0 || nf > MAX_FRAMES) {
      throw new InvalidWavetableError("frame count must be in 1..=64");
    }
    const len = validateSafeNonNegInt("frame_len", frameLen);
    if (len < MIN_FRAME_LEN || len > MAX_FRAME_LEN || !isPowerOfTwo(len)) {
      throw new InvalidWavetableError("frame_len must be a power of two in 64..=4096");
    }
    const maxH = Math.min(len >> 2, 32);
    const frames: Float64Array[] = [];
    for (let f = 0; f < nf; f++) {
      const morph = nf === 1 ? 0.0 : f / (nf - 1);
      const activeH = 1.0 + morph * (maxH - 1);
      const frame = new Float64Array(len);
      let norm = 0.0;
      for (let h = 1; h <= maxH; h++) {
        const weight = clampFloat(activeH + 1.0 - h, 0.0, 1.0) / h;
        if (weight > 0.0) {
          norm += weight;
          for (let i = 0; i < len; i++) {
            const p = i / len;
            frame[i] += weight * Math.sin(TAU * h * p);
          }
        }
      }
      if (norm > 0.0) {
        for (let i = 0; i < len; i++) {
          frame[i] /= norm;
        }
      }
      frames.push(frame);
    }
    return WavetableBank.fromFrames(frames);
  }

  /** Number of wavetable frames (`1..=64`). */
  numFrames(): number {
    return this.#numFrames;
  }

  /** Length of each wavetable frame (`64..=4096`, power of two). */
  frameLen(): number {
    return this.#frameLen;
  }

  /** Number of precomputed mip levels. */
  numLevels(): number {
    return this.#numLevels;
  }

  /** Maximum harmonic retained in mip level `level`. */
  levelMaxHarmonic(level: number): number | undefined {
    const lvl = validateSafeNonNegInt("level", level);
    if (lvl >= this.#numLevels) {
      return undefined;
    }
    return this.#mipKMax[lvl];
  }

  /** Read raw sample from precomputed mip level `level` and `frameIdx`. */
  readMipSample(level: number, frameIdx: number, sampleIdx: number): number {
    const lIn = validateSafeNonNegInt("level", level);
    const fIn = validateSafeNonNegInt("frame_idx", frameIdx);
    const sIn = validateSafeNonNegInt("sample_idx", sampleIdx);
    const lvl = lIn < this.#numLevels ? lIn : this.#numLevels - 1;
    const frm = fIn < this.#numFrames ? fIn : this.#numFrames - 1;
    const idx = sIn & this.#frameMask;
    return this.#mipTables[(lvl * this.#numFrames + frm) * this.#frameLen + idx];
  }

  /** Deep-clone this wavetable bank. */
  clone(): WavetableBank {
    return new WavetableBank(
      BANK_TOKEN,
      this.#numFrames,
      this.#frameLen,
      new Uint32Array(this.#mipKMax),
      new Float64Array(this.#mipTables),
    );
  }

  #sampleFramePhase(
    level: number,
    frameIdx: number,
    phase: number,
    interp: string,
  ): number {
    const pos = remEuclid(phase, 1.0) * this.#frameLen;
    const posFloor = Math.floor(pos);
    const i0 = posFloor & this.#frameMask;
    const t = pos - posFloor;
    const base = (level * this.#numFrames + frameIdx) * this.#frameLen;
    const tbl = this.#mipTables;

    if (interp === SampleInterpolation.Linear) {
      const i1 = (i0 + 1) & this.#frameMask;
      return convexMixFast(tbl[base + i0], tbl[base + i1], t);
    }

    const im1 = (i0 + this.#frameLen - 1) & this.#frameMask;
    const i1 = (i0 + 1) & this.#frameMask;
    const i2 = (i0 + 2) & this.#frameMask;
    const ym1 = tbl[base + im1];
    const y0 = tbl[base + i0];
    const y1 = tbl[base + i1];
    const y2 = tbl[base + i2];

    const c0 = y0;
    const c1 = 0.5 * (y1 - ym1);
    const c2 = ym1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
    const c3 = 0.5 * (y2 - ym1) + 1.5 * (y0 - y1);
    return flushDenormalUnchecked(((c3 * t + c2) * t + c1) * t + c0);
  }

  #evalLevel(
    lvl: number,
    f0: number,
    f1: number,
    fFrac: number,
    phase: number,
    interp: string,
  ): number {
    const s0 = this.#sampleFramePhase(lvl, f0, phase, interp);
    if (f1 === f0 || fFrac === 0.0) {
      return s0;
    }
    const s1 = this.#sampleFramePhase(lvl, f1, phase, interp);
    return convexMixFast(s0, s1, fFrac);
  }

  #sampleBandlimitedInternal(
    wtPos: number,
    phase: number,
    freqHz: number,
    sampleRateHz: number,
    interp: string,
  ): number {
    if (
      !Number.isFinite(freqHz) ||
      !Number.isFinite(sampleRateHz) ||
      freqHz <= 0.0 ||
      sampleRateHz <= 0.0 ||
      freqHz >= 0.495 * sampleRateHz
    ) {
      return 0.0;
    }

    const nyquistK = Math.max((0.49 * sampleRateHz) / freqHz, 1.0);
    let chosenLvl = this.#numLevels - 1;
    for (let lvlIdx = 0; lvlIdx < this.#numLevels; lvlIdx++) {
      if (this.#mipKMax[lvlIdx] <= nyquistK) {
        chosenLvl = lvlIdx;
        break;
      }
    }

    const wtClamped = Number.isFinite(wtPos) ? clampFloat(wtPos, 0.0, 1.0) : 0.0;
    const fPos = wtClamped * (this.#numFrames - 1);
    const f0 = Math.floor(fPos);
    const f1 = f0 + 1 < this.#numFrames ? f0 + 1 : this.#numFrames - 1;
    const fFrac = fPos - f0;

    const sFine = this.#evalLevel(chosenLvl, f0, f1, fFrac, phase, interp);
    if (chosenLvl + 1 < this.#numLevels) {
      const kLvl = this.#mipKMax[chosenLvl];
      const alpha = clampFloat(nyquistK / kLvl - 1.0, 0.0, 1.0);
      const sCoarse = this.#evalLevel(chosenLvl + 1, f0, f1, fFrac, phase, interp);
      return convexMixFast(sCoarse, sFine, alpha);
    }
    return sFine;
  }

  /**
   * Evaluate the band-limited mip-mapped wavetable at `(wtPos, phase)` for `freqHz`
   * at `sampleRateHz` (validates inputs at entry).
   */
  sampleBandlimited(
    wtPos: number,
    phase: number,
    freqHz: number,
    sampleRateHz: number,
    interp: SampleInterpolation,
  ): number {
    const wp = validateFinite("wt_pos", wtPos);
    const ph = validateFinite("phase", phase);
    const hz = validateFinite("freq_hz", freqHz);
    const sr = validateSampleRate(sampleRateHz);
    if (typeof interp !== "string" || !VALID_INTERPOLATIONS.has(interp)) {
      throw new InvalidInputError(`invalid SampleInterpolation: ${safeFormatValue(interp)}`);
    }
    return this.#sampleBandlimitedInternal(wp, ph, hz, sr, interp);
  }
}

/** Configuration for the wavetable oscillator + unison + shapers. */
export interface WavetableConfig {
  /** Frame morph position (`0.0..=1.0`). */
  wtPos: number;
  /** Sample interpolation kernel. */
  interpolation: SampleInterpolation;
  /** Number of unison voices (`1..=8`). */
  unisonVoices: number;
  /** Symmetric unison detune spread in cents (`0.0..=100.0`). */
  unisonDetuneCents: number;
  /** Stereo spread across unison voices (`0.0..=1.0`). */
  stereoSpread: number;
  /** Casio CZ-style phase distortion amount (`0.0..=1.0`). */
  phaseDistortion: number;
  /** Sinusoidal wavefolder drive (`1.0..=16.0`). */
  wavefoldDrive: number;
  /** Wet mix of wavefolder (`0.0..=1.0`). */
  wavefoldMix: number;
  /** Spectral tilt (`-1.0` dark / low-pass .. `0.0` flat .. `+1.0` bright / high-pass). */
  spectralTilt: number;
}

/** Default wavetable oscillator configuration. */
export function defaultWavetableConfig(): WavetableConfig {
  return Object.freeze({
    wtPos: 0.35,
    interpolation: SampleInterpolation.CubicHermite,
    unisonVoices: 1,
    unisonDetuneCents: 12.0,
    stereoSpread: 0.5,
    phaseDistortion: 0.0,
    wavefoldDrive: 1.0,
    wavefoldMix: 0.0,
    spectralTilt: 0.0,
  });
}

/** Validate and normalize a `WavetableConfig` (**CWE-1321**). */
export function validateWavetableConfig(cfg: unknown): WavetableConfig {
  const obj = validateConfigObject("wavetable_config", cfg);
  const wtPos = validateUnit("wt_pos", readOwn(obj, "wtPos"));
  const interp = readOwn(obj, "interpolation");
  if (typeof interp !== "string" || !VALID_INTERPOLATIONS.has(interp)) {
    throw new InvalidInputError(`invalid SampleInterpolation: ${safeFormatValue(interp)}`);
  }
  const rawUni = readOwn(obj, "unisonVoices");
  if (typeof rawUni !== "number") {
    throw new InvalidInputError(`unison_voices must be an integer; got ${safeFormatValue(rawUni)}`);
  }
  if (!Number.isFinite(rawUni)) {
    throw new NonFiniteInputError("unison_voices");
  }
  if (!Number.isSafeInteger(rawUni) || rawUni === 0 || rawUni > MAX_UNISON) {
    throw new InvalidParameterError("unison_voices", `must be an integer in 1..=${MAX_UNISON}`);
  }
  return Object.freeze({
    wtPos,
    interpolation: interp as SampleInterpolation,
    unisonVoices: rawUni,
    unisonDetuneCents: validateRange(
      "unison_detune_cents",
      readOwn(obj, "unisonDetuneCents"),
      0.0,
      MAX_UNISON_DETUNE_CENTS,
    ),
    stereoSpread: validateUnit("stereo_spread", readOwn(obj, "stereoSpread")),
    phaseDistortion: validateUnit("phase_distortion", readOwn(obj, "phaseDistortion")),
    wavefoldDrive: validateRange(
      "wavefold_drive",
      readOwn(obj, "wavefoldDrive"),
      1.0,
      MAX_WAVEFOLD_DRIVE,
    ),
    wavefoldMix: validateUnit("wavefold_mix", readOwn(obj, "wavefoldMix")),
    spectralTilt: validateBipolar("spectral_tilt", readOwn(obj, "spectralTilt")),
  });
}

function warpPhaseDistortionUnchecked(phase: number, pdAmount: number): number {
  const p = remEuclid(phase, 1.0);
  if (pdAmount === 0.0) {
    return flushDenormalUnchecked(p);
  }
  const pivot = 0.5 - 0.45 * pdAmount;
  const out = p < pivot ? 0.5 * (p / pivot) : 0.5 + 0.5 * ((p - pivot) / (1.0 - pivot));
  return flushDenormalUnchecked(out);
}

/** Apply Casio CZ-style continuous phase distortion in `[0.0, 1.0)`. */
export function warpPhaseDistortion(phase: number, pdAmount: number): number {
  const validPhase = validateFinite("phase", phase);
  const validPd = validateUnit("pdAmount", pdAmount);
  return warpPhaseDistortionUnchecked(validPhase, validPd);
}

function applyWavefolderUnchecked(x: number, drive: number, mix: number): number {
  const xc = clampFloat(x, -4.0, 4.0);
  if (mix === 0.0) {
    return flushDenormalUnchecked(xc);
  }
  const folded = Math.sin(xc * drive * FRAC_PI_2);
  return convexMixFast(xc, folded, mix);
}

/** Apply O(1) bounded sinusoidal wavefolder. */
export function applyWavefolder(x: number, drive: number, mix: number): number {
  const vx = validateFinite("x", x);
  const vd = validateRange("drive", drive, 1.0, MAX_WAVEFOLD_DRIVE);
  const vm = validateUnit("mix", mix);
  return applyWavefolderUnchecked(vx, vd, vm);
}

function computeTiltAlpha(sr: number): number {
  const w = clampFloat((TAU * 1_000.0) / sr, 1.0e-4, 1.5);
  return clampFloat(1.0 - Math.exp(-w), 1.0e-6, 0.999);
}

/** Per-voice wavetable oscillator state (zero heap allocations during rendering). */
export class WavetableVoiceState {
  #sampleRateHz: number;
  #phases: Float64Array;
  #tiltLpL: number;
  #tiltLpR: number;
  #tiltAlpha: number;

  constructor(sampleRateHz: number) {
    const sr = validateSampleRate(sampleRateHz);
    this.#sampleRateHz = sr;
    this.#phases = new Float64Array(MAX_UNISON);
    this.#tiltLpL = 0.0;
    this.#tiltLpR = 0.0;
    this.#tiltAlpha = computeTiltAlpha(sr);

    WAVETABLE_VOICE_INTERNALS.set(this, {
      setSampleRateUnchecked: (nextSr: number) => {
        this.#sampleRateHz = nextSr;
        this.#tiltAlpha = computeTiltAlpha(nextSr);
      },
      noteOnUnchecked: (unisonVoices: number) => {
        this.#noteOnInternal(unisonVoices);
      },
      resetUnchecked: () => {
        this.reset();
      },
      processSampleUnchecked: (
        bank: WavetableBank,
        cfg: WavetableConfig,
        noteHz: number,
        wtPosOffset: number,
        outStereo: Float64Array,
      ) => {
        this.#processSampleInternal(bank, cfg, noteHz, wtPosOffset, outStereo);
      },
      copyFrom: (other: WavetableVoiceState) => {
        this.#copyFromInternal(other);
      },
    });
  }

  #noteOnInternal(unisonVoices: number): void {
    const n = Math.max(1, Math.min(MAX_UNISON, unisonVoices));
    for (let i = 0; i < MAX_UNISON; i++) {
      this.#phases[i] = n === 1 ? 0.0 : i / n;
    }
    this.#tiltLpL = 0.0;
    this.#tiltLpR = 0.0;
  }

  #copyFromInternal(other: WavetableVoiceState): void {
    this.#sampleRateHz = other.#sampleRateHz;
    this.#phases.set(other.#phases);
    this.#tiltLpL = other.#tiltLpL;
    this.#tiltLpR = other.#tiltLpR;
    this.#tiltAlpha = other.#tiltAlpha;
  }

  #processSampleInternal(
    bank: WavetableBank,
    cfg: WavetableConfig,
    noteHz: number,
    wtPosOffset: number,
    outStereo: Float64Array,
  ): void {
    const bankInt = WAVETABLE_BANK_INTERNALS.get(bank);
    if (bankInt === undefined) {
      throw new InvalidInputError("bank must be a valid WavetableBank");
    }
    const sr = this.#sampleRateHz;
    const baseHz = Number.isFinite(noteHz) && noteHz > 0.0 ? noteHz : 0.0;
    const nUni = Math.max(1, Math.min(MAX_UNISON, cfg.unisonVoices));
    const wtPos = clampFloat(
      cfg.wtPos + (Number.isFinite(wtPosOffset) ? wtPosOffset : 0.0),
      0.0,
      1.0,
    );
    const spread = clampFloat(cfg.stereoSpread, 0.0, 1.0);
    const detuneCents = clampFloat(cfg.unisonDetuneCents, 0.0, MAX_UNISON_DETUNE_CENTS);

    let sumL = 0.0;
    let sumR = 0.0;

    for (let u = 0; u < nUni; u++) {
      const normOffset = nUni === 1 ? 0.0 : u / (nUni - 1) - 0.5;
      const cents = normOffset * detuneCents;
      const freqU = baseHz * Math.pow(2.0, cents / 1200.0);

      const phaseU = this.#phases[u];
      const warpedPhase = warpPhaseDistortionUnchecked(phaseU, cfg.phaseDistortion);
      const raw = bankInt.sampleBandlimitedUnchecked(
        wtPos,
        warpedPhase,
        freqU,
        sr,
        cfg.interpolation,
      );
      const shaped = applyWavefolderUnchecked(raw, cfg.wavefoldDrive, cfg.wavefoldMix);

      const phaseInc =
        Number.isFinite(freqU) && freqU > 0.0 && freqU < 0.495 * sr ? freqU / sr : 0.0;
      const nextP = remEuclid(phaseU + phaseInc, 1.0);
      this.#phases[u] = Number.isFinite(nextP) ? nextP : 0.0;

      const pan = clampFloat(normOffset * 2.0 * spread, -1.0, 1.0);
      const theta = (pan + 1.0) * 0.25 * Math.PI;
      sumL += shaped * Math.cos(theta);
      sumR += shaped * Math.sin(theta);
    }

    const normUni = 1.0 / nUni;
    const monoNorm = nUni === 1 ? Math.SQRT2 : 1.0;
    const preL = flushDenormalUnchecked(sumL * normUni * monoNorm);
    const preR = flushDenormalUnchecked(sumR * normUni * monoNorm);

    const tilt = clampFloat(cfg.spectralTilt, -1.0, 1.0);
    if (tilt === 0.0) {
      outStereo[0] = preL;
      outStereo[1] = preR;
      return;
    }

    const a = this.#tiltAlpha;
    this.#tiltLpL = flushDenormalUnchecked(this.#tiltLpL + a * (preL - this.#tiltLpL));
    this.#tiltLpR = flushDenormalUnchecked(this.#tiltLpR + a * (preR - this.#tiltLpR));

    const hpL = preL - this.#tiltLpL;
    const hpR = preR - this.#tiltLpR;

    outStereo[0] = flushDenormalUnchecked(preL + tilt * (hpL - this.#tiltLpL) * 0.5);
    outStereo[1] = flushDenormalUnchecked(preR + tilt * (hpR - this.#tiltLpR) * 0.5);
  }

  /** Update sample rate without heap allocation. */
  setSampleRate(sampleRateHz: number): void {
    const sr = validateSampleRate(sampleRateHz);
    this.#sampleRateHz = sr;
    this.#tiltAlpha = computeTiltAlpha(sr);
  }

  /** Trigger note-on with deterministic spread initial phases across unison voices. */
  noteOn(unisonVoices: number): void {
    const n = validateSafeNonNegInt("unison_voices", unisonVoices);
    if (n === 0 || n > MAX_UNISON) {
      throw new InvalidParameterError("unison_voices", `must be in 1..=${MAX_UNISON}, got ${n}`);
    }
    this.#noteOnInternal(n);
  }

  /** Reset all unison phases and filter states. */
  reset(): void {
    this.#phases.fill(0.0);
    this.#tiltLpL = 0.0;
    this.#tiltLpR = 0.0;
  }

  /** Deep-clone this wavetable voice state. */
  clone(): WavetableVoiceState {
    const copy = new WavetableVoiceState(this.#sampleRateHz);
    copy.#copyFromInternal(this);
    return copy;
  }

  /**
   * Render one stereo `[left, right]` wavetable sample with unison, phase distortion,
   * wavefolder, and spectral tilt (validates inputs at entry).
   */
  processSample(
    bank: WavetableBank,
    cfg: WavetableConfig,
    noteHz: number,
    wtPosOffset: number,
  ): readonly [number, number] {
    if (!(bank instanceof WavetableBank) || !WAVETABLE_BANK_INTERNALS.has(bank)) {
      throw new InvalidInputError("bank must be a WavetableBank instance");
    }
    const validCfg = validateWavetableConfig(cfg);
    const hz = validateFinite("note_hz", noteHz);
    const offset = validateFinite("wt_pos_offset", wtPosOffset);
    const out = new Float64Array(2);
    this.#processSampleInternal(bank, validCfg, hz, offset, out);
    return Object.freeze([out[0], out[1]] as const);
  }
}
