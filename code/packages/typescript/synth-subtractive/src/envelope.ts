/**
 * Per-voice ADSR envelope generator and LFO modulation source with FTZ
 * denormal hygiene (`1e-30`) and zero-duration / zero-sample-rate guards.
 */

import {
  flushCoeff,
  readOwn,
  validateBoolean,
  validateConfigObject,
  validateEnumValue,
  validateSeedU64,
} from "./_internal.js";
import {
  MAX_ADSR_SECONDS,
  MAX_LFO_RATE_HZ,
  SplitMix64,
  validateRange,
  validateSampleRate,
  validateUnit,
} from "./error.js";

const TAU = 2.0 * Math.PI;
const LN_1000 = 6.907_755_278_982_137;
const ENV_IDLE_EPSILON = 1.0e-6;

/** Configuration for `AdsrEnvelope`. */
export interface AdsrConfig {
  /** Attack ramp time in seconds (`0.0..=60.0`). */
  attackSeconds: number;
  /** Decay time (`-60 dB`) in seconds (`0.0..=60.0`). */
  decaySeconds: number;
  /** Sustain amplitude level (`0.0..=1.0`). */
  sustainLevel: number;
  /** Release time (`-60 dB`) in seconds (`0.0..=60.0`). */
  releaseSeconds: number;
}

/** Return a fresh default `AdsrConfig`. */
export function defaultAdsrConfig(): AdsrConfig {
  return {
    attackSeconds: 0.005,
    decaySeconds: 0.15,
    sustainLevel: 0.7,
    releaseSeconds: 0.25,
  };
}

function validateAdsrConfig(config: unknown): AdsrConfig {
  validateConfigObject("AdsrConfig", config);
  const obj = config as object;
  const attackSeconds = validateRange(
    "attack_seconds",
    readOwn(obj, "attackSeconds"),
    0.0,
    MAX_ADSR_SECONDS,
  );
  const decaySeconds = validateRange(
    "decay_seconds",
    readOwn(obj, "decaySeconds"),
    0.0,
    MAX_ADSR_SECONDS,
  );
  const sustainLevel = validateUnit("sustain_level", readOwn(obj, "sustainLevel"));
  const releaseSeconds = validateRange(
    "release_seconds",
    readOwn(obj, "releaseSeconds"),
    0.0,
    MAX_ADSR_SECONDS,
  );
  return { attackSeconds, decaySeconds, sustainLevel, releaseSeconds };
}

/** Active stage of an `AdsrEnvelope`. */
export const AdsrStage = Object.freeze({
  /** Envelope is inactive and outputs `0.0`. */
  Idle: "Idle",
  /** Linear ramp from current level up to `1.0`. */
  Attack: "Attack",
  /** Exponential decay from `1.0` down to `sustainLevel`. */
  Decay: "Decay",
  /** Holding at `sustainLevel` while key is held. */
  Sustain: "Sustain",
  /** Exponential decay toward `0.0` after key release. */
  Release: "Release",
} as const);

export type AdsrStage = (typeof AdsrStage)[keyof typeof AdsrStage];

/**
 * Sample-accurate ADSR envelope generator with FTZ coefficient hygiene.
 */
export class AdsrEnvelope {
  #sampleRateHz: number;
  #config: AdsrConfig;
  #stage: AdsrStage;
  #level: number;
  #attackRate: number;
  #decayCoeff: number;
  #releaseCoeff: number;

  constructor(sampleRateHz: number, config: AdsrConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const validCfg = validateAdsrConfig(config);

    this.#sampleRateHz = sr;
    this.#config = validCfg;
    this.#stage = AdsrStage.Idle;
    this.#level = 0.0;
    this.#attackRate = 0.0;
    this.#decayCoeff = 0.0;
    this.#releaseCoeff = 0.0;
    this.#recomputeCoeffs();
  }

