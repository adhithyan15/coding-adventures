/**
 * Physical modal and Helmholtz cavity models for Mridangam, Pakhawaj, Ghatam, Kanjira, and Dholak (`IND04`).
 */

import {
  clampScalar,
  flushDenormalUnchecked,
  modalBankModulateInPlace,
  modalBankSetWeightsInPlace,
  readOwn,
  renderBlockAtomic,
} from "./_internal.js";
import {
  InvalidInputError,
  centsToRatio,
  safeFormatValue,
  safeSoftClip,
  validateConfigObject,
  validateCoupling,
  validateFloat64Buffer,
  validateFrequencyHz,
  validateSampleRate,
  validateSeed,
  validateUnit,
} from "./error.js";
import {
  HelmholtzCavity,
  ModalBank,
  SplitMix64,
  StrikeExcitation,
  type ModeSpec,
} from "./modal.js";

// ============================================================================
// Shared Modal Tables
// ============================================================================

/** *Soru* / *karanai*-loaded treble head (*valanthalai* / *dayan*) harmonic partials + *chapu* ring. */
const BARREL_TREBLE_SPECS: readonly ModeSpec[] = Object.freeze([
  Object.freeze({ ratio: 1.0, gain: 1.05, decaySeconds: 0.46 }),
  Object.freeze({ ratio: 2.0, gain: 0.9, decaySeconds: 0.38 }),
  Object.freeze({ ratio: 3.0, gain: 0.65, decaySeconds: 0.28 }),
  Object.freeze({ ratio: 4.0, gain: 0.42, decaySeconds: 0.2 }),
  Object.freeze({ ratio: 5.0, gain: 0.25, decaySeconds: 0.14 }),
  Object.freeze({ ratio: 1.52, gain: 0.48, decaySeconds: 0.3 }),
  Object.freeze({ ratio: 2.51, gain: 0.34, decaySeconds: 0.18 }),
]);

/** Flour / *atta*-loaded bass head (*thoppi* / *bayan*) deep pitch-drop modes. */
const BARREL_BASS_SPECS: readonly ModeSpec[] = Object.freeze([
  Object.freeze({ ratio: 1.0, gain: 1.25, decaySeconds: 0.6 }),
  Object.freeze({ ratio: 1.48, gain: 0.58, decaySeconds: 0.34 }),
  Object.freeze({ ratio: 2.02, gain: 0.46, decaySeconds: 0.25 }),
  Object.freeze({ ratio: 2.75, gain: 0.26, decaySeconds: 0.13 }),
  Object.freeze({ ratio: 3.6, gain: 0.15, decaySeconds: 0.08 }),
]);

/** Baked clay pot (*Ghatam*) ceramic shell modal partials (high-Q). */
const GHATAM_SHELL_SPECS: readonly ModeSpec[] = Object.freeze([
  Object.freeze({ ratio: 1.0, gain: 0.85, decaySeconds: 0.24 }),
  Object.freeze({ ratio: 2.76, gain: 0.95, decaySeconds: 0.2 }),
  Object.freeze({ ratio: 4.18, gain: 0.72, decaySeconds: 0.16 }),
  Object.freeze({ ratio: 5.92, gain: 0.55, decaySeconds: 0.12 }),
  Object.freeze({ ratio: 7.64, gain: 0.38, decaySeconds: 0.09 }),
  Object.freeze({ ratio: 9.35, gain: 0.24, decaySeconds: 0.06 }),
]);

/** *Kanjira* lizard-skin membrane modal ratios. */
const KANJIRA_MEMBRANE_SPECS: readonly ModeSpec[] = Object.freeze([
  Object.freeze({ ratio: 1.0, gain: 1.15, decaySeconds: 0.32 }),
  Object.freeze({ ratio: 1.59, gain: 0.72, decaySeconds: 0.22 }),
  Object.freeze({ ratio: 2.14, gain: 0.5, decaySeconds: 0.16 }),
  Object.freeze({ ratio: 2.65, gain: 0.34, decaySeconds: 0.11 }),
  Object.freeze({ ratio: 3.16, gain: 0.22, decaySeconds: 0.07 }),
]);

/** *Kanjira* brass *jingle* / *ghungroo* burst modes relative to `2000 Hz`. */
const KANJIRA_JINGLE_SPECS: readonly ModeSpec[] = Object.freeze([
  Object.freeze({ ratio: 2.1, gain: 0.65, decaySeconds: 0.09 }),
  Object.freeze({ ratio: 2.92, gain: 0.72, decaySeconds: 0.075 }),
  Object.freeze({ ratio: 3.81, gain: 0.6, decaySeconds: 0.06 }),
  Object.freeze({ ratio: 4.73, gain: 0.48, decaySeconds: 0.048 }),
]);

/** *Dholak* crisp *chaati* treble membrane modes. */
const DHOLAK_TREBLE_SPECS: readonly ModeSpec[] = Object.freeze([
  Object.freeze({ ratio: 1.0, gain: 1.0, decaySeconds: 0.32 }),
  Object.freeze({ ratio: 1.72, gain: 0.85, decaySeconds: 0.24 }),
  Object.freeze({ ratio: 2.38, gain: 0.62, decaySeconds: 0.18 }),
  Object.freeze({ ratio: 3.12, gain: 0.42, decaySeconds: 0.12 }),
  Object.freeze({ ratio: 4.05, gain: 0.24, decaySeconds: 0.08 }),
]);

/** *Dholak* *dugga* bass head modes. */
const DHOLAK_BASS_SPECS: readonly ModeSpec[] = Object.freeze([
  Object.freeze({ ratio: 1.0, gain: 1.2, decaySeconds: 0.46 }),
  Object.freeze({ ratio: 1.56, gain: 0.55, decaySeconds: 0.26 }),
  Object.freeze({ ratio: 2.12, gain: 0.38, decaySeconds: 0.16 }),
  Object.freeze({ ratio: 2.88, gain: 0.2, decaySeconds: 0.09 }),
]);

// ============================================================================
// Shared Double-Headed Barrel Drum Core (Mridangam & Pakhawaj)
// ============================================================================

class BarrelDrumCore {
  #trebleBank: ModalBank;
  #bassBank: ModalBank;
  #cavity: HelmholtzCavity;
  #trebleExc: StrikeExcitation;
  #bassExc: StrikeExcitation;
  #gumkiPressure: number;
  #lastBassBendCents: number;
  #bendDirty: boolean;

  constructor(
    sr: number,
    trebleHz: number,
    bassHz: number,
    cavityHz: number,
    cavityCoupling: number,
    gumkiPressure: number,
    seed: bigint,
  ) {
    this.#trebleBank = ModalBank.fromSpecs(sr, trebleHz, BARREL_TREBLE_SPECS);
    this.#bassBank = ModalBank.fromSpecs(sr, bassHz, BARREL_BASS_SPECS);
    this.#cavity = new HelmholtzCavity(sr, cavityHz, 0.45, cavityCoupling, 0.55);
    this.#trebleExc = new StrikeExcitation(sr, seed);
    this.#bassExc = new StrikeExcitation(sr, seed ^ 0x9e37_79b9_7f4a_7c15n);
    this.#gumkiPressure = gumkiPressure;
    this.#lastBassBendCents = 0.0;
    this.#bendDirty = false;
  }

  get sampleRateHz(): number {
    return this.#trebleBank.sampleRateHz;
  }

  setGumkiPressure(pressure: number): void {
    this.#gumkiPressure = validateUnit("gumki_pressure", pressure);
    this.#bendDirty = true;
  }

