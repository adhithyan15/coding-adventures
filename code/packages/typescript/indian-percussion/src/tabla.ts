/**
 * Tabla physical model: loaded *syahi* *Dayan*, coupled Helmholtz *Bayan*, and compound strokes (`IND04`).
 */

import {
  clampScalar,
  modalBankModulateInPlace,
  modalBankSetWeightsInPlace,
  readOwn,
  renderBlockAtomic,
} from "./_internal.js";
import {
  InvalidInputError,
  centsToRatio,
  flushDenormal,
  safeFormatValue,
  safeSoftClip,
  validateConfigObject,
  validateFloat64Buffer,
  validateFrequencyHz,
  validateRangeFinite,
  validateSampleRate,
  validateSeed,
  validateUnit,
} from "./error.js";
import {
  HelmholtzCavity,
  ModalBank,
  StrikeExcitation,
  type ModeSpec,
} from "./modal.js";

/** Default *syahi*-loaded *Dayan* modal partials: harmonic series `1..5` + two *chaati* rim modes. */
const DAYAN_MODE_SPECS: readonly ModeSpec[] = Object.freeze([
  Object.freeze({ ratio: 1.0, gain: 1.0, decaySeconds: 0.38 }),
  Object.freeze({ ratio: 2.0, gain: 0.72, decaySeconds: 0.28 }),
  Object.freeze({ ratio: 3.0, gain: 0.32, decaySeconds: 0.13 }),
  Object.freeze({ ratio: 4.0, gain: 0.11, decaySeconds: 0.055 }),
  Object.freeze({ ratio: 5.0, gain: 0.04, decaySeconds: 0.028 }),
  Object.freeze({ ratio: 1.59, gain: 0.13, decaySeconds: 0.032 }),
  Object.freeze({ ratio: 2.92, gain: 0.06, decaySeconds: 0.02 }),
]);

/** *Bayan* bass kettle membrane modal cluster (off-center *syahi* loading). */
const BAYAN_MODE_SPECS: readonly ModeSpec[] = Object.freeze([
  Object.freeze({ ratio: 1.0, gain: 1.6, decaySeconds: 0.52 }),
  Object.freeze({ ratio: 1.58, gain: 0.28, decaySeconds: 0.18 }),
  Object.freeze({ ratio: 2.0, gain: 0.18, decaySeconds: 0.12 }),
  Object.freeze({ ratio: 2.68, gain: 0.06, decaySeconds: 0.045 }),
  Object.freeze({ ratio: 3.45, gain: 0.03, decaySeconds: 0.022 }),
]);

/** Strokes for the *Dayan* (treble tabla drum). */
export const DayanStroke = Object.freeze({
  Na: "Na",
  Ta: "Ta",
  Tin: "Tin",
  Tun: "Tun",
  Te: "Te",
  Ti: "Ti",
  Re: "Re",
} as const);

export type DayanStroke = (typeof DayanStroke)[keyof typeof DayanStroke];

const VALID_DAYAN_STROKES = new Set<string>(Object.values(DayanStroke));

/** Strokes for the *Bayan* (bass kettle tabla drum). */
export const BayanStroke = Object.freeze({
  Ge: "Ge",
  Ghe: "Ghe",
  Ke: "Ke",
  Ka: "Ka",
  Kat: "Kat",
} as const);

export type BayanStroke = (typeof BayanStroke)[keyof typeof BayanStroke];

const VALID_BAYAN_STROKES = new Set<string>(Object.values(BayanStroke));

/** Discriminator kinds for `TablaStroke`. */
export const TablaStrokeKind = Object.freeze({
  Dayan: "Dayan",
  Bayan: "Bayan",
  Dha: "Dha",
  Dhin: "Dhin",
  Tit: "Tit",
  Tirakit: "Tirakit",
} as const);

export type TablaStrokeKind = (typeof TablaStrokeKind)[keyof typeof TablaStrokeKind];

/** Combined *Tabla* strokes spanning single-hand and compound *bols*. */
export type TablaStroke =
  | { readonly kind: "Dayan"; readonly stroke: DayanStroke }
  | { readonly kind: "Bayan"; readonly stroke: BayanStroke }
  | { readonly kind: "Dha" }
  | { readonly kind: "Dhin" }
  | { readonly kind: "Tit" }
  | { readonly kind: "Tirakit" };

