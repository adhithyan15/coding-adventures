/**
 * Continuous fractional-delay digital waveguide plucked string (`IND02`).
 *
 * Each string uses a pre-allocated circular `Float64Array` delay line (bounded by
 * `MAX_DELAY_SAMPLES`) with smooth linear fractional-delay interpolation, zipper-free
 * pitch-bend and frequency-glide smoothers, a passive one-pole loop damping filter,
 * and an optional `JawariBridge`.
 */

import {
  flushDenormalUnchecked,
  readOwn,
  renderStagedInto,
  validateConfigObject,
  validateMutableOutputBlock,
  validateSeed,
} from "./_internal.js";
import {
  InvalidInputError,
  MAX_CONTROL_SECONDS,
  MAX_DELAY_SAMPLES,
  MIN_STRING_FREQ_HZ,
  SplitMix64,
  safeFormatValue,
  validateFinite,
  validateFreqHz,
  validateFrequency,
  validateRange,
  validateSampleRate,
  validateUnitInterval,
} from "./error.js";
import {
  JawariBridge,
  type JawariConfig,
  sitarJawariConfig,
  validateJawariConfig,
} from "./jawari.js";

/** Construction parameters for a `PluckedString`. */
export interface StringParams {
  /** Fundamental pitch in Hertz. */
  freqHz: number;
  /** Round-trip loop amplitude retention in `[0.5, 0.9999]`. */
  decay: number;
  /** One-pole loop lowpass brightness damping in `[0.0, 0.98]` (`0` = brightest). */
  damping: number;
  /** Normalized pluck point along the string in `[0.02, 0.5]`. */
  pluckPos: number;
  /** Smoothing time constant in seconds for pitch bend / glide changes (`[0.0, 60.0]`). */
  bendSmoothingSeconds: number;
  /** Optional *jawari* curved-bridge termination. */
  jawari: JawariConfig | null;
}

/** Return default melody waveguide parameters for `freqHz`. */
export function melodyStringParams(freqHz: number): StringParams {
  const f = validateFreqHz("freq_hz", freqHz);
  return {
    freqHz: f,
    decay: 0.9965,
    damping: 0.25,
    pluckPos: 0.14,
    bendSmoothingSeconds: 0.012,
    jawari: sitarJawariConfig(),
  };
}

/** Validate `StringParams` against `sampleRateHz`. */
export function validateStringParams(rawParams: unknown, sampleRateHz: unknown): StringParams {
  const sr = validateSampleRate(sampleRateHz);
  const p = validateConfigObject("StringParams", rawParams);
  const freqHz = validateFrequency("freq_hz", readOwn(p, "freqHz"), sr);
  const decay = validateRange("decay", readOwn(p, "decay"), 0.5, 0.9999);
  const damping = validateRange("damping", readOwn(p, "damping"), 0.0, 0.98);
  const pluckPos = validateRange("pluck_pos", readOwn(p, "pluckPos"), 0.02, 0.5);
  const bendSmoothingSeconds = validateRange(
    "bend_smoothing_seconds",
    readOwn(p, "bendSmoothingSeconds"),
    0.0,
    MAX_CONTROL_SECONDS,
  );
  const rawJawari = readOwn(p, "jawari");
  let jawari: JawariConfig | null;
  if (rawJawari === null) {
    jawari = null;
  } else if (rawJawari === undefined) {
    throw new InvalidInputError(
      `StringParams.jawari must be JawariConfig or null; got ${safeFormatValue(rawJawari)}`,
    );
  } else {
    jawari = validateJawariConfig(rawJawari);
  }
  return {
    freqHz,
    decay,
    damping,
    pluckPos,
    bendSmoothingSeconds,
    jawari,
  };
}

function smoothingCoeff(sampleRateHz: number, timeSeconds: number): number {
  if (timeSeconds <= 0.0) {
    return 0.0;
  }
  const samples = timeSeconds * sampleRateHz;
  if (samples <= 1.0) {
    return 0.0;
  }
  return flushDenormalUnchecked(Math.exp(-1.0 / samples));
}

/**
 * Digital waveguide string with continuous fractional delay and optional *jawari* bridge.
 */
export class PluckedString {
  readonly #sampleRateHz: number;
  readonly #delayLine: Float64Array;
  #writeIdx: number;
  #baseFreqHz: number;
  #currentFreqHz: number;
  #targetFreqHz: number;
  #freqSmoothCoeff: number;
  #targetBendCents: number;
  #currentBendCents: number;
  #bendSmoothCoeff: number;
  #decay: number;
  #damping: number;
  readonly #pluckPos: number;
  #lpState: number;
  #dcX1: number;
  #dcY1: number;
  #jawari: JawariBridge | null;
  #rng: SplitMix64;

