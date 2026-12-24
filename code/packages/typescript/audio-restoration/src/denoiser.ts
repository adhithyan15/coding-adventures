/**
 * Spectral Noise Reduction (`SpectralDenoiser`, `AUD03`).
 *
 * ## Literate Design Overview
 *
 * Stationary broadband noise (tape hiss, mic preamp floor, HVAC) is suppressed
 * in the short-time Fourier domain:
 *
 * 1. **Noise Profile Capture (`captureNoiseProfile`)**:
 *    Computes bounded STFT magnitude-squared frames via iterative radix-2
 *    `rfftScalar` with a symmetric Hann window. Each frequency bin blends the
 *    arithmetic mean power with the strided-median power (`<= 512` sampled
 *    frames) so occasional clicks inside the noise sample do not skew the floor.
 * 2. **Ephraim-Malah Decision-Directed Wiener Gain**:
 *    For each frame `m` and bin `k`:
 *    - A posteriori SNR: `gamma_k = |X_k|^2 / max(sensitivity * oversubtraction * N_k, 1e-24)`
 *    - Decision-directed a priori SNR:
 *      `xi_k = alpha * G_{m-1,k}^2 * gamma_{m-1,k} + (1 - alpha) * max(gamma_k - 1, 0)`
 *    - Wiener gain: `G_k = clamp(xi_k / (1 + xi_k), 10^(-reductionDb / 20), 1.0)`
 * 3. **Triangular Frequency Smoothing (`<= 15` bins)**:
 *    Smooths gains across neighboring bins `k - S ..= k + S` to suppress
 *    isolated spectral peaks ("musical noise").
 * 4. **Safe COLA Synthesis (`COLA_NORM_FLOOR = 1.0e-3`)**:
 *    Overlap-add divides by `olaNorm[i]` only where `olaNorm[i] > 1.0e-3`,
 *    preventing IFFT roundoff noise from being amplified on silent edges.
 */

import {
  COLA_NORM_FLOOR,
  MAX_FFT_SIZE,
  MAX_FREQ_SMOOTHING_BINS,
  MAX_NOISE_STAT_FRAMES,
  MAX_REDUCTION_DB,
  MIN_FFT_SIZE,
  RestorationError,
  WorkBudget,
  dbToLinearClamped,
  finishOutputSample,
  flushDenormalUnchecked,
  isPlainRecord,
  readOwnProp,
  validateFiniteRange,
  validateMonoSamplesWithBudget,
  validateMutableFloat64Bounds,
  validateMutableMonoWithBudget,
  validateReadonlySamplesBounds,
  validateSampleRate,
  validateSignedSafeInt,
  writeBackInplace,
} from "./error.js";
import { irfftScalar, rfftScalar } from "./fft.js";

/** Partial or full configuration options for `SpectralDenoiserConfig`. */
export interface SpectralDenoiserConfigOptions {
  readonly sampleRateHz?: number;
  readonly fftSize?: number;
  readonly hopSize?: number;
  readonly reductionDb?: number;
  readonly sensitivity?: number;
  readonly freqSmoothingBins?: number;
  readonly timeSmoothing?: number;
  readonly oversubtraction?: number;
}

/** Validated, immutable configuration for `SpectralDenoiser`. */
export class SpectralDenoiserConfig {
  readonly sampleRateHz: number;
  readonly fftSize: number;
  readonly hopSize: number;
  readonly reductionDb: number;
  readonly sensitivity: number;
  readonly freqSmoothingBins: number;
  readonly timeSmoothing: number;
  readonly oversubtraction: number;

