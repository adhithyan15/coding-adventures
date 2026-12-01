/**
 * Tanpura continuous drone synthesizer (`IND02`).
 *
 * Supports 4-string (*Pa-Sa-Sa-Sa*, *Ma-Sa-Sa-Sa*, *Ni-Sa-Sa-Sa*), 5-string, and
 * custom tunings up to `MAX_STRINGS` (`32`). A sample-accurate cyclic pluck scheduler
 * triggers strings sequentially at `pluckIntervalSeconds`.
 */

import {
  clampStringFreqHz,
  flushDenormalUnchecked,
  readOwn,
  renderStagedInto,
  validateBoolean,
  validateConfigObject,
  validateMutableOutputBlock,
  validateNumberArray,
  validateSeed,
} from "./_internal.js";
import {
  InvalidInputError,
  MAX_CONTROL_SECONDS,
  MAX_STRING_FREQ_HZ,
  MIN_STRING_FREQ_HZ,
  SplitMix64,
  safeFormatValue,
  validateFreqHz,
  validateFrequency,
  validateRange,
  validateSampleRate,
  validateStringCount,
  validateUnitInterval,
} from "./error.js";
import { ModalBodyResonator } from "./instruments.js";
import {
  type JawariConfig,
  tanpuraJawariConfig,
  validateJawariConfig,
} from "./jawari.js";
import { PluckedString } from "./waveguide.js";

/** Traditional Tanpura tuning kind discriminant. */
export const TanpuraTuningKind = Object.freeze({
  PaSaSaSa: "PaSaSaSa",
  MaSaSaSa: "MaSaSaSa",
  NiSaSaSa: "NiSaSaSa",
  FiveStringPaSaSaSa: "FiveStringPaSaSaSa",
  Custom: "Custom",
} as const);

export type TanpuraTuningKind = (typeof TanpuraTuningKind)[keyof typeof TanpuraTuningKind];

/** Traditional Tanpura tuning schemes relative to tonic `saHz`. */
export type TanpuraTuning =
  | { readonly kind: typeof TanpuraTuningKind.PaSaSaSa }
  | { readonly kind: typeof TanpuraTuningKind.MaSaSaSa }
  | { readonly kind: typeof TanpuraTuningKind.NiSaSaSa }
  | { readonly kind: typeof TanpuraTuningKind.FiveStringPaSaSaSa }
  | { readonly kind: typeof TanpuraTuningKind.Custom; readonly frequenciesHz: number[] };

/** Frozen helpers for constructing `TanpuraTuning` values. */
export const TanpuraTunings = Object.freeze({
  PaSaSaSa: Object.freeze({ kind: TanpuraTuningKind.PaSaSaSa }) as TanpuraTuning,
  MaSaSaSa: Object.freeze({ kind: TanpuraTuningKind.MaSaSaSa }) as TanpuraTuning,
  NiSaSaSa: Object.freeze({ kind: TanpuraTuningKind.NiSaSaSa }) as TanpuraTuning,
  FiveStringPaSaSaSa: Object.freeze({
    kind: TanpuraTuningKind.FiveStringPaSaSaSa,
  }) as TanpuraTuning,
  custom(frequenciesHz: number[]): TanpuraTuning {
    const validated = validateNumberArray("tanpura_string_freq_hz", frequenciesHz).map((f) =>
      validateFreqHz("tanpura_string_freq_hz", f),
    );
    return Object.freeze({
      kind: TanpuraTuningKind.Custom,
      frequenciesHz: validated,
    });
  },
});

const TANPURA_RATIO_TABLE: ReadonlyMap<string, readonly number[]> = new Map([
  [TanpuraTuningKind.PaSaSaSa, [0.75, 1.0, 1.0, 0.5]],
  [TanpuraTuningKind.MaSaSaSa, [2.0 / 3.0, 1.0, 1.0, 0.5]],
  [TanpuraTuningKind.NiSaSaSa, [15.0 / 16.0, 1.0, 1.0, 0.5]],
  [TanpuraTuningKind.FiveStringPaSaSaSa, [0.75, 1.0, 1.0, 15.0 / 16.0, 0.5]],
]);

