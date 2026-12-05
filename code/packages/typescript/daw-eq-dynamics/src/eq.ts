/**
 * 8-Band Parametric Equalizer with pole-checked **ZDF State-Variable (TPT SVF)**
 * and **DFII-T Biquad** filter topologies (`DAW05`).
 *
 * ## Literate Design Overview
 *
 * Every `EqBand` specifies:
 * - `EqBandType`: `Hpf`, `Lpf`, `Bandpass`, `Notch`, `Peaking`, `LowShelf`, `HighShelf`.
 * - `EqTopology`: `ZdfSvf` (Cytomic trapezoidal-integrated SVF, immune to
 *   audio-rate modulation artifacts) or `BiquadDf2t` (RBJ Audio EQ Cookbook
 *   Direct Form II Transposed).
 * - `freqHz`: strictly guarded inside `(0.0, 0.495 * sampleRateHz)`.
 * - `q`: strictly positive resonance factor (`q === 0.0` throws `ZeroDivisionError`,
 *   bounds `[MIN_Q, MAX_Q] = [1e-4, 1000.0]`).
 * - `gainDb`: bounded within `[-36.0, +36.0] dB` (used by `Peaking`,
 *   `LowShelf`, `HighShelf`, and validated on all band types).
 *
 * Before any band is committed, both topologies undergo an explicit Jury
 * stability-triangle check (`|a2| < 1`, `1 + a1 + a2 > 0`, `1 - a1 + a2 > 0`)
 * and exact pole-radius evaluation (`max(|p1|, |p2|) < 1.0`).
 *
 * ```
 *   ZDF SVF (Cytomic TPT):
 *     v3 = x - z2
 *     v1 = a1 * z1 + a2 * v3
 *     v2 = z2 + a2 * z1 + a3 * v3
 *     z1' = 2 * v1 - z1,   z2' = 2 * v2 - z2
 *     y  = m0 * x + m1 * v1 + m2 * v2
 * ```
 */

import {
  InvalidInputError,
  LimitExceededError,
  MAX_EQ_BANDS,
  MAX_EQ_GAIN_DB,
  MAX_Q,
  MIN_EQ_GAIN_DB,
  MIN_Q,
  NYQUIST_GUARD_RATIO,
  NonFiniteOutputError,
  OutOfRangeError,
  ShapeMismatchError,
  UnstableFilterError,
  ZeroDivisionError,
  flushDenormalUnchecked,
  readOwn,
  safeFormatValue,
  validateBoolean,
  validateChannels,
  validateConfigObject,
  validateFinite,
  validateMutableAudioBlock,
  validatePositiveNonzero,
  validateRange,
  validateSafeNonNegInt,
  validateSampleRate,
} from "./error.js";

/** Filter response shape for an `EqBand`. */
export const EqBandType = Object.freeze({
  /** 2-pole High-Pass Filter. */
  Hpf: "Hpf",
  /** 2-pole Low-Pass Filter. */
  Lpf: "Lpf",
  /** Constant 0 dB peak Band-Pass Filter. */
  Bandpass: "Bandpass",
  /** Band-Reject / Notch Filter. */
  Notch: "Notch",
  /** Parametric Bell / Peaking EQ. */
  Peaking: "Peaking",
  /** Low-Shelf EQ. */
  LowShelf: "LowShelf",
  /** High-Shelf EQ. */
  HighShelf: "HighShelf",
} as const);

export type EqBandType = (typeof EqBandType)[keyof typeof EqBandType];

const VALID_BAND_TYPES = new Set<string>(Object.values(EqBandType));

/** Discrete filter realization topology. */
export const EqTopology = Object.freeze({
  /** Zero-Delay Feedback (Trapezoidal TPT) State-Variable Filter. */
  ZdfSvf: "ZdfSvf",
  /** Direct Form II Transposed biquad (RBJ Audio EQ Cookbook). */
  BiquadDf2t: "BiquadDf2t",
} as const);

export type EqTopology = (typeof EqTopology)[keyof typeof EqTopology];

const VALID_TOPOLOGIES = new Set<string>(Object.values(EqTopology));

