/**
 * 31-Band ISO 1/3-Octave Graphic EQ, Match EQ, Parametric EQ, and Linear-Phase
 * EQ (`AUD05`).
 *
 * - `GraphicEq`: Standard 31 ISO R 266 / ANSI S1.11 1/3-octave centers
 *   (`20.0 Hz .. 20,000.0 Hz`), safely disabling bands above `0.45 * sr`,
 *   with Jury/pole-checked (`|p| < 1.0`) DFII-T RBJ peaking biquads in
 *   `[-18.0, +18.0] dB`.
 * - `MatchEq`: Computes symmetric Hann-windowed `rfftScalar` 31-band spectral
 *   profiles with Parseval window-energy normalization, smooths
 *   `(reference - source)` with a triangular kernel, clamps to
 *   `[-18.0, +18.0] dB`, and applies the fitted curve via `GraphicEq`.
 * - `ParametricEq`: Up to 8-band parametric equalizer supporting both ZDF
 *   State-Variable (TPT SVF) and DFII-T Biquad topologies with Jury pole
 *   verification (`|p| < 1.0`).
 * - `LinearPhaseEq`: Zero-phase FFT overlap-save FIR equalizer derived from
 *   interpolated magnitude curves via `irfftScalar`.
 */

import {
  BiquadCoeffs,
  BiquadState,
  MIN_GAIN_DB,
  MasteringError,
  MutableAudioChannel,
  NYQUIST_GUARD_RATIO,
  ReadonlyAudioChannel,
  WorkBudget,
  assertPlainRecord,
  assertWorkBudget,
  canonicalizeSample,
  checkAndChargeBlockBudget,
  finalizeBiquad,
  flushDenormalUnchecked,
  isPlainArray,
  isRealFloat64Array,
  readOwnProp,
  snapshotMutableBlock,
  snapshotPlainArrayElements,
  snapshotReadonlyBlock,
  validateChannels,
  validateFinite,
  validateMutableBlockShape,
  validatePositiveNonzero,
  validateRange,
  validateReadonlyBlockShape,
  validateSafeInt,
  validateSampleRate,
  validateSignedSafeInt,
  verifyBiquadPoles,
  writeBackBlockInplace,
} from "./error.js";
import { bitLengthPowerOfTwo, irfftScalar, rfftScalar } from "./fft.js";

export const NUM_GRAPHIC_BANDS = 31;
export const MIN_GRAPHIC_GAIN_DB = -18.0;
export const MAX_GRAPHIC_GAIN_DB = 18.0;
export const DEFAULT_GRAPHIC_Q = 4.318_472_538_105_241;
export const MIN_GRAPHIC_Q = 0.1;
export const MAX_GRAPHIC_Q = 20.0;
export const MATCH_EQ_FFT_SIZE = 8_192;

export const MAX_PARAMETRIC_BANDS = 8;
export const MIN_PARAMETRIC_Q = 1.0e-4;
export const MAX_PARAMETRIC_Q = 1_000.0;
export const MIN_PARAMETRIC_GAIN_DB = -36.0;
export const MAX_PARAMETRIC_GAIN_DB = 36.0;
export const PARAMETRIC_NYQUIST_RATIO = 0.495;

/** Standard 31 ISO 1/3-octave center frequencies from 20 Hz to 20 kHz. */
export const ISO_31_BAND_CENTERS_HZ: readonly number[] = Object.freeze([
  20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0,
  315.0, 400.0, 500.0, 630.0, 800.0, 1_000.0, 1_250.0, 1_600.0, 2_000.0,
  2_500.0, 3_150.0, 4_000.0, 5_000.0, 6_300.0, 8_000.0, 10_000.0, 12_500.0,
  16_000.0, 20_000.0,
]);

function snapshotGainsArray(gainsDb: unknown): Float64Array {
  if (isRealFloat64Array(gainsDb)) {
    if (gainsDb.length !== NUM_GRAPHIC_BANDS) {
      throw MasteringError.shapeMismatch(
        `expected ${NUM_GRAPHIC_BANDS} gains, got ${gainsDb.length}`,
      );
    }
    const out = new Float64Array(NUM_GRAPHIC_BANDS);
    for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
      out[i] = validateRange(
        "gain_db",
        gainsDb[i],
        MIN_GRAPHIC_GAIN_DB,
        MAX_GRAPHIC_GAIN_DB,
      );
    }
    return out;
  }
  const elems = snapshotPlainArrayElements(
    gainsDb,
    "gains_db",
    NUM_GRAPHIC_BANDS,
    "NUM_GRAPHIC_BANDS",
  );
  if (elems.length !== NUM_GRAPHIC_BANDS) {
    throw MasteringError.shapeMismatch(
      `expected ${NUM_GRAPHIC_BANDS} gains, got ${elems.length}`,
    );
  }
  const out = new Float64Array(NUM_GRAPHIC_BANDS);
  for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
    out[i] = validateRange(
      "gain_db",
      elems[i],
      MIN_GRAPHIC_GAIN_DB,
      MAX_GRAPHIC_GAIN_DB,
    );
  }
  return out;
}

function designPeakingBiquad(
  fs: number,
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
    throw MasteringError.unstableFilter("non-finite peaking biquad parameters");
  }
  const b0 = 1.0 + alpha * amp;
  const b1 = -2.0 * cosW0;
  const b2 = 1.0 - alpha * amp;
  const a0 = 1.0 + alpha / amp;
  const a1 = -2.0 * cosW0;
  const a2 = 1.0 - alpha / amp;
  return finalizeBiquad(b0, b1, b2, a0, a1, a2);
}

class GraphicBandSlot {
  readonly centerHz: number;
  gainDb: number;
  readonly inNyquist: boolean;
  coeffs: BiquadCoeffs | null;
  readonly states: BiquadState[];

  constructor(
    centerHz: number,
    gainDb: number,
    inNyquist: boolean,
    coeffs: BiquadCoeffs | null,
    states: BiquadState[],
  ) {
    this.centerHz = centerHz;
    this.gainDb = gainDb;
    this.inNyquist = inNyquist;
    this.coeffs = coeffs;
    this.states = states;
  }

  clone(): GraphicBandSlot {
    return new GraphicBandSlot(
      this.centerHz,
      this.gainDb,
      this.inNyquist,
      this.coeffs,
      this.states.map((st) => st.clone()),
    );
  }