/** Resolve string fundamental frequencies in Hz for tonic `saHz`. */
export function resolveTanpuraFrequencies(tuning: TanpuraTuning, saHz: number): number[] {
  const sa = validateFreqHz("sa_hz", saHz);
  const t = validateConfigObject("TanpuraTuning", tuning);
  const kind = readOwn(t, "kind");
  if (typeof kind !== "string") {
    throw new InvalidInputError(`invalid TanpuraTuning kind: ${safeFormatValue(kind)}`);
  }
  if (kind === TanpuraTuningKind.Custom) {
    return validateNumberArray("tanpura_string_freq_hz", readOwn(t, "frequenciesHz")).map((f) =>
      validateFreqHz("tanpura_string_freq_hz", f),
    );
  }
  const ratios = TANPURA_RATIO_TABLE.get(kind);
  if (ratios === undefined) {
    throw new InvalidInputError(`unknown TanpuraTuning kind: ${safeFormatValue(kind)}`);
  }
  return ratios.map((r) => clampStringFreqHz(sa * r));
}

/** Configuration for `TanpuraSynth`. */
export interface TanpuraConfig {
  /** Tonic *Madhya Sa* frequency in Hz (typically `110.0`–`220.0` Hz). */
  saHz: number;
  /** Drone string tuning preset or custom frequency list. */
  tuning: TanpuraTuning;
  /** Time interval between consecutive string plucks in seconds (`[0.05, 60.0]`). */
  pluckIntervalSeconds: number;
  /** Base pluck velocity in `[0.0, 1.0]`. */
  pluckVelocity: number;
  /** Curved *jawari* bridge + *jiva* cotton-thread configuration. */
  jawari: JawariConfig;
  /** Passive *tumbi* gourd resonance wet mix in `[0.0, 1.0]`. */
  bodyResonance: number;
  /** Deterministic PRNG seed (`bigint` or non-negative safe integer). */
  seed: bigint | number;
}

/** Create a default Tanpura configuration for tonic `saHz` and `tuning`. */
export function defaultTanpuraConfig(
  saHz: number = 130.81,
  tuning: TanpuraTuning = TanpuraTunings.PaSaSaSa,
): TanpuraConfig {
  const sa = validateFreqHz("sa_hz", saHz);
  validateConfigObject("TanpuraTuning", tuning);
  resolveTanpuraFrequencies(tuning, sa);
  return {
    saHz: sa,
    tuning,
    pluckIntervalSeconds: 0.70,
    pluckVelocity: 0.78,
    jawari: tanpuraJawariConfig(),
    bodyResonance: 0.40,
    seed: 0x7a4b_0001n,
  };
}

/**
 * Continuous-cycle Tanpura synthesizer with curved *jawari* bridge and *jiva* shimmer.
 */
export class TanpuraSynth {
  readonly #sampleRateHz: number;
  #strings: PluckedString[];
  #body: ModalBodyResonator;
  readonly #pluckIntervalSamples: number;
  #samplesUntilNextPluck: number;
  #nextStringIndex: number;
  readonly #pluckVelocity: number;
  #autoCycle: boolean;
  readonly #normScale: number;
  #rng: SplitMix64;

  /** Construct a validated `TanpuraSynth`. */
  constructor(sampleRateHz: number, config: TanpuraConfig = defaultTanpuraConfig()) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validateConfigObject("TanpuraConfig", config);
    const saHz = validateFrequency("sa_hz", readOwn(cfg, "saHz"), sr);
    const rawTuning = readOwn(cfg, "tuning");
    const freqs = resolveTanpuraFrequencies(rawTuning as TanpuraTuning, saHz);
    validateStringCount("tanpura_strings", freqs.length);
    for (let i = 0; i < freqs.length; i++) {
      validateFrequency("tanpura_string_freq_hz", freqs[i], sr);
    }

    const interval = validateRange(
      "pluck_interval_seconds",
      readOwn(cfg, "pluckIntervalSeconds"),
      0.05,
      MAX_CONTROL_SECONDS,
    );
    const vel = validateUnitInterval("pluck_velocity", readOwn(cfg, "pluckVelocity"));
    const jawari = validateJawariConfig(readOwn(cfg, "jawari"));
    const bodyRes = validateUnitInterval("body_resonance", readOwn(cfg, "bodyResonance"));
    const seedU64 = validateSeed(readOwn(cfg, "seed"));