/** Configuration for one band of `ParametricEq`. */
export interface EqBand {
  /** Whether the band processes audio (`false` = clean bypass). */
  enabled: boolean;
  /** Filter shape (`Hpf`, `Lpf`, `Bandpass`, `Notch`, `Peaking`, `LowShelf`, `HighShelf`). */
  bandType: EqBandType;
  /** Internal filter topology (`ZdfSvf` or `BiquadDf2t`). */
  topology: EqTopology;
  /** Center / corner frequency in Hz (`0 < freqHz < 0.495 * sampleRateHz`). */
  freqHz: number;
  /** Quality / resonance factor (`q > 0`, in `[1e-4, 1000.0]`). */
  q: number;
  /** Boost / cut in dB (`[-36.0, +36.0]`). */
  gainDb: number;
}

/** Return a fresh default `EqBand` (enabled 1 kHz peaking bell at 0 dB, Butterworth Q). */
export function defaultEqBand(): EqBand {
  return {
    enabled: true,
    bandType: EqBandType.Peaking,
    topology: EqTopology.ZdfSvf,
    freqHz: 1_000.0,
    q: Math.SQRT1_2,
    gainDb: 0.0,
  };
}

interface BiquadCoeffs {
  readonly kind: "biquad";
  readonly b0: number;
  readonly b1: number;
  readonly b2: number;
  readonly a1: number;
  readonly a2: number;
  readonly maxPoleRadius: number;
}

interface SvfCoeffs {
  readonly kind: "svf";
  readonly a1: number;
  readonly a2: number;
  readonly a3: number;
  readonly m0: number;
  readonly m1: number;
  readonly m2: number;
  readonly maxPoleRadius: number;
}

type DesignedCoeffs = SvfCoeffs | BiquadCoeffs;

interface BandSlot {
  config: EqBand;
  coeffs: DesignedCoeffs;
  z1: Float64Array;
  z2: Float64Array;
}

/**
 * Verify Jury stability triangle (`|a2| < 1`, `1 + a1 + a2 > 0`, `1 - a1 + a2 > 0`)
 * and return exact maximum discrete pole magnitude `max(|p1|, |p2|) < 1.0`.
 */
export function verifyBiquadPoles(a1: number, a2: number): number {
  if (!Number.isFinite(a1) || !Number.isFinite(a2)) {
    throw new UnstableFilterError("non-finite denominator coefficients");
  }
  if (Math.abs(a2) >= 1.0 || 1.0 + a1 + a2 <= 0.0 || 1.0 - a1 + a2 <= 0.0) {
    throw new UnstableFilterError(`Jury stability triangle violated (a1=${a1}, a2=${a2})`);
  }
  const disc = a1 * a1 - 4.0 * a2;
  let maxRadius: number;
  if (disc < 0.0) {
    if (a2 < 0.0) {
      throw new UnstableFilterError("negative a2 with negative discriminant");
    }
    maxRadius = Math.sqrt(a2);
  } else {
    maxRadius = (Math.abs(a1) + Math.sqrt(disc)) * 0.5;
  }
  if (!Number.isFinite(maxRadius) || maxRadius >= 1.0) {
    throw new UnstableFilterError(`pole radius ${maxRadius} >= 1.0`);
  }
  return maxRadius;
}