  equals(other: GraphicBandSlot): boolean {
    if (
      this.centerHz !== other.centerHz ||
      this.gainDb !== other.gainDb ||
      this.inNyquist !== other.inNyquist ||
      this.states.length !== other.states.length
    ) {
      return false;
    }
    if ((this.coeffs === null) !== (other.coeffs === null)) return false;
    if (this.coeffs !== null && other.coeffs !== null) {
      if (
        this.coeffs.b0 !== other.coeffs.b0 ||
        this.coeffs.b1 !== other.coeffs.b1 ||
        this.coeffs.b2 !== other.coeffs.b2 ||
        this.coeffs.a1 !== other.coeffs.a1 ||
        this.coeffs.a2 !== other.coeffs.a2
      ) {
        return false;
      }
    }
    for (let i = 0; i < this.states.length; i++) {
      if (!this.states[i].equals(other.states[i])) return false;
    }
    return true;
  }
}

const validGraphicEqs = new WeakSet<GraphicEq>();

/** 31-Band ISO 1/3-Octave DFII-T Graphic Equalizer (`AUD05`). */
export class GraphicEq {
  private readonly _sampleRateHz: number;
  private readonly _channels: number;
  private readonly _q: number;
  private _bands: GraphicBandSlot[];

  constructor(
    sampleRateHz: number,
    channels: number,
    gainsDb?: ReadonlyAudioChannel,
    q: number = DEFAULT_GRAPHIC_Q,
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const validQ = validatePositiveNonzero("q", q, MIN_GRAPHIC_Q, MAX_GRAPHIC_Q);
    const cleanGains =
      gainsDb === undefined
        ? new Float64Array(NUM_GRAPHIC_BANDS)
        : snapshotGainsArray(gainsDb);

    const nyquistLimit = NYQUIST_GUARD_RATIO * sr;
    const bands: GraphicBandSlot[] = [];
    for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
      const centerHz = ISO_31_BAND_CENTERS_HZ[i];
      const gainDb = cleanGains[i];
      const inNyquist = centerHz <= nyquistLimit;
      const coeffs = inNyquist
        ? designPeakingBiquad(sr, centerHz, validQ, gainDb)
        : null;
      const states: BiquadState[] = [];
      for (let c = 0; c < ch; c++) {
        states.push(new BiquadState());
      }
      bands.push(
        new GraphicBandSlot(centerHz, gainDb, inNyquist, coeffs, states),
      );
    }

    this._sampleRateHz = sr;
    this._channels = ch;
    this._q = validQ;
    this._bands = bands;
    validGraphicEqs.add(this);
  }

  /** Construct a 31-band ISO Graphic EQ with explicit gains and Q. */
  static withGainsAndQ(
    sampleRateHz: number,
    channels: number,
    gainsDb: ReadonlyAudioChannel,
    q: number,
  ): GraphicEq {
    return new GraphicEq(sampleRateHz, channels, gainsDb, q);
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this._sampleRateHz;
  }

  /** Configured channel count. */
  channels(): number {
    return this._channels;
  }

  /** Configured peaking Q factor. */
  q(): number {
    return this._q;
  }

  /** Return an independent deep copy of this equalizer. */
  clone(): GraphicEq {
    const copy = new GraphicEq(
      this._sampleRateHz,
      this._channels,
      undefined,
      this._q,
    );
    copy._bands = this._bands.map((slot) => slot.clone());
    return copy;
  }

  /** Structural equality comparison. */
  equals(other: unknown): boolean {
    if (
      !(this instanceof GraphicEq) ||
      !validGraphicEqs.has(this) ||
      !(other instanceof GraphicEq) ||
      !validGraphicEqs.has(other)
    ) {
      return false;
    }
    if (
      this._sampleRateHz !== other._sampleRateHz ||
      this._channels !== other._channels ||
      this._q !== other._q ||
      this._bands.length !== other._bands.length
    ) {
      return false;
    }
    for (let i = 0; i < this._bands.length; i++) {
      if (!this._bands[i].equals(other._bands[i])) return false;
    }
    return true;
  }

  /** Return whether band `index` is active below `0.45 * sr`, or `null` if out of bounds. */
  isBandInNyquist(index: number): boolean | null {
    const idx = validateSignedSafeInt("index", index);
    if (idx < 0 || idx >= NUM_GRAPHIC_BANDS) return null;
    return this._bands[idx].inNyquist;
  }

  /** Return the maximum discrete pole radius `< 1.0` for band `index`, or `null`. */
  bandMaxPoleRadius(index: number): number | null {
    const idx = validateSignedSafeInt("index", index);
    if (idx < 0 || idx >= NUM_GRAPHIC_BANDS) return null;
    const c = this._bands[idx].coeffs;
    return c === null ? null : c.maxPoleRadius;
  }

  /** Current gain array in decibels across all 31 bands. */
  gainsDb(): number[] {
    return this._bands.map((slot) => slot.gainDb);
  }

  /** Atomically update a single band's gain in `[-18.0, +18.0] dB`. */
  setBandGainDb(index: number, gainDb: number): void {
    const idx = validateSignedSafeInt("band_index", index);
    if (idx < 0 || idx >= NUM_GRAPHIC_BANDS) {
      throw MasteringError.outOfRange(
        "band_index",
        `band index ${idx} out of [0, ${NUM_GRAPHIC_BANDS})`,
      );
    }
    const g = validateRange(
      "gain_db",
      gainDb,
      MIN_GRAPHIC_GAIN_DB,
      MAX_GRAPHIC_GAIN_DB,
    );
    const slot = this._bands[idx];
    const coeffs = slot.inNyquist
      ? designPeakingBiquad(this._sampleRateHz, slot.centerHz, this._q, g)
      : null;
    slot.gainDb = g;
    slot.coeffs = coeffs;
  }

  /** Atomically replace all 31 band gains (`[-18.0, +18.0] dB`). */
  setGainsDb(gainsDb: ReadonlyAudioChannel): void {
    const cleanGains = snapshotGainsArray(gainsDb);
    const nextCoeffs: Array<BiquadCoeffs | null> = [];
    for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
      const slot = this._bands[i];
      if (slot.inNyquist) {
        nextCoeffs.push(
          designPeakingBiquad(
            this._sampleRateHz,
            slot.centerHz,
            this._q,
            cleanGains[i],
          ),
        );
      } else {
        nextCoeffs.push(null);
      }
    }
    for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
      this._bands[i].gainDb = cleanGains[i];
      this._bands[i].coeffs = nextCoeffs[i];
    }
  }

  /** Reset all biquad filter delay states without changing gains. */
  reset(): void {
    for (let i = 0; i < this._bands.length; i++) {
      const states = this._bands[i].states;
      for (let c = 0; c < states.length; c++) {
        states[c].reset();
      }
    }
  }

  /** Process planar audio slices in-place with default `WorkBudget`. */
  processBlock(channels: readonly MutableAudioChannel[]): void {
    this.processBlockWithBudget(channels, WorkBudget.defaultMax());
  }

  /** Process planar audio slices in-place against a shared `WorkBudget`. */
  processBlockWithBudget(
    channels: readonly MutableAudioChannel[],
    budget: WorkBudget,
  ): void {
    assertWorkBudget(budget);
    const shape = validateMutableBlockShape(this._channels, channels);
    const frames = shape.frames;
    const innerEst =
      BigInt(this._channels) * BigInt(frames) * BigInt(NUM_GRAPHIC_BANDS);
    checkAndChargeBlockBudget(budget, this._channels, frames, innerEst);

    const { staged, originals } = snapshotMutableBlock(
      shape.rawChannels,
      frames,
    );
    const trial = this.clone();
    for (let chIdx = 0; chIdx < this._channels; chIdx++) {
      const chBuf = staged[chIdx];
      for (let frameIdx = 0; frameIdx < frames; frameIdx++) {
        let x = chBuf[frameIdx];
        for (let bIdx = 0; bIdx < NUM_GRAPHIC_BANDS; bIdx++) {
          budget.charge(1);
          const slot = trial._bands[bIdx];
          if (!slot.inNyquist || slot.gainDb === 0.0) continue;
          if (slot.coeffs !== null) {
            x = slot.states[chIdx].processTrusted(slot.coeffs, x);
          }
        }
        chBuf[frameIdx] = canonicalizeSample(x);
      }
    }

    writeBackBlockInplace(shape.rawChannels, staged, originals);
    this._bands = trial._bands;
  }
}

