/**
 * 2D Spectral Frequency Selection, Spot-Healing Brush, Spectral Freeze,
 * Spectral Morph, and HPSS (`AUD04 §1`).
 *
 * ## Literate Design Overview
 *
 * 1. **Safe Padded STFT & `COLA_NORM_FLOOR`**:
 *    Input audio of length `N` is zero-padded by `pad = fftSize - hopSize` on
 *    the left and `pad + extraTail` on the right so every input frame receives
 *    full overlap-add window coverage (`sum(w^2) >= 0.5 >> COLA_NORM_FLOOR`).
 *    During ISTFT reconstruction, samples divide by `olaNorm[i]` only where
 *    `olaNorm[i] > COLA_NORM_FLOOR` (`1.0e-3`), preventing IFFT roundoff noise
 *    on silent boundaries from being amplified.
 * 2. **2D Spectral Frequency Selection (`SpectralRegion`, `SpectralMask`)**:
 *    Each mask selects a 2D rectangle `[startFrame, endFrame) x [lowHz, highHz]`
 *    with raised-cosine edge feathering (`featherBins <= 64`, `featherFrames <= 32`)
 *    and localized gain `gainDb in [-96.0, +24.0]`. Overlapping masks accumulate
 *    feathered dB deltas clamped to `[MIN_GAIN_DB, MAX_GAIN_DB]`.
 * 3. **2D Spectral Spot-Healing Brush (`SpectralSpotHeal`)**:
 *    Heals localized coughs, squeaks, and narrowband clicks via iterative
 *    onion-peel boundary-distance inverse-distance-weighted inpainting from
 *    clean surrounding cells within `neighborhoodRadius in 1..=16`, smoothly
 *    reconstructing phase without zero-division.
 * 4. **Spectral Freeze, Spectral Morph & HPSS**:
 *    - `spectralFreeze`: locks the STFT frame at `freezeFrame` and advances
 *      bin phases linearly at `2 * pi * k * hop / fftSize` over `outputFrames`.
 *    - `spectralMorph`: interpolates magnitudes and normalized unit phasors
 *      between two equal-length signals.
 *    - `hpss`: 2D median filtering across time (`kernelTime`) and frequency
 *      (`kernelFreq`) with soft Wiener masking controlled by `margin`.
 */

import {
  COLA_NORM_FLOOR,
  MAX_CHANNELS,
  MAX_FEATHER_BINS,
  MAX_FEATHER_FRAMES,
  MAX_FFT_SIZE,
  MAX_GAIN_DB,
  MAX_MASKS,
  MAX_OUTPUT_FRAMES,
  MAX_SPOT_RADIUS,
  MIN_CHANNELS,
  MIN_FFT_SIZE,
  MIN_GAIN_DB,
  SpectralEditorError,
  WorkBudget,
  assertPlainRecord,
  assertWorkBudget,
  dbToLinear,
  finishOutputSample,
  flushDenormalUnchecked,
  isPlainArray,
  readOwnProp,
  validateAudioBlockWithBudget,
  validateFiniteRange,
  validateMonoSamplesWithBudget,
  validateMutableAudioBlockWithBudget,
  validateSampleRate,
  validateSignedSafeInt,
  writeBackBlockInplace,
} from "./error.js";
import { irfftScalar, rfftScalar } from "./fft.js";

const hasOwn = Object.prototype.hasOwnProperty;

/** Maximum odd HPSS median kernel width (**CWE-400**: `65`). */
export const MAX_HPSS_KERNEL = 65;

/** Analysis/synthesis STFT window type. */
export const WindowType = {
  Rectangular: "rectangular",
  Hamming: "hamming",
  Hann: "hann",
  Blackman: "blackman",
} as const;

export type WindowType = (typeof WindowType)[keyof typeof WindowType];

const VALID_WINDOWS = new Set<string>([
  WindowType.Rectangular,
  WindowType.Hamming,
  WindowType.Hann,
  WindowType.Blackman,
]);

export interface SpectralConfigInit {
  readonly sampleRateHz?: number;
  readonly fftSize?: number;
  readonly hopSize?: number;
  readonly window?: WindowType;
}

const validSpectralConfigs = new WeakSet<SpectralConfig>();
const validSpectralRegions = new WeakSet<SpectralRegion>();
const validSpectralMasks = new WeakSet<SpectralMask>();
const validSpectralHeals = new WeakSet<SpectralSpotHeal>();

/** Validated immutable STFT configuration for 2D spectral editing (`AUD04 §1`). */
export class SpectralConfig {
  readonly sampleRateHz: number;
  readonly fftSize: number;
  readonly hopSize: number;
  readonly window: WindowType;

  constructor(init: SpectralConfigInit = {}) {
    const rec = assertPlainRecord(
      init,
      "config",
      "must be a SpectralConfig",
      (v) => validSpectralConfigs.has(v as SpectralConfig),
    );
    const rawSr = readOwnProp(rec, "sampleRateHz");
    const rawFft = readOwnProp(rec, "fftSize");
    const rawHop = readOwnProp(rec, "hopSize");
    const rawWin = readOwnProp(rec, "window");

    const sr = validateSampleRate(rawSr === undefined ? 48_000.0 : rawSr);
    const nf = validateSignedSafeInt(
      "fft_size",
      rawFft === undefined ? 2_048 : rawFft,
    );
    if (nf < 0) {
      throw SpectralEditorError.invalidParameter("fft_size", "must be >= 64");
    }
    if (nf === 0) {
      throw SpectralEditorError.zeroDimension("fft_size");
    }
    if (nf < MIN_FFT_SIZE) {
      throw SpectralEditorError.invalidParameter(
        "fft_size",
        `${nf} < MIN_FFT_SIZE (${MIN_FFT_SIZE})`,
      );
    }
    if (nf > MAX_FFT_SIZE) {
      throw SpectralEditorError.limitExceeded("MAX_FFT_SIZE", nf, MAX_FFT_SIZE);
    }
    if ((nf & (nf - 1)) !== 0) {
      throw SpectralEditorError.invalidParameter(
        "fft_size",
        `fft_size ${nf} must be a power of two`,
      );
    }

    const hop = validateSignedSafeInt(
      "hop_size",
      rawHop === undefined ? 512 : rawHop,
    );
    if (hop < 0) {
      throw SpectralEditorError.invalidParameter("hop_size", "must be > 0");
    }
    if (hop === 0) {
      throw SpectralEditorError.zeroDimension("hop_size");
    }
    const minHop = Math.max(1, nf >> 3);
    const maxHop = nf >> 1;
    if (hop < minHop || hop > maxHop) {
      throw SpectralEditorError.invalidParameter(
        "hop_size",
        `hop_size ${hop} must be in [${minHop}, ${maxHop}] for fft_size ${nf}`,
      );
    }

    const winVal = rawWin === undefined ? WindowType.Hann : rawWin;
    if (typeof winVal !== "string" || !VALID_WINDOWS.has(winVal)) {
      throw SpectralEditorError.invalidParameter(
        "window",
        "must be Rectangular, Hamming, Hann, or Blackman",
      );
    }

    this.sampleRateHz = sr;
    this.fftSize = nf;
    this.hopSize = hop;
    this.window = winVal as WindowType;
    Object.freeze(this);
    validSpectralConfigs.add(this);
  }
}