  /** Returns the configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Returns a frozen copy of the ADSR configuration. */
  get config(): AdsrConfig {
    return Object.freeze({ ...this.#config });
  }

  /** Returns the current stage. */
  get stage(): AdsrStage {
    return this.#stage;
  }

  /** Returns true if the envelope is currently `AdsrStage.Idle`. */
  get isIdle(): boolean {
    return this.#stage === AdsrStage.Idle;
  }

  /** Returns the current envelope amplitude in `[0.0, 1.0]`. */
  get level(): number {
    return this.#level;
  }

  #recomputeCoeffs(): void {
    const attackSamples = this.#config.attackSeconds * this.#sampleRateHz;
    this.#attackRate =
      attackSamples <= 1.0 ? 1.0 : flushCoeff(1.0 / attackSamples);

    const decaySamples = this.#config.decaySeconds * this.#sampleRateHz;
    if (decaySamples <= 1.0e-12) {
      this.#decayCoeff = 0.0;
    } else {
      const tau = this.#config.decaySeconds / LN_1000;
      this.#decayCoeff = flushCoeff(Math.exp(-1.0 / (tau * this.#sampleRateHz)));
    }

    const releaseSamples = this.#config.releaseSeconds * this.#sampleRateHz;
    if (releaseSamples <= 1.0e-12) {
      this.#releaseCoeff = 0.0;
    } else {
      const tau = this.#config.releaseSeconds / LN_1000;
      this.#releaseCoeff = flushCoeff(Math.exp(-1.0 / (tau * this.#sampleRateHz)));
    }
  }

  /** Updates ADSR parameters (**CWE-20**). */
  setConfig(config: AdsrConfig): void {
    this.#config = validateAdsrConfig(config);
    this.#recomputeCoeffs();
  }

  /** Triggers the envelope (`Attack` stage). When `resetLevel` is true, restarts from `0.0`. */
  trigger(resetLevel: boolean): void {
    const doReset = validateBoolean("reset_level", resetLevel);
    if (doReset) {
      this.#level = 0.0;
    }
    if (this.#attackRate >= 1.0) {
      this.#level = 1.0;
      this.#enterDecayOrSustain();
    } else {
      this.#stage = AdsrStage.Attack;
    }
  }

  /** Releases the envelope (`Release` stage). */
  release(): void {
    if (this.#stage === AdsrStage.Idle) {
      return;
    }
    if (this.#releaseCoeff === 0.0 || this.#level <= ENV_IDLE_EPSILON) {
      this.#level = 0.0;
      this.#stage = AdsrStage.Idle;
    } else {
      this.#stage = AdsrStage.Release;
    }
  }

  /** Immediately resets the envelope to `AdsrStage.Idle` with level `0.0`. */
  reset(): void {
    this.#stage = AdsrStage.Idle;
    this.#level = 0.0;
  }

  /** Returns a deep copy of this envelope at its current stage and level. */
  clone(): AdsrEnvelope {
    const copy = new AdsrEnvelope(this.#sampleRateHz, this.#config);
    copy.#stage = this.#stage;
    copy.#level = this.#level;
    return copy;
  }

  #enterDecayOrSustain(): void {
    if (this.#decayCoeff === 0.0) {
      this.#level = flushCoeff(this.#config.sustainLevel);
      this.#stage = AdsrStage.Sustain;
    } else {
      this.#stage = AdsrStage.Decay;
    }
  }

  /** Advances the envelope by one sample and returns a value in `[0.0, 1.0]`. */
  nextSample(): number {
    switch (this.#stage) {
      case AdsrStage.Idle:
        this.#level = 0.0;
        break;
      case AdsrStage.Attack: {
        const next = this.#level + this.#attackRate;
        if (next >= 1.0) {
          this.#level = 1.0;
          this.#enterDecayOrSustain();
        } else {
          this.#level = flushCoeff(next);
        }
        break;
      }
      case AdsrStage.Decay: {
        const target = this.#config.sustainLevel;
        const next = target + this.#decayCoeff * (this.#level - target);
        if (Math.abs(next - target) <= ENV_IDLE_EPSILON) {
          this.#level = flushCoeff(target);
          this.#stage = AdsrStage.Sustain;
        } else {
          this.#level = flushCoeff(Math.max(0.0, Math.min(1.0, next)));
        }
        break;
      }
      case AdsrStage.Sustain:
        this.#level = flushCoeff(this.#config.sustainLevel);
        break;
      case AdsrStage.Release: {
        const next = this.#releaseCoeff * this.#level;
        if (next <= ENV_IDLE_EPSILON) {
          this.#level = 0.0;
          this.#stage = AdsrStage.Idle;
        } else {
          this.#level = flushCoeff(next);
        }
        break;
      }
    }
    return this.#level;
  }
}

/** Low-frequency oscillator waveform shape. */
export const LfoWaveform = Object.freeze({
  /** Sinusoidal LFO. */
  Sine: "Sine",
  /** Symmetric triangle LFO. */
  Triangle: "Triangle",
  /** Rising sawtooth LFO. */
  Saw: "Saw",
  /** 50% square LFO. */
  Square: "Square",
  /** Deterministic `SplitMix64` stepped Sample-and-Hold LFO. */
  SampleAndHold: "SampleAndHold",
} as const);

export type LfoWaveform = (typeof LfoWaveform)[keyof typeof LfoWaveform];

const VALID_LFO_WAVEFORMS = new Set<string>(Object.values(LfoWaveform));

/** Configuration for `Lfo`. */
export interface LfoConfig {
  /** LFO waveform shape. */
  waveform: LfoWaveform;
  /** Oscillation rate in Hertz (`0.0..=100.0`). */
  rateHz: number;
  /** When `true`, outputs `[-1.0, 1.0]`; when `false`, outputs `[0.0, 1.0]`. */
  bipolar: boolean;
  /** Seed for `LfoWaveform.SampleAndHold`. */
  seed: bigint;
}

/** Return a fresh default `LfoConfig`. */
export function defaultLfoConfig(): LfoConfig {
  return {
    waveform: LfoWaveform.Sine,
    rateHz: 2.0,
    bipolar: true,
    seed: 0x4c46_4f5f_5359_4e31n,
  };
}

function validateLfoConfig(config: unknown): LfoConfig {
  validateConfigObject("LfoConfig", config);
  const obj = config as object;
  const waveform = validateEnumValue<LfoWaveform>(
    "waveform",
    readOwn(obj, "waveform"),
    VALID_LFO_WAVEFORMS,
  );
  const rateHz = validateRange("rate_hz", readOwn(obj, "rateHz"), 0.0, MAX_LFO_RATE_HZ);
  const bipolar = validateBoolean("bipolar", readOwn(obj, "bipolar"));
  const seed = validateSeedU64("seed", readOwn(obj, "seed"));
  return { waveform, rateHz, bipolar, seed };
}

/**
 * Deterministic per-voice Low-Frequency Oscillator (`Lfo`).
 */
export class Lfo {
  #sampleRateHz: number;
  #config: LfoConfig;
  #phase: number;
  #dt: number;
  #rng: SplitMix64;
  #heldSample: number;

