/**
 * Passive coupled-form modal resonators, Helmholtz air cavity, and strike excitation (`IND04`).
 *
 * Every modal resonator uses a 2D state-space rotation form:
 *
 * ```text
 * u[n+1] = r * (cos(w) * u[n] - sin(w) * v[n]) + g * x[n]
 * v[n+1] = r * (sin(w) * u[n] + cos(w) * v[n])
 * ```
 *
 * Because the rotation matrix `R(w)` is orthogonal (`||R(w)||_2 = 1`), the
 * poles remain strictly inside the unit circle (`|p| = r <= MAX_POLE_RADIUS < 1`)
 * even during continuous heel-pressure *meend* or *gumki* frequency modulation.
 */

import {
  clampScalar,
  flushDenormalUnchecked,
  isFloat64Array,
  modalBankModulateInPlace,
  modalBankSetWeightsInPlace,
  readOwn,
} from "./_internal.js";
import {
  InvalidConfigurationError,
  InvalidInputError,
  MAX_BEND_CENTS,
  MAX_DECAY_SECONDS,
  MAX_POLE_RADIUS,
  NonFiniteOutputError,
  centsToRatio,
  clampDerivedFreqHz,
  safeFormatValue,
  validateConfigObject,
  validateCoupling,
  validateFinite,
  validateFrequencyHz,
  validateModeCount,
  validatePoleRadius,
  validatePositiveRangeFinite,
  validateRangeFinite,
  validateSampleRate,
  validateSeed,
  validateUnit,
} from "./error.js";

const TAU = 2.0 * Math.PI;
const U64_MASK = 0xffff_ffff_ffff_ffffn;
const SPLITMIX_INC = 0x9e37_79b9_7f4a_7c15n;
const SPLITMIX_MUL1 = 0xbf58_476d_1ce4_e5b9n;
const SPLITMIX_MUL2 = 0x94d0_49bb_1331_11ebn;
const F64_INV_2POW53 = 1.0 / 9007199254740992.0; // 1 / 2^53

/**
 * Deterministic 64-bit SplitMix64 PRNG (zero ambient entropy, zero external dependencies).
 */
export class SplitMix64 {
  #state: bigint;

  /** Create a new generator from an unsigned 64-bit seed (`bigint` or safe integer). */
  constructor(seed: bigint | number) {
    this.#state = validateSeed("seed", seed);
  }

  /** Advance and return the next uniformly distributed unsigned 64-bit `bigint`. */
  nextU64(): bigint {
    this.#state = (this.#state + SPLITMIX_INC) & U64_MASK;
    let z = this.#state;
    z = ((z ^ (z >> 30n)) * SPLITMIX_MUL1) & U64_MASK;
    z = ((z ^ (z >> 27n)) * SPLITMIX_MUL2) & U64_MASK;
    return (z ^ (z >> 31n)) & U64_MASK;
  }

  /** Return a deterministic sample in `[-1.0, 1.0]`. */
  nextBipolar(): number {
    const unit = Number(this.nextU64() >> 11n) * F64_INV_2POW53;
    return flushDenormalUnchecked(unit * 2.0 - 1.0);
  }

  /** Deep-clone this PRNG preserving exact internal state. */
  clone(): SplitMix64 {
    const copy = new SplitMix64(0n);
    copy.#state = this.#state;
    return copy;
  }
}

/** Static modal partial specification relative to a drum head's fundamental frequency. */
export interface ModeSpec {
  /** Frequency multiplier relative to the head fundamental (e.g., `1.0`, `2.0`, `2.76`). */
  readonly ratio: number;
  /** Relative excitation amplitude gain in `[0.0, 4.0]`. */
  readonly gain: number;
  /** Nominal 1/e decay time constant in seconds. */
  readonly decaySeconds: number;
}