export interface SpectralRegionInit {
  readonly startFrame: number;
  readonly endFrame: number;
  readonly lowHz: number;
  readonly highHz: number;
  readonly featherBins?: number;
  readonly featherFrames?: number;
  readonly sampleRateHz?: number;
}

/** Validated immutable 2D time-frequency selection rectangle (`AUD04 §1`). */
export class SpectralRegion {
  readonly startFrame: number;
  readonly endFrame: number;
  readonly lowHz: number;
  readonly highHz: number;
  readonly featherBins: number;
  readonly featherFrames: number;

  constructor(
    startFrameOrInit: number | SpectralRegionInit,
    endFrame?: number,
    lowHz?: number,
    highHz?: number,
    featherBins = 0,
    featherFrames = 0,
    sampleRateHz = 48_000.0,
  ) {
    let sfRaw: unknown;
    let efRaw: unknown;
    let loRaw: unknown;
    let hiRaw: unknown;
    let fbRaw: unknown;
    let ffRaw: unknown;
    let srRaw: unknown;

    if (typeof startFrameOrInit === "object" && startFrameOrInit !== null) {
      const rec = assertPlainRecord(
        startFrameOrInit,
        "region",
        "must be a SpectralRegion",
        (v) => validSpectralRegions.has(v as SpectralRegion),
      );
      sfRaw = readOwnProp(rec, "startFrame");
      efRaw = readOwnProp(rec, "endFrame");
      loRaw = readOwnProp(rec, "lowHz");
      hiRaw = readOwnProp(rec, "highHz");
      fbRaw = readOwnProp(rec, "featherBins");
      ffRaw = readOwnProp(rec, "featherFrames");
      srRaw = readOwnProp(rec, "sampleRateHz");
      if (fbRaw === undefined) fbRaw = 0;
      if (ffRaw === undefined) ffRaw = 0;
      if (srRaw === undefined) srRaw = 48_000.0;
    } else {
      sfRaw = startFrameOrInit;
      efRaw = endFrame;
      loRaw = lowHz;
      hiRaw = highHz;
      fbRaw = featherBins;
      ffRaw = featherFrames;
      srRaw = sampleRateHz;
    }

    const sr = validateSampleRate(srRaw);
    const sf = validateSignedSafeInt("start_frame", sfRaw);
    const ef = validateSignedSafeInt("end_frame", efRaw);
    if (sf < 0) {
      throw SpectralEditorError.invalidParameter("start_frame", "must be >= 0");
    }
    if (sf >= ef) {
      throw SpectralEditorError.invalidParameter(
        "end_frame",
        `start_frame (${sf}) must be < end_frame (${ef})`,
      );
    }
    const nyquist = sr * 0.5;
    const low = validateFiniteRange("low_hz", loRaw, 0.0, nyquist);
    const high = validateFiniteRange("high_hz", hiRaw, low, nyquist);
    const fb = validateSignedSafeInt("feather_bins", fbRaw);
    const ff = validateSignedSafeInt("feather_frames", ffRaw);
    if (fb < 0) {
      throw SpectralEditorError.invalidParameter("feather_bins", "must be >= 0");
    }
    if (fb > MAX_FEATHER_BINS) {
      throw SpectralEditorError.limitExceeded(
        "MAX_FEATHER_BINS",
        fb,
        MAX_FEATHER_BINS,
      );
    }
    if (ff < 0) {
      throw SpectralEditorError.invalidParameter("feather_frames", "must be >= 0");
    }
    if (ff > MAX_FEATHER_FRAMES) {
      throw SpectralEditorError.limitExceeded(
        "MAX_FEATHER_FRAMES",
        ff,
        MAX_FEATHER_FRAMES,
      );
    }

    this.startFrame = sf;
    this.endFrame = ef;
    this.lowHz = low;
    this.highHz = high;
    this.featherBins = fb;
    this.featherFrames = ff;
    Object.freeze(this);
    validSpectralRegions.add(this);
  }

  /** Validate region bounds against a concrete signal length and sample rate. */
  validateAgainstSignal(totalFrames: number, sampleRateHz: number): SpectralRegion {
    const clean = new SpectralRegion(
      this.startFrame,
      this.endFrame,
      this.lowHz,
      this.highHz,
      this.featherBins,
      this.featherFrames,
      sampleRateHz,
    );
    if (clean.endFrame > totalFrames) {
      throw SpectralEditorError.invalidParameter(
        "end_frame",
        `region end_frame (${clean.endFrame}) exceeds signal length (${totalFrames})`,
      );
    }
    return clean;
  }
}

export interface SpectralMaskInit {
  readonly region: SpectralRegion;
  readonly gainDb: number;
}

/** Validated immutable 2D spectral gain mask over a `SpectralRegion`. */
export class SpectralMask {
  readonly region: SpectralRegion;
  readonly gainDb: number;

  constructor(regionOrInit: SpectralRegion | SpectralMaskInit, gainDb?: number) {
    let rawRegion: unknown;
    let rawGain: unknown;
    if (validSpectralMasks.has(regionOrInit as SpectralMask)) {
      const existing = regionOrInit as unknown as SpectralMask;
      rawRegion = existing.region;
      rawGain = existing.gainDb;
    } else if (
      typeof regionOrInit === "object" &&
      regionOrInit !== null &&
      !validSpectralRegions.has(regionOrInit as SpectralRegion) &&
      gainDb === undefined
    ) {
      const rec = assertPlainRecord(
        regionOrInit,
        "mask",
        "must be a SpectralMask",
        (v) => validSpectralMasks.has(v as SpectralMask),
      );
      rawRegion = readOwnProp(rec, "region");
      rawGain = readOwnProp(rec, "gainDb");
    } else {
      rawRegion = regionOrInit;
      rawGain = gainDb;
    }

    if (!(rawRegion instanceof SpectralRegion) || !validSpectralRegions.has(rawRegion)) {
      throw SpectralEditorError.invalidParameter(
        "region",
        "must be a SpectralRegion instance",
      );
    }
    const cleanGain = validateFiniteRange("gain_db", rawGain, MIN_GAIN_DB, MAX_GAIN_DB);
    this.region = rawRegion;
    this.gainDb = cleanGain;
    Object.freeze(this);
    validSpectralMasks.add(this);
  }
}