function designSvf(
  fs: number,
  bandType: EqBandType,
  freqHz: number,
  q: number,
  gainDb: number,
): SvfCoeffs {
  const g0 = Math.tan((Math.PI * freqHz) / fs);
  const amp = Math.pow(10.0, gainDb / 40.0);
  if (!Number.isFinite(g0) || g0 <= 0.0 || !Number.isFinite(amp) || amp <= 0.0) {
    throw new UnstableFilterError("non-finite or non-positive SVF warp/gain");
  }

  let g: number;
  let k: number;
  let m0: number;
  let m1: number;
  let m2: number;

  switch (bandType) {
    case EqBandType.Lpf:
      g = g0;
      k = 1.0 / q;
      m0 = 0.0;
      m1 = 0.0;
      m2 = 1.0;
      break;
    case EqBandType.Hpf:
      g = g0;
      k = 1.0 / q;
      m0 = 1.0;
      m1 = -k;
      m2 = -1.0;
      break;
    case EqBandType.Bandpass:
      g = g0;
      k = 1.0 / q;
      m0 = 0.0;
      m1 = k;
      m2 = 0.0;
      break;
    case EqBandType.Notch:
      g = g0;
      k = 1.0 / q;
      m0 = 1.0;
      m1 = -k;
      m2 = 0.0;
      break;
    case EqBandType.Peaking:
      g = g0;
      k = 1.0 / (q * amp);
      m0 = 1.0;
      m1 = k * (amp * amp - 1.0);
      m2 = 0.0;
      break;
    case EqBandType.LowShelf:
      g = g0 / Math.sqrt(amp);
      k = 1.0 / q;
      m0 = 1.0;
      m1 = k * (amp - 1.0);
      m2 = amp * amp - 1.0;
      break;
    case EqBandType.HighShelf:
      g = g0 * Math.sqrt(amp);
      k = 1.0 / q;
      m0 = amp * amp;
      m1 = k * (1.0 - amp) * amp;
      m2 = 1.0 - amp * amp;
      break;
  }

  const d0 = 1.0 + g * (g + k);
  if (!Number.isFinite(d0) || d0 <= 0.0) {
    throw new UnstableFilterError("SVF denominator non-positive");
  }
  const a1 = 1.0 / d0;
  const a2 = g * a1;
  const a3 = g * a2;

  // Equivalent discrete denominator `1 + a1_eq z^-1 + a2_eq z^-2` via bilinear s -> (1/g)*(1-z^-1)/(1+z^-1).
  const a1Eq = (2.0 * (g * g - 1.0)) / d0;
  const a2Eq = (1.0 - k * g + g * g) / d0;
  const maxPoleRadius = verifyBiquadPoles(a1Eq, a2Eq);

  return {
    kind: "svf",
    a1,
    a2,
    a3,
    m0,
    m1,
    m2,
    maxPoleRadius,
  };
}

function designBiquad(
  fs: number,
  bandType: EqBandType,
  freqHz: number,
  q: number,
  gainDb: number,
): BiquadCoeffs {
  const w0 = (2.0 * Math.PI * freqHz) / fs;
  const cosW0 = Math.cos(w0);
  const sinW0 = Math.sin(w0);
  const alpha = sinW0 / (2.0 * q);
  const amp = Math.pow(10.0, gainDb / 40.0);
  if (!Number.isFinite(alpha) || !Number.isFinite(amp) || amp <= 0.0) {
    throw new UnstableFilterError("non-finite RBJ biquad design parameters");
  }

  let b0: number;
  let b1: number;
  let b2: number;
  let a0: number;
  let a1: number;
  let a2: number;

  switch (bandType) {
    case EqBandType.Lpf:
      b0 = (1.0 - cosW0) * 0.5;
      b1 = 1.0 - cosW0;
      b2 = (1.0 - cosW0) * 0.5;
      a0 = 1.0 + alpha;
      a1 = -2.0 * cosW0;
      a2 = 1.0 - alpha;
      break;
    case EqBandType.Hpf:
      b0 = (1.0 + cosW0) * 0.5;
      b1 = -(1.0 + cosW0);
      b2 = (1.0 + cosW0) * 0.5;
      a0 = 1.0 + alpha;
      a1 = -2.0 * cosW0;
      a2 = 1.0 - alpha;
      break;
    case EqBandType.Bandpass:
      b0 = alpha;
      b1 = 0.0;
      b2 = -alpha;
      a0 = 1.0 + alpha;
      a1 = -2.0 * cosW0;
      a2 = 1.0 - alpha;
      break;
    case EqBandType.Notch:
      b0 = 1.0;
      b1 = -2.0 * cosW0;
      b2 = 1.0;
      a0 = 1.0 + alpha;
      a1 = -2.0 * cosW0;
      a2 = 1.0 - alpha;
      break;
    case EqBandType.Peaking:
      b0 = 1.0 + alpha * amp;
      b1 = -2.0 * cosW0;
      b2 = 1.0 - alpha * amp;
      a0 = 1.0 + alpha / amp;
      a1 = -2.0 * cosW0;
      a2 = 1.0 - alpha / amp;
      break;
    case EqBandType.LowShelf: {
      const twoSqrtAAlpha = 2.0 * Math.sqrt(amp) * alpha;
      b0 = amp * ((amp + 1.0) - (amp - 1.0) * cosW0 + twoSqrtAAlpha);
      b1 = 2.0 * amp * ((amp - 1.0) - (amp + 1.0) * cosW0);
      b2 = amp * ((amp + 1.0) - (amp - 1.0) * cosW0 - twoSqrtAAlpha);
      a0 = (amp + 1.0) + (amp - 1.0) * cosW0 + twoSqrtAAlpha;
      a1 = -2.0 * ((amp - 1.0) + (amp + 1.0) * cosW0);
      a2 = (amp + 1.0) + (amp - 1.0) * cosW0 - twoSqrtAAlpha;
      break;
    }
    case EqBandType.HighShelf: {
      const twoSqrtAAlpha = 2.0 * Math.sqrt(amp) * alpha;
      b0 = amp * ((amp + 1.0) + (amp - 1.0) * cosW0 + twoSqrtAAlpha);
      b1 = -2.0 * amp * ((amp - 1.0) + (amp + 1.0) * cosW0);
      b2 = amp * ((amp + 1.0) + (amp - 1.0) * cosW0 - twoSqrtAAlpha);
      a0 = (amp + 1.0) - (amp - 1.0) * cosW0 + twoSqrtAAlpha;
      a1 = 2.0 * ((amp - 1.0) - (amp + 1.0) * cosW0);
      a2 = (amp + 1.0) - (amp - 1.0) * cosW0 - twoSqrtAAlpha;
      break;
    }
  }

  if (!Number.isFinite(a0) || a0 === 0.0) {
    throw new ZeroDivisionError("a0");
  }
  const invA0 = 1.0 / a0;
  const b0n = b0 * invA0;
  const b1n = b1 * invA0;
  const b2n = b2 * invA0;
  const a1n = a1 * invA0;
  const a2n = a2 * invA0;
  if (!Number.isFinite(b0n) || !Number.isFinite(b1n) || !Number.isFinite(b2n)) {
    throw new UnstableFilterError("non-finite biquad numerator coefficients");
  }
  const maxPoleRadius = verifyBiquadPoles(a1n, a2n);
  return {
    kind: "biquad",
    b0: b0n,
    b1: b1n,
    b2: b2n,
    a1: a1n,
    a2: a2n,
    maxPoleRadius,
  };
}