const validSpectralProfiles = new WeakSet<SpectralProfile>();

/** Frozen 31-band ISO 1/3-octave spectral profile in dB. */
export class SpectralProfile {
  readonly bandDb: readonly number[];

  constructor(bandDb?: ReadonlyAudioChannel) {
    let clean: number[];
    if (bandDb === undefined) {
      clean = new Array<number>(NUM_GRAPHIC_BANDS).fill(MIN_GAIN_DB);
    } else if (isRealFloat64Array(bandDb)) {
      if (bandDb.length !== NUM_GRAPHIC_BANDS) {
        throw MasteringError.shapeMismatch(
          `band_db length must be ${NUM_GRAPHIC_BANDS}, got ${bandDb.length}`,
        );
      }
      clean = new Array<number>(NUM_GRAPHIC_BANDS);
      for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
        clean[i] = validateFinite("band_db", bandDb[i]);
      }
    } else {
      const elems = snapshotPlainArrayElements(
        bandDb,
        "band_db",
        NUM_GRAPHIC_BANDS,
        "NUM_GRAPHIC_BANDS",
      );
      if (elems.length !== NUM_GRAPHIC_BANDS) {
        throw MasteringError.shapeMismatch(
          `band_db length must be ${NUM_GRAPHIC_BANDS}, got ${elems.length}`,
        );
      }
      clean = new Array<number>(NUM_GRAPHIC_BANDS);
      for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
        clean[i] = validateFinite("band_db", elems[i]);
      }
    }
    this.bandDb = Object.freeze(clean);
    Object.freeze(this);
    validSpectralProfiles.add(this);
  }
}

const validMatchEqs = new WeakSet<MatchEq>();

/** Spectral Match Equalizer built over `GraphicEq` and `rfftScalar`. */
export class MatchEq {
  private _eq: GraphicEq;
  private _matchedCurveDb: number[];

  constructor(sampleRateHz: number, channels: number) {
    this._eq = new GraphicEq(sampleRateHz, channels);
    this._matchedCurveDb = new Array<number>(NUM_GRAPHIC_BANDS).fill(0.0);
    validMatchEqs.add(this);
  }

  /** Return the underlying 31-band `GraphicEq`. */
  graphicEq(): GraphicEq {
    return this._eq;
  }

  /** Fitted EQ curve in dB (`[-18.0, +18.0]` per band). */
  matchedCurveDb(): number[] {
    return [...this._matchedCurveDb];
  }

  /** Return an independent deep copy of this `MatchEq`. */
  clone(): MatchEq {
    const copy = new MatchEq(this._eq.sampleRateHz(), this._eq.channels());
    copy._eq = this._eq.clone();
    copy._matchedCurveDb = [...this._matchedCurveDb];
    return copy;
  }

