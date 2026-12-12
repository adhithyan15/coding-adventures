/**
 * **Bansuri** — North/South Indian bamboo side-blown flute physical model (`IND03`).
 *
 * Combines:
 * - Embouchure air-jet delay line (`jetRatio * boreDelay`) + nonlinear
 *   jet deflection (`x - x^3`)
 * - Deterministic `SplitMix64` breath turbulence noise filtered through a
 *   passive one-pole shaper
 * - Cylindrical acoustic bore waveguide with passive `OnePoleLoss` and `DcBlocker`
 * - Continuous half-hole / finger-hole *meend* pitch glide plus *gamaka* and
 *   *murki* ornaments
 */

import { flushDenormalUnchecked, readOwn } from "./_internal.js";
import { validateConfigObject, validateU64Seed } from "./_validate.js";
import {
  DcBlocker,
  OnePoleLoss,
  PitchExpression,
  SplitMix64,
  WaveguideDelay,
} from "./bore.js";
import {
  MAX_POLE_RADIUS,
  MIN_FREQ_HZ,
  NonFiniteOutputError,
  OutOfRangeError,
  safeSoftClip,
  validateFrequencyHz,
  validateOutputBuffer,
  validatePoleRadius,
  validatePositiveRangeFinite,
  validateRangeFinite,
  validateSampleRate,
} from "./error.js";

/** Configuration for a `Bansuri` side-blown bamboo flute. */
export interface BansuriConfig {
  /** Sample rate in Hz (`[8_000.0, 384_000.0]`). */
  sampleRateHz: number;
  /** Base fundamental frequency in Hz (`[20.0, (sr * 0.45).min(20_000.0)]`). */
  baseFreqHz: number;
  /** Breath blowing pressure (`[0.0, 1.5]`). */
  breathPressure: number;
  /** Breath turbulence noise amplitude (`[0.0, 0.5]`). */
  breathNoiseLevel: number;
  /** Embouchure jet delay ratio relative to bore length (`[0.1, 0.9]`). */
  jetRatio: number;
  /** Bore reflection lowpass damping pole (`[0.0, MAX_POLE_RADIUS]`). */
  boreDamping: number;
  /** Continuous half-hole *meend* glide time in seconds (`[0.0, MAX_GLIDE_SECONDS]`). */
  meendGlideSeconds: number;
  /** *Gamaka* vibrato rate in Hz (`[0.0, 30.0]`). */
  gamakaRateHz: number;
  /** *Gamaka* vibrato depth in cents (`[0.0, MAX_ORNAMENT_CENTS]`). */
  gamakaDepthCents: number;
  /** Deterministic PRNG seed for breath turbulence noise. */
  seed: bigint | number;
}

/** Sensible default Bansuri configuration tuned near E4 (`329.63 Hz`). */
export function defaultBansuriConfig(sampleRateHz: number): BansuriConfig {
  const sr = validateSampleRate(sampleRateHz);
  return {
    sampleRateHz: sr,
    baseFreqHz: Math.min(329.627_556_912_869_9, sr * 0.4),
    breathPressure: 0.65,
    breathNoiseLevel: 0.04,
    jetRatio: 0.48,
    boreDamping: 0.35,
    meendGlideSeconds: 0.06,
    gamakaRateHz: 5.5,
    gamakaDepthCents: 12.0,
    seed: 0xba50_0001_0000_0001n,
  };
}

/** Validate all fields and return a canonicalized copy (flushing `-0.0` / subnormals). */
export function validateBansuriConfig(config: unknown): BansuriConfig {
  const obj = validateConfigObject("BansuriConfig", config);
  const sampleRateHz = validateSampleRate(readOwn(obj, "sampleRateHz"));
  const baseFreqHz = validateFrequencyHz("base_freq_hz", readOwn(obj, "baseFreqHz"), sampleRateHz);
  const breathPressure = validateRangeFinite(
    "breath_pressure",
    readOwn(obj, "breathPressure"),
    0.0,
    1.5,
  );
  const breathNoiseLevel = validateRangeFinite(
    "breath_noise_level",
    readOwn(obj, "breathNoiseLevel"),
    0.0,
    0.5,
  );
  const jetRatio = validatePositiveRangeFinite("jet_ratio", readOwn(obj, "jetRatio"), 0.1, 0.9);
  const boreDamping = validatePoleRadius("bore_damping", readOwn(obj, "boreDamping"));
  if (boreDamping < 0.0) {
    throw new OutOfRangeError("bore_damping", `must be >= 0.0, got ${boreDamping}`);
  }
  const rawGlide = readOwn(obj, "meendGlideSeconds");
  const rawRate = readOwn(obj, "gamakaRateHz");
  const rawDepth = readOwn(obj, "gamakaDepthCents");
  new PitchExpression(
    sampleRateHz,
    baseFreqHz,
    rawGlide as number,
    rawRate as number,
    rawDepth as number,
  );
  const meendGlideSeconds = flushDenormalUnchecked(rawGlide as number);
  const gamakaRateHz = flushDenormalUnchecked(rawRate as number);
  const gamakaDepthCents = flushDenormalUnchecked(rawDepth as number);
  const seed = validateU64Seed("seed", readOwn(obj, "seed"));

  return {
    sampleRateHz,
    baseFreqHz,
    breathPressure,
    breathNoiseLevel,
    jetRatio,
    boreDamping,
    meendGlideSeconds,
    gamakaRateHz,
    gamakaDepthCents,
    seed,
  };
}