  reset(): void {
    this.#trebleBank.reset();
    this.#bassBank.reset();
    this.#cavity.reset();
    this.#trebleExc.reset();
    this.#bassExc.reset();
    this.#lastBassBendCents = 0.0;
    this.#bendDirty = false;
  }

  clone(): BarrelDrumCore {
    const copy = new BarrelDrumCore(
      this.#trebleBank.sampleRateHz,
      200.0,
      100.0,
      120.0,
      0.0,
      this.#gumkiPressure,
      0n,
    );
    copy.#trebleBank = this.#trebleBank.clone();
    copy.#bassBank = this.#bassBank.clone();
    copy.#cavity = this.#cavity.clone();
    copy.#trebleExc = this.#trebleExc.clone();
    copy.#bassExc = this.#bassExc.clone();
    copy.#lastBassBendCents = this.#lastBassBendCents;
    copy.#bendDirty = this.#bendDirty;
    return copy;
  }

  maxPoleRadius(): number {
    return Math.max(
      this.#trebleBank.maxPoleRadius(),
      this.#bassBank.maxPoleRadius(),
      this.#cavity.poleRadius,
    );
  }

  triggerTreble(
    velocity: number,
    weights: readonly number[],
    decayScale: number,
    pulseMs: number,
    noiseAmp: number,
    noiseMs: number,
  ): void {
    const nextBank = this.#trebleBank.clone();
    modalBankSetWeightsInPlace.get(nextBank)!(weights, decayScale);
    const nextExc = this.#trebleExc.clone();
    nextExc.trigger(velocity, pulseMs, noiseAmp, noiseMs, 0.0, 0.0, 20.0);
    this.#trebleBank = nextBank;
    this.#trebleExc = nextExc;
  }

  triggerBass(
    velocity: number,
    weights: readonly number[],
    decayScale: number,
    pulseMs: number,
    noiseAmp: number,
    noiseMs: number,
    bStart: number,
    bEnd: number,
    bMs: number,
  ): void {
    const nextBank = this.#bassBank.clone();
    modalBankSetWeightsInPlace.get(nextBank)!(weights, decayScale);
    const nextExc = this.#bassExc.clone();
    nextExc.trigger(velocity, pulseMs, noiseAmp, noiseMs, bStart, bEnd, bMs);
    this.#bassBank = nextBank;
    this.#bassExc = nextExc;
    this.#bendDirty = true;
  }