/** Validate and return a frozen canonical `ModeSpec` (**CWE-1321**). */
export function validateModeSpec(spec: unknown): ModeSpec {
  validateConfigObject("ModeSpec", spec);
  const obj = spec as object;
  const ratio = validatePositiveRangeFinite("mode.ratio", readOwn(obj, "ratio"), 0.05, 64.0);
  const gain = validateRangeFinite("mode.gain", readOwn(obj, "gain"), 0.0, 4.0);
  const decaySeconds = validatePositiveRangeFinite(
    "mode.decay_seconds",
    readOwn(obj, "decaySeconds"),
    1.0e-4,
    MAX_DECAY_SECONDS,
  );
  return Object.freeze({
    ratio,
    gain,
    decaySeconds,
  });
}

function computePoleRadius(sr: number, decaySeconds: number): number {
  const raw = clampScalar(Math.exp(-1.0 / (decaySeconds * sr)), 0.0, MAX_POLE_RADIUS);
  return validatePoleRadius("pole_radius", raw);
}

/**
 * Passive 2D coupled-form modal resonator (`|p| <= MAX_POLE_RADIUS < 1`).
 */
export class ModalResonator {
  readonly #sampleRateHz: number;
  readonly #baseFreqHz: number;
  #currentFreqHz: number;
  readonly #baseDecaySeconds: number;
  #poleRadius: number;
  #cosW: number;
  #sinW: number;
  readonly #gain: number;
  #weight: number;
  #u: number;
  #v: number;

  /** Construct a new passive modal resonator, validating `freqHz` explicitly. */
  constructor(
    sampleRateHz: number,
    freqHz: number,
    decaySeconds: number,
    gain: number,
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const validFreq = validateFrequencyHz("freq_hz", freqHz, sr);
    const decay = validatePositiveRangeFinite(
      "decay_seconds",
      decaySeconds,
      1.0e-4,
      MAX_DECAY_SECONDS,
    );
    const g = validateRangeFinite("gain", gain, 0.0, 4.0);
    const poleRadius = computePoleRadius(sr, decay);
    const omega = (TAU * validFreq) / sr;

    this.#sampleRateHz = sr;
    this.#baseFreqHz = validFreq;
    this.#currentFreqHz = validFreq;
    this.#baseDecaySeconds = decay;
    this.#poleRadius = poleRadius;
    this.#cosW = Math.cos(omega);
    this.#sinW = Math.sin(omega);
    this.#gain = g;
    this.#weight = 1.0;
    this.#u = 0.0;
    this.#v = 0.0;
  }