function validateAndDesignBand(
  sampleRateHz: number,
  rawBand: unknown,
): { config: EqBand; coeffs: DesignedCoeffs } {
  validateConfigObject("EqBand", rawBand);
  const b = rawBand as object;
  const enabled = validateBoolean("enabled", readOwn(b, "enabled"));
  const rawBandType = readOwn(b, "bandType");
  if (typeof rawBandType !== "string" || !VALID_BAND_TYPES.has(rawBandType)) {
    throw new InvalidInputError(`invalid EqBandType: ${safeFormatValue(rawBandType)}`);
  }
  const rawTopology = readOwn(b, "topology");
  if (typeof rawTopology !== "string" || !VALID_TOPOLOGIES.has(rawTopology)) {
    throw new InvalidInputError(`invalid EqTopology: ${safeFormatValue(rawTopology)}`);
  }

  const freq = validateFinite("freq_hz", readOwn(b, "freqHz"));
  const nyquistLimit = NYQUIST_GUARD_RATIO * sampleRateHz;
  if (freq <= 0.0 || freq >= nyquistLimit) {
    throw new OutOfRangeError(
      "freq_hz",
      `must satisfy 0 < freq_hz < ${nyquistLimit} (0.495 * fs), got ${freq}`,
    );
  }
  const q = validatePositiveNonzero("q", readOwn(b, "q"), MIN_Q, MAX_Q);
  const gainDb = validateRange("gain_db", readOwn(b, "gainDb"), MIN_EQ_GAIN_DB, MAX_EQ_GAIN_DB);

  const bandType = rawBandType as EqBandType;
  const topology = rawTopology as EqTopology;
  const config: EqBand = {
    enabled,
    bandType,
    topology,
    freqHz: freq,
    q,
    gainDb,
  };

  const coeffs =
    topology === EqTopology.ZdfSvf
      ? designSvf(sampleRateHz, bandType, freq, q, gainDb)
      : designBiquad(sampleRateHz, bandType, freq, q, gainDb);

  return { config, coeffs };
}