  constructor(options: SpectralDenoiserConfigOptions = {}) {
    if (!isPlainRecord(options)) {
      throw RestorationError.invalidParameter(
        "config",
        "must be a SpectralDenoiserConfig object",
      );
    }
    const rawSr = readOwnProp(options, "sampleRateHz");
    const rawNf = readOwnProp(options, "fftSize");
    const rawHop = readOwnProp(options, "hopSize");
    const rawRed = readOwnProp(options, "reductionDb");
    const rawSens = readOwnProp(options, "sensitivity");
    const rawFsb = readOwnProp(options, "freqSmoothingBins");
    const rawTs = readOwnProp(options, "timeSmoothing");
    const rawOver = readOwnProp(options, "oversubtraction");

    const sr = validateSampleRate(rawSr === undefined ? 48_000.0 : rawSr);
    const nf = validateSignedSafeInt(
      "fft_size",
      rawNf === undefined ? 2_048 : rawNf,
    );
    if (nf < 0) {
      throw RestorationError.invalidParameter("fft_size", "must be >= 64");
    }
    if (nf === 0) {
      throw RestorationError.zeroDimension("fft_size");
    }
    if (nf < MIN_FFT_SIZE) {
      throw RestorationError.invalidParameter(
        "fft_size",
        `${nf} < MIN_FFT_SIZE (${MIN_FFT_SIZE})`,
      );
    }
    if (nf > MAX_FFT_SIZE) {
      throw RestorationError.limitExceeded("MAX_FFT_SIZE", nf, MAX_FFT_SIZE);
    }
    if ((nf & (nf - 1)) !== 0) {
      throw RestorationError.invalidParameter(
        "fft_size",
        `fft_size ${nf} must be a power of two`,
      );
    }

    const hop = validateSignedSafeInt(
      "hop_size",
      rawHop === undefined ? 512 : rawHop,
    );
    if (hop < 0) {
      throw RestorationError.invalidParameter("hop_size", "must be > 0");
    }
    if (hop === 0) {
      throw RestorationError.zeroDimension("hop_size");
    }
    const minHop = Math.max(1, nf >> 3);
    const maxHop = nf >> 1;
    if (hop < minHop || hop > maxHop) {
      throw RestorationError.invalidParameter(
        "hop_size",
        `hop_size ${hop} must be in [${minHop}, ${maxHop}]`,
      );
    }

    const reductionDb = validateFiniteRange(
      "reduction_db",
      rawRed === undefined ? 18.0 : rawRed,
      0.0,
      MAX_REDUCTION_DB,
    );
    const sensitivity = validateFiniteRange(
      "sensitivity",
      rawSens === undefined ? 1.0 : rawSens,
      0.1,
      20.0,
    );
    const fsb = validateSignedSafeInt(
      "freq_smoothing_bins",
      rawFsb === undefined ? 3 : rawFsb,
    );
    if (fsb < 0) {
      throw RestorationError.invalidParameter(
        "freq_smoothing_bins",
        "must be >= 0",
      );
    }
    if (fsb > MAX_FREQ_SMOOTHING_BINS) {
      throw RestorationError.limitExceeded(
        "MAX_FREQ_SMOOTHING_BINS",
        fsb,
        MAX_FREQ_SMOOTHING_BINS,
      );
    }
    const timeSmoothing = validateFiniteRange(
      "time_smoothing",
      rawTs === undefined ? 0.7 : rawTs,
      0.0,
      0.99,
    );
    const oversubtraction = validateFiniteRange(
      "oversubtraction",
      rawOver === undefined ? 1.0 : rawOver,
      1.0,
      5.0,
    );

    this.sampleRateHz = sr;
    this.fftSize = nf;
    this.hopSize = hop;
    this.reductionDb = reductionDb;
    this.sensitivity = sensitivity;
    this.freqSmoothingBins = fsb;
    this.timeSmoothing = timeSmoothing;
    this.oversubtraction = oversubtraction;
    Object.freeze(this);
  }

  /** Validate a config instance or plain options object. */
  static from(
    raw?: SpectralDenoiserConfig | SpectralDenoiserConfigOptions,
  ): SpectralDenoiserConfig {
    if (raw === undefined) {
      return new SpectralDenoiserConfig();
    }
    if (raw instanceof SpectralDenoiserConfig) {
      return raw;
    }
    return new SpectralDenoiserConfig(raw);
  }
}

function buildHannWindow(nFft: number): Float64Array {
  const win = new Float64Array(nFft);
  if (nFft <= 1) {
    win.fill(1.0);
    return win;
  }
  const m = nFft - 1;
  for (let n = 0; n < nFft; n++) {
    win[n] = 0.5 * (1.0 - Math.cos((2.0 * Math.PI * n) / m));
  }
  return win;
}

/** STFT Spectral Noise Reduction processor (`AUD03`). */
export class SpectralDenoiser {
  private readonly _config: SpectralDenoiserConfig;
  private readonly _gainFloor: number;
  private readonly _window: Float64Array;
  private _noisePower: Float64Array | null;
  private _prevGain: Float64Array;
  private _prevGamma: Float64Array;

  constructor(
    config?: SpectralDenoiserConfig | SpectralDenoiserConfigOptions,
  ) {
    const cfg = SpectralDenoiserConfig.from(config);
    const bins = (cfg.fftSize >> 1) + 1;
    this._config = cfg;
    this._gainFloor = dbToLinearClamped(-cfg.reductionDb);
    this._window = buildHannWindow(cfg.fftSize);
    this._noisePower = null;
    this._prevGain = new Float64Array(bins).fill(1.0);
    this._prevGamma = new Float64Array(bins).fill(1.0);
  }

  /** Configured parameters. */
  config(): SpectralDenoiserConfig {
    return this._config;
  }

  /** Whether a noise profile has been captured. */
  hasNoiseProfile(): boolean {
    return this._noisePower !== null;
  }