  /** Structural equality comparison. */
  equals(other: unknown): boolean {
    if (
      !(this instanceof MatchEq) ||
      !validMatchEqs.has(this) ||
      !(other instanceof MatchEq) ||
      !validMatchEqs.has(other)
    ) {
      return false;
    }
    if (!this._eq.equals(other._eq)) return false;
    for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
      if (this._matchedCurveDb[i] !== other._matchedCurveDb[i]) return false;
    }
    return true;
  }

  /** Measure a 31-band ISO 1/3-octave `SpectralProfile`. */
  static measureProfile(
    sampleRateHz: number,
    channels: readonly ReadonlyAudioChannel[],
  ): SpectralProfile {
    return MatchEq.measureProfileWithBudget(
      sampleRateHz,
      channels,
      WorkBudget.defaultMax(),
    );
  }

  /** Measure a 31-band `SpectralProfile` against an explicit `WorkBudget`. */
  static measureProfileWithBudget(
    sampleRateHz: number,
    channels: readonly ReadonlyAudioChannel[],
    budget: WorkBudget,
  ): SpectralProfile {
    assertWorkBudget(budget);
    const sr = validateSampleRate(sampleRateHz);
    const shape = validateReadonlyBlockShape(null, null, channels);
    const chCount = shape.channels;
    const frames = shape.frames;
    if (frames === 0) {
      return new SpectralProfile();
    }

    const fftSize = MATCH_EQ_FFT_SIZE;
    const hop = fftSize >> 1;
    const halfBins = (fftSize >> 1) + 1;
    const binHz = sr / fftSize;
    const fftWorkPerBlock = fftSize * bitLengthPowerOfTwo(fftSize);

    let innerEst = 0n;
    let simStart = 0;
    while (simStart < frames) {
      const avail = Math.min(frames - simStart, fftSize);
      innerEst += BigInt(avail * chCount + fftWorkPerBlock + NUM_GRAPHIC_BANDS);
      if (simStart + fftSize >= frames) break;
      simStart += hop;
    }

    checkAndChargeBlockBudget(budget, chCount, frames, innerEst);
    const cleanChannels = snapshotReadonlyBlock(shape.rawChannels, frames);

    const bandFactor = Math.pow(2.0, 1.0 / 6.0);
    const bandPower = new Float64Array(NUM_GRAPHIC_BANDS);
    let totalBlocks = 0;
    const fftIn = new Float64Array(fftSize);
    let start = 0;

    while (start < frames) {
      fftIn.fill(0.0);
      const avail = Math.min(frames - start, fftSize);
      budget.charge(avail * chCount + fftWorkPerBlock);

      let winEnergy = 0.0;
      for (let i = 0; i < avail; i++) {
        const wi =
          avail > 1
            ? 0.5 * (1.0 - Math.cos((2.0 * Math.PI * i) / avail))
            : 1.0;
        winEnergy += wi * wi;
        let mono = 0.0;
        for (let c = 0; c < chCount; c++) {
          mono += cleanChannels[c][start + i];
        }
        mono /= chCount;
        fftIn[i] = mono * wi;
      }

      if (!Number.isFinite(winEnergy) || winEnergy <= 0.0) {
        throw MasteringError.nonFiniteOutput();
      }
      const blockNorm = fftSize * winEnergy;
      const spectrum = rfftScalar(fftIn);

      for (let bIdx = 0; bIdx < NUM_GRAPHIC_BANDS; bIdx++) {
        budget.charge(1);
        const fc = ISO_31_BAND_CENTERS_HZ[bIdx];
        if (fc > NYQUIST_GUARD_RATIO * sr) continue;
        const loHz = fc / bandFactor;
        const hiHz = fc * bandFactor;
        const kLo = Math.max(1, Math.min(halfBins - 1, Math.ceil(loHz / binHz)));
        const kHi = Math.max(
          1,
          Math.min(halfBins - 1, Math.floor(hiHz / binHz)),
        );
        let idxStart: number;
        let idxEnd: number;
        if (kLo <= kHi) {
          idxStart = kLo;
          idxEnd = kHi;
        } else {
          const nearest = Math.max(
            1,
            Math.min(halfBins - 1, Math.round(fc / binHz)),
          );
          idxStart = nearest;
          idxEnd = nearest;
        }
        let sumSq = 0.0;
        const count = idxEnd - idxStart + 1;
        for (let k = idxStart; k <= idxEnd; k++) {
          const reV = spectrum[2 * k];
          const imV = spectrum[2 * k + 1];
          sumSq += reV * reV + imV * imV;
        }
        bandPower[bIdx] += sumSq / count / blockNorm;
      }

      totalBlocks += 1;
      if (start + fftSize >= frames) break;
      start += hop;
    }

    const bandDb = new Array<number>(NUM_GRAPHIC_BANDS).fill(MIN_GAIN_DB);
    const denom = Math.max(1, totalBlocks);
    for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
      const meanP = bandPower[i] / denom;
      if (meanP > 0.0 && Number.isFinite(meanP)) {
        const db = Math.max(MIN_GAIN_DB, 10.0 * Math.log10(meanP));
        bandDb[i] = flushDenormalUnchecked(db);
      }
    }

    return new SpectralProfile(bandDb);
  }

  /** Compute a smoothed `[-18.0, +18.0] dB` match curve. */
  static computeMatchCurve(
    source: SpectralProfile,
    reference: SpectralProfile,
    smoothingBands: number,
    amount: number,
  ): number[] {
    if (
      !(source instanceof SpectralProfile) ||
      !validSpectralProfiles.has(source) ||
      !(reference instanceof SpectralProfile) ||
      !validSpectralProfiles.has(reference)
    ) {
      throw MasteringError.outOfRange(
        "profile",
        "source and reference must be SpectralProfile",
      );
    }
    if (source.bandDb.length !== NUM_GRAPHIC_BANDS) {
      throw MasteringError.shapeMismatch(
        `source.bandDb length must be ${NUM_GRAPHIC_BANDS}`,
      );
    }
    if (reference.bandDb.length !== NUM_GRAPHIC_BANDS) {
      throw MasteringError.shapeMismatch(
        `reference.bandDb length must be ${NUM_GRAPHIC_BANDS}`,
      );
    }
    const sb = validateSignedSafeInt("smoothing_bands", smoothingBands);
    if (sb < 0 || sb > NUM_GRAPHIC_BANDS) {
      throw MasteringError.outOfRange(
        "smoothing_bands",
        `smoothing_bands ${sb} must be in [0, ${NUM_GRAPHIC_BANDS}]`,
      );
    }
    const amt = validateRange("amount", amount, 0.0, 1.0);

    const rawDiff = new Float64Array(NUM_GRAPHIC_BANDS);
    for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
      const s = validateFinite("source.bandDb", source.bandDb[i]);
      const r = validateFinite("reference.bandDb", reference.bandDb[i]);
      rawDiff[i] = r - s;
    }

    const curve = new Array<number>(NUM_GRAPHIC_BANDS);
    for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
      const lo = Math.max(0, i - sb);
      const hi = Math.min(NUM_GRAPHIC_BANDS - 1, i + sb);
      let weightedSum = 0.0;
      let weightTotal = 0.0;
      for (let j = lo; j <= hi; j++) {
        const w = sb + 1 - Math.abs(i - j);
        weightedSum += w * rawDiff[j];
        weightTotal += w;
      }
      const smoothed = (weightedSum / weightTotal) * amt;
      if (!Number.isFinite(smoothed)) {
        throw MasteringError.nonFiniteOutput();
      }
      const clamped = Math.max(
        MIN_GRAPHIC_GAIN_DB,
        Math.min(MAX_GRAPHIC_GAIN_DB, smoothed),
      );
      curve[i] = flushDenormalUnchecked(clamped);
    }
    return curve;
  }

  /** Fit `MatchEq` from two 31-band profiles atomically. */
  fitProfiles(
    source: SpectralProfile,
    reference: SpectralProfile,
    smoothingBands: number,
    amount: number,
  ): number[] {
    const curve = MatchEq.computeMatchCurve(
      source,
      reference,
      smoothingBands,
      amount,
    );
    this._eq.setGainsDb(curve);
    this._matchedCurveDb = [...curve];
    return [...curve];
  }

  /** Measure `sourceAudio` and `referenceAudio` and fit atomically. */
  fitAudio(
    sourceAudio: readonly ReadonlyAudioChannel[],
    referenceAudio: readonly ReadonlyAudioChannel[],
    smoothingBands: number,
    amount: number,
  ): number[] {
    return this.fitAudioWithBudget(
      sourceAudio,
      referenceAudio,
      smoothingBands,
      amount,
      WorkBudget.defaultMax(),
    );
  }

  /** Measure and fit audio profiles against a shared `WorkBudget`. */
  fitAudioWithBudget(
    sourceAudio: readonly ReadonlyAudioChannel[],
    referenceAudio: readonly ReadonlyAudioChannel[],
    smoothingBands: number,
    amount: number,
    budget: WorkBudget,
  ): number[] {
    assertWorkBudget(budget);
    const sr = this._eq.sampleRateHz();
    const srcProf = MatchEq.measureProfileWithBudget(sr, sourceAudio, budget);
    const refProf = MatchEq.measureProfileWithBudget(
      sr,
      referenceAudio,
      budget,
    );
    return this.fitProfiles(srcProf, refProf, smoothingBands, amount);
  }

  /** Reset internal EQ filter memory while keeping the matched curve. */
  reset(): void {
    this._eq.reset();
  }

  /** Process planar audio slices in-place through the fitted EQ. */
  processBlock(channels: readonly MutableAudioChannel[]): void {
    this._eq.processBlock(channels);
  }

  /** Process planar audio slices in-place against a `WorkBudget`. */
  processBlockWithBudget(
    channels: readonly MutableAudioChannel[],
    budget: WorkBudget,
  ): void {
    this._eq.processBlockWithBudget(channels, budget);
  }
}