function processSlotSample(
  enabled: boolean,
  coeffs: DesignedCoeffs,
  z1Arr: Float64Array,
  z2Arr: Float64Array,
  ch: number,
  x: number,
): number {
  if (!enabled) {
    return x;
  }
  if (coeffs.kind === "svf") {
    const z1 = z1Arr[ch];
    const z2 = z2Arr[ch];
    const v3 = x - z2;
    const v1 = coeffs.a1 * z1 + coeffs.a2 * v3;
    const v2 = z2 + coeffs.a2 * z1 + coeffs.a3 * v3;
    const nextIc1 = 2.0 * v1 - z1;
    const nextIc2 = 2.0 * v2 - z2;
    const out = coeffs.m0 * x + coeffs.m1 * v1 + coeffs.m2 * v2;
    if (!Number.isFinite(nextIc1) || !Number.isFinite(nextIc2) || !Number.isFinite(out)) {
      throw new NonFiniteOutputError();
    }
    z1Arr[ch] = flushDenormalUnchecked(nextIc1);
    z2Arr[ch] = flushDenormalUnchecked(nextIc2);
    return flushDenormalUnchecked(out);
  }
  const z1 = z1Arr[ch];
  const z2 = z2Arr[ch];
  const out = coeffs.b0 * x + z1;
  const nextS1 = coeffs.b1 * x - coeffs.a1 * out + z2;
  const nextS2 = coeffs.b2 * x - coeffs.a2 * out;
  if (!Number.isFinite(out) || !Number.isFinite(nextS1) || !Number.isFinite(nextS2)) {
    throw new NonFiniteOutputError();
  }
  z1Arr[ch] = flushDenormalUnchecked(nextS1);
  z2Arr[ch] = flushDenormalUnchecked(nextS2);
  return flushDenormalUnchecked(out);
}

/**
 * 8-band multichannel Parametric Equalizer (`DAW05`).
 */
export class ParametricEq {
  readonly #sampleRateHz: number;
  readonly #channels: number;
  #bands: BandSlot[];

  /**
   * Construct a `ParametricEq` with up to `MAX_EQ_BANDS` (`8`) validated bands.
   */
  constructor(sampleRateHz: number, channels: number, bands: readonly EqBand[]) {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    if (!Array.isArray(bands)) {
      throw new InvalidInputError(`bands must be an array; got ${safeFormatValue(bands)}`);
    }
    if (bands.length > MAX_EQ_BANDS) {
      throw new LimitExceededError("MAX_EQ_BANDS", bands.length, MAX_EQ_BANDS);
    }

    const slots: BandSlot[] = [];
    for (let i = 0; i < bands.length; i++) {
      const designed = validateAndDesignBand(sr, readOwn(bands, String(i)));
      slots.push({
        config: designed.config,
        coeffs: designed.coeffs,
        z1: new Float64Array(ch),
        z2: new Float64Array(ch),
      });
    }

    this.#sampleRateHz = sr;
    this.#channels = ch;
    this.#bands = slots;
  }

  /** Configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Configured channel count. */
  get channels(): number {
    return this.#channels;
  }

  /** Number of configured EQ bands (`0..=8`). */
  get bandCount(): number {
    return this.#bands.length;
  }

