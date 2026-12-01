/**
 * Sympathetic *taraf* string bank (`IND02`).
 *
 * Up to `MAX_TARAF_STRINGS` (`16`) high-Q waveguide strings coupled passively to the
 * main bridge via admittance `|k| < 1.0`.
 */

import {
  clampStringFreqHz,
  flushDenormalUnchecked,
  readOwn,
  renderStagedInto,
  validateConfigObject,
  validateInputBlockAgainstOutput,
  validateMutableOutputBlock,
  validateNumberArray,
  validateSafeNonNegInt,
  validateSeed,
} from "./_internal.js";
import {
  MAX_TARAF_STRINGS,
  OutOfRangeError,
  validateBridgeAdmittance,
  validateFinite,
  validateFreqHz,
  validateFrequency,
  validateRange,
  validateSampleRate,
  validateTarafCount,
  validateUnitInterval,
} from "./error.js";
import { PluckedString } from "./waveguide.js";

/** Configuration for a `TarafBank` of sympathetic strings. */
export interface TarafConfig {
  /** Tuned fundamental frequencies in Hz (`0..=MAX_TARAF_STRINGS`). */
  frequenciesHz: number[];
  /** Passive bridge coupling admittance `k` (`|k| < 1.0`). */
  bridgeAdmittance: number;
  /** Sympathetic string round-trip amplitude decay in `[0.9, 0.9999]`. */
  decay: number;
  /** Sympathetic string high-frequency damping in `[0.0, 0.95]`. */
  damping: number;
  /** Mixed sympathetic output gain in `[0.0, 1.0]`. */
  outputGain: number;
}

/**
 * Standard 11-string *taraf* tuning in Raga Yaman (tonic `saHz`, e.g. `261.63` Hz).
 */
export function sitarYaman11TarafConfig(saHz: number): TarafConfig {
  const sa = validateFreqHz("sa_hz", saHz);
  const ratios = [
    15.0 / 16.0,
    1.0,
    9.0 / 8.0,
    5.0 / 4.0,
    45.0 / 32.0,
    3.0 / 2.0,
    5.0 / 3.0,
    15.0 / 8.0,
    2.0,
    9.0 / 4.0,
    5.0 / 2.0,
  ];
  return {
    frequenciesHz: ratios.map((r) => clampStringFreqHz(sa * r)),
    bridgeAdmittance: 0.08,
    decay: 0.9988,
    damping: 0.24,
    outputGain: 0.40,
  };
}

/** Standard 13-string *taraf* tuning in Raga Bhairav (tonic `saHz`). */
export function sitarBhairav13TarafConfig(saHz: number): TarafConfig {
  const sa = validateFreqHz("sa_hz", saHz);
  const ratios = [
    5.0 / 6.0,
    15.0 / 16.0,
    1.0,
    16.0 / 15.0,
    5.0 / 4.0,
    4.0 / 3.0,
    3.0 / 2.0,
    8.0 / 5.0,
    15.0 / 8.0,
    2.0,
    32.0 / 15.0,
    5.0 / 2.0,
    8.0 / 3.0,
  ];
  return {
    frequenciesHz: ratios.map((r) => clampStringFreqHz(sa * r)),
    bridgeAdmittance: 0.08,
    decay: 0.9988,
    damping: 0.24,
    outputGain: 0.40,
  };
}

/** Standard 15-string *taraf* tuning for Sarod (tonic `saHz`). */
export function sarod15TarafConfig(saHz: number): TarafConfig {
  const sa = validateFreqHz("sa_hz", saHz);
  const ratios = [
    3.0 / 4.0,
    5.0 / 6.0,
    15.0 / 16.0,
    1.0,
    9.0 / 8.0,
    6.0 / 5.0,
    5.0 / 4.0,
    4.0 / 3.0,
    45.0 / 32.0,
    3.0 / 2.0,
    8.0 / 5.0,
    5.0 / 3.0,
    9.0 / 5.0,
    15.0 / 8.0,
    2.0,
  ];
  return {
    frequenciesHz: ratios.map((r) => clampStringFreqHz(sa * r)),
    bridgeAdmittance: 0.075,
    decay: 0.9982,
    damping: 0.18,
    outputGain: 0.35,
  };
}

/** Validate and canonicalize a `TarafConfig` fail-closed. */
export function validateTarafConfig(rawConfig: unknown, sampleRateHz: unknown): TarafConfig {
  const sr = validateSampleRate(sampleRateHz);
  const cfg = validateConfigObject("TarafConfig", rawConfig);
  const rawFreqs = validateNumberArray("taraf_freq_hz", readOwn(cfg, "frequenciesHz"));
  validateTarafCount(rawFreqs.length);
  const frequenciesHz: number[] = [];
  for (let i = 0; i < rawFreqs.length; i++) {
    frequenciesHz.push(validateFrequency("taraf_freq_hz", rawFreqs[i], sr));
  }
  return {
    frequenciesHz,
    bridgeAdmittance: validateBridgeAdmittance(readOwn(cfg, "bridgeAdmittance")),
    decay: validateRange("taraf_decay", readOwn(cfg, "decay"), 0.9, 0.9999),
    damping: validateRange("taraf_damping", readOwn(cfg, "damping"), 0.0, 0.95),
    outputGain: validateUnitInterval("taraf_output_gain", readOwn(cfg, "outputGain")),
  };
}

/**
 * Bank of up to `MAX_TARAF_STRINGS` (`16`) passively coupled sympathetic waveguides.
 */
