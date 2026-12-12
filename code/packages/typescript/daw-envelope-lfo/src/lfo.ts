/**
 * @module lfo
 *
 * §1. Low-Frequency Oscillator (LFO) Engine (`DAW01`).
 *
 * Deterministic sample-accurate oscillator supporting six waveforms:
 * - `Sine`: $\sin(2 \pi p)$
 * - `Triangle`: piecewise-linear $\pm 1$ triangle starting at $0$ at $p = 0$
 * - `SawUp`: $2p - 1$
 * - `SawDown`: $1 - 2p$
 * - `Square`: $+1$ for $p < 0.5$, $-1$ for $p \ge 0.5$
 * - `SampleAndHold`: zero-order hold driven by embedded `SplitMix64` PRNG,
 *   advancing only when normalized phase wraps across $1.0$
 *
 * §2. Rate Modes and Nyquist Guard (**CWE-20 / CWE-369**).
 *
 * - `Hz`: finite frequency in $[0.0, f_s / 2]$ (checked before FTZ).
 * - `TempoSync`: finite `bpm` with `0.0` rejected as `ZeroDivisionError`,
 *   clamped to `[MIN_BPM, MAX_BPM]`, and derived frequency
 *   $f = (\text{bpm} / 60) / \text{beatsPerCycle}(\text{division}) \le f_s / 2$.
 */

import { SplitMix64, validateSeed } from "./curve.js";
import {
  flushDenormalUnchecked,
  MAX_BPM,
  MAX_SAMPLE_RATE_HZ,
  MIN_BPM,
  OutOfRangeError,
  readOwnProperty,
  safeFormatValue,
  validateConfigObject,
  validateFinite,
  validateFloat64Buffer,
  validateSampleRate,
  validateUnitInterval,
  ZeroDivisionError,
} from "./error.js";

const TAU = 2.0 * Math.PI;

/** LFO waveform shapes. */
export enum LfoWaveform {
  Sine = "Sine",
  Triangle = "Triangle",
  SawUp = "SawUp",
  SawDown = "SawDown",
  Square = "Square",
  /** Deterministic Sample-and-Hold driven by `SplitMix64`. */
  SampleAndHold = "SampleAndHold",
}

const VALID_WAVEFORMS: ReadonlySet<string> = new Set([
  LfoWaveform.Sine,
  LfoWaveform.Triangle,
  LfoWaveform.SawUp,
  LfoWaveform.SawDown,
  LfoWaveform.Square,
  LfoWaveform.SampleAndHold,
]);

/** Musical beat divisions for tempo-synced LFO rates. */
export enum TempoDivision {
  Whole = "Whole",
  Half = "Half",
  Quarter = "Quarter",
  Eighth = "Eighth",
  Sixteenth = "Sixteenth",
  ThirtySecond = "ThirtySecond",
  DottedHalf = "DottedHalf",
  DottedQuarter = "DottedQuarter",
  DottedEighth = "DottedEighth",
  TripletQuarter = "TripletQuarter",
  TripletEighth = "TripletEighth",
}

const DIVISION_BEATS: ReadonlyMap<string, number> = new Map<string, number>([
  [TempoDivision.Whole, 4.0],
  [TempoDivision.Half, 2.0],
  [TempoDivision.Quarter, 1.0],
  [TempoDivision.Eighth, 0.5],
  [TempoDivision.Sixteenth, 0.25],
  [TempoDivision.ThirtySecond, 0.125],
  [TempoDivision.DottedHalf, 3.0],
  [TempoDivision.DottedQuarter, 1.5],
  [TempoDivision.DottedEighth, 0.75],
  [TempoDivision.TripletQuarter, 2.0 / 3.0],
  [TempoDivision.TripletEighth, 1.0 / 3.0],
]);

/** Duration of one LFO cycle in quarter-note beats. */
export function beatsPerCycle(division: TempoDivision): number {
  const beats = typeof division === "string" ? DIVISION_BEATS.get(division) : undefined;
  if (beats === undefined) {
    throw new OutOfRangeError("division", `invalid TempoDivision: ${safeFormatValue(division)}`);
  }
  return beats;
}

/** LFO rate specification: free-running Hertz or tempo-synced beats. */
export type LfoRate =
  | { readonly kind: "Hz"; readonly hz: number }
  | { readonly kind: "TempoSync"; readonly bpm: number; readonly division: TempoDivision };

