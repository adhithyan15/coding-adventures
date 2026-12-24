/**
 * Split-Band De-Esser (`DeEsser`, `AUD03`).
 *
 * ## Literate Design Overview
 *
 * Excessive vocal sibilance ("s", "sh", "t" bursts between 4–10 kHz) is tamed
 * without dulling low/mid vowels using a self-contained pole-checked split-band
 * architecture:
 *
 * 1. **LR4 Crossover (`LP_2^2`, `HP_2^2`)**:
 *    Cascading two identical 2nd-order Butterworth (`Q = 1 / sqrt(2)`) sections
 *    for low-pass and high-pass yields a 4th-order Linkwitz-Riley crossover whose
 *    sum `lowBand + 1.0 * highBand` has flat 0.0 dB allpass magnitude at unity
 *    gain.
 * 2. **RBJ Bandpass Sibilance Detector**:
 *    A pole-checked 2nd-order bandpass centered at `sibilanceFreqHz`
 *    (`[2000, 12000]` Hz, `< 0.495 * sampleRateHz`) isolates sibilant energy.
 * 3. **EMA RMS Squared Envelope**:
 *    Computes smooth RMS squared power `rmsSq`, converts to dB, applies soft
 *    ratio gain reduction above `thresholdDb` bounded by `maxReductionDb`, and
 *    smooths gain with separate attack/release coefficients applied solely to
 *    `highBand` (`out = lowBand + gain * highBand`).
 */

import {
  BiquadCoeffs,
  BiquadState,
  MAX_DEESS_FREQ_HZ,
  MAX_DEESS_RATIO,
  MIN_DEESS_FREQ_HZ,
  MIN_DEESS_RATIO,
  NYQUIST_GUARD_RATIO,
  RestorationError,
  WorkBudget,
  finalizeBiquad,
  finishOutputSample,
  flushDenormalUnchecked,
  isPlainRecord,
  readOwnProp,
  safeFormatValue,
  validateChannels,
  validateFiniteRange,
  validateMonoSamplesWithBudget,
  validateMutableFloat64Bounds,
  validateMutableMonoWithBudget,
  validatePositiveNonzero,
  validateSampleRate,
  writeBackInplace,
} from "./error.js";

const FRAC_1_SQRT_2 = 1.0 / Math.SQRT2;

/** Partial or full configuration options for `DeEsserConfig`. */
export interface DeEsserConfigOptions {
  readonly sibilanceFreqHz?: number;
  readonly q?: number;
  readonly thresholdDb?: number;
  readonly ratio?: number;
  readonly attackMs?: number;
  readonly releaseMs?: number;
  readonly maxReductionDb?: number;
}

/** Validated, immutable configuration for `DeEsser`. */
export class DeEsserConfig {
  readonly sibilanceFreqHz: number;
  readonly q: number;
  readonly thresholdDb: number;
  readonly ratio: number;
  readonly attackMs: number;
  readonly releaseMs: number;
  readonly maxReductionDb: number;

  constructor(options: DeEsserConfigOptions = {}) {
    if (!isPlainRecord(options)) {
      throw RestorationError.invalidParameter(
        "config",
        "must be a DeEsserConfig object",
      );
    }
    const rawFreq = readOwnProp(options, "sibilanceFreqHz");
    const rawQ = readOwnProp(options, "q");
    const rawThresh = readOwnProp(options, "thresholdDb");
    const rawRatio = readOwnProp(options, "ratio");
    const rawAtk = readOwnProp(options, "attackMs");
    const rawRel = readOwnProp(options, "releaseMs");
    const rawMaxRed = readOwnProp(options, "maxReductionDb");

    const sibilanceFreqHz = validateFiniteRange(
      "sibilance_freq_hz",
      rawFreq === undefined ? 6_000.0 : rawFreq,
      MIN_DEESS_FREQ_HZ,
      MAX_DEESS_FREQ_HZ,
    );
    const q = validatePositiveNonzero(
      "q",
      rawQ === undefined ? 1.5 : rawQ,
      0.5,
      10.0,
    );
    const thresholdDb = validateFiniteRange(
      "threshold_db",
      rawThresh === undefined ? -24.0 : rawThresh,
      -60.0,
      0.0,
    );
    const ratio = validatePositiveNonzero(
      "ratio",
      rawRatio === undefined ? 4.0 : rawRatio,
      MIN_DEESS_RATIO,
      MAX_DEESS_RATIO,
    );
    const attackMs = validatePositiveNonzero(
      "attack_ms",
      rawAtk === undefined ? 2.0 : rawAtk,
      0.1,
      100.0,
    );
    const releaseMs = validatePositiveNonzero(
      "release_ms",
      rawRel === undefined ? 50.0 : rawRel,
      5.0,
      500.0,
    );
    const maxReductionDb = validateFiniteRange(
      "max_reduction_db",
      rawMaxRed === undefined ? 12.0 : rawMaxRed,
      0.0,
      24.0,
    );

    this.sibilanceFreqHz = sibilanceFreqHz;
    this.q = q;
    this.thresholdDb = thresholdDb;
    this.ratio = ratio;
    this.attackMs = attackMs;
    this.releaseMs = releaseMs;
    this.maxReductionDb = maxReductionDb;
    Object.freeze(this);
  }