export interface SpectralSpotHealInit {
  readonly region: SpectralRegion;
  readonly neighborhoodRadius: number;
  readonly strength?: number;
}

/** Validated immutable 2D spectral spot-healing brush descriptor (`AUD04 §1`). */
export class SpectralSpotHeal {
  readonly region: SpectralRegion;
  readonly neighborhoodRadius: number;
  readonly strength: number;

  constructor(
    regionOrInit: SpectralRegion | SpectralSpotHealInit,
    neighborhoodRadius?: number,
    strength = 1.0,
  ) {
    let rawRegion: unknown;
    let rawRadius: unknown;
    let rawStrength: unknown;

    if (validSpectralHeals.has(regionOrInit as SpectralSpotHeal)) {
      const existing = regionOrInit as unknown as SpectralSpotHeal;
      rawRegion = existing.region;
      rawRadius = existing.neighborhoodRadius;
      rawStrength = existing.strength;
    } else if (
      typeof regionOrInit === "object" &&
      regionOrInit !== null &&
      !validSpectralRegions.has(regionOrInit as SpectralRegion) &&
      neighborhoodRadius === undefined
    ) {
      const rec = assertPlainRecord(
        regionOrInit,
        "heal",
        "must be a SpectralSpotHeal",
        (v) => validSpectralHeals.has(v as SpectralSpotHeal),
      );
      rawRegion = readOwnProp(rec, "region");
      rawRadius = readOwnProp(rec, "neighborhoodRadius");
      rawStrength = readOwnProp(rec, "strength");
      if (rawStrength === undefined) rawStrength = 1.0;
    } else {
      rawRegion = regionOrInit;
      rawRadius = neighborhoodRadius;
      rawStrength = strength;
    }

    if (!(rawRegion instanceof SpectralRegion) || !validSpectralRegions.has(rawRegion)) {
      throw SpectralEditorError.invalidParameter(
        "region",
        "must be a SpectralRegion instance",
      );
    }
    const r = validateSignedSafeInt("neighborhood_radius", rawRadius);
    if (r < 0) {
      throw SpectralEditorError.invalidParameter(
        "neighborhood_radius",
        "must be >= 1",
      );
    }
    if (r === 0) {
      throw SpectralEditorError.zeroDimension("neighborhood_radius");
    }
    if (r > MAX_SPOT_RADIUS) {
      throw SpectralEditorError.limitExceeded(
        "MAX_SPOT_RADIUS",
        r,
        MAX_SPOT_RADIUS,
      );
    }
    const cleanStrength = validateFiniteRange("strength", rawStrength, 0.0, 1.0);

    this.region = rawRegion;
    this.neighborhoodRadius = r;
    this.strength = cleanStrength;
    Object.freeze(this);
    validSpectralHeals.add(this);
  }
}

function validateSpectralConfig(
  config?: SpectralConfig | SpectralConfigInit | null,
): SpectralConfig {
  if (config === undefined || config === null) {
    return new SpectralConfig();
  }
  if (config instanceof SpectralConfig && validSpectralConfigs.has(config)) {
    return config;
  }
  return new SpectralConfig(config);
}

function buildWindow(window: WindowType, nFft: number): Float64Array {
  const win = new Float64Array(nFft);
  if (nFft <= 1) {
    win.fill(1.0);
    return win;
  }
  const m = nFft - 1;
  for (let n = 0; n < nFft; n++) {
    if (window === WindowType.Rectangular) {
      win[n] = 1.0;
    } else if (window === WindowType.Hamming) {
      win[n] = 0.54 - 0.46 * Math.cos((2.0 * Math.PI * n) / m);
    } else if (window === WindowType.Hann) {
      win[n] = 0.5 * (1.0 - Math.cos((2.0 * Math.PI * n) / m));
    } else {
      win[n] =
        0.42 -
        0.5 * Math.cos((2.0 * Math.PI * n) / m) +
        0.08 * Math.cos((4.0 * Math.PI * n) / m);
    }
  }
  return win;
}

interface StftWorkspace {
  readonly n: number;
  readonly nf: number;
  readonly hop: number;
  readonly bins: number;
  readonly pad: number;
  readonly paddedLen: number;
  readonly numFrames: number;
  spec: Float64Array;
  readonly window: Float64Array;
}

function forwardStft(
  samples: Float64Array,
  config: SpectralConfig,
  budget: WorkBudget,
): StftWorkspace {
  const n = samples.length;
  const nf = config.fftSize;
  const hop = config.hopSize;
  const bins = (nf >> 1) + 1;
  const pad = nf - hop;
  const minPadded = n + 2 * pad;
  const remainder = Math.max(0, minPadded - nf) % hop;
  const extraTail = remainder === 0 ? 0 : hop - remainder;
  const paddedLen = minPadded + extraTail;
  const numFrames = 1 + Math.floor((paddedLen - nf) / hop);

  const frameFloats = bins * 2;
  budget.charge(paddedLen + numFrames * bins);

  const padded = new Float64Array(paddedLen);
  for (let i = 0; i < n; i++) {
    padded[pad + i] = flushDenormalUnchecked(samples[i]);
  }

  const window = buildWindow(config.window, nf);
  const spec = new Float64Array(numFrames * frameFloats);
  const frameBuf = new Float64Array(nf);

  for (let m = 0; m < numFrames; m++) {
    budget.charge(nf);
    const start = m * hop;
    for (let j = 0; j < nf; j++) {
      frameBuf[j] = padded[start + j] * window[j];
    }
    const frameSpec = rfftScalar(frameBuf, budget);
    spec.set(frameSpec, m * frameFloats);
  }

  return {
    n,
    nf,
    hop,
    bins,
    pad,
    paddedLen,
    numFrames,
    spec,
    window,
  };
}

function inverseStftOla(ws: StftWorkspace, budget: WorkBudget): Float64Array {
  const frameFloats = ws.bins * 2;
  const olaBuf = new Float64Array(ws.paddedLen);
  const olaNorm = new Float64Array(ws.paddedLen);

  for (let m = 0; m < ws.numFrames; m++) {
    budget.charge(ws.nf);
    const start = m * ws.hop;
    const rowOff = m * frameFloats;
    const timeFrame = irfftScalar(
      ws.spec.subarray(rowOff, rowOff + frameFloats),
      ws.nf,
      budget,
    );
    for (let j = 0; j < ws.nf; j++) {
      const w = ws.window[j];
      olaBuf[start + j] += timeFrame[j] * w;
      olaNorm[start + j] += w * w;
    }
  }

  budget.charge(ws.paddedLen);
  const out = new Float64Array(ws.n);
  const endValid = ws.pad + ws.n;
  for (let i = 0; i < ws.paddedLen; i++) {
    const val = olaNorm[i] > COLA_NORM_FLOOR ? olaBuf[i] / olaNorm[i] : olaBuf[i];
    if (!Number.isFinite(val)) {
      throw SpectralEditorError.nonFiniteOutput();
    }
    if (i >= ws.pad && i < endValid) {
      out[i - ws.pad] = finishOutputSample(val);
    }
  }
  return out;
}