export class TarafBank {
  #strings: PluckedString[];
  #bridgeAdmittance: number;
  readonly #outputGain: number;
  readonly #normScale: number;
  readonly #energies: Float64Array;

  /** Construct a validated `TarafBank` with pre-allocated delay lines. */
  constructor(sampleRateHz: number, config: TarafConfig, seed: bigint | number = 1n) {
    const sr = validateSampleRate(sampleRateHz);
    const validated = validateTarafConfig(config, sr);
    const seedU64 = validateSeed(seed);
    const count = validated.frequenciesHz.length;
    const strings: PluckedString[] = [];
    for (let idx = 0; idx < count; idx++) {
      const freqHz = validated.frequenciesHz[idx];
      const strSeed = seedU64 ^ BigInt.asUintN(64, (BigInt(idx) + 1n) * 0x9e37_79b9n);
      strings.push(
        new PluckedString(
          sr,
          {
            freqHz,
            decay: validated.decay,
            damping: validated.damping,
            pluckPos: 0.12,
            bendSmoothingSeconds: 0.0,
            jawari: null,
          },
          strSeed,
        ),
      );
    }

    this.#strings = strings;
    this.#bridgeAdmittance = validated.bridgeAdmittance;
    this.#outputGain = validated.outputGain;
    this.#normScale = count === 0 ? 0.0 : 1.0 / Math.sqrt(count);
    this.#energies = new Float64Array(MAX_TARAF_STRINGS);
  }

  /** Number of sympathetic strings in the bank (`0..=MAX_TARAF_STRINGS`). */
  get length(): number {
    return this.#strings.length;
  }

  /** Whether the bank has zero sympathetic strings. */
  isEmpty(): boolean {
    return this.#strings.length === 0;
  }

  /** Configured passive bridge admittance `k` (`|k| < 1.0`). */
  get bridgeAdmittance(): number {
    return this.#bridgeAdmittance;
  }

  /** Update passive bridge admittance (`|k| < 1.0`). */
  setBridgeAdmittance(k: number): void {
    this.#bridgeAdmittance = validateBridgeAdmittance(k);
  }

  /** Directly pluck a specific *taraf* string (e.g. a *jod* / *jhala* brush). */
  pluckString(index: number, velocity: number): void {
    const idx = validateSafeNonNegInt("taraf_index", index);
    const len = this.#strings.length;
    if (idx >= len) {
      throw new OutOfRangeError(
        "taraf_index",
        `index ${idx} out of bounds for ${len} taraf strings`,
      );
    }
    this.#strings[idx].pluck(velocity, null, null);
  }

  /** Reset all sympathetic strings and cached energy meters. */
  reset(): void {
    for (let i = 0; i < this.#strings.length; i++) {
      this.#strings[i].reset();
    }
    this.#energies.fill(0.0);
  }

  /** Deep-clone this `TarafBank` preserving string delay lines and energy meters. */
  clone(): TarafBank {
    const sr = this.#strings.length > 0 ? this.#strings[0].sampleRateHz : 48_000.0;
    const copy = new TarafBank(
      sr,
      {
        frequenciesHz: this.#strings.map((s) => s.baseFreqHz),
        bridgeAdmittance: this.#bridgeAdmittance,
        decay: 0.998,
        damping: 0.1,
        outputGain: this.#outputGain,
      },
      0n,
    );
    for (let i = 0; i < this.#strings.length; i++) {
      copy.#strings[i] = this.#strings[i].clone();
    }
    copy.#energies.set(this.#energies);
    return copy;
  }

  /** Return the smoothed instantaneous squared energy of string `index`. */
  stringEnergy(index: number): number | undefined {
    const idx = validateSafeNonNegInt("taraf_index", index);
    if (idx < this.#strings.length) {
      return this.#energies[idx];
    }
    return undefined;
  }

  /** Return exact instantaneous delay-line energy of string `index`. */
  delayLineEnergy(index: number): number | undefined {
    const idx = validateSafeNonNegInt("taraf_index", index);
    if (idx < this.#strings.length) {
      return this.#strings[idx].energy();
    }
    return undefined;
  }

  /**
   * Drive the sympathetic bank with one sample of main bridge velocity and return
   * the mixed sympathetic acoustic output.
   */
  processSample(bridgeVelocity: number): number {
    const bv = validateFinite("bridge_velocity", bridgeVelocity);
    if (this.#strings.length === 0) {
      return 0.0;
    }
    const drive = flushDenormalUnchecked(this.#bridgeAdmittance * bv);
    let sum = 0.0;
    for (let idx = 0; idx < this.#strings.length; idx++) {
      const [, out] = this.#strings[idx].tickWithExcitation(drive);
      this.#energies[idx | 0] = flushDenormalUnchecked(
        0.995 * this.#energies[idx] + 0.005 * out * out,
      );
      sum += out;
    }
    return flushDenormalUnchecked(sum * this.#normScale * this.#outputGain);
  }

  /**
   * Drive the sympathetic bank with an input `Float64Array` of bridge velocities.
   *
   * Transactional: validates lengths, aliasing, and finite inputs, stages samples
   * with state rollback on error, and commits to `output` only on success.
   */
  renderBlock(bridgeVelocities: Float64Array, output: Float64Array): void {
    const out = validateMutableOutputBlock(output);
    const bv = validateInputBlockAgainstOutput("bridge_velocities", bridgeVelocities, out);
    renderStagedInto(
      out,
      () => this.clone(),
      (backup) => {
        this.#strings = backup.#strings;
        this.#energies.set(backup.#energies);
      },
      (i) => this.processSample(bv[i]),
    );
  }
}