/** Frozen constructors and constants for `TablaStroke`. */
export const TablaStroke = Object.freeze({
  Dha: Object.freeze({ kind: "Dha" }) as TablaStroke,
  Dhin: Object.freeze({ kind: "Dhin" }) as TablaStroke,
  Tit: Object.freeze({ kind: "Tit" }) as TablaStroke,
  Tirakit: Object.freeze({ kind: "Tirakit" }) as TablaStroke,
  dayan(stroke: DayanStroke): TablaStroke {
    if (typeof stroke !== "string" || !VALID_DAYAN_STROKES.has(stroke)) {
      throw new InvalidInputError(`invalid DayanStroke: ${safeFormatValue(stroke)}`);
    }
    return Object.freeze({ kind: "Dayan", stroke });
  },
  bayan(stroke: BayanStroke): TablaStroke {
    if (typeof stroke !== "string" || !VALID_BAYAN_STROKES.has(stroke)) {
      throw new InvalidInputError(`invalid BayanStroke: ${safeFormatValue(stroke)}`);
    }
    return Object.freeze({ kind: "Bayan", stroke });
  },
});

/** Configuration for the *Dayan* (right-hand loaded *syahi* treble tabla). */
export interface DayanConfig {
  fundamentalHz: number;
  /** Harmonic *syahi* overtone weighting in `[0.0, 1.0]`. */
  syahiHarmonics: number;
  /** Overall membrane damping in `[0.0, 1.0]`. */
  damping: number;
  seed: bigint | number;
}

/** Canonical validated `DayanConfig` with `bigint` seed. */
export interface ValidatedDayanConfig {
  readonly fundamentalHz: number;
  readonly syahiHarmonics: number;
  readonly damping: number;
  readonly seed: bigint;
}

/** Return a fresh default `DayanConfig`. */
export function defaultDayanConfig(): DayanConfig {
  return {
    fundamentalHz: 293.66, // D4
    syahiHarmonics: 0.85,
    damping: 0.25,
    seed: 0x1d04_0001n,
  };
}

/** Validate and canonicalize a `DayanConfig` against `sampleRateHz`. */
export function validateDayanConfig(
  sampleRateHz: number,
  rawConfig: unknown,
): ValidatedDayanConfig {
  const sr = validateSampleRate(sampleRateHz);
  validateConfigObject("DayanConfig", rawConfig);
  const cfg = rawConfig as object;
  const fundamentalHz = validateFrequencyHz(
    "dayan.fundamental_hz",
    readOwn(cfg, "fundamentalHz"),
    sr,
  );
  const syahiHarmonics = validateUnit("dayan.syahi_harmonics", readOwn(cfg, "syahiHarmonics"));
  const damping = validateUnit("dayan.damping", readOwn(cfg, "damping"));
  const seed = validateSeed("dayan.seed", readOwn(cfg, "seed"));
  return Object.freeze({
    fundamentalHz,
    syahiHarmonics,
    damping,
    seed,
  });
}

/** Configuration for the *Bayan* (left-hand kettle bass tabla with Helmholtz cavity). */
export interface BayanConfig {
  fundamentalHz: number;
  cavityHz: number;
  cavityCoupling: number;
  /** Continuous heel-pressure pitch-bend / *meend* modulation in `[0.0, 1.0]`. */
  heelPressure: number;
  damping: number;
  seed: bigint | number;
}

/** Canonical validated `BayanConfig` with `bigint` seed. */
export interface ValidatedBayanConfig {
  readonly fundamentalHz: number;
  readonly cavityHz: number;
  readonly cavityCoupling: number;
  readonly heelPressure: number;
  readonly damping: number;
  readonly seed: bigint;
}

/** Return a fresh default `BayanConfig`. */
export function defaultBayanConfig(): BayanConfig {
  return {
    fundamentalHz: 82.41, // E2 deep warm kettle bass
    cavityHz: 96.0,
    cavityCoupling: 0.55,
    heelPressure: 0.25,
    damping: 0.18,
    seed: 0x1d04_0002n,
  };
}