// ---- Parametric EQ (ZDF SVF & DFII-T Biquad) --------------------------------

/** Filter response shape for `EqBand`. */
export const EqBandType = Object.freeze({
  HPF: "hpf",
  LPF: "lpf",
  BANDPASS: "bandpass",
  NOTCH: "notch",
  PEAKING: "peaking",
  LOW_SHELF: "low_shelf",
  HIGH_SHELF: "high_shelf",
} as const);

export type EqBandType = (typeof EqBandType)[keyof typeof EqBandType];

/** Discrete filter realization topology. */
export const EqTopology = Object.freeze({
  ZDF_SVF: "zdf_svf",
  BIQUAD_DF2T: "biquad_df2t",
} as const);

export type EqTopology = (typeof EqTopology)[keyof typeof EqTopology];

const VALID_BAND_TYPES = new Set<string>(Object.values(EqBandType));
const VALID_TOPOLOGIES = new Set<string>(Object.values(EqTopology));

/** Partial or full options for `EqBand`. */
export interface EqBandOptions {
  readonly enabled?: boolean;
  readonly bandType?: EqBandType;
  readonly topology?: EqTopology;
  readonly freqHz?: number;
  readonly q?: number;
  readonly gainDb?: number;
}

const validEqBands = new WeakSet<EqBand>();

/** Validated, frozen configuration for one band of `ParametricEq`. */
export class EqBand {
  readonly enabled: boolean;
  readonly bandType: EqBandType;
  readonly topology: EqTopology;
  readonly freqHz: number;
  readonly q: number;
  readonly gainDb: number;

  constructor(options: EqBandOptions = {}) {
    const rec = assertPlainRecord(
      options,
      "band",
      "must be an EqBand",
      (v) => v instanceof EqBand && validEqBands.has(v),
    );
    const rawEnabled = readOwnProp(rec, "enabled");
    const rawType = readOwnProp(rec, "bandType");
    const rawTopo = readOwnProp(rec, "topology");
    const rawFreq = readOwnProp(rec, "freqHz");
    const rawQ = readOwnProp(rec, "q");
    const rawGain = readOwnProp(rec, "gainDb");

    const enabled = rawEnabled === undefined ? true : rawEnabled;
    if (typeof enabled !== "boolean") {
      throw MasteringError.outOfRange("enabled", "must be a boolean");
    }
    const bandType = rawType === undefined ? EqBandType.PEAKING : rawType;
    if (typeof bandType !== "string" || !VALID_BAND_TYPES.has(bandType)) {
      throw MasteringError.outOfRange("band_type", "must be an EqBandType");
    }
    const topology = rawTopo === undefined ? EqTopology.ZDF_SVF : rawTopo;
    if (typeof topology !== "string" || !VALID_TOPOLOGIES.has(topology)) {
      throw MasteringError.outOfRange("topology", "must be an EqTopology");
    }

    this.enabled = enabled;
    this.bandType = bandType as EqBandType;
    this.topology = topology as EqTopology;
    this.freqHz = validateFinite(
      "freq_hz",
      rawFreq === undefined ? 1_000.0 : rawFreq,
    );
    this.q = validateFinite("q", rawQ === undefined ? Math.SQRT1_2 : rawQ);
    this.gainDb = validateFinite(
      "gain_db",
      rawGain === undefined ? 0.0 : rawGain,
    );
    Object.freeze(this);
    validEqBands.add(this);
  }
}

interface SvfCoeffs {
  readonly a1: number;
  readonly a2: number;
  readonly a3: number;
  readonly m0: number;
  readonly m1: number;
  readonly m2: number;
  readonly maxPoleRadius: number;
}

class SvfState {
  ic1eq = 0.0;
  ic2eq = 0.0;

  reset(): void {
    this.ic1eq = 0.0;
    this.ic2eq = 0.0;
  }

  clone(): SvfState {
    const st = new SvfState();
    st.ic1eq = this.ic1eq;
    st.ic2eq = this.ic2eq;
    return st;
  }

  process(c: SvfCoeffs, v0: number): number {
    const v3 = v0 - this.ic2eq;
    const v1 = c.a1 * this.ic1eq + c.a2 * v3;
    const v2 = this.ic2eq + c.a2 * this.ic1eq + c.a3 * v3;
    const nextIc1 = 2.0 * v1 - this.ic1eq;
    const nextIc2 = 2.0 * v2 - this.ic2eq;
    const out = c.m0 * v0 + c.m1 * v1 + c.m2 * v2;
    if (
      !Number.isFinite(out) ||
      !Number.isFinite(nextIc1) ||
      !Number.isFinite(nextIc2)
    ) {
      throw MasteringError.nonFiniteOutput();
    }
    this.ic1eq = flushDenormalUnchecked(nextIc1);
    this.ic2eq = flushDenormalUnchecked(nextIc2);
    return flushDenormalUnchecked(out);
  }
}