  /** Construct a new `PluckedString` with a pre-allocated bounded delay line. */
  constructor(sampleRateHz: number, params: StringParams, seed: bigint | number = 1n) {
    const sr = validateSampleRate(sampleRateHz);
    const validated = validateStringParams(params, sr);
    const seedU64 = validateSeed(seed);
    const maxDelay = Math.min(Math.ceil(sr / MIN_STRING_FREQ_HZ) + 8, MAX_DELAY_SAMPLES);
    const jawari = validated.jawari !== null ? new JawariBridge(validated.jawari) : null;
    const bendCoeff = smoothingCoeff(sr, validated.bendSmoothingSeconds);

    this.#sampleRateHz = sr;
    this.#delayLine = new Float64Array(maxDelay);
    this.#writeIdx = 0;
    this.#baseFreqHz = validated.freqHz;
    this.#currentFreqHz = validated.freqHz;
    this.#targetFreqHz = validated.freqHz;
    this.#freqSmoothCoeff = bendCoeff;
    this.#targetBendCents = 0.0;
    this.#currentBendCents = 0.0;
    this.#bendSmoothCoeff = bendCoeff;
    this.#decay = validated.decay;
    this.#damping = validated.damping;
    this.#pluckPos = validated.pluckPos;
    this.#lpState = 0.0;
    this.#dcX1 = 0.0;
    this.#dcY1 = 0.0;
    this.#jawari = jawari;
    this.#rng = new SplitMix64(seedU64);
  }

  /** Configured sample rate in Hz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Nominal base frequency in Hz. */
  get baseFreqHz(): number {
    return this.#baseFreqHz;
  }

  /** Current *meend* / pitch bend in cents. */
  get currentBendCents(): number {
    return this.#currentBendCents;
  }

  /** Cloned *jawari* bridge if configured, or `null`. */
  get jawari(): JawariBridge | null {
    return this.#jawari !== null ? this.#jawari.clone() : null;
  }