/** Companion constructors for `LfoRate` values. */
export const LfoRate: {
  hz(hz: number): LfoRate;
  tempoSync(bpm: number, division?: TempoDivision): LfoRate;
} = Object.freeze({
  hz(hz: number): LfoRate {
    const h = validateFinite("frequency_hz", hz);
    const maxHz = MAX_SAMPLE_RATE_HZ * 0.5;
    if (h < 0.0 || h > maxHz) {
      throw new OutOfRangeError(
        "frequency_hz",
        `must be in [0.0, ${maxHz}], got ${safeFormatValue(h)}`,
      );
    }
    return Object.freeze({ kind: "Hz" as const, hz: flushDenormalUnchecked(h) });
  },
  tempoSync(bpm: number, division: TempoDivision = TempoDivision.Quarter): LfoRate {
    const b = validateFinite("bpm", bpm);
    if (b === 0.0) {
      throw new ZeroDivisionError("bpm");
    }
    if (b < MIN_BPM || b > MAX_BPM) {
      throw new OutOfRangeError(
        "bpm",
        `must be in [${MIN_BPM}, ${MAX_BPM}], got ${safeFormatValue(b)}`,
      );
    }
    beatsPerCycle(division);
    return Object.freeze({ kind: "TempoSync" as const, bpm: b, division });
  },
});

/** LFO output range mapping. */
export enum LfoPolarity {
  /** Output spans `[-1.0, 1.0]`. */
  Bipolar = "Bipolar",
  /** Output spans `[0.0, 1.0]`. */
  Unipolar = "Unipolar",
}

const VALID_POLARITIES: ReadonlySet<string> = new Set([
  LfoPolarity.Bipolar,
  LfoPolarity.Unipolar,
]);

/** Configuration for `LfoEngine`. */
export interface LfoConfig {
  readonly waveform: LfoWaveform;
  readonly rate: LfoRate;
  readonly phaseOffset: number;
  readonly polarity: LfoPolarity;
  readonly seed: bigint | number;
}

/** Default `LfoConfig` (`Sine`, `1.0 Hz`, `phaseOffset = 0.0`, `Bipolar`). */
export const DEFAULT_LFO_CONFIG: LfoConfig = Object.freeze({
  waveform: LfoWaveform.Sine,
  rate: Object.freeze({ kind: "Hz", hz: 1.0 }),
  phaseOffset: 0.0,
  polarity: LfoPolarity.Bipolar,
  seed: 0x4441_5730_315f_4c46n,
});

function validateWaveform(field: string, value: unknown): LfoWaveform {
  if (typeof value !== "string" || !VALID_WAVEFORMS.has(value)) {
    throw new OutOfRangeError(field, `invalid LfoWaveform: ${safeFormatValue(value)}`);
  }
  return value as LfoWaveform;
}

function validatePolarity(field: string, value: unknown): LfoPolarity {
  if (typeof value !== "string" || !VALID_POLARITIES.has(value)) {
    throw new OutOfRangeError(field, `invalid LfoPolarity: ${safeFormatValue(value)}`);
  }
  return value as LfoPolarity;
}

function resolveFrequency(sampleRateHz: number, rawRate: unknown): readonly [LfoRate, number] {
  const rateObj = validateConfigObject("rate", rawRate);
  const kind = readOwnProperty(rateObj, "kind", undefined);
  const nyquist = sampleRateHz * 0.5;

  if (kind === "Hz") {
    const h = validateFinite("frequency_hz", readOwnProperty(rateObj, "hz", undefined));
    if (h < 0.0 || h > nyquist) {
      throw new OutOfRangeError(
        "frequency_hz",
        `must be in [0.0, ${nyquist}], got ${safeFormatValue(h)}`,
      );
    }
    const cleanHz = flushDenormalUnchecked(h);
    return [Object.freeze({ kind: "Hz", hz: cleanHz }), cleanHz];
  }

  if (kind === "TempoSync") {
    const b = validateFinite("bpm", readOwnProperty(rateObj, "bpm", undefined));
    if (b === 0.0) {
      throw new ZeroDivisionError("bpm");
    }
    if (b < MIN_BPM || b > MAX_BPM) {
      throw new OutOfRangeError(
        "bpm",
        `must be in [${MIN_BPM}, ${MAX_BPM}], got ${safeFormatValue(b)}`,
      );
    }
    const division = readOwnProperty(rateObj, "division", undefined) as TempoDivision;
    const beats = beatsPerCycle(division);
    const f = (b / 60.0) / beats;
    if (!Number.isFinite(f) || f > nyquist) {
      throw new OutOfRangeError(
        "bpm",
        `derived LFO frequency ${safeFormatValue(f)} Hz exceeds Nyquist ${nyquist} Hz`,
      );
    }
    return [Object.freeze({ kind: "TempoSync", bpm: b, division }), f];
  }

  throw new OutOfRangeError("rate", `invalid LfoRate kind: ${safeFormatValue(kind)}`);
}

/**
 * Sample-accurate LFO generator.
 */
export class LfoEngine {
  #sampleRateHz: number;
  #waveform: LfoWaveform;
  #rate: LfoRate;
  #phaseOffset: number;
  #polarity: LfoPolarity;
  #seed: bigint;
  #frequencyHz: number;
  #phaseInc: number;
  #phase: number;
  #rng: SplitMix64;
  #shValue: number;