  /** Validate a config instance or plain options object. */
  static from(
    raw?: DeEsserConfig | DeEsserConfigOptions,
  ): DeEsserConfig {
    if (raw === undefined) {
      return new DeEsserConfig();
    }
    if (raw instanceof DeEsserConfig) {
      return raw;
    }
    return new DeEsserConfig(raw);
  }
}

class DeEssChannelState {
  lp1 = new BiquadState();
  lp2 = new BiquadState();
  hp1 = new BiquadState();
  hp2 = new BiquadState();
  bp = new BiquadState();
  rmsSq = 0.0;
  gainEnv = 1.0;

  clone(): DeEssChannelState {
    const st = new DeEssChannelState();
    st.lp1 = this.lp1.clone();
    st.lp2 = this.lp2.clone();
    st.hp1 = this.hp1.clone();
    st.hp2 = this.hp2.clone();
    st.bp = this.bp.clone();
    st.rmsSq = this.rmsSq;
    st.gainEnv = this.gainEnv;
    return st;
  }

  reset(): void {
    this.lp1.reset();
    this.lp2.reset();
    this.hp1.reset();
    this.hp2.reset();
    this.bp.reset();
    this.rmsSq = 0.0;
    this.gainEnv = 1.0;
  }
}

function designButterworthLpfHpf(
  sr: number,
  freqHz: number,
): [BiquadCoeffs, BiquadCoeffs] {
  const w0 = (2.0 * Math.PI * freqHz) / sr;
  const cosW0 = Math.cos(w0);
  const sinW0 = Math.sin(w0);
  const alpha = sinW0 / (2.0 * FRAC_1_SQRT_2);
  if (!Number.isFinite(alpha) || alpha <= 0.0) {
    throw RestorationError.unstableFilter("invalid Butterworth crossover alpha");
  }
  const lp = finalizeBiquad(
    (1.0 - cosW0) * 0.5,
    1.0 - cosW0,
    (1.0 - cosW0) * 0.5,
    1.0 + alpha,
    -2.0 * cosW0,
    1.0 - alpha,
  );
  const hp = finalizeBiquad(
    (1.0 + cosW0) * 0.5,
    -(1.0 + cosW0),
    (1.0 + cosW0) * 0.5,
    1.0 + alpha,
    -2.0 * cosW0,
    1.0 - alpha,
  );
  return [lp, hp];
}

function designBandpass(sr: number, freqHz: number, q: number): BiquadCoeffs {
  const w0 = (2.0 * Math.PI * freqHz) / sr;
  const cosW0 = Math.cos(w0);
  const sinW0 = Math.sin(w0);
  const alpha = sinW0 / (2.0 * q);
  if (!Number.isFinite(alpha) || alpha <= 0.0) {
    throw RestorationError.unstableFilter("invalid bandpass detector alpha");
  }
  return finalizeBiquad(
    alpha,
    0.0,
    -alpha,
    1.0 + alpha,
    -2.0 * cosW0,
    1.0 - alpha,
  );
}

function timeCoeff(ms: number, sr: number): number {
  const samples = ms * 0.001 * sr;
  if (!Number.isFinite(samples) || samples <= 0.0) {
    return 0.0;
  }
  return Math.max(0.0, Math.min(1.0, Math.exp(-1.0 / samples)));
}

/** Self-contained pole-checked Split-Band De-Esser (`AUD03`). */
export class DeEsser {
  private readonly _sampleRateHz: number;
  private readonly _channels: number;
  private readonly _config: DeEsserConfig;
  private readonly _lpCoeffs: BiquadCoeffs;
  private readonly _hpCoeffs: BiquadCoeffs;
  private readonly _bpCoeffs: BiquadCoeffs;
  private readonly _attackCoeff: number;
  private readonly _releaseCoeff: number;
  private readonly _states: DeEssChannelState[];