interface MappedRegion {
  readonly mLo: number;
  readonly mHi: number;
  readonly kLo: number;
  readonly kHi: number;
  readonly extMLo: number;
  readonly extMHi: number;
  readonly extKLo: number;
  readonly extKHi: number;
  readonly featherFrames: number;
  readonly featherBins: number;
}

function mapRegionToGrid(
  region: SpectralRegion,
  ws: StftWorkspace,
  sr: number,
): MappedRegion {
  const halfHop = ws.hop >> 1;
  const shift = (ws.nf >> 1) - ws.pad;
  const startS = region.startFrame;
  const endS = region.endFrame;

  const numLo = startS - shift - halfHop + 1;
  let mLo =
    numLo <= 0
      ? 0
      : Math.min(Math.floor((numLo + ws.hop - 1) / ws.hop), ws.numFrames);

  const numHi = endS - 1 - shift + halfHop;
  let mHi =
    numHi < 0 ? 0 : Math.min(Math.floor(numHi / ws.hop) + 1, ws.numFrames);

  if (mLo >= mHi) {
    const midS = 0.5 * (region.startFrame + region.endFrame);
    const nearestM = Math.trunc(
      Math.max(
        0.0,
        Math.min(
          Math.max(0, ws.numFrames - 1),
          Math.round((midS - shift) / ws.hop),
        ),
      ),
    );
    mLo = nearestM;
    mHi = Math.min(nearestM + 1, ws.numFrames);
  }

  const hzPerBin = sr / ws.nf;
  let kLo = Math.min(
    Math.max(0, Math.ceil((region.lowHz - 1.0e-9) / hzPerBin)),
    ws.bins,
  );
  let kHi = Math.min(
    Math.max(0, Math.floor((region.highHz + 1.0e-9) / hzPerBin) + 1),
    ws.bins,
  );

  while (kLo > 0 && (kLo - 1) * hzPerBin >= region.lowHz - 1.0e-9) {
    kLo -= 1;
  }
  while (kLo < ws.bins && kLo * hzPerBin < region.lowHz - 1.0e-9) {
    kLo += 1;
  }
  while (kHi < ws.bins && kHi * hzPerBin <= region.highHz + 1.0e-9) {
    kHi += 1;
  }
  while (kHi > 0 && (kHi - 1) * hzPerBin > region.highHz + 1.0e-9) {
    kHi -= 1;
  }

  if (kLo >= kHi) {
    const midHz = 0.5 * (region.lowHz + region.highHz);
    const nearestK = Math.trunc(
      Math.max(
        0.0,
        Math.min(Math.max(0, ws.bins - 1), Math.round(midHz / hzPerBin)),
      ),
    );
    kLo = nearestK;
    kHi = Math.min(nearestK + 1, ws.bins);
  }

  return {
    mLo,
    mHi,
    kLo,
    kHi,
    extMLo: Math.max(0, mLo - region.featherFrames),
    extMHi: Math.min(ws.numFrames, mHi + region.featherFrames),
    extKLo: Math.max(0, kLo - region.featherBins),
    extKHi: Math.min(ws.bins, kHi + region.featherBins),
    featherFrames: region.featherFrames,
    featherBins: region.featherBins,
  };
}

function raisedCosineWeight(
  idx: number,
  lo: number,
  hi: number,
  feather: number,
): number {
  let dist = 0;
  if (idx < lo) {
    dist = lo - idx;
  } else if (idx >= hi) {
    dist = idx - hi + 1;
  }
  if (dist === 0) return 1.0;
  if (dist > feather) return 0.0;
  return 0.5 * (1.0 + Math.cos((Math.PI * dist) / (feather + 1)));
}

function validateMasks(
  masks: unknown,
  n: number,
  sampleRateHz: number,
): SpectralMask[] {
  if (!isPlainArray(masks)) {
    throw SpectralEditorError.shapeMismatch("masks must be a plain Array");
  }
  if (masks.length > MAX_MASKS) {
    throw SpectralEditorError.limitExceeded("MAX_MASKS", masks.length, MAX_MASKS);
  }
  const validated: SpectralMask[] = [];
  for (let i = 0; i < masks.length; i++) {
    if (!hasOwn.call(masks, i)) {
      throw SpectralEditorError.shapeMismatch(`masks sparse hole at index ${i}`);
    }
    const item = masks[i];
    if (!(item instanceof SpectralMask) || !validSpectralMasks.has(item)) {
      throw SpectralEditorError.invalidParameter(
        "masks",
        "each item must be a SpectralMask instance",
      );
    }
    const region = item.region.validateAgainstSignal(n, sampleRateHz);
    validated.push(new SpectralMask(region, item.gainDb));
  }
  return validated;
}

function validateHeals(
  heals: unknown,
  n: number,
  sampleRateHz: number,
): SpectralSpotHeal[] {
  if (!isPlainArray(heals)) {
    throw SpectralEditorError.shapeMismatch("heals must be a plain Array");
  }
  if (heals.length > MAX_MASKS) {
    throw SpectralEditorError.limitExceeded("MAX_MASKS", heals.length, MAX_MASKS);
  }
  const validated: SpectralSpotHeal[] = [];
  for (let i = 0; i < heals.length; i++) {
    if (!hasOwn.call(heals, i)) {
      throw SpectralEditorError.shapeMismatch(`heals sparse hole at index ${i}`);
    }
    const item = heals[i];
    if (!(item instanceof SpectralSpotHeal) || !validSpectralHeals.has(item)) {
      throw SpectralEditorError.invalidParameter(
        "heals",
        "each item must be a SpectralSpotHeal instance",
      );
    }
    const region = item.region.validateAgainstSignal(n, sampleRateHz);
    validated.push(
      new SpectralSpotHeal(region, item.neighborhoodRadius, item.strength),
    );
  }
  return validated;
}

