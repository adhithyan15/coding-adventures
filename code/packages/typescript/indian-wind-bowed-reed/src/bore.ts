/**
 * Shared physical waveguide, passive filter, formant bank, PRNG, and
 * *meend* / *gamaka* / *murki* expression primitives (`IND03`).
 *
 * All state buffers are pre-allocated at construction time so `processSample`
 * performs zero heap allocations.
 */

import { flushDenormalUnchecked, readOwn, safeFormatValue } from "./_internal.js";
import { validateConfigObject, validateU64Seed } from "./_validate.js";
import {
  InvalidInputError,
  LimitExceededError,
  MAX_DELAY_SAMPLES,
  MAX_FORMANTS,
  MAX_GLIDE_SECONDS,
  MAX_MEEND_CENTS,
  MAX_ORNAMENT_CENTS,
  MAX_POLE_RADIUS,
  NonFiniteOutputError,
  OutOfRangeError,
  centsToRatio,
  clampDerivedFreqHz,
  validateFrequencyHz,
  validatePoleRadius,
  validatePositiveRangeFinite,
  validateRangeFinite,
  validateSampleRate,
} from "./error.js";

const GOLDEN_GAMMA = 0x9e37_79b9_7f4a_7c15n;
const SCRAMBLE_1 = 0xbf58_476d_1ce4_e5b9n;
const SCRAMBLE_2 = 0x94d0_49bb_1331_11ebn;
const POW2_53 = 9007199254740992.0;

/**
 * Deterministic SplitMix64 PRNG for breath turbulence and micro-jitter.
 */
export class SplitMix64 {
  #state: bigint;

  /** Construct a PRNG from a deterministic 64-bit seed (`bigint` or safe integer). */
  constructor(seed: bigint | number) {
    this.#state = validateU64Seed("seed", seed);
  }

  /** Advance and return the next 64-bit unsigned pseudo-random integer. */
  nextU64(): bigint {
    this.#state = BigInt.asUintN(64, this.#state + GOLDEN_GAMMA);
    let z = this.#state;
    z = BigInt.asUintN(64, (z ^ (z >> 30n)) * SCRAMBLE_1);
    z = BigInt.asUintN(64, (z ^ (z >> 27n)) * SCRAMBLE_2);
    return BigInt.asUintN(64, z ^ (z >> 31n));
  }

  /** Return a deterministic uniform sample in `[0.0, 1.0)`. */
  nextUnitF64(): number {
    return Number(this.nextU64() >> 11n) / POW2_53;
  }

  /** Return a deterministic uniform sample in `[-1.0, 1.0)`. */
  nextBipolarF64(): number {
    return flushDenormalUnchecked(this.nextUnitF64() * 2.0 - 1.0);
  }

  /** Reset internal state deterministically to `seed`. */
  reset(seed: bigint | number): void {
    this.#state = validateU64Seed("seed", seed);
  }

  /** Return an independent copy of this PRNG preserving its exact internal state. */
  clone(): SplitMix64 {
    const copy = new SplitMix64(0n);
    copy.#state = this.#state;
    return copy;
  }
}

/**
 * Pre-allocated circular waveguide delay line with passive fractional interpolation.
 */
export class WaveguideDelay {
  readonly #bufferArray: Float64Array;
  #writeIdx: number;
  readonly #maxDelay: number;

  /** Pre-allocate a circular delay buffer supporting up to `maxDelaySamples` (`1..=MAX_DELAY_SAMPLES`). */
  constructor(maxDelaySamples: number) {
    if (typeof maxDelaySamples !== "number" || !Number.isFinite(maxDelaySamples)) {
      throw new InvalidInputError(
        `max_delay_samples must be a safe integer; got ${safeFormatValue(maxDelaySamples)}`,
      );
    }
    if (!Number.isSafeInteger(maxDelaySamples) || maxDelaySamples < 1) {
      throw new OutOfRangeError("max_delay_samples", "must be >= 1");
    }
    if (maxDelaySamples > MAX_DELAY_SAMPLES) {
      throw new LimitExceededError("MAX_DELAY_SAMPLES", maxDelaySamples, MAX_DELAY_SAMPLES);
    }
    this.#bufferArray = new Float64Array(maxDelaySamples + 4);
    this.#writeIdx = 0;
    this.#maxDelay = maxDelaySamples;
  }