  /** Defensive copy of captured per-bin noise power spectrum, or `null`. */
  noiseProfile(): Float64Array | null {
    return this._noisePower === null ? null : new Float64Array(this._noisePower);
  }

  /** Reset decision-directed tracking state while keeping the captured noise profile. */
  resetTemporalState(): void {
    this._prevGain.fill(1.0);
    this._prevGamma.fill(1.0);
  }

  /** Return a deep copy for staged transactional execution. */
  clone(): SpectralDenoiser {
    const copy = new SpectralDenoiser(this._config);
    copy._noisePower =
      this._noisePower === null ? null : new Float64Array(this._noisePower);
    copy._prevGain = new Float64Array(this._prevGain);
    copy._prevGamma = new Float64Array(this._prevGamma);
    return copy;
  }

  /** Capture a stationary noise profile from a noise-only mono slice. */
  captureNoiseProfile(noiseOnly: Float64Array | readonly number[]): void {
    const seq = validateReadonlySamplesBounds(noiseOnly, "noise_only");
    if (seq.length === 0) {
      throw RestorationError.zeroDimension("noise_only");
    }
    const budget = new WorkBudget();
    const clean = validateMonoSamplesWithBudget(seq, "noise_only", budget);

    const nf = this._config.fftSize;
    const hop = this._config.hopSize;
    const bins = (nf >> 1) + 1;
    const framePowers: Float64Array[] = [];

    if (clean.length < nf) {
      const padded = new Float64Array(nf);
      for (let i = 0; i < clean.length; i++) {
        padded[i] = clean[i] * this._window[i];
      }
      const spec = rfftScalar(padded, budget);
      budget.charge(bins);
      const pk = new Float64Array(bins);
      for (let k = 0; k < bins; k++) {
        const re = spec[2 * k];
        const im = spec[2 * k + 1];
        pk[k] = re * re + im * im;
      }
      framePowers.push(pk);
    } else {
      const frame = new Float64Array(nf);
      let pos = 0;
      while (pos + nf <= clean.length) {
        budget.charge(nf);
        for (let i = 0; i < nf; i++) {
          frame[i] = clean[pos + i] * this._window[i];
        }
        const spec = rfftScalar(frame, budget);
        budget.charge(bins);
        const pk = new Float64Array(bins);
        for (let k = 0; k < bins; k++) {
          const re = spec[2 * k];
          const im = spec[2 * k + 1];
          pk[k] = re * re + im * im;
        }
        framePowers.push(pk);
        pos += hop;
      }
    }

    const numFrames = framePowers.length;
    const meanPower = new Float64Array(bins);
    for (let f = 0; f < numFrames; f++) {
      budget.charge(bins);
      const fp = framePowers[f];
      for (let k = 0; k < bins; k++) {
        meanPower[k] += fp[k];
      }
    }
    for (let k = 0; k < bins; k++) {
      meanPower[k] /= numFrames;
    }

    const stride = Math.max(
      1,
      Math.floor((numFrames + MAX_NOISE_STAT_FRAMES - 1) / MAX_NOISE_STAT_FRAMES),
    );
    const sampledIndices: number[] = [];
    for (
      let idx = 0;
      idx < numFrames && sampledIndices.length < MAX_NOISE_STAT_FRAMES;
      idx += stride
    ) {
      sampledIndices.push(idx);
    }

    const sampleCount = sampledIndices.length;
    const vals = new Float64Array(sampleCount);
    const profile = new Float64Array(bins);
    for (let k = 0; k < bins; k++) {
      budget.charge(sampleCount);
      for (let s = 0; s < sampleCount; s++) {
        vals[s] = framePowers[sampledIndices[s]][k];
      }
      vals.sort();
      const mid = sampleCount >> 1;
      const med =
        sampleCount % 2 === 1
          ? vals[mid]
          : 0.5 * (vals[mid - 1] + vals[mid]);
      profile[k] = Math.max(1.0e-24, 0.5 * (meanPower[k] + med));
    }

    this._noisePower = profile;
    this.resetTemporalState();
  }

  /** Process a mono slice, returning a newly allocated denoised `Float64Array`. */
  process(samples: Float64Array | readonly number[]): Float64Array {
    const budget = new WorkBudget();
    const out = validateMonoSamplesWithBudget(samples, "sample", budget);
    this.processWithBudget(out, budget);
    return out;
  }

  /** Process a mono `Float64Array` slice in-place atomically. */
  processInplace(samples: Float64Array): void {
    const buf = validateMutableFloat64Bounds(samples, "sample");
    const budget = new WorkBudget();
    this.processWithBudget(buf, budget);
  }