function applyMasksToWorkspace(
  ws: StftWorkspace,
  sampleRateHz: number,
  masks: readonly SpectralMask[],
  budget: WorkBudget,
): void {
  if (masks.length === 0) return;
  const totalCells = ws.numFrames * ws.bins;
  budget.charge(totalCells);
  const gainDbGrid = new Float64Array(totalCells);
  const touched = new Uint8Array(totalCells);

  let dirtyMLo = ws.numFrames;
  let dirtyMHi = 0;
  let dirtyKLo = ws.bins;
  let dirtyKHi = 0;

  for (const mask of masks) {
    budget.charge(1);
    if (mask.gainDb === 0.0) continue;
    const mapped = mapRegionToGrid(mask.region, ws, sampleRateHz);
    const rows = mapped.extMHi - mapped.extMLo;
    const cols = mapped.extKHi - mapped.extKLo;
    budget.charge(rows * cols);
    dirtyMLo = Math.min(dirtyMLo, mapped.extMLo);
    dirtyMHi = Math.max(dirtyMHi, mapped.extMHi);
    dirtyKLo = Math.min(dirtyKLo, mapped.extKLo);
    dirtyKHi = Math.max(dirtyKHi, mapped.extKHi);

    for (let m = mapped.extMLo; m < mapped.extMHi; m++) {
      const wt = raisedCosineWeight(
        m,
        mapped.mLo,
        mapped.mHi,
        mapped.featherFrames,
      );
      if (wt <= 0.0) continue;
      const rowOff = m * ws.bins;
      for (let k = mapped.extKLo; k < mapped.extKHi; k++) {
        const wf = raisedCosineWeight(
          k,
          mapped.kLo,
          mapped.kHi,
          mapped.featherBins,
        );
        const alpha = wt * wf;
        if (alpha > 0.0) {
          const cell = rowOff + k;
          const updated = gainDbGrid[cell] + alpha * mask.gainDb;
          gainDbGrid[cell] = Math.max(MIN_GAIN_DB, Math.min(MAX_GAIN_DB, updated));
          touched[cell] = 1;
        }
      }
    }
  }

  if (dirtyMLo < dirtyMHi && dirtyKLo < dirtyKHi) {
    const frameFloats = ws.bins * 2;
    for (let m = dirtyMLo; m < dirtyMHi; m++) {
      const rowOff = m * ws.bins;
      const specRow = m * frameFloats;
      for (let k = dirtyKLo; k < dirtyKHi; k++) {
        const cell = rowOff + k;
        if (touched[cell] === 1) {
          budget.charge(1);
          const g = dbToLinear(gainDbGrid[cell]);
          ws.spec[specRow + 2 * k] *= g;
          ws.spec[specRow + 2 * k + 1] *= g;
        }
      }
    }
  }
}

function applySpotHealsToWorkspace(
  ws: StftWorkspace,
  sampleRateHz: number,
  heals: readonly SpectralSpotHeal[],
  budget: WorkBudget,
): void {
  if (heals.length === 0) return;
  const totalCells = ws.numFrames * ws.bins;
  const frameFloats = ws.bins * 2;

  budget.charge(totalCells * 3);
  const mags = new Float64Array(totalCells);
  const workRe = new Float64Array(totalCells);
  const workIm = new Float64Array(totalCells);
  for (let m = 0; m < ws.numFrames; m++) {
    const row = m * frameFloats;
    const base = m * ws.bins;
    for (let k = 0; k < ws.bins; k++) {
      const reV = ws.spec[row + 2 * k];
      const imV = ws.spec[row + 2 * k + 1];
      const idx = base + k;
      mags[idx] = Math.hypot(reV, imV);
      workRe[idx] = reV;
      workIm[idx] = imV;
    }
  }
  const known = new Uint8Array(totalCells);
  known.fill(1);

  const sentinelRing = ws.numFrames + ws.bins + 1;

  for (const heal of heals) {
    budget.charge(1);
    if (heal.strength === 0.0) continue;
    const mapped = mapRegionToGrid(heal.region, ws, sampleRateHz);
    const r = heal.neighborhoodRadius;

    const coreRows = Math.max(0, mapped.mHi - mapped.mLo);
    const coreCols = Math.max(0, mapped.kHi - mapped.kLo);
    const coreCells = coreRows * coreCols;
    const patchRows = Math.max(0, mapped.extMHi - mapped.extMLo);
    const patchCols = Math.max(0, mapped.extKHi - mapped.extKLo);
    const patchCells = patchRows * patchCols;

    let bitLen = 0;
    let tmp = Math.max(2, coreCells);
    while (tmp > 1) {
      tmp >>= 1;
      bitLen += 1;
    }
    const coreCost = coreCells * (1 + Math.max(1, bitLen));
    budget.charge(coreCost + patchCells);

    const origPatchMags = new Float64Array(patchCells);
    let pIdx = 0;
    for (let m = mapped.extMLo; m < mapped.extMHi; m++) {
      const row = m * ws.bins;
      for (let k = mapped.extKLo; k < mapped.extKHi; k++) {
        origPatchMags[pIdx++] = mags[row + k];
      }
    }

    const coreOrder: Array<{ ring: number; m: number; k: number }> = [];
    for (let m = mapped.mLo; m < mapped.mHi; m++) {
      for (let k = mapped.kLo; k < mapped.kHi; k++) {
        known[m * ws.bins + k] = 0;
        const dLeft = mapped.mLo > 0 ? m - mapped.mLo + 1 : sentinelRing;
        const dRight = mapped.mHi < ws.numFrames ? mapped.mHi - m : sentinelRing;
        const dDown = mapped.kLo > 0 ? k - mapped.kLo + 1 : sentinelRing;
        const dUp = mapped.kHi < ws.bins ? mapped.kHi - k : sentinelRing;
        const ring = Math.min(dLeft, dRight, dDown, dUp);
        coreOrder.push({ ring, m, k });
      }
    }
    coreOrder.sort((a, b) => a.ring - b.ring || a.m - b.m || a.k - b.k);

    for (const entry of coreOrder) {
      const { ring, m, k } = entry;
      const cell = m * ws.bins + k;
      if (ring === sentinelRing) {
        known[cell] = 1;
        continue;
      }
      const mStart = Math.max(0, m - r);
      const mStop = Math.min(ws.numFrames, m + r + 1);
      const kStart = Math.max(0, k - r);
      const kStop = Math.min(ws.bins, k + r + 1);
      budget.charge((mStop - mStart) * (kStop - kStart));

      let wSum = 0.0;
      let magSum = 0.0;
      let reSum = 0.0;
      let imSum = 0.0;
      for (let nm = mStart; nm < mStop; nm++) {
        const dm = Math.abs(m - nm);
        const dm2 = dm * dm;
        const nRow = nm * ws.bins;
        for (let nk = kStart; nk < kStop; nk++) {
          const nCell = nRow + nk;
          if (known[nCell] === 0) continue;
          const dk = Math.abs(k - nk);
          const d2 = dm2 + dk * dk;
          if (d2 > 0.0) {
            const w = 1.0 / d2;
            wSum += w;
            magSum += w * mags[nCell];
            reSum += w * workRe[nCell];
            imSum += w * workIm[nCell];
          }
        }
      }

      if (wSum > 0.0) {
        const newMag = magSum / wSum;
        const origMag = mags[cell];
        let uRe: number;
        let uIm: number;
        if (origMag > 1.0e-12) {
          uRe = workRe[cell] / origMag;
          uIm = workIm[cell] / origMag;
        } else {
          const nMag = Math.hypot(reSum, imSum);
          if (nMag > 1.0e-12) {
            uRe = reSum / nMag;
            uIm = imSum / nMag;
          } else {
            uRe = 1.0;
            uIm = 0.0;
          }
        }
        mags[cell] = newMag;
        workRe[cell] = newMag * uRe;
        workIm[cell] = newMag * uIm;
      }
      known[cell] = 1;
    }

    for (let m = mapped.extMLo; m < mapped.extMHi; m++) {
      const wt = raisedCosineWeight(
        m,
        mapped.mLo,
        mapped.mHi,
        mapped.featherFrames,
      );
      const specRow = m * frameFloats;
      const base = m * ws.bins;
      const patchRow = (m - mapped.extMLo) * patchCols;
      for (let k = mapped.extKLo; k < mapped.extKHi; k++) {
        const wf = raisedCosineWeight(
          k,
          mapped.kLo,
          mapped.kHi,
          mapped.featherBins,
        );
        const alpha = heal.strength * wt * wf;
        if (alpha <= 0.0) continue;
        const cell = base + k;
        const origMag = origPatchMags[patchRow + (k - mapped.extKLo)];
        const healedMag = mags[cell];
        const blendedMag = (1.0 - alpha) * origMag + alpha * healedMag;
        const curRe = workRe[cell];
        const curIm = workIm[cell];
        const curMag = Math.hypot(curRe, curIm);
        let newRe = 0.0;
        let newIm = 0.0;
        if (curMag > 1.0e-12) {
          const scale = blendedMag / curMag;
          newRe = curRe * scale;
          newIm = curIm * scale;
        } else {
          const specRe = ws.spec[specRow + 2 * k];
          const specIm = ws.spec[specRow + 2 * k + 1];
          const specMag = Math.hypot(specRe, specIm);
          if (specMag > 1.0e-12) {
            const scale = blendedMag / specMag;
            newRe = specRe * scale;
            newIm = specIm * scale;
          }
        }
        mags[cell] = blendedMag;
        workRe[cell] = newRe;
        workIm[cell] = newIm;
        ws.spec[specRow + 2 * k] = newRe;
        ws.spec[specRow + 2 * k + 1] = newIm;
      }
    }
  }
}