/** Bamboo side-blown flute waveguide synthesizer. */
export class Bansuri {
  readonly #config: BansuriConfig;
  readonly #sampleRateHz: number;
  #breathPressure: number;
  #prevBreathPressure: number;
  readonly #breathNoiseLevel: number;
  readonly #jetRatio: number;
  readonly #boreDamping: number;
  #boreDelay: WaveguideDelay;
  #jetDelay: WaveguideDelay;
  #boreLoss: OnePoleLoss;
  #noiseShaper: OnePoleLoss;
  #loopDc: DcBlocker;
  #dcBlocker: DcBlocker;
  #expr: PitchExpression;
  #rng: SplitMix64;
  readonly #seed: bigint;

  /** Construct and pre-allocate a `Bansuri` from a validated `BansuriConfig`. */
  constructor(config: BansuriConfig) {
    const cfg = validateBansuriConfig(config);
    const maxDelay = Math.max(16, Math.ceil(cfg.sampleRateHz / MIN_FREQ_HZ));
    const dcPole = Math.min(
      MAX_POLE_RADIUS,
      Math.max(0.95, Math.exp((-2.0 * Math.PI * 3.0) / cfg.sampleRateHz)),
    );
    this.#config = cfg;
    this.#sampleRateHz = cfg.sampleRateHz;
    this.#breathPressure = cfg.breathPressure;
    this.#prevBreathPressure = 0.0;
    this.#breathNoiseLevel = cfg.breathNoiseLevel;
    this.#jetRatio = cfg.jetRatio;
    this.#boreDamping = cfg.boreDamping;
    this.#boreDelay = new WaveguideDelay(maxDelay);
    this.#jetDelay = new WaveguideDelay(maxDelay);
    this.#boreLoss = new OnePoleLoss(cfg.boreDamping);
    this.#noiseShaper = new OnePoleLoss(0.45);
    this.#loopDc = new DcBlocker(dcPole);
    this.#dcBlocker = new DcBlocker(dcPole);
    this.#expr = new PitchExpression(
      cfg.sampleRateHz,
      cfg.baseFreqHz,
      cfg.meendGlideSeconds,
      cfg.gamakaRateHz,
      cfg.gamakaDepthCents,
    );
    this.#seed = cfg.seed as bigint;
    this.#rng = new SplitMix64(this.#seed);
  }

  /** Configured sample rate in Hz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Current breath pressure in `[0.0, 1.5]`. */
  get breathPressure(): number {
    return this.#breathPressure;
  }

  /** Current target frequency (base + target meend) in Hz. */
  targetFrequencyHz(): number {
    return this.#expr.targetFreqHz();
  }

  /** Transactionally set breath blowing pressure (`[0.0, 1.5]`). */
  setBreathPressure(pressure: number): void {
    this.#breathPressure = validateRangeFinite("breath_pressure", pressure, 0.0, 1.5);
  }

  /** Transactionally set continuous half-hole / finger-hole *meend* target frequency in Hz. */
  setTargetFrequency(freqHz: number): void {
    this.#expr.setTargetFrequency(freqHz);
  }

  /** Transactionally set continuous *meend* pitch bend in cents (`[-2400, 2400]`). */
  setMeendCents(cents: number): void {
    this.#expr.setMeendCents(cents);
  }

  /** Transactionally set *meend* glide time constant in seconds (`[0.0, 10.0]`). */
  setMeendGlideSeconds(seconds: number): void {
    this.#expr.setGlideSeconds(seconds);
  }

  /** Transactionally configure *gamaka* (*kampita*) vibrato rate and depth. */
  setGamaka(rateHz: number, depthCents: number): void {
    this.#expr.setGamaka(rateHz, depthCents);
  }

  /** Transactionally trigger a fast ornamental *murki* inflection. */
  triggerMurki(depthCents: number, durationSeconds: number): void {
    this.#expr.triggerMurki(depthCents, durationSeconds);
  }

  /** Reset waveguide, filter, and PRNG state deterministically without reallocating. */
  reset(): void {
    this.#boreDelay.reset();
    this.#jetDelay.reset();
    this.#boreLoss.reset();
    this.#noiseShaper.reset();
    this.#loopDc.reset();
    this.#dcBlocker.reset();
    this.#expr.reset();
    this.#rng.reset(this.#seed);
    this.#prevBreathPressure = 0.0;
  }

  /** Deep-clone this `Bansuri` preserving waveguide, expression, and PRNG state. */
  clone(): Bansuri {
    const copy = new Bansuri(this.#config);
    copy.#restoreFrom(this);
    return copy;
  }

  #restoreFrom(src: Bansuri): void {
    this.#breathPressure = src.#breathPressure;
    this.#prevBreathPressure = src.#prevBreathPressure;
    this.#boreDelay = src.#boreDelay.clone();
    this.#jetDelay = src.#jetDelay.clone();
    this.#boreLoss = src.#boreLoss.clone();
    this.#noiseShaper = src.#noiseShaper.clone();
    this.#loopDc = src.#loopDc.clone();
    this.#dcBlocker = src.#dcBlocker.clone();
    this.#expr = src.#expr.clone();
    this.#rng = src.#rng.clone();
  }

  /** Synthesize one audio sample with zero heap allocation. */
  processSample(): number {
    const freqHz = this.#expr.nextFreqHz();
    const w = (2.0 * Math.PI * freqHz) / this.#sampleRateHz;
    const g = this.#boreDamping;
    const phaseDelay =
      g > 0.0 && w > 0.0 ? Math.atan2(g * Math.sin(w), 1.0 - g * Math.cos(w)) / w : 0.0;
    const boreDelaySamples = Math.max(2.0, this.#sampleRateHz / freqHz - phaseDelay);
    const jetDelaySamples = Math.max(1.0, boreDelaySamples * this.#jetRatio);

    const rawNoise = this.#rng.nextBipolarF64();
    const shapedNoise = this.#noiseShaper.process(rawNoise);
    const breathTurbulence = this.#breathPressure * this.#breathNoiseLevel * shapedNoise;

    const boreRaw = this.#boreDelay.readFractional(boreDelaySamples);
    const boreFiltered = this.#boreLoss.process(boreRaw);
    const boreAc = this.#loopDc.process(boreFiltered);

    const breathStep = this.#breathPressure - this.#prevBreathPressure;
    this.#prevBreathPressure = this.#breathPressure;
    const jetDrive = breathStep * 0.35 + breathTurbulence - boreAc;
    if (!Number.isFinite(jetDrive)) {
      throw new NonFiniteOutputError();
    }

    const jetDelayed = this.#jetDelay.readFractional(jetDelaySamples);
    this.#jetDelay.push(jetDrive);

    const jetGain = this.#breathPressure > 0.05 ? 1.35 + 1.25 * this.#breathPressure : 0.0;
    const scaledJet = Math.min(1.05, Math.max(-1.05, jetDelayed * jetGain));
    const jetOut = Math.min(
      1.0,
      Math.max(-1.0, scaledJet - scaledJet * scaledJet * scaledJet),
    );

    const boreIn = safeSoftClip(0.9 * boreAc + 0.42 * jetOut);
    this.#boreDelay.push(boreIn);

    const blocked = this.#dcBlocker.process(boreAc + 0.15 * breathTurbulence);
    return safeSoftClip(blocked * 1.15);
  }

  /**
   * Render `output.length` samples (`<= MAX_BLOCK_SAMPLES = 4096`) into a genuine
   * `Float64Array`, rolling back state and leaving `output` untouched on error.
   */
  renderBlock(output: Float64Array): void {
    const buf = validateOutputBuffer(output);
    if (buf.length === 0) {
      return;
    }
    const staged = new Float64Array(buf.length);
    const backup = this.clone();
    try {
      for (let i = 0; i < buf.length; i++) {
        staged[i] = this.processSample();
      }
    } catch (err) {
      this.#restoreFrom(backup);
      throw err;
    }
    buf.set(staged);
  }
}