  processSample(trebleMix: number, bassMix: number): number {
    const [tDrive] = this.#trebleExc.nextStep();
    const [bDrive, contourCents] = this.#bassExc.nextStep();
    const targetCents = flushDenormalUnchecked(
      clampScalar(contourCents + this.#gumkiPressure * 140.0, -1200.0, 1200.0),
    );
    if (this.#bendDirty || Math.abs(targetCents - this.#lastBassBendCents) > 0.25) {
      const ratio = centsToRatio(targetCents);
      modalBankModulateInPlace.get(this.#bassBank)!(ratio, 1.0);
      this.#cavity.modulate(Math.sqrt(ratio), 1.0);
      this.#lastBassBendCents = targetCents;
      this.#bendDirty = false;
    }
    const fb = this.#cavity.membraneFeedback();
    const tOut = this.#trebleBank.processSampleCoupled(tDrive, fb * 0.25);
    const bOut = this.#bassBank.processSampleCoupled(bDrive, fb);
    const cavOut = this.#cavity.processSample(bOut + tOut * 0.2);
    return safeSoftClip(tOut * trebleMix + (bOut + cavOut) * bassMix);
  }
}

// ============================================================================
// 1. Mridangam
// ============================================================================

/** Strokes for the South Indian **Mridangam**. */
export const MridangamStroke = Object.freeze({
  Tha: "Tha",
  Thom: "Thom",
  Nam: "Nam",
  Dhin: "Dhin",
  Chapu: "Chapu",
  Gumki: "Gumki",
  Ki: "Ki",
  Ta: "Ta",
} as const);

export type MridangamStroke = (typeof MridangamStroke)[keyof typeof MridangamStroke];

/** Configuration for `Mridangam`. */
export interface MridangamConfig {
  trebleHz: number;
  bassHz: number;
  cavityHz: number;
  cavityCoupling: number;
  /** Continuous *gumki* bass pressure in `[0.0, 1.0]`. */
  gumkiPressure: number;
  damping: number;
  seed: bigint | number;
}

/** Canonical validated `MridangamConfig` with `bigint` seed. */
export interface ValidatedMridangamConfig {
  readonly trebleHz: number;
  readonly bassHz: number;
  readonly cavityHz: number;
  readonly cavityCoupling: number;
  readonly gumkiPressure: number;
  readonly damping: number;
  readonly seed: bigint;
}

/** Return a fresh default `MridangamConfig`. */
export function defaultMridangamConfig(): MridangamConfig {
  return {
    trebleHz: 261.63, // C4
    bassHz: 87.31, // F2
    cavityHz: 118.0,
    cavityCoupling: 0.45,
    gumkiPressure: 0.3,
    damping: 0.22,
    seed: 0x1d04_0010n,
  };
}

/** Validate and canonicalize `MridangamConfig` against `sampleRateHz`. */
export function validateMridangamConfig(
  sampleRateHz: number,
  rawConfig: unknown,
): ValidatedMridangamConfig {
  const sr = validateSampleRate(sampleRateHz);
  validateConfigObject("MridangamConfig", rawConfig);
  const cfg = rawConfig as object;
  const trebleHz = validateFrequencyHz("mridangam.treble_hz", readOwn(cfg, "trebleHz"), sr);
  const bassHz = validateFrequencyHz("mridangam.bass_hz", readOwn(cfg, "bassHz"), sr);
  const cavityHz = validateFrequencyHz("mridangam.cavity_hz", readOwn(cfg, "cavityHz"), sr);
  const cavityCoupling = validateCoupling(
    "mridangam.cavity_coupling",
    readOwn(cfg, "cavityCoupling"),
  );
  const gumkiPressure = validateUnit(
    "mridangam.gumki_pressure",
    readOwn(cfg, "gumkiPressure"),
  );
  const damping = validateUnit("mridangam.damping", readOwn(cfg, "damping"));
  const seed = validateSeed("mridangam.seed", readOwn(cfg, "seed"));
  return Object.freeze({
    trebleHz,
    bassHz,
    cavityHz,
    cavityCoupling,
    gumkiPressure,
    damping,
    seed,
  });
}

type BarrelStrokeTrigger = (
  core: BarrelDrumCore,
  vel: number,
  damp: number,
  gumkiPressure: number,
) => void;

const MRIDANGAM_STROKE_TABLE: ReadonlyMap<MridangamStroke, BarrelStrokeTrigger> = new Map<
  MridangamStroke,
  BarrelStrokeTrigger
>([
  [
    MridangamStroke.Tha,
    (core, vel, damp) => {
      core.triggerBass(
        vel,
        [0.45, 0.38, 0.3, 0.55, 0.4],
        clampScalar(0.14 * damp, 0.02, 8.0),
        2.0,
        0.68,
        5.5,
        0.0,
        0.0,
        20.0,
      );
    },
  ],
  [
    MridangamStroke.Thom,
    (core, vel, damp) => {
      core.triggerBass(
        vel,
        [1.3, 0.6, 0.45, 0.22, 0.1],
        clampScalar(1.25 * damp, 0.02, 8.0),
        5.2,
        0.18,
        9.0,
        280.0,
        0.0,
        140.0,
      );
    },
  ],
  [
    MridangamStroke.Gumki,
    (core, vel, damp, gp) => {
      const sweep = 220.0 + gp * 480.0;
      core.triggerBass(
        vel,
        [1.35, 0.65, 0.48, 0.24, 0.12],
        clampScalar(1.3 * damp, 0.02, 8.0),
        5.0,
        0.16,
        8.5,
        -160.0,
        sweep,
        160.0,
      );
    },
  ],
  [
    MridangamStroke.Nam,
    (core, vel, damp) => {
      core.triggerTreble(
        vel,
        [0.35, 1.25, 1.0, 0.55, 0.28, 0.3, 0.2],
        clampScalar(0.95 * damp, 0.02, 8.0),
        1.5,
        0.34,
        5.0,
      );
    },
  ],
  [
    MridangamStroke.Chapu,
    (core, vel, damp) => {
      core.triggerTreble(
        vel,
        [0.3, 1.15, 0.85, 0.45, 0.25, 1.1, 0.72],
        clampScalar(1.35 * damp, 0.02, 8.0),
        1.6,
        0.26,
        5.5,
      );
    },
  ],
  [
    MridangamStroke.Dhin,
    (core, vel, damp) => {
      core.triggerTreble(
        vel,
        [0.95, 1.05, 0.75, 0.4, 0.2, 0.32, 0.18],
        clampScalar(1.15 * damp, 0.02, 8.0),
        1.8,
        0.28,
        5.5,
      );
      core.triggerBass(
        vel,
        [1.25, 0.58, 0.42, 0.2, 0.1],
        clampScalar(1.2 * damp, 0.02, 8.0),
        5.0,
        0.18,
        8.5,
        240.0,
        0.0,
        130.0,
      );
    },
  ],
  [
    MridangamStroke.Ki,
    (core, vel, damp) => {
      core.triggerTreble(
        vel,
        [0.3, 0.26, 0.18, 0.1, 0.05, 0.48, 0.36],
        clampScalar(0.16 * damp, 0.02, 8.0),
        1.2,
        0.56,
        4.0,
      );
    },
  ],
  [
    MridangamStroke.Ta,
    (core, vel, damp) => {
      core.triggerTreble(
        vel,
        [0.3, 0.26, 0.18, 0.1, 0.05, 0.48, 0.36],
        clampScalar(0.16 * damp, 0.02, 8.0),
        1.2,
        0.56,
        4.0,
      );
    },
  ],
]);

/** Physical model of the South Indian **Mridangam**. */
export class Mridangam {
  #config: ValidatedMridangamConfig;
  #core: BarrelDrumCore;

  constructor(sampleRateHz: number, config: MridangamConfig = defaultMridangamConfig()) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validateMridangamConfig(sr, config);
    const core = new BarrelDrumCore(
      sr,
      cfg.trebleHz,
      cfg.bassHz,
      cfg.cavityHz,
      cfg.cavityCoupling,
      cfg.gumkiPressure,
      cfg.seed,
    );
    this.#config = cfg;
    this.#core = core;
  }

  get sampleRateHz(): number {
    return this.#core.sampleRateHz;
  }

  get config(): ValidatedMridangamConfig {
    return this.#config;
  }

  /** Update continuous *gumki* bass pressure in `[0.0, 1.0]`. */
  setGumkiPressure(pressure: number): void {
    const p = validateUnit("mridangam.gumki_pressure", pressure);
    this.#core.setGumkiPressure(p);
    this.#config = Object.freeze({
      ...this.#config,
      gumkiPressure: p,
    });
  }

  /** Trigger a Mridangam stroke atomically. */
  trigger(stroke: MridangamStroke, velocity: number): void {
    const fn = typeof stroke === "string" ? MRIDANGAM_STROKE_TABLE.get(stroke) : undefined;
    if (fn === undefined) {
      throw new InvalidInputError(`invalid MridangamStroke: ${safeFormatValue(stroke)}`);
    }
    const vel = validateUnit("velocity", velocity);
    const damp = 1.15 - 0.65 * this.#config.damping;
    const next = this.#core.clone();
    fn(next, vel, damp, this.#config.gumkiPressure);
    this.#core = next;
  }

  reset(): void {
    this.#core.reset();
  }

  clone(): Mridangam {
    const copy = new Mridangam(this.#core.sampleRateHz, this.#config);
    copy.#core = this.#core.clone();
    return copy;
  }

  maxPoleRadius(): number {
    return this.#core.maxPoleRadius();
  }

  processSample(): number {
    return this.#core.processSample(0.85, 0.9);
  }

  renderBlock(output: Float64Array): void {
    renderBlockAtomic(
      () => this.clone(),
      (staged) => {
        this.#config = staged.#config;
        this.#core = staged.#core;
      },
      output,
      validateFloat64Buffer,
    );
  }
}

// ============================================================================
// 2. Pakhawaj
// ============================================================================

/** Strokes for the North Indian **Pakhawaj** barrel drum. */
export const PakhawajStroke = Object.freeze({
  Ta: "Ta",
  Na: "Na",
  Dhin: "Dhin",
  Dha: "Dha",
  Kat: "Kat",
  Thom: "Thom",
  Ge: "Ge",
  Ti: "Ti",
  Ra: "Ra",
  Ki: "Ki",
} as const);

export type PakhawajStroke = (typeof PakhawajStroke)[keyof typeof PakhawajStroke];

/** Configuration for `Pakhawaj`. */
export interface PakhawajConfig {
  dayanHz: number;
  bayanHz: number;
  cavityHz: number;
  cavityCoupling: number;
  gumkiPressure: number;
  damping: number;
  seed: bigint | number;
}

/** Canonical validated `PakhawajConfig` with `bigint` seed. */
export interface ValidatedPakhawajConfig {
  readonly dayanHz: number;
  readonly bayanHz: number;
  readonly cavityHz: number;
  readonly cavityCoupling: number;
  readonly gumkiPressure: number;
  readonly damping: number;
  readonly seed: bigint;
}

/** Return a fresh default `PakhawajConfig`. */
export function defaultPakhawajConfig(): PakhawajConfig {
  return {
    dayanHz: 174.61, // F3 (lower & heavier than tabla)
    bayanHz: 65.41, // C2 (*atta*-loaded deep bass)
    cavityHz: 96.0,
    cavityCoupling: 0.5,
    gumkiPressure: 0.25,
    damping: 0.2,
    seed: 0x1d04_0020n,
  };
}

/** Validate and canonicalize `PakhawajConfig` against `sampleRateHz`. */
export function validatePakhawajConfig(
  sampleRateHz: number,
  rawConfig: unknown,
): ValidatedPakhawajConfig {
  const sr = validateSampleRate(sampleRateHz);
  validateConfigObject("PakhawajConfig", rawConfig);
  const cfg = rawConfig as object;
  const dayanHz = validateFrequencyHz("pakhawaj.dayan_hz", readOwn(cfg, "dayanHz"), sr);
  const bayanHz = validateFrequencyHz("pakhawaj.bayan_hz", readOwn(cfg, "bayanHz"), sr);
  const cavityHz = validateFrequencyHz("pakhawaj.cavity_hz", readOwn(cfg, "cavityHz"), sr);
  const cavityCoupling = validateCoupling(
    "pakhawaj.cavity_coupling",
    readOwn(cfg, "cavityCoupling"),
  );
  const gumkiPressure = validateUnit(
    "pakhawaj.gumki_pressure",
    readOwn(cfg, "gumkiPressure"),
  );
  const damping = validateUnit("pakhawaj.damping", readOwn(cfg, "damping"));
  const seed = validateSeed("pakhawaj.seed", readOwn(cfg, "seed"));
  return Object.freeze({
    dayanHz,
    bayanHz,
    cavityHz,
    cavityCoupling,
    gumkiPressure,
    damping,
    seed,
  });
}

const PAKHAWAJ_TREBLE_STROKE: BarrelStrokeTrigger = (core, vel, damp) => {
  core.triggerTreble(
    vel,
    [0.32, 1.25, 0.98, 0.52, 0.25, 0.35, 0.22],
    clampScalar(1.05 * damp, 0.02, 8.0),
    1.8,
    0.35,
    6.0,
  );
};

const PAKHAWAJ_BASS_STROKE: BarrelStrokeTrigger = (core, vel, damp) => {
  core.triggerBass(
    vel,
    [1.35, 0.62, 0.48, 0.24, 0.12],
    clampScalar(1.35 * damp, 0.02, 8.0),
    5.8,
    0.2,
    10.0,
    310.0,
    0.0,
    160.0,
  );
};

const PAKHAWAJ_DAMP_TREBLE_STROKE: BarrelStrokeTrigger = (core, vel, damp) => {
  core.triggerTreble(
    vel,
    [0.34, 0.28, 0.18, 0.1, 0.05, 0.52, 0.4],
    clampScalar(0.17 * damp, 0.02, 8.0),
    1.3,
    0.58,
    4.2,
  );
};

function makePakhawajCompoundTrigger(isDhin: boolean): BarrelStrokeTrigger {
  const weights = isDhin
    ? [1.05, 1.0, 0.72, 0.38, 0.18, 0.24, 0.14]
    : [0.38, 1.22, 0.95, 0.5, 0.24, 0.34, 0.2];
  return (core, vel, damp) => {
    core.triggerTreble(
      vel,
      weights,
      clampScalar(1.15 * damp, 0.02, 8.0),
      1.9,
      0.32,
      6.0,
    );
    core.triggerBass(
      vel,
      [1.35, 0.6, 0.45, 0.22, 0.11],
      clampScalar(1.32 * damp, 0.02, 8.0),
      5.6,
      0.2,
      10.0,
      290.0,
      0.0,
      155.0,
    );
  };
}

const PAKHAWAJ_STROKE_TABLE: ReadonlyMap<PakhawajStroke, BarrelStrokeTrigger> = new Map<
  PakhawajStroke,
  BarrelStrokeTrigger
>([
  [PakhawajStroke.Ta, PAKHAWAJ_TREBLE_STROKE],
  [PakhawajStroke.Na, PAKHAWAJ_TREBLE_STROKE],
  [PakhawajStroke.Thom, PAKHAWAJ_BASS_STROKE],
  [PakhawajStroke.Ge, PAKHAWAJ_BASS_STROKE],
  [PakhawajStroke.Dha, makePakhawajCompoundTrigger(false)],
  [PakhawajStroke.Dhin, makePakhawajCompoundTrigger(true)],
  [
    PakhawajStroke.Kat,
    (core, vel, damp) => {
      core.triggerBass(
        vel,
        [0.4, 0.45, 0.38, 0.58, 0.44],
        clampScalar(0.18 * damp, 0.02, 8.0),
        1.8,
        0.72,
        5.0,
        50.0,
        0.0,
        25.0,
      );
    },
  ],
  [PakhawajStroke.Ti, PAKHAWAJ_DAMP_TREBLE_STROKE],
  [PakhawajStroke.Ra, PAKHAWAJ_DAMP_TREBLE_STROKE],
  [PakhawajStroke.Ki, PAKHAWAJ_DAMP_TREBLE_STROKE],
]);

/** Physical model of the North Indian **Pakhawaj**. */
export class Pakhawaj {
  #config: ValidatedPakhawajConfig;
  #core: BarrelDrumCore;

  constructor(sampleRateHz: number, config: PakhawajConfig = defaultPakhawajConfig()) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validatePakhawajConfig(sr, config);
    const core = new BarrelDrumCore(
      sr,
      cfg.dayanHz,
      cfg.bayanHz,
      cfg.cavityHz,
      cfg.cavityCoupling,
      cfg.gumkiPressure,
      cfg.seed,
    );
    this.#config = cfg;
    this.#core = core;
  }

  get sampleRateHz(): number {
    return this.#core.sampleRateHz;
  }

  get config(): ValidatedPakhawajConfig {
    return this.#config;
  }

  /** Update continuous bass *gumki* modulation (`[0.0, 1.0]`). */
  setGumkiPressure(pressure: number): void {
    const p = validateUnit("pakhawaj.gumki_pressure", pressure);
    this.#core.setGumkiPressure(p);
    this.#config = Object.freeze({
      ...this.#config,
      gumkiPressure: p,
    });
  }

  /** Trigger a Pakhawaj stroke atomically. */
  trigger(stroke: PakhawajStroke, velocity: number): void {
    const fn = typeof stroke === "string" ? PAKHAWAJ_STROKE_TABLE.get(stroke) : undefined;
    if (fn === undefined) {
      throw new InvalidInputError(`invalid PakhawajStroke: ${safeFormatValue(stroke)}`);
    }
    const vel = validateUnit("velocity", velocity);
    const damp = 1.15 - 0.65 * this.#config.damping;
    const next = this.#core.clone();
    fn(next, vel, damp, this.#config.gumkiPressure);
    this.#core = next;
  }

  reset(): void {
    this.#core.reset();
  }

  clone(): Pakhawaj {
    const copy = new Pakhawaj(this.#core.sampleRateHz, this.#config);
    copy.#core = this.#core.clone();
    return copy;
  }

  maxPoleRadius(): number {
    return this.#core.maxPoleRadius();
  }

  processSample(): number {
    return this.#core.processSample(0.84, 0.95);
  }

  renderBlock(output: Float64Array): void {
    renderBlockAtomic(
      () => this.clone(),
      (staged) => {
        this.#config = staged.#config;
        this.#core = staged.#core;
      },
      output,
      validateFloat64Buffer,
    );
  }
}

// ============================================================================
// 3. Ghatam
// ============================================================================

/** Strokes for the South Indian **Ghatam** (baked clay pot). */
export const GhatamStroke = Object.freeze({
  Tha: "Tha",
  Ki: "Ki",
  Ta: "Ta",
  Nam: "Nam",
  Gumki: "Gumki",
} as const);

export type GhatamStroke = (typeof GhatamStroke)[keyof typeof GhatamStroke];

/** Configuration for `Ghatam`. */
export interface GhatamConfig {
  shellHz: number;
  cavityHz: number;
  cavityCoupling: number;
  /** Continuous abdomen-aperture *gumki* pitch occlusion in `[0.0, 1.0]`. */
  gumkiPressure: number;
  damping: number;
  seed: bigint | number;
}

/** Canonical validated `GhatamConfig` with `bigint` seed. */
export interface ValidatedGhatamConfig {
  readonly shellHz: number;
  readonly cavityHz: number;
  readonly cavityCoupling: number;
  readonly gumkiPressure: number;
  readonly damping: number;
  readonly seed: bigint;
}

/** Return a fresh default `GhatamConfig`. */
export function defaultGhatamConfig(): GhatamConfig {
  return {
    shellHz: 392.0, // G4 ceramic fundamental
    cavityHz: 110.0, // A2 pot Helmholtz cavity
    cavityCoupling: 0.52,
    gumkiPressure: 0.25,
    damping: 0.18,
    seed: 0x1d04_0030n,
  };
}

/** Validate and canonicalize `GhatamConfig` against `sampleRateHz`. */
export function validateGhatamConfig(
  sampleRateHz: number,
  rawConfig: unknown,
): ValidatedGhatamConfig {
  const sr = validateSampleRate(sampleRateHz);
  validateConfigObject("GhatamConfig", rawConfig);
  const cfg = rawConfig as object;
  const shellHz = validateFrequencyHz("ghatam.shell_hz", readOwn(cfg, "shellHz"), sr);
  const cavityHz = validateFrequencyHz("ghatam.cavity_hz", readOwn(cfg, "cavityHz"), sr);
  const cavityCoupling = validateCoupling(
    "ghatam.cavity_coupling",
    readOwn(cfg, "cavityCoupling"),
  );
  const gumkiPressure = validateUnit("ghatam.gumki_pressure", readOwn(cfg, "gumkiPressure"));
  const damping = validateUnit("ghatam.damping", readOwn(cfg, "damping"));
  const seed = validateSeed("ghatam.seed", readOwn(cfg, "seed"));
  return Object.freeze({
    shellHz,
    cavityHz,
    cavityCoupling,
    gumkiPressure,
    damping,
    seed,
  });
}

interface GhatamStrokeSpec {
  readonly weights: readonly number[];
  readonly decayScale: number;
  readonly pulseMs: number;
  readonly noiseAmp: number;
  readonly noiseMs: number;
  readonly bendRange: (baseGumki: number, gumkiPressure: number) => readonly [number, number, number];
}

const GHATAM_STROKE_TABLE: ReadonlyMap<GhatamStroke, GhatamStrokeSpec> = new Map<
  GhatamStroke,
  GhatamStrokeSpec
>([
  [
    GhatamStroke.Tha,
    {
      weights: [1.2, 0.65, 0.45, 0.25, 0.14, 0.08],
      decayScale: 0.95,
      pulseMs: 3.2,
      noiseAmp: 0.26,
      noiseMs: 5.0,
      bendRange: (bg) => [bg + 90.0, bg, 70.0],
    },
  ],
  [
    GhatamStroke.Ki,
    {
      weights: [0.32, 0.95, 1.15, 0.95, 0.72, 0.52],
      decayScale: 0.35,
      pulseMs: 0.65,
      noiseAmp: 0.48,
      noiseMs: 2.8,
      bendRange: (bg) => [bg, bg, 20.0],
    },
  ],
  [
    GhatamStroke.Ta,
    {
      weights: [0.5, 1.15, 0.95, 0.68, 0.45, 0.28],
      decayScale: 0.55,
      pulseMs: 0.85,
      noiseAmp: 0.38,
      noiseMs: 3.2,
      bendRange: (bg) => [bg, bg, 25.0],
    },
  ],
  [
    GhatamStroke.Nam,
    {
      weights: [0.95, 1.05, 0.8, 0.48, 0.26, 0.14],
      decayScale: 1.15,
      pulseMs: 1.4,
      noiseAmp: 0.22,
      noiseMs: 4.0,
      bendRange: (bg) => [bg, bg, 30.0],
    },
  ],
  [
    GhatamStroke.Gumki,
    {
      weights: [1.25, 0.75, 0.5, 0.3, 0.16, 0.08],
      decayScale: 1.25,
      pulseMs: 3.6,
      noiseAmp: 0.2,
      noiseMs: 6.0,
      bendRange: (_bg, gp) => [-380.0, 260.0 * (1.0 - 0.5 * gp), 150.0],
    },
  ],
]);

/** Physical model of the South Indian **Ghatam**. */
export class Ghatam {
  #config: ValidatedGhatamConfig;
  #shell: ModalBank;
  #cavity: HelmholtzCavity;
  #excitation: StrikeExcitation;
  #lastCavityBendCents: number;
  #bendDirty: boolean;

  constructor(sampleRateHz: number, config: GhatamConfig = defaultGhatamConfig()) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validateGhatamConfig(sr, config);
    const shell = ModalBank.fromSpecs(sr, cfg.shellHz, GHATAM_SHELL_SPECS);
    const cavity = new HelmholtzCavity(sr, cfg.cavityHz, 0.36, cfg.cavityCoupling, 0.92);
    const excitation = new StrikeExcitation(sr, cfg.seed);

    this.#config = cfg;
    this.#shell = shell;
    this.#cavity = cavity;
    this.#excitation = excitation;
    this.#lastCavityBendCents = 0.0;
    this.#bendDirty = false;
  }

  get sampleRateHz(): number {
    return this.#shell.sampleRateHz;
  }

  get config(): ValidatedGhatamConfig {
    return this.#config;
  }

  /** Update continuous abdomen-aperture *gumki* pitch occlusion in `[0.0, 1.0]`. */
  setGumkiPressure(pressure: number): void {
    const p = validateUnit("ghatam.gumki_pressure", pressure);
    this.#config = Object.freeze({
      ...this.#config,
      gumkiPressure: p,
    });
    this.#bendDirty = true;
  }

  /** Trigger a Ghatam stroke atomically. */
  trigger(stroke: GhatamStroke, velocity: number): void {
    const spec = typeof stroke === "string" ? GHATAM_STROKE_TABLE.get(stroke) : undefined;
    if (spec === undefined) {
      throw new InvalidInputError(`invalid GhatamStroke: ${safeFormatValue(stroke)}`);
    }
    const vel = validateUnit("velocity", velocity);
    const damp = 1.15 - 0.6 * this.#config.damping;
    const baseGumki = -this.#config.gumkiPressure * 450.0;
    const [bStart, bEnd, bMs] = spec.bendRange(baseGumki, this.#config.gumkiPressure);

    const nextShell = this.#shell.clone();
    modalBankSetWeightsInPlace.get(nextShell)!(
      spec.weights,
      clampScalar(spec.decayScale * damp, 0.02, 8.0),
    );
    const nextExc = this.#excitation.clone();
    nextExc.trigger(vel, spec.pulseMs, spec.noiseAmp, spec.noiseMs, bStart, bEnd, bMs);

    this.#shell = nextShell;
    this.#excitation = nextExc;
    this.#bendDirty = true;
  }

  reset(): void {
    this.#shell.reset();
    this.#cavity.reset();
    this.#excitation.reset();
    this.#lastCavityBendCents = 0.0;
    this.#bendDirty = false;
  }

  clone(): Ghatam {
    const copy = new Ghatam(this.#shell.sampleRateHz, this.#config);
    copy.#shell = this.#shell.clone();
    copy.#cavity = this.#cavity.clone();
    copy.#excitation = this.#excitation.clone();
    copy.#lastCavityBendCents = this.#lastCavityBendCents;
    copy.#bendDirty = this.#bendDirty;
    return copy;
  }

  maxPoleRadius(): number {
    return Math.max(this.#shell.maxPoleRadius(), this.#cavity.poleRadius);
  }

  processSample(): number {
    const [drive, contourCents] = this.#excitation.nextStep();
    const cavCents = flushDenormalUnchecked(
      clampScalar(contourCents - this.#config.gumkiPressure * 220.0, -1200.0, 1200.0),
    );
    if (this.#bendDirty || Math.abs(cavCents - this.#lastCavityBendCents) > 0.25) {
      const ratio = centsToRatio(cavCents);
      this.#cavity.modulate(ratio, 1.0);
      this.#lastCavityBendCents = cavCents;
      this.#bendDirty = false;
    }
    const mem = this.#shell.processSampleCoupled(drive, this.#cavity.membraneFeedback());
    const cav = this.#cavity.processCoupled(drive * 0.45, mem);
    return safeSoftClip((mem * 0.72 + cav * 0.95) * 0.88);
  }

  renderBlock(output: Float64Array): void {
    renderBlockAtomic(
      () => this.clone(),
      (staged) => {
        this.#config = staged.#config;
        this.#shell = staged.#shell;
        this.#cavity = staged.#cavity;
        this.#excitation = staged.#excitation;
        this.#lastCavityBendCents = staged.#lastCavityBendCents;
        this.#bendDirty = staged.#bendDirty;
      },
      output,
      validateFloat64Buffer,
    );
  }
}

// ============================================================================
// 4. Kanjira
// ============================================================================

/** Strokes for the South Indian **Kanjira** frame drum. */
export const KanjiraStroke = Object.freeze({
  Ta: "Ta",
  Tha: "Tha",
  Ki: "Ki",
  Nam: "Nam",
  Gumki: "Gumki",
} as const);

export type KanjiraStroke = (typeof KanjiraStroke)[keyof typeof KanjiraStroke];

/** Configuration for `Kanjira`. */
export interface KanjiraConfig {
  fundamentalHz: number;
  /** Finger-pressure lizard-skin pitch bend in `[0.0, 1.0]`. */
  pitchBend: number;
  /** Metallic *jingle* / *ghungroo* burst mix in `[0.0, 1.0]`. */
  jingleMix: number;
  damping: number;
  seed: bigint | number;
}

/** Canonical validated `KanjiraConfig` with `bigint` seed. */
export interface ValidatedKanjiraConfig {
  readonly fundamentalHz: number;
  readonly pitchBend: number;
  readonly jingleMix: number;
  readonly damping: number;
  readonly seed: bigint;
}

/** Return a fresh default `KanjiraConfig`. */
export function defaultKanjiraConfig(): KanjiraConfig {
  return {
    fundamentalHz: 110.0,
    pitchBend: 0.25,
    jingleMix: 0.55,
    damping: 0.22,
    seed: 0x1d04_0040n,
  };
}

/** Validate and canonicalize `KanjiraConfig` against `sampleRateHz`. */
export function validateKanjiraConfig(
  sampleRateHz: number,
  rawConfig: unknown,
): ValidatedKanjiraConfig {
  const sr = validateSampleRate(sampleRateHz);
  validateConfigObject("KanjiraConfig", rawConfig);
  const cfg = rawConfig as object;
  const fundamentalHz = validateFrequencyHz(
    "kanjira.fundamental_hz",
    readOwn(cfg, "fundamentalHz"),
    sr,
  );
  const pitchBend = validateUnit("kanjira.pitch_bend", readOwn(cfg, "pitchBend"));
  const jingleMix = validateUnit("kanjira.jingle_mix", readOwn(cfg, "jingleMix"));
  const damping = validateUnit("kanjira.damping", readOwn(cfg, "damping"));
  const seed = validateSeed("kanjira.seed", readOwn(cfg, "seed"));
  return Object.freeze({
    fundamentalHz,
    pitchBend,
    jingleMix,
    damping,
    seed,
  });
}

interface KanjiraStrokeSpec {
  readonly weights: readonly number[];
  readonly decayScale: number;
  readonly pulseMs: number;
  readonly noiseAmp: number;
  readonly noiseMs: number;
  readonly bendRange: (bendBase: number) => readonly [number, number, number];
  readonly jingleBurst: number;
}

const KANJIRA_TA_KI_SPEC: KanjiraStrokeSpec = {
  weights: [0.45, 0.52, 0.4, 0.3, 0.22],
  decayScale: 0.22,
  pulseMs: 1.0,
  noiseAmp: 0.55,
  noiseMs: 4.0,
  bendRange: (bb) => [bb + 80.0, bb, 25.0],
  jingleBurst: 1.0,
};

const KANJIRA_STROKE_TABLE: ReadonlyMap<KanjiraStroke, KanjiraStrokeSpec> = new Map<
  KanjiraStroke,
  KanjiraStrokeSpec
>([
  [
    KanjiraStroke.Tha,
    {
      weights: [1.25, 0.7, 0.45, 0.25, 0.14],
      decayScale: 1.15,
      pulseMs: 3.8,
      noiseAmp: 0.22,
      noiseMs: 7.5,
      bendRange: (bb) => [bb + 180.0, bb, 110.0],
      jingleBurst: 0.85,
    },
  ],
  [
    KanjiraStroke.Gumki,
    {
      weights: [1.3, 0.72, 0.48, 0.28, 0.15],
      decayScale: 1.25,
      pulseMs: 4.0,
      noiseAmp: 0.2,
      noiseMs: 8.0,
      bendRange: (bb) => [bb - 150.0, bb + 480.0, 140.0],
      jingleBurst: 0.95,
    },
  ],
  [
    KanjiraStroke.Nam,
    {
      weights: [0.95, 0.9, 0.62, 0.35, 0.2],
      decayScale: 0.85,
      pulseMs: 1.6,
      noiseAmp: 0.34,
      noiseMs: 5.0,
      bendRange: (bb) => [bb, bb, 30.0],
      jingleBurst: 0.7,
    },
  ],
  [KanjiraStroke.Ta, KANJIRA_TA_KI_SPEC],
  [KanjiraStroke.Ki, KANJIRA_TA_KI_SPEC],
]);

/** Physical model of the South Indian **Kanjira** (lizard-skin + metallic *ghungroo* jingle). */
export class Kanjira {
  #config: ValidatedKanjiraConfig;
  #membrane: ModalBank;
  #jingles: ModalBank;
  #excitation: StrikeExcitation;
  #jingleRng: SplitMix64;
  #jingleBurstEnv: number;
  readonly #jingleBurstDecay: number;
  #lastBendCents: number;
  #bendDirty: boolean;

  constructor(sampleRateHz: number, config: KanjiraConfig = defaultKanjiraConfig()) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validateKanjiraConfig(sr, config);
    const membrane = ModalBank.fromSpecs(sr, cfg.fundamentalHz, KANJIRA_MEMBRANE_SPECS);
    const jingles = ModalBank.fromSpecs(sr, 2_000.0, KANJIRA_JINGLE_SPECS);
    const excitation = new StrikeExcitation(sr, cfg.seed);
    const jingleBurstDecay = clampScalar(Math.exp(-1.0 / (0.045 * sr)), 0.0, 0.9999);

    this.#config = cfg;
    this.#membrane = membrane;
    this.#jingles = jingles;
    this.#excitation = excitation;
    this.#jingleRng = new SplitMix64(cfg.seed ^ 0xa5a5_5a5a_1234_5678n);
    this.#jingleBurstEnv = 0.0;
    this.#jingleBurstDecay = jingleBurstDecay;
    this.#lastBendCents = 0.0;
    this.#bendDirty = false;
  }

  get sampleRateHz(): number {
    return this.#membrane.sampleRateHz;
  }

  get config(): ValidatedKanjiraConfig {
    return this.#config;
  }

  /** Update finger-pressure pitch-bend on the lizard-skin membrane (`[0.0, 1.0]`). */
  setPitchBend(pitchBend: number): void {
    const b = validateUnit("kanjira.pitch_bend", pitchBend);
    this.#config = Object.freeze({
      ...this.#config,
      pitchBend: b,
    });
    this.#bendDirty = true;
  }

  /** Trigger a Kanjira stroke atomically. */
  trigger(stroke: KanjiraStroke, velocity: number): void {
    const spec = typeof stroke === "string" ? KANJIRA_STROKE_TABLE.get(stroke) : undefined;
    if (spec === undefined) {
      throw new InvalidInputError(`invalid KanjiraStroke: ${safeFormatValue(stroke)}`);
    }
    const vel = validateUnit("velocity", velocity);
    const damp = 1.15 - 0.65 * this.#config.damping;
    const bendBase = this.#config.pitchBend * 600.0;
    const [bStart, bEnd, bMs] = spec.bendRange(bendBase);

    const nextMem = this.#membrane.clone();
    modalBankSetWeightsInPlace.get(nextMem)!(
      spec.weights,
      clampScalar(spec.decayScale * damp, 0.02, 8.0),
    );
    const nextExc = this.#excitation.clone();
    nextExc.trigger(vel, spec.pulseMs, spec.noiseAmp, spec.noiseMs, bStart, bEnd, bMs);

    this.#membrane = nextMem;
    this.#excitation = nextExc;
    const burstNorm = Math.sqrt(Math.max(1.0 - this.#jingleBurstDecay, 1.0e-5));
    this.#jingleBurstEnv = flushDenormalUnchecked(vel * spec.jingleBurst * burstNorm * 1.4);
    this.#bendDirty = true;
  }

  reset(): void {
    this.#membrane.reset();
    this.#jingles.reset();
    this.#excitation.reset();
    this.#jingleBurstEnv = 0.0;
    this.#lastBendCents = 0.0;
    this.#bendDirty = false;
  }

  clone(): Kanjira {
    const copy = new Kanjira(this.#membrane.sampleRateHz, this.#config);
    copy.#membrane = this.#membrane.clone();
    copy.#jingles = this.#jingles.clone();
    copy.#excitation = this.#excitation.clone();
    copy.#jingleRng = this.#jingleRng.clone();
    copy.#jingleBurstEnv = this.#jingleBurstEnv;
    copy.#lastBendCents = this.#lastBendCents;
    copy.#bendDirty = this.#bendDirty;
    return copy;
  }

  maxPoleRadius(): number {
    return Math.max(this.#membrane.maxPoleRadius(), this.#jingles.maxPoleRadius());
  }

  processSample(): number {
    const [drive, contourCents] = this.#excitation.nextStep();
    const targetCents = flushDenormalUnchecked(
      clampScalar(contourCents + this.#config.pitchBend * 220.0, -1200.0, 1200.0),
    );
    if (this.#bendDirty || Math.abs(targetCents - this.#lastBendCents) > 0.25) {
      const ratio = centsToRatio(targetCents);
      modalBankModulateInPlace.get(this.#membrane)!(ratio, 1.0);
      this.#lastBendCents = targetCents;
      this.#bendDirty = false;
    }
    const memOut = this.#membrane.processSample(drive);
    let jingleImp = 0.0;
    if (this.#jingleBurstEnv > 0.0) {
      jingleImp = this.#jingleBurstEnv * this.#jingleRng.nextBipolar();
      this.#jingleBurstEnv = flushDenormalUnchecked(
        this.#jingleBurstEnv * this.#jingleBurstDecay,
      );
    }
    const jingleOut = this.#jingles.processSampleCoupled(jingleImp, memOut * 0.25);
    return safeSoftClip(memOut * 0.85 + jingleOut * this.#config.jingleMix * 0.45);
  }

  renderBlock(output: Float64Array): void {
    renderBlockAtomic(
      () => this.clone(),
      (staged) => {
        this.#config = staged.#config;
        this.#membrane = staged.#membrane;
        this.#jingles = staged.#jingles;
        this.#excitation = staged.#excitation;
        this.#jingleRng = staged.#jingleRng;
        this.#jingleBurstEnv = staged.#jingleBurstEnv;
        this.#lastBendCents = staged.#lastBendCents;
        this.#bendDirty = staged.#bendDirty;
      },
      output,
      validateFloat64Buffer,
    );
  }
}

// ============================================================================
// 5. Dholak
// ============================================================================

/** Strokes for the North/folk **Dholak** double-headed barrel drum. */
export const DholakStroke = Object.freeze({
  Na: "Na",
  Ta: "Ta",
  Tin: "Tin",
  Ge: "Ge",
  Dha: "Dha",
  Dhin: "Dhin",
  Ke: "Ke",
} as const);

export type DholakStroke = (typeof DholakStroke)[keyof typeof DholakStroke];

/** Configuration for `Dholak`. */
export interface DholakConfig {
  chaatiHz: number;
  duggaHz: number;
  cavityHz: number;
  cavityCoupling: number;
  /** *Dugga* bass pitch-bend modulation in `[0.0, 1.0]`. */
  bassBend: number;
  damping: number;
  seed: bigint | number;
}

/** Canonical validated `DholakConfig` with `bigint` seed. */
export interface ValidatedDholakConfig {
  readonly chaatiHz: number;
  readonly duggaHz: number;
  readonly cavityHz: number;
  readonly cavityCoupling: number;
  readonly bassBend: number;
  readonly damping: number;
  readonly seed: bigint;
}

/** Return a fresh default `DholakConfig`. */
export function defaultDholakConfig(): DholakConfig {
  return {
    chaatiHz: 329.63, // E4 crisp chaati
    duggaHz: 110.0, // A2 dugga bass
    cavityHz: 145.0,
    cavityCoupling: 0.42,
    bassBend: 0.3,
    damping: 0.24,
    seed: 0x1d04_0050n,
  };
}

/** Validate and canonicalize `DholakConfig` against `sampleRateHz`. */
export function validateDholakConfig(
  sampleRateHz: number,
  rawConfig: unknown,
): ValidatedDholakConfig {
  const sr = validateSampleRate(sampleRateHz);
  validateConfigObject("DholakConfig", rawConfig);
  const cfg = rawConfig as object;
  const chaatiHz = validateFrequencyHz("dholak.chaati_hz", readOwn(cfg, "chaatiHz"), sr);
  const duggaHz = validateFrequencyHz("dholak.dugga_hz", readOwn(cfg, "duggaHz"), sr);
  const cavityHz = validateFrequencyHz("dholak.cavity_hz", readOwn(cfg, "cavityHz"), sr);
  const cavityCoupling = validateCoupling(
    "dholak.cavity_coupling",
    readOwn(cfg, "cavityCoupling"),
  );
  const bassBend = validateUnit("dholak.bass_bend", readOwn(cfg, "bassBend"));
  const damping = validateUnit("dholak.damping", readOwn(cfg, "damping"));
  const seed = validateSeed("dholak.seed", readOwn(cfg, "seed"));
  return Object.freeze({
    chaatiHz,
    duggaHz,
    cavityHz,
    cavityCoupling,
    bassBend,
    damping,
    seed,
  });
}

type DholakTriggerFn = (
  chaati: ModalBank,
  dugga: ModalBank,
  cexc: StrikeExcitation,
  dexc: StrikeExcitation,
  vel: number,
  damp: number,
  bendHi: number,
) => void;

const DHOLAK_NA_TA_FN: DholakTriggerFn = (chaati, _dugga, cexc, _dexc, vel, damp) => {
  modalBankSetWeightsInPlace.get(chaati)!(
    [0.3, 1.25, 0.95, 0.55, 0.3],
    clampScalar(0.85 * damp, 0.02, 8.0),
  );
  cexc.trigger(vel, 1.2, 0.48, 4.5, 0.0, 0.0, 20.0);
};

function makeDholakCompoundFn(isDhin: boolean): DholakTriggerFn {
  const cWeights = isDhin ? [1.0, 1.0, 0.65, 0.35, 0.18] : [0.35, 1.22, 0.92, 0.52, 0.28];
  return (chaati, dugga, cexc, dexc, vel, damp, bendHi) => {
    modalBankSetWeightsInPlace.get(chaati)!(cWeights, clampScalar(1.0 * damp, 0.02, 8.0));
    cexc.trigger(vel, 1.4, 0.4, 5.0, 0.0, 0.0, 20.0);
    modalBankSetWeightsInPlace.get(dugga)!(
      [1.28, 0.58, 0.36, 0.18],
      clampScalar(1.12 * damp, 0.02, 8.0),
    );
    dexc.trigger(vel, 4.2, 0.22, 8.0, bendHi + 140.0, bendHi * 0.4, 105.0);
  };
}

const DHOLAK_STROKE_TABLE: ReadonlyMap<DholakStroke, DholakTriggerFn> = new Map<
  DholakStroke,
  DholakTriggerFn
>([
  [DholakStroke.Na, DHOLAK_NA_TA_FN],
  [DholakStroke.Ta, DHOLAK_NA_TA_FN],
  [
    DholakStroke.Tin,
    (chaati, _dugga, cexc, _dexc, vel, damp) => {
      modalBankSetWeightsInPlace.get(chaati)!(
        [1.05, 1.0, 0.65, 0.35, 0.18],
        clampScalar(1.1 * damp, 0.02, 8.0),
      );
      cexc.trigger(vel, 1.6, 0.32, 5.5, 0.0, 0.0, 20.0);
    },
  ],
  [
    DholakStroke.Ge,
    (_chaati, dugga, _cexc, dexc, vel, damp, bendHi) => {
      modalBankSetWeightsInPlace.get(dugga)!(
        [1.3, 0.6, 0.38, 0.18],
        clampScalar(1.15 * damp, 0.02, 8.0),
      );
      dexc.trigger(vel, 4.4, 0.22, 8.0, bendHi + 160.0, bendHi * 0.4, 110.0);
    },
  ],
  [
    DholakStroke.Ke,
    (_chaati, dugga, _cexc, dexc, vel, damp) => {
      modalBankSetWeightsInPlace.get(dugga)!(
        [0.32, 0.3, 0.45, 0.4],
        clampScalar(0.14 * damp, 0.02, 8.0),
      );
      dexc.trigger(vel, 1.5, 0.7, 4.8, 0.0, 0.0, 20.0);
    },
  ],
  [DholakStroke.Dha, makeDholakCompoundFn(false)],
  [DholakStroke.Dhin, makeDholakCompoundFn(true)],
]);

/** Physical model of the folk **Dholak** (*chaati* treble + *dugga* pitch-bent bass). */
export class Dholak {
  #config: ValidatedDholakConfig;
  #chaati: ModalBank;
  #dugga: ModalBank;
  #cavity: HelmholtzCavity;
  #chaatiExc: StrikeExcitation;
  #duggaExc: StrikeExcitation;
  #lastDuggaBendCents: number;
  #bendDirty: boolean;

  constructor(sampleRateHz: number, config: DholakConfig = defaultDholakConfig()) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validateDholakConfig(sr, config);
    const chaati = ModalBank.fromSpecs(sr, cfg.chaatiHz, DHOLAK_TREBLE_SPECS);
    const dugga = ModalBank.fromSpecs(sr, cfg.duggaHz, DHOLAK_BASS_SPECS);
    const cavity = new HelmholtzCavity(sr, cfg.cavityHz, 0.38, cfg.cavityCoupling, 0.6);
    const chaatiExc = new StrikeExcitation(sr, cfg.seed);
    const duggaExc = new StrikeExcitation(sr, cfg.seed ^ 0x517c_c1b7_2722_0a95n);

    this.#config = cfg;
    this.#chaati = chaati;
    this.#dugga = dugga;
    this.#cavity = cavity;
    this.#chaatiExc = chaatiExc;
    this.#duggaExc = duggaExc;
    this.#lastDuggaBendCents = 0.0;
    this.#bendDirty = false;
  }

  get sampleRateHz(): number {
    return this.#chaati.sampleRateHz;
  }

  get config(): ValidatedDholakConfig {
    return this.#config;
  }

  /** Update continuous *dugga* bass pitch-bend modulation (`[0.0, 1.0]`). */
  setBassBend(bassBend: number): void {
    const b = validateUnit("dholak.bass_bend", bassBend);
    this.#config = Object.freeze({
      ...this.#config,
      bassBend: b,
    });
    this.#bendDirty = true;
  }

  /** Trigger a Dholak stroke atomically. */
  trigger(stroke: DholakStroke, velocity: number): void {
    const fn = typeof stroke === "string" ? DHOLAK_STROKE_TABLE.get(stroke) : undefined;
    if (fn === undefined) {
      throw new InvalidInputError(`invalid DholakStroke: ${safeFormatValue(stroke)}`);
    }
    const vel = validateUnit("velocity", velocity);
    const damp = 1.15 - 0.65 * this.#config.damping;
    const bendHi = this.#config.bassBend * 420.0;

    const nextChaati = this.#chaati.clone();
    const nextDugga = this.#dugga.clone();
    const nextCexc = this.#chaatiExc.clone();
    const nextDexc = this.#duggaExc.clone();

    fn(nextChaati, nextDugga, nextCexc, nextDexc, vel, damp, bendHi);

    this.#chaati = nextChaati;
    this.#dugga = nextDugga;
    this.#chaatiExc = nextCexc;
    this.#duggaExc = nextDexc;
    this.#bendDirty = true;
  }

  reset(): void {
    this.#chaati.reset();
    this.#dugga.reset();
    this.#cavity.reset();
    this.#chaatiExc.reset();
    this.#duggaExc.reset();
    this.#lastDuggaBendCents = 0.0;
    this.#bendDirty = false;
  }

  clone(): Dholak {
    const copy = new Dholak(this.#chaati.sampleRateHz, this.#config);
    copy.#chaati = this.#chaati.clone();
    copy.#dugga = this.#dugga.clone();
    copy.#cavity = this.#cavity.clone();
    copy.#chaatiExc = this.#chaatiExc.clone();
    copy.#duggaExc = this.#duggaExc.clone();
    copy.#lastDuggaBendCents = this.#lastDuggaBendCents;
    copy.#bendDirty = this.#bendDirty;
    return copy;
  }

  maxPoleRadius(): number {
    return Math.max(
      this.#chaati.maxPoleRadius(),
      this.#dugga.maxPoleRadius(),
      this.#cavity.poleRadius,
    );
  }

  processSample(): number {
    const [cDrive] = this.#chaatiExc.nextStep();
    const [dDrive, contourCents] = this.#duggaExc.nextStep();
    const targetCents = flushDenormalUnchecked(
      clampScalar(contourCents + this.#config.bassBend * 120.0, -1200.0, 1200.0),
    );
    if (this.#bendDirty || Math.abs(targetCents - this.#lastDuggaBendCents) > 0.25) {
      const ratio = centsToRatio(targetCents);
      modalBankModulateInPlace.get(this.#dugga)!(ratio, 1.0);
      this.#cavity.modulate(Math.sqrt(ratio), 1.0);
      this.#lastDuggaBendCents = targetCents;
      this.#bendDirty = false;
    }
    const fb = this.#cavity.membraneFeedback();
    const cOut = this.#chaati.processSampleCoupled(cDrive, fb * 0.2);
    const dOut = this.#dugga.processSampleCoupled(dDrive, fb);
    const cavOut = this.#cavity.processSample(dOut + cOut * 0.15);
    return safeSoftClip(cOut * 0.85 + (dOut + cavOut) * 0.9);
  }

  renderBlock(output: Float64Array): void {
    renderBlockAtomic(
      () => this.clone(),
      (staged) => {
        this.#config = staged.#config;
        this.#chaati = staged.#chaati;
        this.#dugga = staged.#dugga;
        this.#cavity = staged.#cavity;
        this.#chaatiExc = staged.#chaatiExc;
        this.#duggaExc = staged.#duggaExc;
        this.#lastDuggaBendCents = staged.#lastDuggaBendCents;
        this.#bendDirty = staged.#bendDirty;
      },
      output,
      validateFloat64Buffer,
    );
  }
}