function designParametricBiquad(fs: number, band: EqBand): BiquadCoeffs {
  if (band.bandType === EqBandType.PEAKING) {
    return designPeakingBiquad(fs, band.freqHz, band.q, band.gainDb);
  }
  const w0 = (2.0 * Math.PI * band.freqHz) / fs;
  const cosW0 = Math.cos(w0);
  const sinW0 = Math.sin(w0);
  const alpha = sinW0 / (2.0 * band.q);
  const amp = Math.pow(10.0, band.gainDb / 40.0);
  if (!Number.isFinite(alpha) || !Number.isFinite(amp) || amp <= 0.0) {
    throw MasteringError.unstableFilter("non-finite biquad parameters");
  }

  let b0: number;
  let b1: number;
  let b2: number;
  let a0: number;
  let a1: number;
  let a2: number;

  switch (band.bandType) {
    case EqBandType.HPF:
      b0 = (1.0 + cosW0) * 0.5;
      b1 = -(1.0 + cosW0);
      b2 = (1.0 + cosW0) * 0.5;
      a0 = 1.0 + alpha;
      a1 = -2.0 * cosW0;
      a2 = 1.0 - alpha;
      break;
    case EqBandType.LPF:
      b0 = (1.0 - cosW0) * 0.5;
      b1 = 1.0 - cosW0;
      b2 = (1.0 - cosW0) * 0.5;
      a0 = 1.0 + alpha;
      a1 = -2.0 * cosW0;
      a2 = 1.0 - alpha;
      break;
    case EqBandType.BANDPASS:
      b0 = alpha;
      b1 = 0.0;
      b2 = -alpha;
      a0 = 1.0 + alpha;
      a1 = -2.0 * cosW0;
      a2 = 1.0 - alpha;
      break;
    case EqBandType.NOTCH:
      b0 = 1.0;
      b1 = -2.0 * cosW0;
      b2 = 1.0;
      a0 = 1.0 + alpha;
      a1 = -2.0 * cosW0;
      a2 = 1.0 - alpha;
      break;
    case EqBandType.LOW_SHELF: {
      const sTerm = 2.0 * Math.sqrt(amp) * alpha;
      b0 = amp * (amp + 1.0 - (amp - 1.0) * cosW0 + sTerm);
      b1 = 2.0 * amp * (amp - 1.0 - (amp + 1.0) * cosW0);
      b2 = amp * (amp + 1.0 - (amp - 1.0) * cosW0 - sTerm);
      a0 = amp + 1.0 + (amp - 1.0) * cosW0 + sTerm;
      a1 = -2.0 * (amp - 1.0 + (amp + 1.0) * cosW0);
      a2 = amp + 1.0 + (amp - 1.0) * cosW0 - sTerm;
      break;
    }
    case EqBandType.HIGH_SHELF: {
      const sTerm = 2.0 * Math.sqrt(amp) * alpha;
      b0 = amp * (amp + 1.0 + (amp - 1.0) * cosW0 + sTerm);
      b1 = -2.0 * amp * (amp - 1.0 + (amp + 1.0) * cosW0);
      b2 = amp * (amp + 1.0 + (amp - 1.0) * cosW0 - sTerm);
      a0 = amp + 1.0 - (amp - 1.0) * cosW0 + sTerm;
      a1 = 2.0 * (amp - 1.0 - (amp + 1.0) * cosW0);
      a2 = amp + 1.0 - (amp - 1.0) * cosW0 - sTerm;
      break;
    }
  }
  return finalizeBiquad(b0, b1, b2, a0, a1, a2);
}

function designSvf(fs: number, band: EqBand): SvfCoeffs {
  const g0 = Math.tan((Math.PI * band.freqHz) / fs);
  if (!Number.isFinite(g0) || g0 <= 0.0) {
    throw MasteringError.unstableFilter("non-positive SVF pre-warp");
  }
  const amp = Math.pow(10.0, band.gainDb / 40.0);
  const k = 1.0 / band.q;
  let g: number;
  let kEff: number;
  let m0: number;
  let m1: number;
  let m2: number;

  switch (band.bandType) {
    case EqBandType.PEAKING:
      g = g0;
      kEff = k / amp;
      m0 = 1.0;
      m1 = kEff * (amp * amp - 1.0);
      m2 = 0.0;
      break;
    case EqBandType.LOW_SHELF:
      g = g0 / Math.sqrt(amp);
      kEff = k;
      m0 = 1.0;
      m1 = k * (amp - 1.0);
      m2 = amp * amp - 1.0;
      break;
    case EqBandType.HIGH_SHELF:
      g = g0 * Math.sqrt(amp);
      kEff = k;
      m0 = amp * amp;
      m1 = k * (1.0 - amp) * amp;
      m2 = 1.0 - amp * amp;
      break;
    case EqBandType.LPF:
      g = g0;
      kEff = k;
      m0 = 0.0;
      m1 = 0.0;
      m2 = 1.0;
      break;
    case EqBandType.HPF:
      g = g0;
      kEff = k;
      m0 = 1.0;
      m1 = -k;
      m2 = -1.0;
      break;
    case EqBandType.BANDPASS:
      g = g0;
      kEff = k;
      m0 = 0.0;
      m1 = k;
      m2 = 0.0;
      break;
    case EqBandType.NOTCH:
      g = g0;
      kEff = k;
      m0 = 1.0;
      m1 = -k;
      m2 = 0.0;
      break;
  }

  const denom = 1.0 + g * (g + kEff);
  if (!Number.isFinite(denom) || denom === 0.0) {
    throw MasteringError.zeroDivision("svf_denom");
  }
  const a1 = 1.0 / denom;
  const a2 = g * a1;
  const a3 = g * a2;
  const g2 = g * g;
  const d0 = 1.0 + kEff * g + g2;
  const d1 = (2.0 * (g2 - 1.0)) / d0;
  const d2 = (1.0 - kEff * g + g2) / d0;
  const maxPoleRadius = verifyBiquadPoles(d1, d2);
  return Object.freeze({ a1, a2, a3, m0, m1, m2, maxPoleRadius });
}

type ParametricBandSlot =
  | { readonly kind: "svf"; readonly coeffs: SvfCoeffs; readonly states: SvfState[] }
  | { readonly kind: "biquad"; readonly coeffs: BiquadCoeffs; readonly states: BiquadState[] };

/** Up to 8-band Parametric EQ with ZDF SVF and DFII-T Biquad topologies (`AUD05`). */
export class ParametricEq {
  private readonly _sampleRateHz: number;
  private readonly _channels: number;
  private _bands: EqBand[] = [];
  private _slots: ParametricBandSlot[] = [];

  constructor(
    sampleRateHz: number,
    channels: number,
    bands?: readonly (EqBand | EqBandOptions)[],
  ) {
    this._sampleRateHz = validateSampleRate(sampleRateHz);
    this._channels = validateChannels(channels);
    if (bands !== undefined) {
      this.setBands(bands);
    }
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this._sampleRateHz;
  }

  /** Configured channel count. */
  channels(): number {
    return this._channels;
  }

  /** Configured bands. */
  bands(): EqBand[] {
    return [...this._bands];
  }

  /** Maximum discrete pole radius across all configured bands (`< 1.0`). */
  maxPoleRadius(): number {
    let maxR = 0.0;
    for (let i = 0; i < this._slots.length; i++) {
      const r = this._slots[i].coeffs.maxPoleRadius;
      if (r > maxR) maxR = r;
    }
    return maxR;
  }