  /** Return the configured maximum delay length in samples. */
  get maxDelay(): number {
    return this.#maxDelay;
  }

  /** Zero all delay-line samples without reallocating. */
  reset(): void {
    this.#bufferArray.fill(0.0);
    this.#writeIdx = 0;
  }

  /**
   * Read a fractional sample `delaySamples` behind the write head using passive
   * linear interpolation (unconditionally bounded `<= 1` during rapid *meend*).
   */
  readFractional(delaySamples: number): number {
    if (typeof delaySamples !== "number" || !Number.isFinite(delaySamples)) {
      throw new NonFiniteOutputError();
    }
    const clamped = Math.min(this.#maxDelay, Math.max(1.0, delaySamples));
    const intPart = Math.floor(clamped);
    const frac = clamped - intPart;
    const len = this.#bufferArray.length;
    const idx0 = (this.#writeIdx + len - intPart) % len;
    const idx1 = idx0 === 0 ? len - 1 : idx0 - 1;
    const s0 = this.#bufferArray[idx0];
    const s1 = this.#bufferArray[idx1];
    const out = s0 + frac * (s1 - s0);
    if (!Number.isFinite(out)) {
      throw new NonFiniteOutputError();
    }
    return flushDenormalUnchecked(out);
  }

  /** Write a finite, FTZ-sanitized sample into the delay line and advance the head. */
  push(sample: number): void {
    if (typeof sample !== "number" || !Number.isFinite(sample)) {
      throw new NonFiniteOutputError();
    }
    const idx = this.#writeIdx;
    this.#bufferArray[idx] = flushDenormalUnchecked(sample);
    this.#writeIdx = (idx + 1) % this.#bufferArray.length;
  }

  /** Deep-clone this delay line preserving buffer contents and write pointer. */
  clone(): WaveguideDelay {
    const copy = new WaveguideDelay(this.#maxDelay);
    copy.#bufferArray.set(this.#bufferArray);
    copy.#writeIdx = this.#writeIdx;
    return copy;
  }
}

/**
 * Passive, DC-preserving one-pole lowpass / reflection damping filter.
 *
 * Difference equation: `y[n] = (1 - g) * x[n] + g * y[n - 1]` with `g in [0, MAX_POLE_RADIUS]`.
 * DC gain is identically `1.0`, and pole magnitude satisfies `|p| = g < 1`.
 */
export class OnePoleLoss {
  #g: number;
  #state: number;

  /** Construct a one-pole loss filter with pole `g` in `[0.0, MAX_POLE_RADIUS]`. */
  constructor(g: number) {
    const validated = validatePoleRadius("damping", g);
    if (validated < 0.0) {
      throw new OutOfRangeError("damping", `must be >= 0.0, got ${validated}`);
    }
    this.#g = validated;
    this.#state = 0.0;
  }

  /** Current damping pole `g` in `[0.0, MAX_POLE_RADIUS]`. */
  get damping(): number {
    return this.#g;
  }

  /** Update the damping pole transactionally. */
  setDamping(g: number): void {
    const validated = validatePoleRadius("damping", g);
    if (validated < 0.0) {
      throw new OutOfRangeError("damping", `must be >= 0.0, got ${validated}`);
    }
    this.#g = validated;
  }

  /** Reset internal filter state. */
  reset(): void {
    this.#state = 0.0;
  }

  /** Process one sample with FTZ and non-finite guards. */
  process(x: number): number {
    if (typeof x !== "number" || !Number.isFinite(x)) {
      throw new NonFiniteOutputError();
    }
    const next = (1.0 - this.#g) * x + this.#g * this.#state;
    if (!Number.isFinite(next)) {
      throw new NonFiniteOutputError();
    }
    const clean = flushDenormalUnchecked(next);
    this.#state = clean;
    return clean;
  }

  /** Deep-clone this filter preserving state. */
  clone(): OnePoleLoss {
    const copy = new OnePoleLoss(this.#g);
    copy.#state = this.#state;
    return copy;
  }
}

/**
 * First-order passive DC blocker (`|r| < 1`, `||H||_inf == 1.0`):
 * `y[n] = ((1 + r) / 2) * (x[n] - x[n-1]) + r * y[n-1]`.
 */
export class DcBlocker {
  readonly #r: number;
  readonly #gain: number;
  #xPrev: number;
  #yPrev: number;

  /** Create a passive DC blocker with pole `r` in `[0.95, MAX_POLE_RADIUS]`. */
  constructor(r: number) {
    const validated = validateRangeFinite("dc_blocker_pole", r, 0.95, MAX_POLE_RADIUS);
    this.#r = validated;
    this.#gain = 0.5 * (1.0 + validated);
    this.#xPrev = 0.0;
    this.#yPrev = 0.0;
  }

  /** Pole radius `r` in `[0.95, MAX_POLE_RADIUS]`. */
  get poleRadius(): number {
    return this.#r;
  }

  /** Reset filter state. */
  reset(): void {
    this.#xPrev = 0.0;
    this.#yPrev = 0.0;
  }

  /** Process one sample with FTZ and non-finite guards. */
  process(x: number): number {
    if (typeof x !== "number" || !Number.isFinite(x)) {
      throw new NonFiniteOutputError();
    }
    const y = this.#gain * (x - this.#xPrev) + this.#r * this.#yPrev;
    if (!Number.isFinite(y)) {
      throw new NonFiniteOutputError();
    }
    this.#xPrev = flushDenormalUnchecked(x);
    this.#yPrev = flushDenormalUnchecked(y);
    return this.#yPrev;
  }

  /** Deep-clone this DC blocker preserving state. */
  clone(): DcBlocker {
    const copy = new DcBlocker(this.#r);
    copy.#xPrev = this.#xPrev;
    copy.#yPrev = this.#yPrev;
    return copy;
  }
}

/** Configuration for a single formant bandpass resonator. */
export interface FormantSpec {
  /** Center frequency in Hz, validated within `[MIN_FREQ_HZ, (sr * 0.45).min(MAX_FREQ_HZ)]`. */
  freqHz: number;
  /** 3 dB bandwidth in Hz (`[5.0, min(sr * 0.40, 10_000.0)]`). */
  bandwidthHz: number;
  /** Linear resonator gain (`[0.0, 4.0]`). */
  gain: number;
}

/**
 * Validate and canonicalize a `FormantSpec` against `sampleRateHz`.
 */
export function validateFormantSpec(spec: unknown, sampleRateHz: unknown): FormantSpec {
  const sr = validateSampleRate(sampleRateHz);
  const obj = validateConfigObject("FormantSpec", spec);
  const freqHz = validateFrequencyHz("formant.freq_hz", readOwn(obj, "freqHz"), sr);
  const bwUpper = Math.min(sr * 0.4, 10_000.0);
  const bandwidthHz = validatePositiveRangeFinite(
    "formant.bandwidth_hz",
    readOwn(obj, "bandwidthHz"),
    5.0,
    bwUpper,
  );
  const gain = validateRangeFinite("formant.gain", readOwn(obj, "gain"), 0.0, 4.0);
  return { freqHz, bandwidthHz, gain };
}

/**
 * Second-order constant-peak bandpass resonator with strict passive pole `|p| = r < 1`.
 *
 * Zero gain at DC (`z = 1`) and Nyquist (`z = -1`), preventing DC accumulation.
 */
export class FormantFilter {
  readonly #spec: FormantSpec;
  readonly #sampleRateHz: number;
  readonly #a1: number;
  readonly #a2: number;
  readonly #b0: number;
  #x1: number;
  #x2: number;
  #y1: number;
  #y2: number;
  readonly #poleRadius: number;

  /** Construct a resonator from a validated `FormantSpec` and sample rate. */
  constructor(spec: FormantSpec, sampleRateHz: number) {
    const sr = validateSampleRate(sampleRateHz);
    const validated = validateFormantSpec(spec, sr);
    const rRaw = Math.exp((-Math.PI * validated.bandwidthHz) / sr);
    const r = validatePoleRadius(
      "formant.pole_radius",
      Math.min(MAX_POLE_RADIUS, Math.max(0.0, rRaw)),
    );
    const w0 = (2.0 * Math.PI * validated.freqHz) / sr;
    const a1 = -2.0 * r * Math.cos(w0);
    const a2 = r * r;
    const b0 = validated.gain * (1.0 - r);
    this.#spec = validated;
    this.#sampleRateHz = sr;
    this.#a1 = flushDenormalUnchecked(a1);
    this.#a2 = flushDenormalUnchecked(a2);
    this.#b0 = flushDenormalUnchecked(b0);
    this.#x1 = 0.0;
    this.#x2 = 0.0;
    this.#y1 = 0.0;
    this.#y2 = 0.0;
    this.#poleRadius = r;
  }

  /** Return the guaranteed passive pole radius `|p| < 1`. */
  get poleRadius(): number {
    return this.#poleRadius;
  }

  /** Reset resonator delay registers. */
  reset(): void {
    this.#x1 = 0.0;
    this.#x2 = 0.0;
    this.#y1 = 0.0;
    this.#y2 = 0.0;
  }

  /** Process one sample with FTZ and non-finite checks. */
  process(x: number): number {
    if (typeof x !== "number" || !Number.isFinite(x)) {
      throw new NonFiniteOutputError();
    }
    const y = this.#b0 * (x - this.#x2) - this.#a1 * this.#y1 - this.#a2 * this.#y2;
    if (!Number.isFinite(y)) {
      throw new NonFiniteOutputError();
    }
    this.#x2 = this.#x1;
    this.#x1 = flushDenormalUnchecked(x);
    this.#y2 = this.#y1;
    this.#y1 = flushDenormalUnchecked(y);
    return this.#y1;
  }

  /** Deep-clone this formant filter preserving internal delay registers. */
  clone(): FormantFilter {
    const copy = new FormantFilter({ ...this.#spec }, this.#sampleRateHz);
    copy.#x1 = this.#x1;
    copy.#x2 = this.#x2;
    copy.#y1 = this.#y1;
    copy.#y2 = this.#y2;
    return copy;
  }
}

/**
 * Parallel bank of up to `MAX_FORMANTS = 16` passive bandpass formant resonators.
 */
export class FormantBank {
  readonly #filters: FormantFilter[];

  /**
   * Construct a formant bank, failing closed if `sampleRateHz` is invalid or
   * `specs.length > MAX_FORMANTS`.
   */
  constructor(specs: readonly FormantSpec[], sampleRateHz: number) {
    const sr = validateSampleRate(sampleRateHz);
    if (!Array.isArray(specs)) {
      throw new InvalidInputError(`formants must be an array; got ${safeFormatValue(specs)}`);
    }
    if (specs.length > MAX_FORMANTS) {
      throw new LimitExceededError("MAX_FORMANTS", specs.length, MAX_FORMANTS);
    }
    const filters: FormantFilter[] = [];
    for (let i = 0; i < specs.length; i++) {
      const spec = readOwn(specs, String(i)) as FormantSpec;
      filters.push(new FormantFilter(spec, sr));
    }
    this.#filters = filters;
  }

  /** Number of active formant filters (`<= MAX_FORMANTS`). */
  get length(): number {
    return this.#filters.length;
  }

  /** Whether the formant bank is empty. */
  get isEmpty(): boolean {
    return this.#filters.length === 0;
  }

  /** Reset all filters in the bank without reallocating. */
  reset(): void {
    for (let i = 0; i < this.#filters.length; i++) {
      this.#filters[i].reset();
    }
  }

  /** Process one sample across all resonators (scaled by `1 / sqrt(N)` when non-empty). */
  process(x: number): number {
    if (typeof x !== "number" || !Number.isFinite(x)) {
      throw new NonFiniteOutputError();
    }
    if (this.#filters.length === 0) {
      return 0.0;
    }
    let sum = 0.0;
    for (let i = 0; i < this.#filters.length; i++) {
      sum += this.#filters[i].process(x);
    }
    const norm = 1.0 / Math.sqrt(this.#filters.length);
    const out = sum * norm;
    if (!Number.isFinite(out)) {
      throw new NonFiniteOutputError();
    }
    return flushDenormalUnchecked(out);
  }

  /** Deep-clone this formant bank preserving all filter delay registers. */
  clone(): FormantBank {
    const copy = new FormantBank([], 48_000.0);
    for (let i = 0; i < this.#filters.length; i++) {
      copy.#filters.push(this.#filters[i].clone());
    }
    return copy;
  }
}

function computeGlideCoeff(glideSeconds: number, sampleRateHz: number): number {
  if (glideSeconds <= 0.0) {
    return 0.0;
  }
  const tauSamples = glideSeconds * sampleRateHz;
  return Math.min(MAX_POLE_RADIUS, Math.max(0.0, Math.exp(-1.0 / Math.max(1.0, tauSamples))));
}

/**
 * Continuous *meend* (portamento glide), *gamaka* (*kampita* vibrato), and
 * *murki* (fast ornamental turn) pitch expression controller.
 */
export class PitchExpression {
  #baseFreqHz: number;
  #currentCents: number;
  #targetCents: number;
  #glideSeconds: number;
  #glideCoeff: number;
  #gamakaRateHz: number;
  #gamakaDepthCents: number;
  #gamakaPhase: number;
  #murkiDepthCents: number;
  #murkiTotalSamples: number;
  #murkiElapsedSamples: number;
  readonly #sampleRateHz: number;

  /** Construct a pitch expression controller with validated parameters. */
  constructor(
    sampleRateHz: number,
    baseFreqHz: number,
    glideSeconds: number,
    gamakaRateHz: number,
    gamakaDepthCents: number,
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const base = validateFrequencyHz("base_freq_hz", baseFreqHz, sr);
    const glide = validateRangeFinite(
      "meend_glide_seconds",
      glideSeconds,
      0.0,
      MAX_GLIDE_SECONDS,
    );
    const rate = validateRangeFinite("gamaka_rate_hz", gamakaRateHz, 0.0, 30.0);
    const depth = validateRangeFinite(
      "gamaka_depth_cents",
      gamakaDepthCents,
      0.0,
      MAX_ORNAMENT_CENTS,
    );
    this.#sampleRateHz = sr;
    this.#baseFreqHz = base;
    this.#currentCents = 0.0;
    this.#targetCents = 0.0;
    this.#glideSeconds = glide;
    this.#glideCoeff = computeGlideCoeff(glide, sr);
    this.#gamakaRateHz = rate;
    this.#gamakaDepthCents = depth;
    this.#gamakaPhase = 0.0;
    this.#murkiDepthCents = 0.0;
    this.#murkiTotalSamples = 0;
    this.#murkiElapsedSamples = 0;
  }

  /** Current target frequency (base + target meend cents) clamped to derived bounds. */
  targetFreqHz(): number {
    const ratio = centsToRatio(this.#targetCents);
    return clampDerivedFreqHz(this.#baseFreqHz * ratio, this.#sampleRateHz);
  }

  /** Current smoothed meend offset in cents. */
  get currentCents(): number {
    return this.#currentCents;
  }

  /** Set continuous *meend* bend offset in cents (`[-MAX_MEEND_CENTS, MAX_MEEND_CENTS]`). */
  setMeendCents(cents: number): void {
    const validated = validateRangeFinite(
      "meend_cents",
      cents,
      -MAX_MEEND_CENTS,
      MAX_MEEND_CENTS,
    );
    this.#targetCents = validated;
  }

  /** Set target frequency while preserving continuous *meend* pitch trajectory. */
  setTargetFrequency(freqHz: number): void {
    const f = validateFrequencyHz("target_freq_hz", freqHz, this.#sampleRateHz);
    const shiftCents = 1_200.0 * Math.log2(this.#baseFreqHz / f);
    if (!Number.isFinite(shiftCents)) {
      throw new NonFiniteOutputError();
    }
    const nextCurrent = flushDenormalUnchecked(
      Math.min(12_000.0, Math.max(-12_000.0, this.#currentCents + shiftCents)),
    );
    this.#baseFreqHz = f;
    this.#currentCents = nextCurrent;
    this.#targetCents = 0.0;
  }

  /** Set *meend* portamento glide time in seconds. */
  setGlideSeconds(seconds: number): void {
    const validated = validateRangeFinite(
      "meend_glide_seconds",
      seconds,
      0.0,
      MAX_GLIDE_SECONDS,
    );
    this.#glideSeconds = validated;
    this.#glideCoeff = computeGlideCoeff(validated, this.#sampleRateHz);
  }

  /** Configure periodic *gamaka* (*kampita*) pitch oscillation. */
  setGamaka(rateHz: number, depthCents: number): void {
    const rate = validateRangeFinite("gamaka_rate_hz", rateHz, 0.0, 30.0);
    const depth = validateRangeFinite(
      "gamaka_depth_cents",
      depthCents,
      0.0,
      MAX_ORNAMENT_CENTS,
    );
    this.#gamakaRateHz = rate;
    this.#gamakaDepthCents = depth;
  }

  /** Trigger a fast ornamental *murki* pitch turn over `durationSeconds`. */
  triggerMurki(depthCents: number, durationSeconds: number): void {
    const depth = validateRangeFinite(
      "murki_depth_cents",
      depthCents,
      -MAX_ORNAMENT_CENTS,
      MAX_ORNAMENT_CENTS,
    );
    const dur = validatePositiveRangeFinite("murki_duration_seconds", durationSeconds, 0.005, 1.0);
    const total = Math.max(1, Math.round(dur * this.#sampleRateHz));
    this.#murkiDepthCents = depth;
    this.#murkiTotalSamples = total;
    this.#murkiElapsedSamples = 0;
  }

  /** Reset expression phase and offsets to zero. */
  reset(): void {
    this.#currentCents = 0.0;
    this.#targetCents = 0.0;
    this.#gamakaPhase = 0.0;
    this.#murkiDepthCents = 0.0;
    this.#murkiTotalSamples = 0;
    this.#murkiElapsedSamples = 0;
  }

  /** Advance one sample and return the derived frequency clamped to `[MIN_FREQ_HZ, (sr * 0.45).min(MAX_FREQ_HZ)]`. */
  nextFreqHz(): number {
    if (this.#glideCoeff === 0.0) {
      this.#currentCents = this.#targetCents;
    } else {
      const next =
        this.#targetCents + this.#glideCoeff * (this.#currentCents - this.#targetCents);
      this.#currentCents = flushDenormalUnchecked(next);
    }

    let gamakaCents = 0.0;
    if (this.#gamakaRateHz > 0.0 && this.#gamakaDepthCents > 0.0) {
      this.#gamakaPhase =
        (this.#gamakaPhase + this.#gamakaRateHz / this.#sampleRateHz) % 1.0;
      const s = Math.sin(2.0 * Math.PI * this.#gamakaPhase);
      gamakaCents = flushDenormalUnchecked(this.#gamakaDepthCents * s);
    }

    let murkiCents = 0.0;
    if (this.#murkiElapsedSamples < this.#murkiTotalSamples) {
      const u = this.#murkiElapsedSamples / this.#murkiTotalSamples;
      this.#murkiElapsedSamples += 1;
      const turn = Math.sin(2.0 * Math.PI * u) * Math.sin(Math.PI * u);
      murkiCents = flushDenormalUnchecked(this.#murkiDepthCents * turn);
    }

    const totalCents = Math.min(
      12_000.0,
      Math.max(-12_000.0, this.#currentCents + gamakaCents + murkiCents),
    );
    const ratio = centsToRatio(totalCents);
    return clampDerivedFreqHz(this.#baseFreqHz * ratio, this.#sampleRateHz);
  }

  /** Deep-clone this expression controller preserving glide/vibrato/murki state. */
  clone(): PitchExpression {
    const copy = new PitchExpression(
      this.#sampleRateHz,
      this.#baseFreqHz,
      this.#glideSeconds,
      this.#gamakaRateHz,
      this.#gamakaDepthCents,
    );
    copy.#currentCents = this.#currentCents;
    copy.#targetCents = this.#targetCents;
    copy.#gamakaPhase = this.#gamakaPhase;
    copy.#murkiDepthCents = this.#murkiDepthCents;
    copy.#murkiTotalSamples = this.#murkiTotalSamples;
    copy.#murkiElapsedSamples = this.#murkiElapsedSamples;
    return copy;
  }
}