/** Apply 2D `SpectralMask` edits to a mono audio buffer. */
export function applySpectralMasks(
  samples: Float64Array | readonly number[],
  config?: SpectralConfig | SpectralConfigInit | null,
  masks: readonly SpectralMask[] = [],
): Float64Array {
  return applySpectralMasksWithBudget(samples, config, masks, new WorkBudget());
}

/** Apply 2D `SpectralMask` edits to a mono audio buffer with an explicit `WorkBudget`. */
export function applySpectralMasksWithBudget(
  samples: Float64Array | readonly number[],
  config: SpectralConfig | SpectralConfigInit | null | undefined,
  masks: readonly SpectralMask[],
  budget: WorkBudget,
): Float64Array {
  assertWorkBudget(budget);
  const cfg = validateSpectralConfig(config);
  const clean = validateMonoSamplesWithBudget(samples, "samples", budget);
  const validated = validateMasks(masks, clean.length, cfg.sampleRateHz);

  const ws = forwardStft(clean, cfg, budget);
  applyMasksToWorkspace(ws, cfg.sampleRateHz, validated, budget);
  return inverseStftOla(ws, budget);
}

/** Apply 2D `SpectralMask` edits across a multi-channel block (`1..=16` ch). */
export function applySpectralMasksBlock(
  channels: readonly (Float64Array | readonly number[])[],
  config?: SpectralConfig | SpectralConfigInit | null,
  masks: readonly SpectralMask[] = [],
): Float64Array[] {
  return applySpectralMasksBlockWithBudget(
    channels,
    config,
    masks,
    new WorkBudget(),
  );
}

/** Multi-channel `applySpectralMasksBlock` with an explicit `WorkBudget`. */
export function applySpectralMasksBlockWithBudget(
  channels: readonly (Float64Array | readonly number[])[],
  config: SpectralConfig | SpectralConfigInit | null | undefined,
  masks: readonly SpectralMask[],
  budget: WorkBudget,
): Float64Array[] {
  assertWorkBudget(budget);
  const cfg = validateSpectralConfig(config);
  const { channels: cleanBlock, frames } = validateAudioBlockWithBudget(
    channels,
    MIN_CHANNELS,
    MAX_CHANNELS,
    budget,
  );
  const validated = validateMasks(masks, frames, cfg.sampleRateHz);

  const out: Float64Array[] = [];
  for (const ch of cleanBlock) {
    const ws = forwardStft(ch, cfg, budget);
    applyMasksToWorkspace(ws, cfg.sampleRateHz, validated, budget);
    out.push(inverseStftOla(ws, budget));
  }
  return out;
}

/** In-place multi-channel `SpectralMask` application with atomic rollback on error. */
export function applySpectralMasksBlockInplace(
  channels: Float64Array[],
  config?: SpectralConfig | SpectralConfigInit | null,
  masks: readonly SpectralMask[] = [],
  budget?: WorkBudget,
): void {
  const b = budget === undefined ? new WorkBudget() : assertWorkBudget(budget);
  const cfg = validateSpectralConfig(config);
  const { targets, clean, frames } = validateMutableAudioBlockWithBudget(
    channels,
    MIN_CHANNELS,
    MAX_CHANNELS,
    b,
  );
  const validated = validateMasks(masks, frames, cfg.sampleRateHz);

  const staged: Float64Array[] = [];
  for (const ch of clean) {
    const ws = forwardStft(ch, cfg, b);
    applyMasksToWorkspace(ws, cfg.sampleRateHz, validated, b);
    staged.push(inverseStftOla(ws, b));
  }
  writeBackBlockInplace(targets, staged);
}

/** Heal localized coughs, squeaks, and clicks in a mono signal via 2D STFT inpainting. */
export function applySpotHeal(
  samples: Float64Array | readonly number[],
  config?: SpectralConfig | SpectralConfigInit | null,
  heals: readonly SpectralSpotHeal[] = [],
): Float64Array {
  return applySpotHealWithBudget(samples, config, heals, new WorkBudget());
}