/** Validate and canonicalize a `BayanConfig` against `sampleRateHz`. */
export function validateBayanConfig(
  sampleRateHz: number,
  rawConfig: unknown,
): ValidatedBayanConfig {
  const sr = validateSampleRate(sampleRateHz);
  validateConfigObject("BayanConfig", rawConfig);
  const cfg = rawConfig as object;
  const fundamentalHz = validateFrequencyHz(
    "bayan.fundamental_hz",
    readOwn(cfg, "fundamentalHz"),
    sr,
  );
  const cavityHz = validateFrequencyHz("bayan.cavity_hz", readOwn(cfg, "cavityHz"), sr);
  const cavityCoupling = validateRangeFinite(
    "bayan.cavity_coupling",
    readOwn(cfg, "cavityCoupling"),
    -0.98,
    0.98,
  );
  const heelPressure = validateUnit("bayan.heel_pressure", readOwn(cfg, "heelPressure"));
  const damping = validateUnit("bayan.damping", readOwn(cfg, "damping"));
  const seed = validateSeed("bayan.seed", readOwn(cfg, "seed"));
  return Object.freeze({
    fundamentalHz,
    cavityHz,
    cavityCoupling,
    heelPressure,
    damping,
    seed,
  });
}

/** Configuration for a paired *Tabla* (*Dayan* + *Bayan*). */
export interface TablaConfig {
  dayan: DayanConfig;
  bayan: BayanConfig;
  dayanLevel: number;
  bayanLevel: number;
}

/** Canonical validated `TablaConfig`. */
export interface ValidatedTablaConfig {
  readonly dayan: ValidatedDayanConfig;
  readonly bayan: ValidatedBayanConfig;
  readonly dayanLevel: number;
  readonly bayanLevel: number;
}

/** Return a fresh default `TablaConfig`. */
export function defaultTablaConfig(): TablaConfig {
  return {
    dayan: defaultDayanConfig(),
    bayan: defaultBayanConfig(),
    dayanLevel: 0.72,
    bayanLevel: 1.25,
  };
}

/** Validate and canonicalize a `TablaConfig` against `sampleRateHz`. */
export function validateTablaConfig(
  sampleRateHz: number,
  rawConfig: unknown,
): ValidatedTablaConfig {
  const sr = validateSampleRate(sampleRateHz);
  validateConfigObject("TablaConfig", rawConfig);
  const cfg = rawConfig as object;
  const dayan = validateDayanConfig(sr, readOwn(cfg, "dayan"));
  const bayan = validateBayanConfig(sr, readOwn(cfg, "bayan"));
  const dayanLevel = validateRangeFinite("tabla.dayan_level", readOwn(cfg, "dayanLevel"), 0.0, 2.0);
  const bayanLevel = validateRangeFinite("tabla.bayan_level", readOwn(cfg, "bayanLevel"), 0.0, 2.0);
  return Object.freeze({
    dayan,
    bayan,
    dayanLevel,
    bayanLevel,
  });
}

interface DayanStrokeSpec {
  readonly computeWeights: (h: number) => readonly number[];
  readonly strokeDecay: number;
  readonly pulseMs: number;
  readonly noiseAmp: number;
  readonly noiseMs: number;
  readonly bendStartCents: number;
  readonly bendEndCents: number;
  readonly bendMs: number;
}

const DAYAN_STROKE_TABLE: ReadonlyMap<DayanStroke, DayanStrokeSpec> = new Map<
  DayanStroke,
  DayanStrokeSpec