  constructor(sampleRateHz: number, config: LfoConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const validCfg = validateLfoConfig(config);
    const dt = flushCoeff(validCfg.rateHz / sr);
    const rng = new SplitMix64(validCfg.seed);
    const heldSample = rng.nextBipolarF64();

    this.#sampleRateHz = sr;
    this.#config = validCfg;
    this.#phase = 0.0;
    this.#dt = dt;
    this.#rng = rng;
    this.#heldSample = heldSample;
  }

  /** Returns the configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Returns a frozen copy of the LFO configuration. */
  get config(): LfoConfig {
    return Object.freeze({ ...this.#config });
  }

  /** Resets LFO phase and sample-and-hold PRNG deterministically. */
  reset(): void {
    this.#phase = 0.0;
    this.#rng = new SplitMix64(this.#config.seed);
    this.#heldSample = this.#rng.nextBipolarF64();
  }

  /** Returns a deep copy of this LFO including phase and S&H RNG state. */
  clone(): Lfo {
    const copy = new Lfo(this.#sampleRateHz, this.#config);
    copy.#phase = this.#phase;
    copy.#rng = this.#rng.clone();
    copy.#heldSample = this.#heldSample;
    return copy;
  }

  /** Updates LFO configuration (**CWE-20**). */
  setConfig(config: LfoConfig): void {
    const validCfg = validateLfoConfig(config);
    this.#dt = flushCoeff(validCfg.rateHz / this.#sampleRateHz);
    this.#config = validCfg;
  }

  /** Advances the LFO by one sample and returns `[-1.0, 1.0]` (bipolar) or `[0.0, 1.0]` (unipolar). */
  nextSample(): number {
    const p = this.#phase;
    let bipolar: number;
    switch (this.#config.waveform) {
      case LfoWaveform.Sine:
        bipolar = Math.sin(TAU * p);
        break;
      case LfoWaveform.Triangle:
        if (p < 0.25) {
          bipolar = 4.0 * p;
        } else if (p < 0.75) {
          bipolar = 2.0 - 4.0 * p;
        } else {
          bipolar = 4.0 * p - 4.0;
        }
        break;
      case LfoWaveform.Saw:
        bipolar = 2.0 * p - 1.0;
        break;
      case LfoWaveform.Square:
        bipolar = p < 0.5 ? 1.0 : -1.0;
        break;
      case LfoWaveform.SampleAndHold:
        bipolar = this.#heldSample;
        break;
    }

    const out = this.#config.bipolar ? bipolar : 0.5 * (bipolar + 1.0);
    let nextP = p + this.#dt;
    if (nextP >= 1.0) {
      nextP -= 1.0;
      if (this.#config.waveform === LfoWaveform.SampleAndHold) {
        this.#heldSample = this.#rng.nextBipolarF64();
      }
    }
    this.#phase = nextP;
    return flushCoeff(out);
  }
}