  /** Instantaneous effective pitch in Hz including glide and *meend* / *gamaka*. */
  effectiveFreqHz(): number {
    const raw = this.#currentFreqHz * Math.pow(2.0, this.#currentBendCents / 1200.0);
    return Math.max(MIN_STRING_FREQ_HZ, Math.min(this.#sampleRateHz * 0.45, raw));
  }

  /** Current delay line length in fractional samples (compensating for loop LP and jawari delay). */
  currentDelaySamples(): number {
    const maxUsable = Math.max(0, this.#delayLine.length - 3);
    const rawDelay = this.#sampleRateHz / this.effectiveFreqHz();
    const lpGroupDelay = this.#damping / Math.max(0.02, 1.0 - this.#damping);
    const jawariGroupDelay =
      this.#jawari !== null ? this.#jawari.nominalGroupDelaySamples() : 0.0;
    const totalFilterDelay = Math.min(lpGroupDelay + jawariGroupDelay, rawDelay * 0.35);
    return Math.max(2.0, Math.min(maxUsable, rawDelay - totalFilterDelay));
  }

  /** Set continuous pitch bend target in cents within `[minCents, maxCents]`. */
  setPitchBendCentsBounded(cents: number, minCents: number, maxCents: number): void {
    const c = validateRange("bend_cents", cents, minCents, maxCents);
    this.#targetBendCents = c;
    if (this.#bendSmoothCoeff === 0.0) {
      this.#currentBendCents = c;
    }
  }

  /** Set pitch bend immediately (used when driving per-sample control curves). */
  setPitchBendImmediateBounded(cents: number, minCents: number, maxCents: number): void {
    const c = validateRange("bend_cents", cents, minCents, maxCents);
    this.#targetBendCents = c;
    this.#currentBendCents = c;
  }

  /** Set a new target fundamental frequency with optional fretless glide duration. */
  setTargetFrequency(freqHz: number, glideSeconds: number): void {
    const f = validateFrequency("freq_hz", freqHz, this.#sampleRateHz);
    const glide = validateRange("glide_seconds", glideSeconds, 0.0, MAX_CONTROL_SECONDS);
    this.#baseFreqHz = f;
    this.#targetFreqHz = f;
    this.#freqSmoothCoeff = smoothingCoeff(this.#sampleRateHz, glide);
    if (this.#freqSmoothCoeff === 0.0) {
      this.#currentFreqHz = f;
    }
  }

  /** Update round-trip decay and damping factors atomically. */
  setDecayAndDamping(decay: number, damping: number): void {
    const dec = validateRange("decay", decay, 0.5, 0.9999);
    const damp = validateRange("damping", damping, 0.0, 0.98);
    this.#decay = dec;
    this.#damping = damp;
  }

  /**
   * Pluck the string with normalized `velocity` (`[0.0, 1.0]`) and optional overrides.
   *
   * Transactional: validates all arguments before mutating the delay line or RNG.
   */
  pluck(
    velocity: number,
    pluckPosOverride: number | null = null,
    brightnessOverride: number | null = null,
  ): void {
    const vel = validateUnitInterval("velocity", velocity);
    const pos =
      pluckPosOverride !== null
        ? validateRange("pluck_pos", pluckPosOverride, 0.02, 0.5)
        : this.#pluckPos;
    const bright =
      brightnessOverride !== null
        ? validateUnitInterval("brightness", brightnessOverride)
        : 0.78;

    if (vel === 0.0) {
      return;
    }

    const len = this.#delayLine.length;
    const period = Math.max(4, Math.min(len - 2, Math.round(this.currentDelaySamples())));
    const combDelay = Math.max(1, Math.min(period - 1, Math.round(period * pos)));

    const lpAlpha = 0.08 + 0.75 * (1.0 - bright);
    let lp = 0.0;
    let prevNoise = 0.0;
    for (let i = 0; i < period; i++) {
      const n = this.#rng.nextBipolar();
      lp = (1.0 - lpAlpha) * n + lpAlpha * lp;
      const win = Math.sin((Math.PI * (i + 0.5)) / period);
      const raw = vel * (0.75 * lp + 0.25 * (lp - prevNoise)) * (0.35 + 0.65 * win);
      prevNoise = lp;

      const idx = (this.#writeIdx + len - period + i) % len;
      let combSub = 0.0;
      if (i >= combDelay) {
        const ci = (this.#writeIdx + len - period + i - combDelay) % len;
        combSub = 0.45 * this.#delayLine[ci];
      }
      const existing = this.#delayLine[idx];
      const combined = existing + raw - combSub;
      const bounded = combined / (1.0 + 0.25 * Math.abs(combined));
      this.#delayLine[idx] = flushDenormalUnchecked(Math.max(-1.0, Math.min(1.0, bounded)));
    }
  }

  /** Inject a sharp plectrum (*java* / *mezrab*) micro-transient directly into the delay head. */
  injectTransient(impulse: number): void {
    const raw = validateFinite("impulse", impulse);
    const x = Math.max(-1.0, Math.min(1.0, flushDenormalUnchecked(raw)));
    if (x === 0.0) {
      return;
    }
    const len = this.#delayLine.length;
    const idx = (this.#writeIdx + len - 1) % len;
    const combined = Math.max(-1.0, Math.min(1.0, this.#delayLine[idx] + x));
    this.#delayLine[idx] = flushDenormalUnchecked(combined);
  }

  /** Reset delay buffer and filter states to `0.0`. */
  reset(): void {
    this.#delayLine.fill(0.0);
    this.#writeIdx = 0;
    this.#lpState = 0.0;
    this.#dcX1 = 0.0;
    this.#dcY1 = 0.0;
    this.#currentFreqHz = this.#targetFreqHz;
    this.#currentBendCents = this.#targetBendCents;
    if (this.#jawari !== null) {
      this.#jawari.reset();
    }
  }

  /** Deep-clone this `PluckedString` including delay line and PRNG state. */
  clone(): PluckedString {
    const copy = new PluckedString(
      this.#sampleRateHz,
      {
        freqHz: this.#baseFreqHz,
        decay: this.#decay,
        damping: this.#damping,
        pluckPos: this.#pluckPos,
        bendSmoothingSeconds: 0.0,
        jawari: this.#jawari !== null ? this.#jawari.config : null,
      },
      0n,
    );
    copy.#delayLine.set(this.#delayLine);
    copy.#writeIdx = this.#writeIdx;
    copy.#currentFreqHz = this.#currentFreqHz;
    copy.#targetFreqHz = this.#targetFreqHz;
    copy.#freqSmoothCoeff = this.#freqSmoothCoeff;
    copy.#targetBendCents = this.#targetBendCents;
    copy.#currentBendCents = this.#currentBendCents;
    copy.#bendSmoothCoeff = this.#bendSmoothCoeff;
    copy.#lpState = this.#lpState;
    copy.#dcX1 = this.#dcX1;
    copy.#dcY1 = this.#dcY1;
    copy.#jawari = this.#jawari !== null ? this.#jawari.clone() : null;
    copy.#rng = this.#rng.clone();
    return copy;
  }

  /** Compute total instantaneous squared energy stored in the delay line. */
  energy(): number {
    let sum = 0.0;
    for (let i = 0; i < this.#delayLine.length; i++) {
      const s = this.#delayLine[i];
      sum += s * s;
    }
    return flushDenormalUnchecked(sum);
  }

  /**
   * Advance the waveguide by one sample, optionally injecting `externalInput`
   * (for sympathetic *taraf* bridge coupling).
   *
   * Returns `[bridgeForceOutput, dcBlockedAudioOutput]`.
   */
  tickWithExcitation(externalInput: number = 0.0): [number, number] {
    const extRaw = validateFinite("external_input", externalInput);

    if (this.#bendSmoothCoeff > 0.0) {
      this.#currentBendCents = flushDenormalUnchecked(
        this.#targetBendCents +
          this.#bendSmoothCoeff * (this.#currentBendCents - this.#targetBendCents),
      );
    }
    if (this.#freqSmoothCoeff > 0.0) {
      this.#currentFreqHz = flushDenormalUnchecked(
        this.#targetFreqHz + this.#freqSmoothCoeff * (this.#currentFreqHz - this.#targetFreqHz),
      );
    }

    const len = this.#delayLine.length;
    const delay = this.currentDelaySamples();
    const intDelay = Math.floor(delay);
    const frac = delay - intDelay;

    const idx0 = (this.#writeIdx + len - intDelay) % len;
    const idx1 = (idx0 + len - 1) % len;
    const delayed = (1.0 - frac) * this.#delayLine[idx0] + frac * this.#delayLine[idx1];

    // Passive one-pole loop damping + round-trip decay.
    const lp = (1.0 - this.#damping) * delayed + this.#damping * this.#lpState;
    this.#lpState = flushDenormalUnchecked(lp);
    const loopWave = flushDenormalUnchecked(lp * this.#decay);

    // Optional passive jawari bridge reflection.
    let reflected: number;
    let bridgeTap: number;
    if (this.#jawari !== null) {
      [reflected, bridgeTap] = this.#jawari.reflect(loopWave);
    } else {
      reflected = loopWave;
      bridgeTap = loopWave;
    }

    const ext = Math.max(-1.0, Math.min(1.0, flushDenormalUnchecked(extRaw)));
    const nextWrite = flushDenormalUnchecked(Math.max(-2.0, Math.min(2.0, reflected + ext)));
    this.#delayLine[this.#writeIdx | 0] = nextWrite;
    this.#writeIdx = (this.#writeIdx + 1) % len;

    // First-order DC blocker on the acoustic output tap.
    const dcOut = bridgeTap - this.#dcX1 + 0.995 * this.#dcY1;
    this.#dcX1 = bridgeTap;
    this.#dcY1 = flushDenormalUnchecked(dcOut);

    return [flushDenormalUnchecked(bridgeTap), flushDenormalUnchecked(this.#dcY1)];
  }

  /** Advance the waveguide by one sample and return the acoustic output sample. */
  processSample(): number {
    return this.tickWithExcitation(0.0)[1];
  }

  /**
   * Fill `output` with synthesized samples, bounded by `MAX_BLOCK_SAMPLES`.
   *
   * Transactional: stages samples into a temporary buffer and rolls back state
   * on error before committing to `output`.
   */
  renderBlock(output: Float64Array): void {
    const out = validateMutableOutputBlock(output);
    renderStagedInto(
      out,
      () => this.clone(),
      (backup) => {
        this.#delayLine.set(backup.#delayLine);
        this.#writeIdx = backup.#writeIdx;
        this.#baseFreqHz = backup.#baseFreqHz;
        this.#currentFreqHz = backup.#currentFreqHz;
        this.#targetFreqHz = backup.#targetFreqHz;
        this.#freqSmoothCoeff = backup.#freqSmoothCoeff;
        this.#targetBendCents = backup.#targetBendCents;
        this.#currentBendCents = backup.#currentBendCents;
        this.#bendSmoothCoeff = backup.#bendSmoothCoeff;
        this.#decay = backup.#decay;
        this.#damping = backup.#damping;
        this.#lpState = backup.#lpState;
        this.#dcX1 = backup.#dcX1;
        this.#dcY1 = backup.#dcY1;
        this.#jawari = backup.#jawari;
        this.#rng = backup.#rng;
      },
      () => this.processSample(),
    );
  }
}