>([
  [
    DayanStroke.Na,
    {
      computeWeights: (h) => [0.48, 1.05 * h + 0.15, 0.5 * h, 0.18 * h, 0.07 * h, 0.2, 0.1],
      strokeDecay: 0.85,
      pulseMs: 2.4,
      noiseAmp: 0.16,
      noiseMs: 5.0,
      bendStartCents: 35.0,
      bendEndCents: 0.0,
      bendMs: 18.0,
    },
  ],
  [
    DayanStroke.Ta,
    {
      computeWeights: (h) => [0.48, 1.05 * h + 0.15, 0.5 * h, 0.18 * h, 0.07 * h, 0.2, 0.1],
      strokeDecay: 0.85,
      pulseMs: 2.4,
      noiseAmp: 0.16,
      noiseMs: 5.0,
      bendStartCents: 35.0,
      bendEndCents: 0.0,
      bendMs: 18.0,
    },
  ],
  [
    DayanStroke.Tin,
    {
      computeWeights: (h) => [0.95, 1.05 * h + 0.1, 0.68 * h, 0.35 * h, 0.18 * h, 0.25, 0.14],
      strokeDecay: 1.25,
      pulseMs: 3.0,
      noiseAmp: 0.11,
      noiseMs: 7.0,
      bendStartCents: 35.0,
      bendEndCents: 0.0,
      bendMs: 18.0,
    },
  ],
  [
    DayanStroke.Tun,
    {
      computeWeights: (h) => [1.3, 0.45 * h, 0.22 * h, 0.1 * h, 0.05 * h, 0.12, 0.06],
      strokeDecay: 1.45,
      pulseMs: 3.2,
      noiseAmp: 0.08,
      noiseMs: 6.0,
      bendStartCents: 0.0,
      bendEndCents: 0.0,
      bendMs: 20.0,
    },
  ],
  [
    DayanStroke.Te,
    {
      computeWeights: () => [0.32, 0.22, 0.14, 0.08, 0.04, 0.62, 0.48],
      strokeDecay: 0.14,
      pulseMs: 1.1,
      noiseAmp: 0.55,
      noiseMs: 3.5,
      bendStartCents: 0.0,
      bendEndCents: 0.0,
      bendMs: 20.0,
    },
  ],
  [
    DayanStroke.Ti,
    {
      computeWeights: () => [0.32, 0.22, 0.14, 0.08, 0.04, 0.62, 0.48],
      strokeDecay: 0.14,
      pulseMs: 1.1,
      noiseAmp: 0.55,
      noiseMs: 3.5,
      bendStartCents: 0.0,
      bendEndCents: 0.0,
      bendMs: 20.0,
    },
  ],
  [
    DayanStroke.Re,
    {
      computeWeights: () => [0.26, 0.28, 0.16, 0.09, 0.05, 0.5, 0.38],
      strokeDecay: 0.18,
      pulseMs: 1.2,
      noiseAmp: 0.48,
      noiseMs: 3.8,
      bendStartCents: 0.0,
      bendEndCents: 0.0,
      bendMs: 20.0,
    },
  ],
]);

/**
 * Synthesizes the *Dayan* (loaded *syahi* harmonic-series modal membrane).
 */
export class Dayan {
  readonly #config: ValidatedDayanConfig;
  #bank: ModalBank;
  #excitation: StrikeExcitation;
  #strokeDecayScale: number;
  #lastBendCents: number;
  #bendDirty: boolean;

  constructor(sampleRateHz: number, config: DayanConfig = defaultDayanConfig()) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validateDayanConfig(sr, config);
    const bank = ModalBank.fromSpecs(sr, cfg.fundamentalHz, DAYAN_MODE_SPECS);
    const excitation = new StrikeExcitation(sr, cfg.seed);
    excitation.setNoiseCutoffHz(2_200.0);