  /** Atomically validate and replace all EQ bands (up to 8). */
  setBands(bands: readonly (EqBand | EqBandOptions)[]): void {
    const rawBands = snapshotPlainArrayElements(
      bands,
      "bands",
      MAX_PARAMETRIC_BANDS,
      "MAX_PARAMETRIC_BANDS",
    );
    const maxHz = PARAMETRIC_NYQUIST_RATIO * this._sampleRateHz;
    const cleanBands: EqBand[] = [];
    const nextSlots: ParametricBandSlot[] = [];

    for (let i = 0; i < rawBands.length; i++) {
      const entry = rawBands[i];
      const parsed =
        entry instanceof EqBand && validEqBands.has(entry)
          ? entry
          : new EqBand(entry as EqBandOptions);
      const freqHz = validatePositiveNonzero("freq_hz", parsed.freqHz, 1.0, maxHz);
      const q = validatePositiveNonzero(
        "q",
        parsed.q,
        MIN_PARAMETRIC_Q,
        MAX_PARAMETRIC_Q,
      );
      const gainDb = validateRange(
        "gain_db",
        parsed.gainDb,
        MIN_PARAMETRIC_GAIN_DB,
        MAX_PARAMETRIC_GAIN_DB,
      );
      const cb = new EqBand({
        enabled: parsed.enabled,
        bandType: parsed.bandType,
        topology: parsed.topology,
        freqHz,
        q,
        gainDb,
      });
      cleanBands.push(cb);
      if (cb.topology === EqTopology.ZDF_SVF) {
        const coeffs = designSvf(this._sampleRateHz, cb);
        const states: SvfState[] = [];
        for (let c = 0; c < this._channels; c++) {
          states.push(new SvfState());
        }
        nextSlots.push({ kind: "svf", coeffs, states });
      } else {
        const coeffs = designParametricBiquad(this._sampleRateHz, cb);
        const states: BiquadState[] = [];
        for (let c = 0; c < this._channels; c++) {
          states.push(new BiquadState());
        }
        nextSlots.push({ kind: "biquad", coeffs, states });
      }
    }

    this._bands = cleanBands;
    this._slots = nextSlots;
  }

  /** Return an independent deep copy. */
  clone(): ParametricEq {
    const copy = new ParametricEq(this._sampleRateHz, this._channels);
    copy._bands = [...this._bands];
    copy._slots = this._slots.map((slot) =>
      slot.kind === "svf"
        ? {
            kind: "svf",
            coeffs: slot.coeffs,
            states: slot.states.map((st) => st.clone()),
          }
        : {
            kind: "biquad",
            coeffs: slot.coeffs,
            states: slot.states.map((st) => st.clone()),
          },
    );
    return copy;
  }

  /** Clear filter delay states while retaining bands. */
  reset(): void {
    for (let i = 0; i < this._slots.length; i++) {
      const states = this._slots[i].states;
      for (let c = 0; c < states.length; c++) {
        states[c].reset();
      }
    }
  }

  /** Process planar audio slices in-place with default `WorkBudget`. */
  processBlock(channels: readonly MutableAudioChannel[]): void {
    this.processBlockWithBudget(channels, WorkBudget.defaultMax());
  }

  /** Process planar audio slices in-place against a shared `WorkBudget`. */
  processBlockWithBudget(
    channels: readonly MutableAudioChannel[],
    budget: WorkBudget,
  ): void {
    assertWorkBudget(budget);
    const shape = validateMutableBlockShape(this._channels, channels);
    const frames = shape.frames;
    const numBands = this._bands.length;
    const innerEst =
      BigInt(this._channels) * BigInt(frames) * BigInt(Math.max(1, numBands));
    checkAndChargeBlockBudget(budget, this._channels, frames, innerEst);

    const { staged, originals } = snapshotMutableBlock(
      shape.rawChannels,
      frames,
    );
    const trial = this.clone();
    for (let chIdx = 0; chIdx < this._channels; chIdx++) {
      const chBuf = staged[chIdx];
      for (let frameIdx = 0; frameIdx < frames; frameIdx++) {
        let x = chBuf[frameIdx];
        if (numBands === 0) {
          budget.charge(1);
        } else {
          for (let bIdx = 0; bIdx < numBands; bIdx++) {
            budget.charge(1);
            if (!trial._bands[bIdx].enabled) continue;
            const slot = trial._slots[bIdx];
            if (slot.kind === "svf") {
              x = slot.states[chIdx].process(slot.coeffs, x);
            } else {
              x = slot.states[chIdx].processTrusted(slot.coeffs, x);
            }
          }
        }
        chBuf[frameIdx] = canonicalizeSample(x);
      }
    }

    writeBackBlockInplace(shape.rawChannels, staged, originals);
    this._slots = trial._slots;
  }
}

// ---- Linear-Phase FFT FIR Equalizer -----------------------------------------

/** Zero-phase FFT overlap-save FIR equalizer using 31 ISO band gains (`AUD05`). */
export class LinearPhaseEq {
  private readonly _sampleRateHz: number;
  private readonly _channels: number;
  private readonly _blockSize: number;
  private _gainsDb: Float64Array;
  private _irSpectrum: Float64Array = new Float64Array(0);
  private _inputBufs: Float64Array[];
  private _fillPos: Int32Array;

  constructor(
    sampleRateHz: number,
    channels: number,
    blockSize = 512,
    gainsDb?: ReadonlyAudioChannel,
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const b = validateSignedSafeInt("block_size", blockSize);
    if (b < 64 || b > 4_096 || (b & (b - 1)) !== 0) {
      throw MasteringError.outOfRange(
        "block_size",
        `must be power of two in [64, 4096], got ${b}`,
      );
    }
    this._sampleRateHz = sr;
    this._channels = ch;
    this._blockSize = b;
    this._gainsDb = new Float64Array(NUM_GRAPHIC_BANDS);
    this._inputBufs = [];
    for (let c = 0; c < ch; c++) {
      this._inputBufs.push(new Float64Array(2 * b));
    }
    this._fillPos = new Int32Array(ch);
    this.setGainsDb(
      gainsDb === undefined ? new Float64Array(NUM_GRAPHIC_BANDS) : gainsDb,
    );
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this._sampleRateHz;
  }

  /** Configured channel count. */
  channels(): number {
    return this._channels;
  }

  /** FIR partition block size in samples. */
  blockSize(): number {
    return this._blockSize;
  }

  /** Constant linear-phase group delay `blockSize / 2`. */
  latencySamples(): number {
    return this._blockSize >> 1;
  }

  /** Configured 31-band gains in dB. */
  gainsDb(): number[] {
    return Array.from(this._gainsDb);
  }