  /** Process a mono `Float64Array` slice in-place charging `budget`. */
  processWithBudget(samples: Float64Array, budget: WorkBudget): void {
    if (!(budget instanceof WorkBudget)) {
      throw RestorationError.invalidParameter("budget", "must be a WorkBudget");
    }
    const buf = validateMutableFloat64Bounds(samples, "sample");
    if (this._noisePower === null) {
      throw RestorationError.missingNoiseProfile();
    }
    const clean = validateMutableMonoWithBudget(buf, "sample", budget);
    const n = clean.length;
    if (n === 0) {
      return;
    }

    const noiseProfile = this._noisePower;
    const nf = this._config.fftSize;
    const hop = this._config.hopSize;
    const bins = (nf >> 1) + 1;
    const pad = nf - hop;
    const minPadded = n + 2 * pad;
    const remainder = Math.max(0, minPadded - nf) % hop;
    const extraTail = remainder === 0 ? 0 : hop - remainder;
    const paddedLen = minPadded + extraTail;
    const numFrames = 1 + Math.floor((paddedLen - nf) / hop);

    budget.charge(paddedLen);
    const padded = new Float64Array(paddedLen);
    for (let i = 0; i < n; i++) {
      padded[pad + i] = flushDenormalUnchecked(clean[i]);
    }

    const olaBuf = new Float64Array(paddedLen);
    const olaNorm = new Float64Array(paddedLen);
    const windowed = new Float64Array(nf);
    const rawGain = new Float64Array(bins).fill(1.0);
    const smoothedGain = new Float64Array(bins).fill(1.0);
    const stagedPrevGain = new Float64Array(this._prevGain);
    const stagedPrevGamma = new Float64Array(this._prevGamma);

    const alphaT = this._config.timeSmoothing;
    const smoothRadius = this._config.freqSmoothingBins;
    const gMin = this._gainFloor;
    const sens = this._config.sensitivity * this._config.oversubtraction;

    for (let m = 0; m < numFrames; m++) {
      const start = m * hop;
      budget.charge(nf);
      for (let k = 0; k < nf; k++) {
        windowed[k] = padded[start + k] * this._window[k];
      }
      const spec = rfftScalar(windowed, budget);

      budget.charge(bins);
      for (let k = 0; k < bins; k++) {
        const re = spec[2 * k];
        const im = spec[2 * k + 1];
        const magSq = re * re + im * im;
        const noiseK = Math.max(1.0e-24, noiseProfile[k] * sens);
        const gamma = Math.min(1.0e12, magSq / noiseK);
        const priorPart =
          alphaT * stagedPrevGain[k] * stagedPrevGain[k] * stagedPrevGamma[k];
        const postPart = (1.0 - alphaT) * Math.max(0.0, gamma - 1.0);
        const xi = priorPart + postPart;
        const wiener = xi / (1.0 + xi);
        rawGain[k] = Math.max(gMin, Math.min(1.0, wiener));
        stagedPrevGamma[k] = gamma;
      }

      if (smoothRadius === 0) {
        budget.charge(bins);
        smoothedGain.set(rawGain);
      } else {
        for (let k = 0; k < bins; k++) {
          const lo = Math.max(0, k - smoothRadius);
          const hi = Math.min(bins - 1, k + smoothRadius);
          budget.charge(hi - lo + 1);
          let wSum = 0.0;
          let gSum = 0.0;
          for (let j = lo; j <= hi; j++) {
            const w = smoothRadius + 1 - Math.abs(k - j);
            wSum += w;
            gSum += w * rawGain[j];
          }
          smoothedGain[k] = Math.max(gMin, Math.min(1.0, gSum / wSum));
        }
      }

      budget.charge(bins);
      for (let k = 0; k < bins; k++) {
        const g = smoothedGain[k];
        stagedPrevGain[k] = g;
        spec[2 * k] *= g;
        spec[2 * k + 1] *= g;
      }

      const timeFrame = irfftScalar(spec, nf, budget);
      budget.charge(nf);
      for (let j = 0; j < nf; j++) {
        const w = this._window[j];
        olaBuf[start + j] += timeFrame[j] * w;
        olaNorm[start + j] += w * w;
      }
    }

    const stagedOut = new Float64Array(n);
    budget.charge(paddedLen);
    for (let i = 0; i < paddedLen; i++) {
      const val =
        olaNorm[i] > COLA_NORM_FLOOR ? olaBuf[i] / olaNorm[i] : olaBuf[i];
      if (i >= pad && i < pad + n) {
        stagedOut[i - pad] = finishOutputSample(val);
      } else if (!Number.isFinite(val)) {
        throw RestorationError.nonFiniteOutput();
      }
    }

    writeBackInplace(buf, stagedOut);
    this._prevGain = stagedPrevGain;
    this._prevGamma = stagedPrevGamma;
  }
}