    this.#config = cfg;
    this.#bank = bank;
    this.#excitation = excitation;
    this.#strokeDecayScale = 1.0;
    this.#lastBendCents = 0.0;
    this.#bendDirty = false;
  }

  /** Configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#bank.sampleRateHz;
  }

  /** Frozen validated configuration snapshot. */
  get config(): ValidatedDayanConfig {
    return this.#config;
  }

  /** Trigger a *Dayan* stroke atomically (validates all inputs before mutating state). */
  trigger(stroke: DayanStroke, velocity: number): void {
    const spec = typeof stroke === "string" ? DAYAN_STROKE_TABLE.get(stroke) : undefined;
    if (spec === undefined) {
      throw new InvalidInputError(`invalid DayanStroke: ${safeFormatValue(stroke)}`);
    }
    const vel = validateUnit("velocity", velocity);
    const dampFactor = 1.15 - 0.7 * this.#config.damping;
    const rawWeights = spec.computeWeights(this.#config.syahiHarmonics);
    const decayScale = clampScalar(spec.strokeDecay * dampFactor, 0.02, 8.0);

    const nextBank = this.#bank.clone();
    modalBankSetWeightsInPlace.get(nextBank)!(rawWeights, decayScale);
    const nextExc = this.#excitation.clone();
    nextExc.trigger(
      vel,
      spec.pulseMs,
      spec.noiseAmp,
      spec.noiseMs,
      spec.bendStartCents,
      spec.bendEndCents,
      spec.bendMs,
    );

    this.#bank = nextBank;
    this.#excitation = nextExc;
    this.#strokeDecayScale = decayScale;
    this.#bendDirty = true;
  }

  /** Reset modal and excitation state to silence. */
  reset(): void {
    this.#bank.reset();
    this.#excitation.reset();
    this.#strokeDecayScale = 1.0;
    this.#lastBendCents = 0.0;
    this.#bendDirty = false;
  }

  /** Deep-clone this *Dayan* preserving exact modal and excitation state. */
  clone(): Dayan {
    const copy = new Dayan(this.#bank.sampleRateHz, this.#config);
    copy.#bank = this.#bank.clone();
    copy.#excitation = this.#excitation.clone();
    copy.#strokeDecayScale = this.#strokeDecayScale;
    copy.#lastBendCents = this.#lastBendCents;
    copy.#bendDirty = this.#bendDirty;
    return copy;
  }

  /** Maximum active modal pole radius (`< 1.0`). */
  maxPoleRadius(): number {
    return this.#bank.maxPoleRadius();
  }

  /** Advance by one sample. */
  processSample(): number {
    const [drive, contourCents] = this.#excitation.nextStep();
    const targetCents = flushDenormal(clampScalar(contourCents, -1200.0, 1200.0));
    if (this.#bendDirty || Math.abs(targetCents - this.#lastBendCents) > 0.25) {
      const ratio = centsToRatio(targetCents);
      modalBankModulateInPlace.get(this.#bank)!(ratio, this.#strokeDecayScale);
      this.#lastBendCents = targetCents;
      this.#bendDirty = false;
    }
    const out = this.#bank.processSample(drive);
    return safeSoftClip(out * 0.72);
  }

  /** Fill `output` (`Float64Array`, length `<= MAX_BLOCK_SAMPLES`) atomically. */
  renderBlock(output: Float64Array): void {
    renderBlockAtomic(
      () => this.clone(),
      (staged) => {
        this.#bank = staged.#bank;
        this.#excitation = staged.#excitation;
        this.#strokeDecayScale = staged.#strokeDecayScale;
        this.#lastBendCents = staged.#lastBendCents;
        this.#bendDirty = staged.#bendDirty;
      },
      output,
      validateFloat64Buffer,
    );
  }
}

interface BayanStrokeSpec {
  readonly weights: readonly number[];
  readonly strokeDecay: number;
  readonly pulseMs: number;
  readonly noiseAmp: number;
  readonly noiseMs: number;
  readonly bendRange: () => readonly [number, number, number];
}

const BAYAN_STROKE_TABLE: ReadonlyMap<BayanStroke, BayanStrokeSpec> = new Map<
  BayanStroke,
  BayanStrokeSpec
>([
  [
    BayanStroke.Ge,
    {
      weights: [1.2, 0.52, 0.45, 0.2, 0.1],
      strokeDecay: 1.15,
      pulseMs: 8.0,
      noiseAmp: 0.08,
      noiseMs: 7.0,
      bendRange: () => [-110.0, 170.0, 140.0],
    },
  ],
  [
    BayanStroke.Ghe,
    {
      weights: [1.35, 0.62, 0.52, 0.25, 0.14],
      strokeDecay: 1.28,
      pulseMs: 8.8,
      noiseAmp: 0.1,
      noiseMs: 8.0,
      bendRange: () => [-110.0, 170.0, 140.0],
    },
  ],
  [
    BayanStroke.Ke,
    {
      weights: [0.24, 0.18, 0.16, 0.42, 0.35],
      strokeDecay: 0.12,
      pulseMs: 1.6,
      noiseAmp: 0.65,
      noiseMs: 5.0,
      bendRange: () => [0.0, 0.0, 15.0],
    },
  ],
  [
    BayanStroke.Ka,
    {
      weights: [0.24, 0.18, 0.16, 0.42, 0.35],
      strokeDecay: 0.12,
      pulseMs: 1.6,
      noiseAmp: 0.65,
      noiseMs: 5.0,
      bendRange: () => [0.0, 0.0, 15.0],
    },
  ],
  [
    BayanStroke.Kat,
    {
      weights: [0.3, 0.36, 0.28, 0.55, 0.42],
      strokeDecay: 0.2,
      pulseMs: 1.4,
      noiseAmp: 0.58,
      noiseMs: 4.5,
      bendRange: () => [60.0, 0.0, 25.0],
    },
  ],
]);

/**
 * Synthesizes the *Bayan* (bass kettle membrane + Helmholtz cavity + heel-pressure *meend*).
 */
export class Bayan {
  #config: ValidatedBayanConfig;
  #bank: ModalBank;
  #cavity: HelmholtzCavity;
  #excitation: StrikeExcitation;
  #strokeDecayScale: number;
  #lastBendCents: number;
  #bendDirty: boolean;

  constructor(sampleRateHz: number, config: BayanConfig = defaultBayanConfig()) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validateBayanConfig(sr, config);
    const bank = ModalBank.fromSpecs(sr, cfg.fundamentalHz, BAYAN_MODE_SPECS);
    const cavity = new HelmholtzCavity(sr, cfg.cavityHz, 0.42, cfg.cavityCoupling, 0.65);
    const excitation = new StrikeExcitation(sr, cfg.seed);
    excitation.setNoiseCutoffHz(700.0);

    this.#config = cfg;
    this.#bank = bank;
    this.#cavity = cavity;
    this.#excitation = excitation;
    this.#strokeDecayScale = 1.0;
    this.#lastBendCents = 0.0;
    this.#bendDirty = false;
  }

  /** Configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#bank.sampleRateHz;
  }

  /** Frozen validated configuration snapshot. */
  get config(): ValidatedBayanConfig {
    return this.#config;
  }

  /** Update continuous heel-pressure pitch-bend / *meend* modulation (`[0.0, 1.0]`). */
  setHeelPressure(heelPressure: number): void {
    const p = validateUnit("bayan.heel_pressure", heelPressure);
    this.#config = Object.freeze({
      ...this.#config,
      heelPressure: p,
    });
    this.#bendDirty = true;
  }

  /** Trigger a *Bayan* stroke atomically. */
  trigger(stroke: BayanStroke, velocity: number): void {
    const spec = typeof stroke === "string" ? BAYAN_STROKE_TABLE.get(stroke) : undefined;
    if (spec === undefined) {
      throw new InvalidInputError(`invalid BayanStroke: ${safeFormatValue(stroke)}`);
    }
    const vel = validateUnit("velocity", velocity);
    const dampFactor = 1.15 - 0.65 * this.#config.damping;
    const [bStart, bEnd, bMs] = spec.bendRange();
    const decayScale = clampScalar(spec.strokeDecay * dampFactor, 0.02, 8.0);

    const nextBank = this.#bank.clone();
    modalBankSetWeightsInPlace.get(nextBank)!(spec.weights, decayScale);
    const nextExc = this.#excitation.clone();
    nextExc.trigger(vel, spec.pulseMs, spec.noiseAmp, spec.noiseMs, bStart, bEnd, bMs);

    this.#bank = nextBank;
    this.#excitation = nextExc;
    this.#strokeDecayScale = decayScale;
    this.#bendDirty = true;
  }

  /** Reset membrane, Helmholtz cavity, and excitation state to silence. */
  reset(): void {
    this.#bank.reset();
    this.#cavity.reset();
    this.#excitation.reset();
    this.#strokeDecayScale = 1.0;
    this.#lastBendCents = 0.0;
    this.#bendDirty = false;
  }

  /** Deep-clone this *Bayan* preserving exact modal, cavity, and excitation state. */
  clone(): Bayan {
    const copy = new Bayan(this.#bank.sampleRateHz, this.#config);
    copy.#bank = this.#bank.clone();
    copy.#cavity = this.#cavity.clone();
    copy.#excitation = this.#excitation.clone();
    copy.#strokeDecayScale = this.#strokeDecayScale;
    copy.#lastBendCents = this.#lastBendCents;
    copy.#bendDirty = this.#bendDirty;
    return copy;
  }

  /** Maximum active pole radius across membrane and Helmholtz cavity (`< 1.0`). */
  maxPoleRadius(): number {
    return Math.max(this.#bank.maxPoleRadius(), this.#cavity.poleRadius);
  }

  /** Advance by one sample. */
  processSample(): number {
    const [drive, contourCents] = this.#excitation.nextStep();
    const heelCents = this.#config.heelPressure * 260.0;
    const targetCents = flushDenormal(
      clampScalar(contourCents + heelCents, -1200.0, 1200.0),
    );
    if (this.#bendDirty || Math.abs(targetCents - this.#lastBendCents) > 0.25) {
      const ratio = centsToRatio(targetCents);
      modalBankModulateInPlace.get(this.#bank)!(ratio, this.#strokeDecayScale);
      this.#cavity.modulate(Math.sqrt(ratio), 1.0);
      this.#lastBendCents = targetCents;
      this.#bendDirty = false;
    }
    const mem = this.#bank.processSampleCoupled(drive, this.#cavity.membraneFeedback());
    const cav = this.#cavity.processSample(mem);
    return safeSoftClip((mem + cav) * 0.92);
  }

  /** Fill `output` (`Float64Array`, length `<= MAX_BLOCK_SAMPLES`) atomically. */
  renderBlock(output: Float64Array): void {
    renderBlockAtomic(
      () => this.clone(),
      (staged) => {
        this.#config = staged.#config;
        this.#bank = staged.#bank;
        this.#cavity = staged.#cavity;
        this.#excitation = staged.#excitation;
        this.#strokeDecayScale = staged.#strokeDecayScale;
        this.#lastBendCents = staged.#lastBendCents;
        this.#bendDirty = staged.#bendDirty;
      },
      output,
      validateFloat64Buffer,
    );
  }
}

interface MicroTap {
  remainingSamples: number;
  stroke: TablaStroke;
  velocity: number;
  active: boolean;
}

function makeIdleMicroTap(): MicroTap {
  return {
    remainingSamples: 0,
    stroke: TablaStroke.dayan(DayanStroke.Re),
    velocity: 0.0,
    active: false,
  };
}

function validateTablaStroke(raw: unknown): TablaStroke {
  validateConfigObject("TablaStroke", raw);
  const obj = raw as object;
  const kind = readOwn(obj, "kind");
  if (kind === TablaStrokeKind.Dayan) {
    return TablaStroke.dayan(readOwn(obj, "stroke") as DayanStroke);
  }
  if (kind === TablaStrokeKind.Bayan) {
    return TablaStroke.bayan(readOwn(obj, "stroke") as BayanStroke);
  }
  if (kind === TablaStrokeKind.Dha) return TablaStroke.Dha;
  if (kind === TablaStrokeKind.Dhin) return TablaStroke.Dhin;
  if (kind === TablaStrokeKind.Tit) return TablaStroke.Tit;
  if (kind === TablaStrokeKind.Tirakit) return TablaStroke.Tirakit;
  throw new InvalidInputError(`invalid TablaStroke kind: ${safeFormatValue(kind)}`);
}

/**
 * Complete *Tabla* pair combining *Dayan* and *Bayan* with compound strokes.
 */
export class Tabla {
  readonly #sampleRateHz: number;
  #dayan: Dayan;
  #bayan: Bayan;
  readonly #dayanLevel: number;
  readonly #bayanLevel: number;
  #microTaps: MicroTap[];

  constructor(sampleRateHz: number, config: TablaConfig = defaultTablaConfig()) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validateTablaConfig(sr, config);
    const dayan = new Dayan(sr, cfg.dayan);
    const bayan = new Bayan(sr, cfg.bayan);

    this.#sampleRateHz = sr;
    this.#dayan = dayan;
    this.#bayan = bayan;
    this.#dayanLevel = cfg.dayanLevel;
    this.#bayanLevel = cfg.bayanLevel;
    this.#microTaps = [makeIdleMicroTap(), makeIdleMicroTap(), makeIdleMicroTap(), makeIdleMicroTap()];
  }

  /** Configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Adjust *Bayan* heel pressure (`[0.0, 1.0]`). */
  setHeelPressure(heelPressure: number): void {
    this.#bayan.setHeelPressure(heelPressure);
  }

  /** Trigger a *Tabla* stroke atomically (including compound *bols* `Dha`, `Dhin`, `Tit`, `Tirakit`). */
  trigger(stroke: TablaStroke, velocity: number): void {
    const validStroke = validateTablaStroke(stroke);
    const vel = validateUnit("velocity", velocity);
    const nextDayan = this.#dayan.clone();
    const nextBayan = this.#bayan.clone();
    const nextTaps: MicroTap[] = [
      makeIdleMicroTap(),
      makeIdleMicroTap(),
      makeIdleMicroTap(),
      makeIdleMicroTap(),
    ];

    if (validStroke.kind === "Dayan") {
      nextDayan.trigger(validStroke.stroke, vel);
    } else if (validStroke.kind === "Bayan") {
      nextBayan.trigger(validStroke.stroke, vel);
    } else if (validStroke.kind === "Dha") {
      nextDayan.trigger(DayanStroke.Na, vel);
      nextBayan.trigger(BayanStroke.Ge, vel);
    } else if (validStroke.kind === "Dhin") {
      nextDayan.trigger(DayanStroke.Tin, vel);
      nextBayan.trigger(BayanStroke.Ge, vel);
    } else if (validStroke.kind === "Tit") {
      nextDayan.trigger(DayanStroke.Te, vel);
      const delay = Math.max(Math.round(0.045 * this.#sampleRateHz), 1);
      nextTaps[0] = {
        remainingSamples: delay,
        stroke: TablaStroke.dayan(DayanStroke.Re),
        velocity: vel * 0.82,
        active: true,
      };
    } else {
      nextDayan.trigger(DayanStroke.Ti, vel);
      const step = Math.max(Math.round(0.032 * this.#sampleRateHz), 1);
      nextTaps[0] = {
        remainingSamples: step,
        stroke: TablaStroke.dayan(DayanStroke.Re),
        velocity: vel * 0.8,
        active: true,
      };
      nextTaps[1] = {
        remainingSamples: step * 2,
        stroke: TablaStroke.bayan(BayanStroke.Ke),
        velocity: vel * 0.85,
        active: true,
      };
      nextTaps[2] = {
        remainingSamples: step * 3,
        stroke: TablaStroke.dayan(DayanStroke.Ta),
        velocity: vel * 0.9,
        active: true,
      };
    }

    this.#dayan = nextDayan;
    this.#bayan = nextBayan;
    this.#microTaps = nextTaps;
  }

  /** Reset both heads and pending micro-taps to silence. */
  reset(): void {
    this.#dayan.reset();
    this.#bayan.reset();
    this.#microTaps = [makeIdleMicroTap(), makeIdleMicroTap(), makeIdleMicroTap(), makeIdleMicroTap()];
  }

  /** Deep-clone this *Tabla* preserving both heads and pending micro-tap ornament queue. */
  clone(): Tabla {
    const copy = new Tabla(this.#sampleRateHz, {
      dayan: this.#dayan.config,
      bayan: this.#bayan.config,
      dayanLevel: this.#dayanLevel,
      bayanLevel: this.#bayanLevel,
    });
    copy.#dayan = this.#dayan.clone();
    copy.#bayan = this.#bayan.clone();
    copy.#microTaps = this.#microTaps.map((t) => ({ ...t }));
    return copy;
  }

  /** Maximum pole radius across *Dayan* and *Bayan* (`< 1.0`). */
  maxPoleRadius(): number {
    return Math.max(this.#dayan.maxPoleRadius(), this.#bayan.maxPoleRadius());
  }

  /** Advance by one sample. */
  processSample(): number {
    for (let i = 0; i < this.#microTaps.length; i++) {
      const tap = this.#microTaps[i];
      if (tap.active) {
        if (tap.remainingSamples <= 1) {
          tap.active = false;
          if (tap.stroke.kind === "Dayan") {
            this.#dayan.trigger(tap.stroke.stroke, tap.velocity);
          } else if (tap.stroke.kind === "Bayan") {
            this.#bayan.trigger(tap.stroke.stroke, tap.velocity);
          }
        } else {
          tap.remainingSamples -= 1;
        }
      }
    }
    const d = this.#dayan.processSample();
    const b = this.#bayan.processSample();
    return safeSoftClip(d * this.#dayanLevel + b * this.#bayanLevel);
  }

  /** Fill `output` (`Float64Array`, length `<= MAX_BLOCK_SAMPLES`) atomically. */
  renderBlock(output: Float64Array): void {
    renderBlockAtomic(
      () => this.clone(),
      (staged) => {
        this.#dayan = staged.#dayan;
        this.#bayan = staged.#bayan;
        this.#microTaps = staged.#microTaps;
      },
      output,
      validateFloat64Buffer,
    );
  }
}