  /** Read-only copy of band `index` configuration. */
  band(index: number): EqBand | undefined {
    if (!Number.isSafeInteger(index) || index < 0 || index >= this.#bands.length) {
      return undefined;
    }
    return { ...this.#bands[index].config };
  }

  /** Maximum discrete pole magnitude `max(|p1|, |p2|) < 1.0` proved for band `index`. */
  bandMaxPoleRadius(index: number): number | undefined {
    if (!Number.isSafeInteger(index) || index < 0 || index >= this.#bands.length) {
      return undefined;
    }
    return this.#bands[index].coeffs.maxPoleRadius;
  }

  /**
   * Atomically replace all bands (`<= MAX_EQ_BANDS`), preserving existing state if
   * any band fails validation or pole stability.
   */
  setBands(bands: readonly EqBand[]): void {
    if (!Array.isArray(bands)) {
      throw new InvalidInputError(`bands must be an array; got ${safeFormatValue(bands)}`);
    }
    if (bands.length > MAX_EQ_BANDS) {
      throw new LimitExceededError("MAX_EQ_BANDS", bands.length, MAX_EQ_BANDS);
    }
    const newSlots: BandSlot[] = [];
    for (let i = 0; i < bands.length; i++) {
      const designed = validateAndDesignBand(this.#sampleRateHz, readOwn(bands, String(i)));
      newSlots.push({
        config: designed.config,
        coeffs: designed.coeffs,
        z1: new Float64Array(this.#channels),
        z2: new Float64Array(this.#channels),
      });
    }
    this.#bands = newSlots;
  }

  /**
   * Atomically update band `index`, preserving its filter delay memory on success
   * and leaving state untouched on error.
   */
  setBand(index: number, band: EqBand): void {
    const idx = validateSafeNonNegInt("band_index", index);
    if (idx >= this.#bands.length) {
      throw new OutOfRangeError(
        "band_index",
        `index ${idx} out of range for ${this.#bands.length} bands`,
      );
    }
    const designed = validateAndDesignBand(this.#sampleRateHz, band);
    this.#bands[idx].config = designed.config;
    this.#bands[idx].coeffs = designed.coeffs;
  }

  /** Zero all internal filter states without changing band parameters. */
  reset(): void {
    for (let i = 0; i < this.#bands.length; i++) {
      this.#bands[i].z1.fill(0.0);
      this.#bands[i].z2.fill(0.0);
    }
  }

  /** Deep-clone this `ParametricEq` including all filter delay states. */
  clone(): ParametricEq {
    const copy = new ParametricEq(this.#sampleRateHz, this.#channels, []);
    copy.#bands = this.#bands.map((slot) => ({
      config: { ...slot.config },
      coeffs: slot.coeffs,
      z1: new Float64Array(slot.z1),
      z2: new Float64Array(slot.z2),
    }));
    return copy;
  }

  /**
   * Process one finite sample for channel `ch` (transactional: preserves state on error).
   */
  processSample(ch: number, sample: number): number {
    if (typeof ch !== "number" || !Number.isFinite(ch) || !Number.isSafeInteger(ch) || ch < 0 || ch >= this.#channels) {
      throw new ShapeMismatchError(
        `channel index ${safeFormatValue(ch)} out of range (${this.#channels} channels)`,
      );
    }
    let x = flushDenormalUnchecked(validateFinite("sample", sample));

    const nBands = this.#bands.length;
    const stagedZ1 = new Float64Array(nBands);
    const stagedZ2 = new Float64Array(nBands);
    const singleChZ1 = new Float64Array(1);
    const singleChZ2 = new Float64Array(1);

    for (let i = 0; i < nBands; i++) {
      const slot = this.#bands[i];
      singleChZ1[0] = slot.z1[ch];
      singleChZ2[0] = slot.z2[ch];
      x = processSlotSample(slot.config.enabled, slot.coeffs, singleChZ1, singleChZ2, 0, x);
      stagedZ1[i] = singleChZ1[0];
      stagedZ2[i] = singleChZ2[0];
    }

    for (let i = 0; i < nBands; i++) {
      this.#bands[i].z1[ch] = stagedZ1[i];
      this.#bands[i].z2[ch] = stagedZ2[i];
    }
    return flushDenormalUnchecked(x);
  }

  /**
   * Process a multichannel `Float64Array[]` audio block in-place (transactional: validates
   * channels, aliasing, lengths `<= MAX_BLOCK_FRAMES`, and finiteness of all samples,
   * and only commits state and outputs if every frame completes without non-finite output).
   */
  processBlock(channels: Float64Array[]): void {
    const frames = validateMutableAudioBlock(this.#channels, channels);
    const nBands = this.#bands.length;

    const stagedZ1: Float64Array[] = [];
    const stagedZ2: Float64Array[] = [];
    for (let i = 0; i < nBands; i++) {
      stagedZ1.push(new Float64Array(this.#bands[i].z1));
      stagedZ2.push(new Float64Array(this.#bands[i].z2));
    }

    const stagedOut: Float64Array[] = [];
    for (let ch = 0; ch < this.#channels; ch++) {
      const buf = new Float64Array(channels[ch]);
      for (let f = 0; f < frames; f++) {
        let x = flushDenormalUnchecked(buf[f]);
        for (let b = 0; b < nBands; b++) {
          const slot = this.#bands[b];
          x = processSlotSample(slot.config.enabled, slot.coeffs, stagedZ1[b], stagedZ2[b], ch, x);
        }
        buf[f] = flushDenormalUnchecked(x);
      }
      stagedOut.push(buf);
    }

    for (let b = 0; b < nBands; b++) {
      this.#bands[b].z1.set(stagedZ1[b]);
      this.#bands[b].z2.set(stagedZ2[b]);
    }
    for (let ch = 0; ch < this.#channels; ch++) {
      channels[ch].set(stagedOut[ch]);
    }
  }
}