  constructor(
    sampleRateHz: number,
    channels: number,
    config?: DeEsserConfig | DeEsserConfigOptions,
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannels(channels);
    const cfg = DeEsserConfig.from(config);

    const nyquistLimit = NYQUIST_GUARD_RATIO * sr;
    if (cfg.sibilanceFreqHz >= nyquistLimit) {
      throw RestorationError.invalidParameter(
        "sibilance_freq_hz",
        `${cfg.sibilanceFreqHz} Hz must be below Nyquist guard ${nyquistLimit} Hz`,
      );
    }

    const crossoverHz = Math.max(
      1_000.0,
      Math.min(0.45 * sr, cfg.sibilanceFreqHz * 0.65),
    );
    const [lpCoeffs, hpCoeffs] = designButterworthLpfHpf(sr, crossoverHz);
    const bpCoeffs = designBandpass(sr, cfg.sibilanceFreqHz, cfg.q);

    this._sampleRateHz = sr;
    this._channels = ch;
    this._config = cfg;
    this._lpCoeffs = lpCoeffs;
    this._hpCoeffs = hpCoeffs;
    this._bpCoeffs = bpCoeffs;
    this._attackCoeff = timeCoeff(cfg.attackMs, sr);
    this._releaseCoeff = timeCoeff(cfg.releaseMs, sr);
    this._states = [];
    for (let c = 0; c < ch; c++) {
      this._states.push(new DeEssChannelState());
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

  /** Maximum discrete pole radius across crossover and detector (`< 1.0`). */
  maxPoleRadius(): number {
    return Math.max(
      this._lpCoeffs.maxPoleRadius,
      this._hpCoeffs.maxPoleRadius,
      this._bpCoeffs.maxPoleRadius,
    );
  }

  /** Configured parameters. */
  config(): DeEsserConfig {
    return this._config;
  }

  /** Reset all crossover, detector, and envelope states. */
  reset(): void {
    for (let c = 0; c < this._states.length; c++) {
      this._states[c].reset();
    }
  }

  /** Return a deep copy for staged transactional execution. */
  clone(): DeEsser {
    const copy = new DeEsser(this._sampleRateHz, this._channels, this._config);
    for (let c = 0; c < this._channels; c++) {
      copy._states[c] = this._states[c].clone();
    }
    return copy;
  }

  /** Process a single channel slice, returning a newly allocated `Float64Array`. */
  process(
    channelIdx: number,
    samples: Float64Array | readonly number[],
  ): Float64Array {
    const budget = new WorkBudget();
    const out = validateMonoSamplesWithBudget(samples, "sample", budget);
    this.processChannelWithBudget(channelIdx, out, budget);
    return out;
  }

  /** Process a single channel `Float64Array` slice in-place atomically. */
  processInplace(channelIdx: number, samples: Float64Array): void {
    const buf = validateMutableFloat64Bounds(samples, "sample");
    const budget = new WorkBudget();
    this.processChannelWithBudget(channelIdx, buf, budget);
  }

  /** Process a channel `Float64Array` slice in-place charging `budget`. */
  processChannelWithBudget(
    channelIdx: number,
    samples: Float64Array,
    budget: WorkBudget,
  ): void {
    if (
      typeof channelIdx !== "number" ||
      !Number.isSafeInteger(channelIdx) ||
      channelIdx < 0 ||
      channelIdx >= this._channels
    ) {
      throw RestorationError.shapeMismatch(
        `channel index ${safeFormatValue(channelIdx)} out of range (${this._channels} channels)`,
      );
    }
    if (!(budget instanceof WorkBudget)) {
      throw RestorationError.invalidParameter("budget", "must be a WorkBudget");
    }
    const buf = validateMutableFloat64Bounds(samples, "sample");
    const clean = validateMutableMonoWithBudget(buf, "sample", budget);
    const n = clean.length;
    if (n === 0) {
      return;
    }

    const st = this._states[channelIdx].clone();
    const staged = new Float64Array(n);
    const slope = 1.0 - 1.0 / this._config.ratio;
    const rmsAlpha = Math.min(this._attackCoeff, this._releaseCoeff);
    const thresh = this._config.thresholdDb;
    const maxGr = this._config.maxReductionDb;

    for (let i = 0; i < n; i++) {
      budget.charge(1);
      const x = clean[i];
      const lo1 = st.lp1.processSample(this._lpCoeffs, x);
      const lo = st.lp2.processSample(this._lpCoeffs, lo1);
      const hi1 = st.hp1.processSample(this._hpCoeffs, x);
      const hi = st.hp2.processSample(this._hpCoeffs, hi1);

      const det = st.bp.processSample(this._bpCoeffs, x);
      const detSq = det * det;
      if (!Number.isFinite(detSq)) {
        throw RestorationError.nonFiniteOutput();
      }
      const nextRmsSq = flushDenormalUnchecked(
        rmsAlpha * st.rmsSq + (1.0 - rmsAlpha) * detSq,
      );
      st.rmsSq = nextRmsSq;

      const rmsDb =
        nextRmsSq <= 1.0e-24 ? -240.0 : 10.0 * Math.log10(nextRmsSq);
      const targetGrDb =
        rmsDb > thresh ? Math.min((rmsDb - thresh) * slope, maxGr) : 0.0;
      const targetGain = Math.max(
        0.0,
        Math.min(1.0, Math.pow(10.0, -targetGrDb / 20.0)),
      );
      const envCoeff =
        targetGain < st.gainEnv ? this._attackCoeff : this._releaseCoeff;
      st.gainEnv = Math.max(
        0.0,
        Math.min(1.0, envCoeff * st.gainEnv + (1.0 - envCoeff) * targetGain),
      );
      staged[i] = finishOutputSample(lo + st.gainEnv * hi);
    }

    writeBackInplace(buf, staged);
    this._states[channelIdx] = st;
  }
}