  /** Update instantaneous frequency ratio and damping scale without resetting phase. */
  modulate(sampleRateHz: number, freqRatio: number, decayScale: number): void {
    const sr = validateSampleRate(sampleRateHz);
    const ratio = validatePositiveRangeFinite("freq_ratio", freqRatio, 0.1, 16.0);
    const dScale = validatePositiveRangeFinite("decay_scale", decayScale, 0.01, 10.0);
    const targetFreq = clampDerivedFreqHz(this.#baseFreqHz * ratio, sr);
    const targetDecay = clampScalar(this.#baseDecaySeconds * dScale, 1.0e-4, MAX_DECAY_SECONDS);
    const newPole = computePoleRadius(sr, targetDecay);
    const omega = (TAU * targetFreq) / sr;

    this.#currentFreqHz = targetFreq;
    this.#poleRadius = newPole;
    this.#cosW = Math.cos(omega);
    this.#sinW = Math.sin(omega);
  }

  /** Set the active stroke weight in `[0.0, 4.0]`. */
  setWeight(weight: number): void {
    this.#weight = validateRangeFinite("mode_weight", weight, 0.0, 4.0);
  }

  /** Current active pole radius (`< 1.0`). */
  get poleRadius(): number {
    return this.#poleRadius;
  }

  /** Current clamped modal frequency in Hertz. */
  get currentFreqHz(): number {
    return this.#currentFreqHz;
  }

  /** Base modal frequency in Hertz. */
  get baseFreqHz(): number {
    return this.#baseFreqHz;
  }

  /** Base decay time constant in seconds. */
  get baseDecaySeconds(): number {
    return this.#baseDecaySeconds;
  }

  /** Configured mode excitation gain. */
  get gain(): number {
    return this.#gain;
  }

  /** Current active stroke weight. */
  get weight(): number {
    return this.#weight;
  }

  /** Reset resonator state to silence. */
  reset(): void {
    this.#u = 0.0;
    this.#v = 0.0;
  }

  /** Deep-clone this resonator preserving exact state. */
  clone(): ModalResonator {
    const copy = new ModalResonator(
      this.#sampleRateHz,
      this.#baseFreqHz,
      this.#baseDecaySeconds,
      this.#gain,
    );
    copy.#currentFreqHz = this.#currentFreqHz;
    copy.#poleRadius = this.#poleRadius;
    copy.#cosW = this.#cosW;
    copy.#sinW = this.#sinW;
    copy.#weight = this.#weight;
    copy.#u = this.#u;
    copy.#v = this.#v;
    return copy;
  }

  /**
   * Advance the resonator by one impulse-normalized strike sample plus a
   * `(1 - r)`-normalized continuous coupling drive (guarantees passive BIBO stability).
   */
  processCoupled(impulseDrive: number, continuousDrive: number): number {
    if (
      typeof impulseDrive !== "number" ||
      !Number.isFinite(impulseDrive) ||
      typeof continuousDrive !== "number" ||
      !Number.isFinite(continuousDrive)
    ) {
      throw new NonFiniteOutputError();
    }
    const g = this.#gain * this.#weight;
    const contScale = g * (1.0 - this.#poleRadius);
    const uNext =
      this.#poleRadius * (this.#cosW * this.#u - this.#sinW * this.#v) +
      g * impulseDrive +
      contScale * continuousDrive;
    const vNext = this.#poleRadius * (this.#sinW * this.#u + this.#cosW * this.#v);
    if (!Number.isFinite(uNext) || !Number.isFinite(vNext)) {
      throw new NonFiniteOutputError();
    }
    this.#u = flushDenormalUnchecked(uNext);
    this.#v = flushDenormalUnchecked(vNext);
    return this.#u;
  }

  /** Advance the resonator by one impulse-normalized sample. */
  process(drive: number): number {
    return this.processCoupled(drive, 0.0);
  }
}

const MODAL_BANK_TOKEN = Symbol("ModalBank.internal");

/**
 * Bounded bank of up to `MAX_MODES` (`32`) coupled-form modal resonators.
 */
export class ModalBank {
  readonly #sampleRateHz: number;
  #modes: ModalResonator[];

  constructor(token: symbol, sampleRateHz: number, modes: ModalResonator[]) {
    if (token !== MODAL_BANK_TOKEN) {
      throw new InvalidInputError("use ModalBank.fromSpecs() to construct a ModalBank");
    }
    this.#sampleRateHz = sampleRateHz;
    this.#modes = modes;

    modalBankModulateInPlace.set(this, (ratio: number, decayScale: number) => {
      for (let i = 0; i < this.#modes.length; i++) {
        this.#modes[i].modulate(this.#sampleRateHz, ratio, decayScale);
      }
    });

    modalBankSetWeightsInPlace.set(this, (weights: readonly number[], decayScale: number) => {
      for (let i = 0; i < this.#modes.length; i++) {
        this.#modes[i].setWeight(weights[i]);
        this.#modes[i].modulate(this.#sampleRateHz, 1.0, decayScale);
      }
    });
  }

  /** Build a `ModalBank` at `sampleRateHz` from explicit `fundamentalHz` and `specs`. */
  static fromSpecs(
    sampleRateHz: number,
    fundamentalHz: number,
    specs: readonly ModeSpec[],
  ): ModalBank {
    const sr = validateSampleRate(sampleRateHz);
    const f0 = validateFrequencyHz("fundamental_hz", fundamentalHz, sr);
    if (!Array.isArray(specs)) {
      throw new InvalidInputError(
        `specs must be an array of ModeSpec; got ${safeFormatValue(specs)}`,
      );
    }
    const count = validateModeCount(specs.length);
    const modes: ModalResonator[] = [];
    for (let i = 0; i < count; i++) {
      const clean = validateModeSpec(readOwn(specs, String(i)));
      const modeHz = clampDerivedFreqHz(f0 * clean.ratio, sr);
      modes.push(new ModalResonator(sr, modeHz, clean.decaySeconds, clean.gain));
    }
    return new ModalBank(MODAL_BANK_TOKEN, sr, modes);
  }

  /** Configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Number of active modal resonators. */
  get length(): number {
    return this.#modes.length;
  }

  /** Returns `true` if the bank is empty (always `false` for valid banks). */
  get isEmpty(): boolean {
    return this.#modes.length === 0;
  }

  /** Read-only defensive snapshot of all active modal resonators. */
  modes(): readonly ModalResonator[] {
    const copy: ModalResonator[] = [];
    for (let i = 0; i < this.#modes.length; i++) {
      copy.push(this.#modes[i].clone());
    }
    return Object.freeze(copy);
  }

  /** Maximum pole radius across all active modes (`< 1.0`). */
  maxPoleRadius(): number {
    let maxR = 0.0;
    for (let i = 0; i < this.#modes.length; i++) {
      const r = this.#modes[i].poleRadius;
      if (r > maxR) maxR = r;
    }
    return maxR;
  }

  /** Reset all active modal states to zero. */
  reset(): void {
    for (let i = 0; i < this.#modes.length; i++) {
      this.#modes[i].reset();
    }
  }

  /** Deep-clone this `ModalBank` preserving exact mode frequencies, weights, and oscillator state. */
  clone(): ModalBank {
    const clonedModes: ModalResonator[] = [];
    for (let i = 0; i < this.#modes.length; i++) {
      clonedModes.push(this.#modes[i].clone());
    }
    return new ModalBank(MODAL_BANK_TOKEN, this.#sampleRateHz, clonedModes);
  }

  /** Apply uniform pitch bend (in cents) and damping scale across all modes atomically. */
  applyModulation(bendCents: number, decayScale: number): void {
    const clampedCents = validateRangeFinite(
      "bend_cents",
      bendCents,
      -MAX_BEND_CENTS,
      MAX_BEND_CENTS,
    );
    const dScale = validatePositiveRangeFinite("decay_scale", decayScale, 0.01, 10.0);
    const ratio = centsToRatio(clampedCents);
    const updated: ModalResonator[] = [];
    for (let i = 0; i < this.#modes.length; i++) {
      const m = this.#modes[i].clone();
      m.modulate(this.#sampleRateHz, ratio, dScale);
      updated.push(m);
    }
    this.#modes = updated;
  }

  /** Apply per-mode stroke weights (`Float64Array` or `number[]`) and uniform damping scale atomically. */
  configureStroke(weights: Float64Array | readonly number[], decayScale: number): void {
    let weightLen: number;
    const isF64 = isFloat64Array(weights);
    if (isF64) {
      weightLen = weights.length;
    } else if (Array.isArray(weights)) {
      weightLen = weights.length;
    } else {
      throw new InvalidInputError(
        `weights must be a Float64Array or array of numbers; got ${safeFormatValue(weights)}`,
      );
    }
    if (weightLen !== this.#modes.length) {
      throw new InvalidConfigurationError(
        `expected ${this.#modes.length} mode weights, got ${weightLen}`,
      );
    }
    const dScale = validatePositiveRangeFinite("decay_scale", decayScale, 0.01, 10.0);
    const updated: ModalResonator[] = [];
    for (let i = 0; i < this.#modes.length; i++) {
      const w = isF64 ? weights[i] : readOwn(weights as readonly unknown[], String(i));
      const m = this.#modes[i].clone();
      m.setWeight(w as number);
      m.modulate(this.#sampleRateHz, 1.0, dScale);
      updated.push(m);
    }
    this.#modes = updated;
  }

  /** Process one impulse-normalized strike sample plus continuous coupling feedback. */
  processSampleCoupled(impulseDrive: number, continuousDrive: number): number {
    if (
      typeof impulseDrive !== "number" ||
      !Number.isFinite(impulseDrive) ||
      typeof continuousDrive !== "number" ||
      !Number.isFinite(continuousDrive)
    ) {
      throw new NonFiniteOutputError();
    }
    let sum = 0.0;
    for (let i = 0; i < this.#modes.length; i++) {
      sum += this.#modes[i].processCoupled(impulseDrive, continuousDrive);
    }
    if (!Number.isFinite(sum)) {
      throw new NonFiniteOutputError();
    }
    return flushDenormalUnchecked(sum);
  }

  /** Process one excitation sample through all modes and return their sum. */
  processSample(drive: number): number {
    return this.processSampleCoupled(drive, 0.0);
  }
}

/**
 * Passive coupled Helmholtz air-cavity resonator (`|k| <= MAX_COUPLING < 1.0`).
 */
export class HelmholtzCavity {
  readonly #sampleRateHz: number;
  #resonator: ModalResonator;
  readonly #coupling: number;
  readonly #radiationGain: number;
  #lastPressure: number;

  /** Construct a coupled Helmholtz cavity resonator, validating `cavityFreqHz` explicitly. */
  constructor(
    sampleRateHz: number,
    cavityFreqHz: number,
    decaySeconds: number,
    coupling: number,
    radiationGain: number,
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const f = validateFrequencyHz("helmholtz.cavity_freq_hz", cavityFreqHz, sr);
    const k = validateCoupling("helmholtz.coupling", coupling);
    const rad = validateRangeFinite("helmholtz.radiation_gain", radiationGain, 0.0, 2.0);
    const resonator = new ModalResonator(sr, f, decaySeconds, 1.0);

    this.#sampleRateHz = sr;
    this.#resonator = resonator;
    this.#coupling = k;
    this.#radiationGain = rad;
    this.#lastPressure = 0.0;
  }

  /** Configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Configured coupling coefficient. */
  get coupling(): number {
    return this.#coupling;
  }

  /** Configured radiation gain. */
  get radiationGain(): number {
    return this.#radiationGain;
  }

  /** Continuous feedback force applied back into the primary membrane (`|k| < 1`). */
  membraneFeedback(): number {
    return flushDenormalUnchecked(this.#lastPressure * this.#coupling * 0.28);
  }

  /** Current passive pole radius of the cavity resonator. */
  get poleRadius(): number {
    return this.#resonator.poleRadius;
  }

  /** Current clamped cavity resonance frequency in Hertz. */
  get currentFreqHz(): number {
    return this.#resonator.currentFreqHz;
  }

  /** Modulate cavity pitch ratio (e.g. belly/heel aperture shift). */
  modulate(freqRatio: number, decayScale: number): void {
    this.#resonator.modulate(this.#sampleRateHz, freqRatio, decayScale);
  }

  /** Advance the Helmholtz cavity from continuous membrane coupling. */
  processSample(membraneDisp: number): number {
    return this.processCoupled(0.0, membraneDisp);
  }

  /** Advance the Helmholtz cavity with separate impulse and continuous membrane drives. */
  processCoupled(impulseDrive: number, membraneDisp: number): number {
    if (
      typeof impulseDrive !== "number" ||
      !Number.isFinite(impulseDrive) ||
      typeof membraneDisp !== "number" ||
      !Number.isFinite(membraneDisp)
    ) {
      throw new NonFiniteOutputError();
    }
    const cont = membraneDisp * this.#coupling * 0.42;
    const imp = impulseDrive * this.#coupling * 0.55;
    const p = this.#resonator.processCoupled(imp, cont);
    this.#lastPressure = flushDenormalUnchecked(p);
    const out = this.#lastPressure * this.#radiationGain;
    if (!Number.isFinite(out)) {
      throw new NonFiniteOutputError();
    }
    return flushDenormalUnchecked(out);
  }

  /** Reset cavity pressure state. */
  reset(): void {
    this.#resonator.reset();
    this.#lastPressure = 0.0;
  }

  /** Deep-clone this Helmholtz cavity preserving exact resonator and pressure state. */
  clone(): HelmholtzCavity {
    const copy = new HelmholtzCavity(
      this.#sampleRateHz,
      this.#resonator.baseFreqHz,
      this.#resonator.baseDecaySeconds,
      this.#coupling,
      this.#radiationGain,
    );
    copy.#resonator = this.#resonator.clone();
    copy.#lastPressure = this.#lastPressure;
    return copy;
  }
}

const DEFAULT_NOISE_CUTOFF_HZ = 2_200.0;

function computeNoiseLpAlpha(sr: number, cutoffHz: number): number {
  return clampScalar(1.0 - Math.exp((-TAU * cutoffHz) / sr), 1.0e-6, 1.0);
}

/**
 * Shared mallet/finger impact pulse + deterministic noise transient + pitch contour.
 */
export class StrikeExcitation {
  readonly #sampleRateHz: number;
  #pulseTotal: number;
  #pulsePos: number;
  #pulseAmp: number;
  #noiseEnv: number;
  #noiseDecayMul: number;
  #noiseAmp: number;
  #noiseLpState: number;
  #noiseLpAlpha: number;
  #bendEnv: number;
  #bendDecayMul: number;
  #bendStartCents: number;
  #bendEndCents: number;
  #rng: SplitMix64;

  /** Construct an idle excitation generator with deterministic seed. */
  constructor(sampleRateHz: number, seed: bigint | number) {
    const sr = validateSampleRate(sampleRateHz);
    const rng = new SplitMix64(seed);
    this.#sampleRateHz = sr;
    this.#pulseTotal = 0;
    this.#pulsePos = 0;
    this.#pulseAmp = 0.0;
    this.#noiseEnv = 0.0;
    this.#noiseDecayMul = 0.99;
    this.#noiseAmp = 0.0;
    this.#noiseLpState = 0.0;
    this.#noiseLpAlpha = computeNoiseLpAlpha(sr, DEFAULT_NOISE_CUTOFF_HZ);
    this.#bendEnv = 0.0;
    this.#bendDecayMul = 0.999;
    this.#bendStartCents = 0.0;
    this.#bendEndCents = 0.0;
    this.#rng = rng;
  }

  /** Configure the passive 1-pole low-pass cutoff frequency (Hz) applied to the noise transient. */
  setNoiseCutoffHz(cutoffHz: number): void {
    const validHz = validateFrequencyHz("noise_cutoff_hz", cutoffHz, this.#sampleRateHz);
    this.#noiseLpAlpha = computeNoiseLpAlpha(this.#sampleRateHz, validHz);
  }

  /** Trigger a new impact pulse, noise burst, and optional pitch contour atomically. */
  trigger(
    velocity: number,
    pulseMs: number,
    noiseAmp: number,
    noiseDecayMs: number,
    bendStartCents: number,
    bendEndCents: number,
    bendDecayMs: number,
  ): void {
    const vel = validateUnit("velocity", velocity);
    const pMs = validatePositiveRangeFinite("pulse_ms", pulseMs, 0.1, 40.0);
    const nAmp = validateRangeFinite("noise_amp", noiseAmp, 0.0, 2.0);
    const nMs = validatePositiveRangeFinite("noise_decay_ms", noiseDecayMs, 0.1, 500.0);
    const bStart = validateRangeFinite(
      "bend_start_cents",
      bendStartCents,
      -MAX_BEND_CENTS,
      MAX_BEND_CENTS,
    );
    const bEnd = validateRangeFinite(
      "bend_end_cents",
      bendEndCents,
      -MAX_BEND_CENTS,
      MAX_BEND_CENTS,
    );
    const bMs = validatePositiveRangeFinite("bend_decay_ms", bendDecayMs, 1.0, 2_000.0);

    const pSamples = Math.round(
      clampScalar(Math.round(pMs * 0.001 * this.#sampleRateHz), 1.0, 2048.0),
    );
    const nSamples = Math.max(nMs * 0.001 * this.#sampleRateHz, 1.0);
    const nMul = clampScalar(Math.exp(-1.0 / nSamples), 0.0, MAX_POLE_RADIUS);
    const bMul = clampScalar(
      Math.exp(-1.0 / (bMs * 0.001 * this.#sampleRateHz)),
      0.0,
      MAX_POLE_RADIUS,
    );

    this.#pulseTotal = pSamples;
    this.#pulsePos = 0;
    this.#pulseAmp = flushDenormalUnchecked(vel * (Math.PI * 0.5 / pSamples) * 0.45);
    this.#noiseEnv = flushDenormalUnchecked(vel);
    this.#noiseDecayMul = nMul;
    this.#noiseAmp = flushDenormalUnchecked(nAmp * (1.0 / Math.sqrt(nSamples)) * 0.85);
    this.#bendEnv = 1.0;
    this.#bendDecayMul = bMul;
    this.#bendStartCents = bStart;
    this.#bendEndCents = bEnd;
  }

  /** Reset excitation state to idle. */
  reset(): void {
    this.#pulseTotal = 0;
    this.#pulsePos = 0;
    this.#pulseAmp = 0.0;
    this.#noiseEnv = 0.0;
    this.#noiseLpState = 0.0;
    this.#bendEnv = 0.0;
  }

  /** Deep-clone this excitation generator preserving exact RNG and envelope state. */
  clone(): StrikeExcitation {
    const copy = new StrikeExcitation(this.#sampleRateHz, 0n);
    copy.#pulseTotal = this.#pulseTotal;
    copy.#pulsePos = this.#pulsePos;
    copy.#pulseAmp = this.#pulseAmp;
    copy.#noiseEnv = this.#noiseEnv;
    copy.#noiseDecayMul = this.#noiseDecayMul;
    copy.#noiseAmp = this.#noiseAmp;
    copy.#noiseLpState = this.#noiseLpState;
    copy.#noiseLpAlpha = this.#noiseLpAlpha;
    copy.#bendEnv = this.#bendEnv;
    copy.#bendDecayMul = this.#bendDecayMul;
    copy.#bendStartCents = this.#bendStartCents;
    copy.#bendEndCents = this.#bendEndCents;
    copy.#rng = this.#rng.clone();
    return copy;
  }

  /** Advance one sample, returning `[driveImpulse, currentContourCents]`. */
  nextStep(): readonly [number, number] {
    let drive = 0.0;
    if (this.#pulsePos < this.#pulseTotal && this.#pulseTotal > 0) {
      const phase = (this.#pulsePos + 0.5) / this.#pulseTotal;
      drive += this.#pulseAmp * Math.sin(Math.PI * phase);
      this.#pulsePos += 1;
    }
    if (this.#noiseEnv > 0.0 || this.#noiseLpState !== 0.0) {
      let rawNoise = 0.0;
      if (this.#noiseEnv > 0.0) {
        rawNoise = this.#noiseEnv * this.#noiseAmp * this.#rng.nextBipolar();
        this.#noiseEnv = flushDenormalUnchecked(this.#noiseEnv * this.#noiseDecayMul);
      }
      const filtered =
        this.#noiseLpState + this.#noiseLpAlpha * (rawNoise - this.#noiseLpState);
      this.#noiseLpState = flushDenormalUnchecked(filtered);
      drive += this.#noiseLpState;
    }
    let bendCents: number;
    if (this.#bendEnv > 0.0) {
      const c = this.#bendEndCents + (this.#bendStartCents - this.#bendEndCents) * this.#bendEnv;
      this.#bendEnv = flushDenormalUnchecked(this.#bendEnv * this.#bendDecayMul);
      bendCents = flushDenormalUnchecked(c);
    } else {
      bendCents = this.#bendEndCents;
    }
    if (!Number.isFinite(drive) || !Number.isFinite(bendCents)) {
      throw new NonFiniteOutputError();
    }
    return Object.freeze([flushDenormalUnchecked(drive), bendCents] as const);
  }
}