    const maxFreq = Math.min(sr * 0.45, MAX_STRING_FREQ_HZ);
    const strings: PluckedString[] = [];
    for (let i = 0; i < freqs.length; i++) {
      const detuneRatio = freqs.length >= 4 && i === 2 ? 1.0007 : 1.0;
      const fEff = Math.max(MIN_STRING_FREQ_HZ, Math.min(maxFreq, freqs[i] * detuneRatio));
      const strSeed = seedU64 ^ BigInt.asUintN(64, (BigInt(i) + 1n) * 0x9e37_79b9n);
      strings.push(
        new PluckedString(
          sr,
          {
            freqHz: fEff,
            decay: 0.9986,
            damping: 0.14,
            pluckPos: 0.11,
            bendSmoothingSeconds: 0.0,
            jawari,
          },
          strSeed,
        ),
      );
    }

    const body = ModalBodyResonator.tanpuraTumbi(sr, bodyRes);
    const pluckIntervalSamples = Math.max(1, Math.round(interval * sr));
    const normScale = 1.0 / Math.sqrt(strings.length);

    this.#sampleRateHz = sr;
    this.#strings = strings;
    this.#body = body;
    this.#pluckIntervalSamples = pluckIntervalSamples;
    this.#samplesUntilNextPluck = 0;
    this.#nextStringIndex = 0;
    this.#pluckVelocity = vel;
    this.#autoCycle = true;
    this.#normScale = normScale;
    this.#rng = new SplitMix64(seedU64 ^ 0xcafe_baben);
  }

  /** Configured sample rate in Hz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Number of drone strings (`4`, `5`, or custom up to `MAX_STRINGS`). */
  get stringCount(): number {
    return this.#strings.length;
  }

  /** Index of the next string to be plucked in the cycle. */
  get nextStringIndex(): number {
    return this.#nextStringIndex;
  }

  /** Enable or disable the automatic cyclic pluck scheduler. */
  setAutoCycle(enabled: boolean): void {
    this.#autoCycle = validateBoolean("auto_cycle", enabled);
  }

  /** Trigger the next string in the drone cycle manually, returning the plucked index. */
  triggerNextPluck(): number {
    const idx = this.#nextStringIndex;
    const microVar = 0.92 + 0.08 * this.#rng.nextUnit();
    const vel = Math.max(0.0, Math.min(1.0, this.#pluckVelocity * microVar));
    this.#strings[idx].pluck(vel, null, 0.75);
    this.#nextStringIndex = (idx + 1) % this.#strings.length;
    return idx;
  }

  /** Sum of squared delay-line energies across all drone strings. */
  totalStringEnergy(): number {
    let sum = 0.0;
    for (let i = 0; i < this.#strings.length; i++) {
      sum += this.#strings[i].energy();
    }
    return flushDenormalUnchecked(sum);
  }

  /** Reset all strings, body resonator, and cyclic pluck scheduler. */
  reset(): void {
    for (let i = 0; i < this.#strings.length; i++) {
      this.#strings[i].reset();
    }
    this.#body.reset();
    this.#samplesUntilNextPluck = 0;
    this.#nextStringIndex = 0;
  }

  /** Render one Tanpura audio sample. */
  processSample(): number {
    if (this.#autoCycle) {
      if (this.#samplesUntilNextPluck === 0) {
        this.triggerNextPluck();
        this.#samplesUntilNextPluck = this.#pluckIntervalSamples;
      } else {
        this.#samplesUntilNextPluck -= 1;
      }
    }

    let sum = 0.0;
    for (let i = 0; i < this.#strings.length; i++) {
      sum += this.#strings[i].processSample();
    }
    const mix = sum * this.#normScale * 0.9;
    return flushDenormalUnchecked(Math.max(-1.0, Math.min(1.0, this.#body.processSample(mix))));
  }

  /** Render a block of Tanpura samples (`output.length <= MAX_BLOCK_SAMPLES`). */
  renderBlock(output: Float64Array): void {
    const out = validateMutableOutputBlock(output);
    renderStagedInto(
      out,
      () => ({
        strings: this.#strings.map((s) => s.clone()),
        body: this.#body.clone(),
        samplesUntilNextPluck: this.#samplesUntilNextPluck,
        nextStringIndex: this.#nextStringIndex,
        rng: this.#rng.clone(),
      }),
      (backup) => {
        this.#strings = backup.strings;
        this.#body = backup.body;
        this.#samplesUntilNextPluck = backup.samplesUntilNextPluck;
        this.#nextStringIndex = backup.nextStringIndex;
        this.#rng = backup.rng;
      },
      () => this.processSample(),
    );
  }
}