  /** Atomically update the 31-band linear-phase FIR response. */
  setGainsDb(gainsDb: ReadonlyAudioChannel): void {
    const cleanGains = snapshotGainsArray(gainsDb);
    const b = this._blockSize;
    const fftSize = 2 * b;
    const bins = (b >> 1) + 1;
    const nyquistLimit = NYQUIST_GUARD_RATIO * this._sampleRateHz;
    const logCenters = new Float64Array(NUM_GRAPHIC_BANDS);
    for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
      logCenters[i] = Math.log(ISO_31_BAND_CENTERS_HZ[i]);
    }
    const halfSpec = new Float64Array(bins * 2);
    for (let k = 0; k < bins; k++) {
      const freq = (k * this._sampleRateHz) / b;
      let gDb: number;
      if (freq <= ISO_31_BAND_CENTERS_HZ[0]) {
        gDb = cleanGains[0];
      } else if (
        freq >= ISO_31_BAND_CENTERS_HZ[NUM_GRAPHIC_BANDS - 1] ||
        freq > nyquistLimit
      ) {
        gDb =
          freq > nyquistLimit
            ? 0.0
            : cleanGains[NUM_GRAPHIC_BANDS - 1];
      } else {
        const lf = Math.log(freq);
        let idx = 0;
        while (idx < NUM_GRAPHIC_BANDS - 2 && logCenters[idx + 1] < lf) {
          idx += 1;
        }
        const t =
          (lf - logCenters[idx]) / (logCenters[idx + 1] - logCenters[idx]);
        gDb = cleanGains[idx] * (1.0 - t) + cleanGains[idx + 1] * t;
      }
      halfSpec[2 * k] = Math.pow(10.0, gDb / 20.0);
      halfSpec[2 * k + 1] = 0.0;
    }

    const rawIr = irfftScalar(halfSpec, b);
    const halfB = b >> 1;
    let anyNonZero = false;
    for (let i = 0; i < NUM_GRAPHIC_BANDS; i++) {
      if (cleanGains[i] !== 0.0) {
        anyNonZero = true;
        break;
      }
    }
    const fir = new Float64Array(fftSize);
    for (let n = 0; n < b; n++) {
      if (anyNonZero) {
        const srcIdx = (n - halfB + b) % b;
        const w = 0.5 * (1.0 - Math.cos((2.0 * Math.PI * n) / (b - 1)));
        fir[n] = rawIr[srcIdx] * w;
      } else {
        fir[n] = n === halfB ? 1.0 : 0.0;
      }
    }
    this._irSpectrum = rfftScalar(fir);
    this._gainsDb = cleanGains;
  }

  /** Return an independent deep copy. */
  clone(): LinearPhaseEq {
    const copy = new LinearPhaseEq(
      this._sampleRateHz,
      this._channels,
      this._blockSize,
      this._gainsDb,
    );
    copy._inputBufs = this._inputBufs.map((buf) => new Float64Array(buf));
    copy._fillPos = new Int32Array(this._fillPos);
    return copy;
  }

  /** Reset overlap-save input history. */
  reset(): void {
    for (let c = 0; c < this._inputBufs.length; c++) {
      this._inputBufs[c].fill(0.0);
    }
    this._fillPos.fill(0);
  }

  /** Process planar audio slices in-place with default `WorkBudget`. */
  processBlock(channels: readonly MutableAudioChannel[]): void {
    this.processBlockWithBudget(channels, WorkBudget.defaultMax());
  }

  /** Process planar audio slices in-place against a shared `WorkBudget`. */
  processBlockWithBudget(
    channels: readonly MutableAudioChannel[],
    budget: WorkBudget,
  ): void {
    assertWorkBudget(budget);
    const shape = validateMutableBlockShape(this._channels, channels);
    const frames = shape.frames;
    if (frames === 0) return;

    const b = this._blockSize;
    const fftSize = 2 * b;
    const bins = b + 1;
    const fftWork = 2 * fftSize * bitLengthPowerOfTwo(fftSize);
    let totalPasses = 0;
    for (let c = 0; c < this._channels; c++) {
      totalPasses += Math.floor((this._fillPos[c] + frames + b - 1) / b);
    }
    const innerEst = BigInt(totalPasses) * BigInt(fftWork + bins);
    checkAndChargeBlockBudget(budget, this._channels, frames, innerEst);

    const { staged, originals } = snapshotMutableBlock(
      shape.rawChannels,
      frames,
    );
    const trial = this.clone();
    const outBufs: Float64Array[] = [];
    for (let c = 0; c < this._channels; c++) {
      outBufs.push(new Float64Array(frames));
    }
    const irSpec = trial._irSpectrum;
    const prod = new Float64Array(bins * 2);

    for (let ch = 0; ch < this._channels; ch++) {
      const inBuf = trial._inputBufs[ch];
      let fillPos = trial._fillPos[ch];
      const dry = staged[ch];
      const out = outBufs[ch];
      let frameIdx = 0;
      while (frameIdx < frames) {
        const take = Math.min(b - fillPos, frames - frameIdx);
        for (let i = 0; i < take; i++) {
          inBuf[b + fillPos + i] = dry[frameIdx + i];
        }
        const startInBlock = fillPos;
        fillPos += take;
        budget.charge(fftWork + bins);
        if (fillPos === b) {
          const xSpec = rfftScalar(inBuf);
          for (let k = 0; k < bins; k++) {
            const reI = 2 * k;
            const imI = reI + 1;
            const xr = xSpec[reI];
            const xi = xSpec[imI];
            const hr = irSpec[reI];
            const hi = irSpec[imI];
            prod[reI] = xr * hr - xi * hi;
            prod[imI] = xr * hi + xi * hr;
          }
          const yFull = irfftScalar(prod, fftSize);
          for (let i = 0; i < take; i++) {
            out[frameIdx + i] = canonicalizeSample(
              yFull[b + startInBlock + i],
            );
          }
          inBuf.copyWithin(0, b, fftSize);
          fillPos = 0;
        } else {
          inBuf.fill(0.0, b + fillPos, fftSize);
          const xSpec = rfftScalar(inBuf);
          for (let k = 0; k < bins; k++) {
            const reI = 2 * k;
            const imI = reI + 1;
            const xr = xSpec[reI];
            const xi = xSpec[imI];
            const hr = irSpec[reI];
            const hi = irSpec[imI];
            prod[reI] = xr * hr - xi * hi;
            prod[imI] = xr * hi + xi * hr;
          }
          const yFull = irfftScalar(prod, fftSize);
          for (let i = 0; i < take; i++) {
            out[frameIdx + i] = canonicalizeSample(
              yFull[b + startInBlock + i],
            );
          }
        }
        frameIdx += take;
      }
      trial._fillPos[ch] = fillPos;
    }

    writeBackBlockInplace(shape.rawChannels, outBufs, originals);
    this._inputBufs = trial._inputBufs;
    this._fillPos = trial._fillPos;
  }
}