/** Heal localized defects in a mono signal with an explicit `WorkBudget`. */
export function applySpotHealWithBudget(
  samples: Float64Array | readonly number[],
  config: SpectralConfig | SpectralConfigInit | null | undefined,
  heals: readonly SpectralSpotHeal[],
  budget: WorkBudget,
): Float64Array {
  assertWorkBudget(budget);
  const cfg = validateSpectralConfig(config);
  const clean = validateMonoSamplesWithBudget(samples, "samples", budget);
  const validated = validateHeals(heals, clean.length, cfg.sampleRateHz);

  const ws = forwardStft(clean, cfg, budget);
  applySpotHealsToWorkspace(ws, cfg.sampleRateHz, validated, budget);
  return inverseStftOla(ws, budget);
}

/** Apply 2D spot healing across a multi-channel block (`1..=16` channels). */
export function applySpotHealBlock(
  channels: readonly (Float64Array | readonly number[])[],
  config?: SpectralConfig | SpectralConfigInit | null,
  heals: readonly SpectralSpotHeal[] = [],
): Float64Array[] {
  return applySpotHealBlockWithBudget(channels, config, heals, new WorkBudget());
}

/** Multi-channel `applySpotHealBlock` with an explicit `WorkBudget`. */
export function applySpotHealBlockWithBudget(
  channels: readonly (Float64Array | readonly number[])[],
  config: SpectralConfig | SpectralConfigInit | null | undefined,
  heals: readonly SpectralSpotHeal[],
  budget: WorkBudget,
): Float64Array[] {
  assertWorkBudget(budget);
  const cfg = validateSpectralConfig(config);
  const { channels: cleanBlock, frames } = validateAudioBlockWithBudget(
    channels,
    MIN_CHANNELS,
    MAX_CHANNELS,
    budget,
  );
  const validated = validateHeals(heals, frames, cfg.sampleRateHz);

  const out: Float64Array[] = [];
  for (const ch of cleanBlock) {
    const ws = forwardStft(ch, cfg, budget);
    applySpotHealsToWorkspace(ws, cfg.sampleRateHz, validated, budget);
    out.push(inverseStftOla(ws, budget));
  }
  return out;
}

/** Freeze the STFT spectrum at `freezeFrame` for `outputFrames` samples. */
export function spectralFreeze(
  samples: Float64Array | readonly number[],
  config?: SpectralConfig | SpectralConfigInit | null,
  freezeFrame = 0,
  outputFrames?: number,
  budget?: WorkBudget,
): Float64Array {
  const b = budget === undefined ? new WorkBudget() : assertWorkBudget(budget);
  const cfg = validateSpectralConfig(config);
  const clean = validateMonoSamplesWithBudget(samples, "samples", b);
  const n = clean.length;

  const ff = validateSignedSafeInt("freeze_frame", freezeFrame);
  if (ff < 0 || ff >= n) {
    throw SpectralEditorError.invalidParameter(
      "freeze_frame",
      `${ff} out of [0, ${n - 1}]`,
    );
  }
  let outN: number;
  if (outputFrames === undefined) {
    outN = n;
  } else {
    outN = validateSignedSafeInt("output_frames", outputFrames);
    if (outN <= 0) {
      throw SpectralEditorError.zeroDimension("output_frames");
    }
    if (outN > MAX_OUTPUT_FRAMES) {
      throw SpectralEditorError.limitExceeded(
        "MAX_OUTPUT_FRAMES",
        outN,
        MAX_OUTPUT_FRAMES,
      );
    }
  }

  const ws = forwardStft(clean, cfg, b);
  const shift = (ws.nf >> 1) - ws.pad;
  const m0 = Math.trunc(
    Math.max(
      0.0,
      Math.min(ws.numFrames - 1, Math.round((ff - shift) / ws.hop)),
    ),
  );
  const frameFloats = ws.bins * 2;
  const row0 = m0 * frameFloats;
  const mags = new Float64Array(ws.bins);
  const phases = new Float64Array(ws.bins);
  const phaseSteps = new Float64Array(ws.bins);
  for (let k = 0; k < ws.bins; k++) {
    const reV = ws.spec[row0 + 2 * k];
    const imV = ws.spec[row0 + 2 * k + 1];
    mags[k] = Math.hypot(reV, imV);
    phases[k] = Math.atan2(imV, reV);
    phaseSteps[k] = (2.0 * Math.PI * k * ws.hop) / ws.nf;
  }

  const pad = ws.pad;
  const minPadded = outN + 2 * pad;
  const remainder = Math.max(0, minPadded - ws.nf) % ws.hop;
  const extraTail = remainder === 0 ? 0 : ws.hop - remainder;
  const outPadded = minPadded + extraTail;
  const outNumFrames = 1 + Math.floor((outPadded - ws.nf) / ws.hop);
  b.charge(outNumFrames * ws.bins);

  const frozenSpec = new Float64Array(outNumFrames * frameFloats);
  for (let m = 0; m < outNumFrames; m++) {
    const row = m * frameFloats;
    for (let k = 0; k < ws.bins; k++) {
      if (k === 0 || (k === ws.bins - 1 && ws.nf % 2 === 0)) {
        frozenSpec[row + 2 * k] = ws.spec[row0 + 2 * k];
        frozenSpec[row + 2 * k + 1] = 0.0;
      } else {
        const ang = phases[k] + m * phaseSteps[k];
        frozenSpec[row + 2 * k] = mags[k] * Math.cos(ang);
        frozenSpec[row + 2 * k + 1] = mags[k] * Math.sin(ang);
      }
    }
  }

  return inverseStftOla(
    {
      n: outN,
      nf: ws.nf,
      hop: ws.hop,
      bins: ws.bins,
      pad,
      paddedLen: outPadded,
      numFrames: outNumFrames,
      spec: frozenSpec,
      window: ws.window,
    },
    b,
  );
}