  /**
   * Create a validated `LfoEngine`.
   */
  constructor(sampleRateHz: number, config: Partial<LfoConfig> = DEFAULT_LFO_CONFIG) {
    const rateHz = validateSampleRate(sampleRateHz);
    const cfgObj = validateConfigObject("config", config);

    const waveform = validateWaveform(
      "waveform",
      readOwnProperty(cfgObj, "waveform", DEFAULT_LFO_CONFIG.waveform),
    );
    const rawRate = readOwnProperty(cfgObj, "rate", DEFAULT_LFO_CONFIG.rate);
    const phaseOffset = validateUnitInterval(
      "phase_offset",
      readOwnProperty(cfgObj, "phaseOffset", DEFAULT_LFO_CONFIG.phaseOffset),
    );
    const polarity = validatePolarity(
      "polarity",
      readOwnProperty(cfgObj, "polarity", DEFAULT_LFO_CONFIG.polarity),
    );
    const seed = validateSeed(readOwnProperty(cfgObj, "seed", DEFAULT_LFO_CONFIG.seed));

    const [cleanRate, freq] = resolveFrequency(rateHz, rawRate);
    const rng = new SplitMix64(seed);
    const shValue = rng.nextBipolarF64();
    const initialPhase = phaseOffset >= 1.0 ? 0.0 : phaseOffset;

    this.#sampleRateHz = rateHz;
    this.#waveform = waveform;
    this.#rate = cleanRate;
    this.#phaseOffset = phaseOffset;
    this.#polarity = polarity;
    this.#seed = seed;
    this.#frequencyHz = freq;
    this.#phaseInc = freq / rateHz;
    this.#phase = initialPhase;
    this.#rng = rng;
    this.#shValue = shValue;
  }

  /**
   * Atomically update the LFO rate (`Hz` or `TempoSync`).
   */
  setRate(rate: LfoRate): void {
    const [cleanRate, freq] = resolveFrequency(this.#sampleRateHz, rate);
    this.#rate = cleanRate;
    this.#frequencyHz = freq;
    this.#phaseInc = freq / this.#sampleRateHz;
  }

  /**
   * Atomically update the sample rate and recompute phase increment.
   */
  setSampleRate(sampleRateHz: number): void {
    const rateHz = validateSampleRate(sampleRateHz);
    const [, freq] = resolveFrequency(rateHz, this.#rate);
    this.#sampleRateHz = rateHz;
    this.#frequencyHz = freq;
    this.#phaseInc = freq / rateHz;
  }

  /**
   * Reset phase to `phaseOffset` and re-seed the deterministic Sample-and-Hold state.
   */
  resetPhase(): void {
    this.#phase = this.#phaseOffset >= 1.0 ? 0.0 : this.#phaseOffset;
    this.#rng = new SplitMix64(this.#seed);
    this.#shValue = this.#rng.nextBipolarF64();
  }

  /** Current normalized phase in `[0.0, 1.0)`. */
  phase(): number {
    return this.#phase;
  }

  /** Effective LFO frequency in Hertz. */
  frequencyHz(): number {
    return this.#frequencyHz;
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Evaluate the current sample and advance phase by one sample interval. */
  nextSample(): number {
    const p = this.#phase;
    let bipolar: number;
    switch (this.#waveform) {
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
      case LfoWaveform.SawUp:
        bipolar = 2.0 * p - 1.0;
        break;
      case LfoWaveform.SawDown:
        bipolar = 1.0 - 2.0 * p;
        break;
      case LfoWaveform.Square:
        bipolar = p < 0.5 ? 1.0 : -1.0;
        break;
      case LfoWaveform.SampleAndHold:
        bipolar = this.#shValue;
        break;
    }

    let out: number;
    if (this.#polarity === LfoPolarity.Bipolar) {
      out = bipolar < -1.0 ? -1.0 : bipolar > 1.0 ? 1.0 : bipolar;
    } else {
      const uni = 0.5 * (bipolar + 1.0);
      out = uni < 0.0 ? 0.0 : uni > 1.0 ? 1.0 : uni;
    }

    const nextP = this.#phase + this.#phaseInc;
    if (nextP >= 1.0) {
      this.#phase = nextP - Math.floor(nextP);
      if (this.#waveform === LfoWaveform.SampleAndHold) {
        this.#shValue = this.#rng.nextBipolarF64();
      }
    } else {
      this.#phase = nextP;
    }

    return flushDenormalUnchecked(out);
  }

  /**
   * Fill `output` (`Float64Array`) with LFO samples, bounded by `MAX_BLOCK_FRAMES`.
   */
  processBlock(output: Float64Array): void {
    const buf = validateFloat64Buffer(output, "output");
    for (let i = 0; i < buf.length; i++) {
      buf[i] = this.nextSample();
    }
  }
}