/** Morph two equal-length signals in the STFT magnitude/phasor domain. */
export function spectralMorph(
  samplesA: Float64Array | readonly number[],
  samplesB: Float64Array | readonly number[],
  config?: SpectralConfig | SpectralConfigInit | null,
  mix = 0.5,
  budget?: WorkBudget,
): Float64Array {
  const b = budget === undefined ? new WorkBudget() : assertWorkBudget(budget);
  const cfg = validateSpectralConfig(config);
  const alpha = validateFiniteRange("mix", mix, 0.0, 1.0);
  const cleanA = validateMonoSamplesWithBudget(samplesA, "samples_a", b);
  const cleanB = validateMonoSamplesWithBudget(samplesB, "samples_b", b);
  if (cleanA.length !== cleanB.length) {
    throw SpectralEditorError.shapeMismatch(
      `samples_a length ${cleanA.length} != samples_b length ${cleanB.length}`,
    );
  }

  const wsA = forwardStft(cleanA, cfg, b);
  const wsB = forwardStft(cleanB, cfg, b);
  const totalCells = wsA.numFrames * wsA.bins;
  b.charge(totalCells);
  const frameFloats = wsA.bins * 2;
  const oneMinus = 1.0 - alpha;

  for (let m = 0; m < wsA.numFrames; m++) {
    const row = m * frameFloats;
    for (let k = 0; k < wsA.bins; k++) {
      const idxRe = row + 2 * k;
      const idxIm = idxRe + 1;
      const ra = wsA.spec[idxRe];
      const ia = wsA.spec[idxIm];
      const rb = wsB.spec[idxRe];
      const ib = wsB.spec[idxIm];
      const ma = Math.hypot(ra, ia);
      const mb = Math.hypot(rb, ib);
      const mag = oneMinus * ma + alpha * mb;
      if (ma > 1.0e-12 && mb > 1.0e-12) {
        const uaRe = ra / ma;
        const uaIm = ia / ma;
        const ubRe = rb / mb;
        const ubIm = ib / mb;
        const mixRe = oneMinus * uaRe + alpha * ubRe;
        const mixIm = oneMinus * uaIm + alpha * ubIm;
        const mixNorm = Math.hypot(mixRe, mixIm);
        if (mixNorm > 1.0e-12) {
          wsA.spec[idxRe] = mag * (mixRe / mixNorm);
          wsA.spec[idxIm] = mag * (mixIm / mixNorm);
        } else {
          wsA.spec[idxRe] = mag * (alpha < 0.5 ? uaRe : ubRe);
          wsA.spec[idxIm] = mag * (alpha < 0.5 ? uaIm : ubIm);
        }
      } else if (ma > 1.0e-12) {
        wsA.spec[idxRe] = mag * (ra / ma);
        wsA.spec[idxIm] = mag * (ia / ma);
      } else if (mb > 1.0e-12) {
        wsA.spec[idxRe] = mag * (rb / mb);
        wsA.spec[idxIm] = mag * (ib / mb);
      } else {
        wsA.spec[idxRe] = 0.0;
        wsA.spec[idxIm] = 0.0;
      }
    }
  }

  return inverseStftOla(wsA, b);
}

function medianSlice(scratch: Float64Array, len: number): number {
  const sub = scratch.subarray(0, len);
  sub.sort();
  return sub[len >> 1];
}

/** Harmonic-Percussive Source Separation via 2D median filtering + Wiener masks. */
export function hpss(
  samples: Float64Array | readonly number[],
  config?: SpectralConfig | SpectralConfigInit | null,
  kernelTime = 17,
  kernelFreq = 17,
  margin = 1.0,
  budget?: WorkBudget,
): [Float64Array, Float64Array] {
  const b = budget === undefined ? new WorkBudget() : assertWorkBudget(budget);
  const cfg = validateSpectralConfig(config);
  const kt = validateSignedSafeInt("kernel_time", kernelTime);
  const kf = validateSignedSafeInt("kernel_freq", kernelFreq);
  for (const [name, kVal] of [
    ["kernel_time", kt],
    ["kernel_freq", kf],
  ] as const) {
    if (kVal <= 0) {
      throw SpectralEditorError.zeroDimension(name);
    }
    if (kVal > MAX_HPSS_KERNEL) {
      throw SpectralEditorError.limitExceeded(
        "MAX_HPSS_KERNEL",
        kVal,
        MAX_HPSS_KERNEL,
      );
    }
    if (kVal % 2 === 0) {
      throw SpectralEditorError.invalidParameter(name, `${name} (${kVal}) must be odd`);
    }
  }
  const marg = validateFiniteRange("margin", margin, 1.0, 10.0);
  const clean = validateMonoSamplesWithBudget(samples, "samples", b);

  const wsH = forwardStft(clean, cfg, b);
  const nfFrames = wsH.numFrames;
  const bins = wsH.bins;
  const frameFloats = bins * 2;
  const totalCells = nfFrames * bins;
  b.charge(totalCells * (kt + kf + 1));

  const mags = new Float64Array(totalCells);
  for (let m = 0; m < nfFrames; m++) {
    const row = m * frameFloats;
    const base = m * bins;
    for (let k = 0; k < bins; k++) {
      mags[base + k] = Math.hypot(wsH.spec[row + 2 * k], wsH.spec[row + 2 * k + 1]);
    }
  }

  const rt = kt >> 1;
  const rf = kf >> 1;
  const harmSpec = new Float64Array(wsH.spec.length);
  const percSpec = new Float64Array(wsH.spec.length);
  const tScratch = new Float64Array(kt);
  const fScratch = new Float64Array(kf);
  const eps = 1.0e-24;

  for (let m = 0; m < nfFrames; m++) {
    const mLo = Math.max(0, m - rt);
    const mHi = Math.min(nfFrames, m + rt + 1);
    const row = m * frameFloats;
    const mBase = m * bins;
    for (let k = 0; k < bins; k++) {
      const kLo = Math.max(0, k - rf);
      const kHi = Math.min(bins, k + rf + 1);
      let tLen = 0;
      for (let mm = mLo; mm < mHi; mm++) {
        tScratch[tLen++] = mags[mm * bins + k];
      }
      let fLen = 0;
      for (let kk = kLo; kk < kHi; kk++) {
        fScratch[fLen++] = mags[mBase + kk];
      }
      const hMed = medianSlice(tScratch, tLen);
      const pMed = medianSlice(fScratch, fLen);
      const h2 = hMed * hMed;
      const p2 = pMed * pMed;
      const mh2 = marg * hMed * (marg * hMed);
      const mp2 = marg * pMed * (marg * pMed);
      const wH = h2 / (h2 + mp2 + eps);
      const wP = p2 / (mh2 + p2 + eps);
      const reV = wsH.spec[row + 2 * k];
      const imV = wsH.spec[row + 2 * k + 1];
      harmSpec[row + 2 * k] = reV * wH;
      harmSpec[row + 2 * k + 1] = imV * wH;
      percSpec[row + 2 * k] = reV * wP;
      percSpec[row + 2 * k + 1] = imV * wP;
    }
  }

  wsH.spec = harmSpec;
  const wsP: StftWorkspace = {
    n: wsH.n,
    nf: wsH.nf,
    hop: wsH.hop,
    bins: wsH.bins,
    pad: wsH.pad,
    paddedLen: wsH.paddedLen,
    numFrames: wsH.numFrames,
    spec: percSpec,
    window: wsH.window,
  };
  return [inverseStftOla(wsH, b), inverseStftOla(wsP, b)];
}
