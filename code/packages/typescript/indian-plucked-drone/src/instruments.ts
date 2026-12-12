/**
 * Modal body resonators and Sarod, Rudra/Saraswati Veena, and Santoor synthesizers (`IND02`).
 *
 * All body resonators use parallel coupled-form 2D Givens-rotation damped
 * resonators (`<= MAX_MODES = 32`) whose Euclidean norm decays strictly by `r < 1.0`
 * per sample, guaranteeing unconditional passivity at every sample rate in
 * `[8000, 384000]` Hz.
 */

import {
  clampStringFreqHz,
  flushDenormalUnchecked,
  readOwn,
  renderStagedInto,
  validateConfigObject,
  validateMutableOutputBlock,
  validateNumberArray,
  validateSafeNonNegInt,
  validateSeed,
} from "./_internal.js";
import {
  EmptyInputError,
  InvalidInputError,
  LimitExceededError,
  MAX_CONTROL_SECONDS,
  MAX_MODES,
  MAX_STRINGS,
  MAX_STRING_FREQ_HZ,
  MAX_TARAF_STRINGS,
  MIN_STRING_FREQ_HZ,
  OutOfRangeError,
  safeFormatValue,
  validateFinite,
  validateFreqHz,
  validateFrequency,
  validateModeCount,
  validateRange,
  validateSampleRate,
  validateStringCount,
  validateTarafCount,
  validateUnitInterval,
} from "./error.js";
import {
  type JawariConfig,
  sarodJawariConfig,
  validateJawariConfig,
  veenaJawariConfig,
} from "./jawari.js";
import {
  TarafBank,
  type TarafConfig,
  sarod15TarafConfig,
} from "./taraf.js";
import { PluckedString } from "./waveguide.js";

/** Specification for one damped modal resonance in a `ModalBodyResonator`. */
export interface ModalSpec {
  /** Center resonance frequency in Hz. */
  freqHz: number;
  /** Pole radius in `[0.01, 0.9995]` controlling modal ring time. */
  decayRadius: number;
  /** Normalized modal contribution gain in `[0.0, 1.0]`. */
  gain: number;
}

class CoupledMode {
  readonly #cosW: number;
  readonly #sinW: number;
  readonly #radius: number;
  readonly #inputScale: number;
  #u: number;
  #v: number;

  constructor(sampleRateHz: number, rawSpec: unknown) {
    const spec = validateConfigObject("ModalSpec", rawSpec);
    const freq = validateFrequency("mode_freq_hz", readOwn(spec, "freqHz"), sampleRateHz);
    const radius = validateRange("mode_decay_radius", readOwn(spec, "decayRadius"), 0.01, 0.9995);
    const gain = validateUnitInterval("mode_gain", readOwn(spec, "gain"));
    const w = (2.0 * Math.PI * freq) / sampleRateHz;
    this.#cosW = Math.cos(w);
    this.#sinW = Math.sin(w);
    this.#radius = radius;
    this.#inputScale = gain * (1.0 - radius);
    this.#u = 0.0;
    this.#v = 0.0;
  }

  tick(x: number): number {
    const rotU = this.#cosW * this.#u - this.#sinW * this.#v;
    const rotV = this.#sinW * this.#u + this.#cosW * this.#v;
    this.#u = flushDenormalUnchecked(this.#radius * rotU + this.#inputScale * x);
    this.#v = flushDenormalUnchecked(this.#radius * rotV);
    return this.#u;
  }

  reset(): void {
    this.#u = 0.0;
    this.#v = 0.0;
  }

  cloneInto(target: CoupledMode): void {
    target.#u = this.#u;
    target.#v = this.#v;
  }
}

function clampSpecsToSr(
  sr: number,
  raw: readonly (readonly [number, number, number])[],
): ModalSpec[] {
  const maxF = sr * 0.42;
  const out: ModalSpec[] = [];
  for (let i = 0; i < raw.length && out.length < MAX_MODES; i++) {
    const [freqHz, decayRadius, gain] = raw[i];
    if (freqHz >= 25.0 && freqHz <= maxF) {
      out.push({ freqHz, decayRadius, gain });
    }
  }
  return out;
}

/** Veena body voicing variant (Rudra vs. Saraswati Veena). */
export const VeenaVariant = Object.freeze({
  /** Rudra Veena (deep twin *tumbi* gourd resonators). */
  Rudra: "Rudra",
  /** Saraswati Veena (jackfruit wood body + secondary gourd resonator). */
  Saraswati: "Saraswati",
} as const);

export type VeenaVariant = (typeof VeenaVariant)[keyof typeof VeenaVariant];

const VALID_VEENA_VARIANTS = new Set<string>(Object.values(VeenaVariant));

/**
 * Passive parallel coupled-form modal body resonator (up to `MAX_MODES = 32`).
 */
export class ModalBodyResonator {
  readonly #sampleRateHz: number;
  readonly #specs: ModalSpec[];
  readonly #modes: CoupledMode[];
  readonly #dryMix: number;
  readonly #wetMix: number;
  readonly #normScale: number;

  /** Construct a validated `ModalBodyResonator` with up to `MAX_MODES` modes. */
  constructor(
    sampleRateHz: number,
    specs: readonly ModalSpec[],
    dryMix: number,
    wetMix: number,
  ) {
    const sr = validateSampleRate(sampleRateHz);
    if (!Array.isArray(specs)) {
      throw new InvalidInputError(
        `specs must be an array of ModalSpec; got ${safeFormatValue(specs)}`,
      );
    }
    validateModeCount(specs.length);
    const dry = validateUnitInterval("dry_mix", dryMix);
    const wet = validateUnitInterval("wet_mix", wetMix);

    const validatedSpecs: ModalSpec[] = [];
    const modes: CoupledMode[] = [];
    for (let i = 0; i < specs.length; i++) {
      const rawSpec = readOwn(specs, String(i));
      const mode = new CoupledMode(sr, rawSpec);
      const specObj = rawSpec as object;
      validatedSpecs.push({
        freqHz: readOwn(specObj, "freqHz") as number,
        decayRadius: readOwn(specObj, "decayRadius") as number,
        gain: readOwn(specObj, "gain") as number,
      });
      modes.push(mode);
    }
    const normScale = modes.length === 0 ? 0.0 : 1.0 / Math.sqrt(modes.length);

    this.#sampleRateHz = sr;
    this.#specs = validatedSpecs;
    this.#modes = modes;
    this.#dryMix = dry;
    this.#wetMix = wet;
    this.#normScale = normScale;
  }

  /** Hollow *tumbi* gourd body preset for Tanpura. */
  static tanpuraTumbi(sampleRateHz: number, wetMix: number): ModalBodyResonator {
    const sr = validateSampleRate(sampleRateHz);
    const specs = clampSpecsToSr(sr, [
      [115.0, 0.992, 0.55],
      [195.0, 0.990, 0.50],
      [285.0, 0.986, 0.42],
      [430.0, 0.980, 0.35],
      [680.0, 0.972, 0.25],
      [1120.0, 0.960, 0.18],
    ]);
    return new ModalBodyResonator(sr, specs, 0.72, wetMix);
  }

  /** Sitar *tumba* gourd and *tabli* soundboard modal preset. */
  static sitarTumba(sampleRateHz: number, wetMix: number): ModalBodyResonator {
    const sr = validateSampleRate(sampleRateHz);
    const specs = clampSpecsToSr(sr, [
      [135.0, 0.990, 0.48],
      [245.0, 0.988, 0.50],
      [390.0, 0.983, 0.42],
      [640.0, 0.978, 0.32],
      [980.0, 0.970, 0.24],
      [1520.0, 0.962, 0.18],
    ]);
    return new ModalBodyResonator(sr, specs, 0.76, wetMix);
  }

  /** Warm lower-brightness *chamra* goatskin + wood cavity preset for Sarod. */
  static sarodChamra(sampleRateHz: number, wetMix: number): ModalBodyResonator {
    const sr = validateSampleRate(sampleRateHz);
    const specs = clampSpecsToSr(sr, [
      [145.0, 0.986, 0.58],
      [235.0, 0.982, 0.52],
      [340.0, 0.976, 0.40],
      [510.0, 0.968, 0.28],
      [760.0, 0.955, 0.16],
    ]);
    return new ModalBodyResonator(sr, specs, 0.74, wetMix);
  }

  /** Deep hollow *tumbi* gourd preset for Rudra / Saraswati Veena. */
  static veenaTumbi(
    sampleRateHz: number,
    variant: VeenaVariant,
    wetMix: number,
  ): ModalBodyResonator {
    const sr = validateSampleRate(sampleRateHz);
    if (typeof variant !== "string" || !VALID_VEENA_VARIANTS.has(variant)) {
      throw new InvalidInputError(`invalid VeenaVariant: ${safeFormatValue(variant)}`);
    }
    const raw: readonly (readonly [number, number, number])[] =
      variant === VeenaVariant.Rudra
        ? [
            [98.0, 0.994, 0.65],
            [165.0, 0.992, 0.58],
            [260.0, 0.988, 0.46],
            [385.0, 0.982, 0.34],
            [570.0, 0.975, 0.24],
            [890.0, 0.965, 0.16],
            [1320.0, 0.955, 0.12],
          ]
        : [
            [122.0, 0.992, 0.58],
            [210.0, 0.989, 0.52],
            [330.0, 0.984, 0.44],
            [510.0, 0.978, 0.34],
            [790.0, 0.970, 0.24],
            [1240.0, 0.960, 0.16],
            [1850.0, 0.950, 0.11],
          ];
    const specs = clampSpecsToSr(sr, raw);
    return new ModalBodyResonator(sr, specs, 0.70, wetMix);
  }

  /** Bright wooden trapezoid box-zither modal preset for Santoor. */
  static santoorBox(sampleRateHz: number, wetMix: number): ModalBodyResonator {
    const sr = validateSampleRate(sampleRateHz);
    const specs = clampSpecsToSr(sr, [
      [240.0, 0.982, 0.42],
      [420.0, 0.978, 0.46],
      [690.0, 0.972, 0.42],
      [1080.0, 0.965, 0.34],
      [1640.0, 0.955, 0.25],
      [2420.0, 0.945, 0.18],
    ]);
    return new ModalBodyResonator(sr, specs, 0.78, wetMix);
  }

  /** Number of active resonant modes (`0..=MAX_MODES`). */
  get modeCount(): number {
    return this.#modes.length;
  }

  /** Reset all modal states to `0.0`. */
  reset(): void {
    for (let i = 0; i < this.#modes.length; i++) {
      this.#modes[i].reset();
    }
  }

  /** Deep-clone this `ModalBodyResonator` preserving oscillator states. */
  clone(): ModalBodyResonator {
    const copy = new ModalBodyResonator(
      this.#sampleRateHz,
      this.#specs,
      this.#dryMix,
      this.#wetMix,
    );
    for (let i = 0; i < this.#modes.length; i++) {
      this.#modes[i].cloneInto(copy.#modes[i]);
    }
    return copy;
  }

  /** Process one input sample through the parallel modal bank. */
  processSample(input: number): number {
    const raw = validateFinite("input", input);
    const x = flushDenormalUnchecked(Math.max(-4.0, Math.min(4.0, raw)));
    let sum = 0.0;
    for (let i = 0; i < this.#modes.length; i++) {
      sum += this.#modes[i].tick(x);
    }
    const wet = sum * this.#normScale * this.#wetMix;
    return flushDenormalUnchecked(this.#dryMix * x + wet);
  }
}

// ============================================================================
// Sarod
// ============================================================================

/** Configuration for `SarodSynth`. */
export interface SarodConfig {
  /** Tonic *Sa* frequency in Hz. */
  saHz: number;
  /** Initial fretless *baj* string frequency in Hz. */
  bajFreqHz: number;
  /** Rhythmic *chikari* drone string frequencies in Hz. */
  chikariFreqsHz: number[];
  /** Sympathetic *taraf* bank configuration. */
  taraf: TarafConfig;
  /** Warm *chamra* bridge configuration. */
  jawari: JawariConfig;
  /** *Java* plectrum attack transient crispness in `[0.0, 1.0]`. */
  javaCrispness: number;
  /** Body resonance wet mix in `[0.0, 1.0]`. */
  bodyResonance: number;
  /** Deterministic PRNG seed (`bigint` or non-negative safe integer). */
  seed: bigint | number;
}

/** Return default Sarod preset tuned to `saHz` (e.g. `196.0` Hz G3). */
export function defaultSarodConfig(saHz: number): SarodConfig {
  const sa = validateFreqHz("sa_hz", saHz);
  return {
    saHz: sa,
    bajFreqHz: sa,
    chikariFreqsHz: [clampStringFreqHz(sa * 2.0), clampStringFreqHz(sa * 3.0)],
    taraf: sarod15TarafConfig(sa),
    jawari: sarodJawariConfig(),
    javaCrispness: 0.72,
    bodyResonance: 0.42,
    seed: 0x5a20_d001n,
  };
}

/**
 * Fretless Sarod waveguide synthesizer with *java* transient, *chikari*, *taraf*,
 * and warm lower-brightness *chamra* body resonance.
 */
export class SarodSynth {
  readonly #sampleRateHz: number;
  #baj: PluckedString;
  #chikari: PluckedString[];
  #taraf: TarafBank;
  #body: ModalBodyResonator;
  #warmthLp: number;
  readonly #warmthCoeff: number;
  readonly #javaCrispness: number;
  #javaEnv: number;
  readonly #javaDecay: number;

  /** Construct a validated `SarodSynth`. */
  constructor(sampleRateHz: number, config: SarodConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validateConfigObject("SarodConfig", config);
    validateFrequency("sa_hz", readOwn(cfg, "saHz"), sr);
    const chikariFreqsHz = validateNumberArray("chikari_freq_hz", readOwn(cfg, "chikariFreqsHz"));
    const rawTaraf = validateConfigObject("TarafConfig", readOwn(cfg, "taraf"));
    const rawTarafFreqs = readOwn(rawTaraf, "frequenciesHz");
    if (!Array.isArray(rawTarafFreqs)) {
      throw new InvalidInputError(
        `taraf.frequenciesHz must be an array; got ${safeFormatValue(rawTarafFreqs)}`,
      );
    }
    validateTarafCount(rawTarafFreqs.length);
    const totalStrings = 1 + chikariFreqsHz.length + rawTarafFreqs.length;
    validateStringCount("sarod_total_strings", totalStrings);

    const javaCrispness = validateUnitInterval("java_crispness", readOwn(cfg, "javaCrispness"));
    const bodyRes = validateUnitInterval("body_resonance", readOwn(cfg, "bodyResonance"));
    const jawari = validateJawariConfig(readOwn(cfg, "jawari"));
    const seedU64 = validateSeed(readOwn(cfg, "seed"));

    const baj = new PluckedString(
      sr,
      {
        freqHz: readOwn(cfg, "bajFreqHz") as number,
        decay: 0.9958,
        damping: 0.34,
        pluckPos: 0.12,
        bendSmoothingSeconds: 0.015,
        jawari,
      },
      seedU64,
    );

    const chikari: PluckedString[] = [];
    for (let i = 0; i < chikariFreqsHz.length; i++) {
      const cSeed = seedU64 ^ BigInt.asUintN(64, (BigInt(i) + 10n) * 0x517c_c1b7n);
      chikari.push(
        new PluckedString(
          sr,
          {
            freqHz: chikariFreqsHz[i],
            decay: 0.9935,
            damping: 0.28,
            pluckPos: 0.16,
            bendSmoothingSeconds: 0.0,
            jawari,
          },
          cSeed,
        ),
      );
    }

    const taraf = new TarafBank(sr, rawTaraf as TarafConfig, seedU64 ^ 0xa5a5_1234n);
    const body = ModalBodyResonator.sarodChamra(sr, bodyRes);
    const cutoff = Math.min(2_800.0, sr * 0.4);
    const warmthCoeff = Math.exp((-2.0 * Math.PI * cutoff) / sr);
    const javaDecay = Math.exp(-1.0 / (0.004 * sr));

    this.#sampleRateHz = sr;
    this.#baj = baj;
    this.#chikari = chikari;
    this.#taraf = taraf;
    this.#body = body;
    this.#warmthLp = 0.0;
    this.#warmthCoeff = warmthCoeff;
    this.#javaCrispness = javaCrispness;
    this.#javaEnv = 0.0;
    this.#javaDecay = javaDecay;
  }

  /** Configured sample rate in Hz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Current effective pitch of the *baj* string in Hz. */
  get bajEffectiveFreqHz(): number {
    return this.#baj.effectiveFreqHz();
  }

  /** Cloned snapshot of the *taraf* sympathetic bank. */
  get taraf(): TarafBank {
    return this.#taraf.clone();
  }

  /** Number of *taraf* sympathetic strings. */
  get tarafLength(): number {
    return this.#taraf.length;
  }

  /**
   * Pluck the fretless *baj* string at `freqHz` with *java* plectrum transient.
   *
   * Transactional: validates all arguments before mutating string state.
   */
  pluckBaj(freqHz: number, velocity: number, glideSeconds: number): void {
    const freq = validateFrequency("freq_hz", freqHz, this.#sampleRateHz);
    const vel = validateUnitInterval("velocity", velocity);
    const glide = validateRange("glide_seconds", glideSeconds, 0.0, MAX_CONTROL_SECONDS);
    this.#baj.setTargetFrequency(freq, glide);
    this.#baj.pluck(vel, null, 0.68);
    this.#baj.injectTransient(0.28 * vel * this.#javaCrispness);
    this.#javaEnv = Math.min(0.6, this.#javaEnv + 0.35 * vel * this.#javaCrispness);
  }

  /** Glide the fretless *baj* string smoothly to `freqHz` without re-plucking (*meend*). */
  glideTo(freqHz: number, glideSeconds: number): void {
    this.#baj.setTargetFrequency(freqHz, glideSeconds);
  }

  /** Set continuous *meend* pitch bend in `[-700.0, 700.0]` cents. */
  setMeendCents(cents: number): void {
    this.#baj.setPitchBendCentsBounded(cents, -700.0, 700.0);
  }

  /** Strum all *chikari* rhythmic drone strings. */
  strumChikari(velocity: number): void {
    const vel = validateUnitInterval("velocity", velocity);
    for (let i = 0; i < this.#chikari.length; i++) {
      this.#chikari[i].pluck(vel * 0.75, null, 0.62);
    }
  }

  /** Pluck a specific *taraf* sympathetic string by index. */
  pluckTaraf(index: number, velocity: number): void {
    this.#taraf.pluckString(index, velocity);
  }

  /** Update the *taraf* bridge admittance (`|k| < 1.0`). */
  setTarafBridgeAdmittance(k: number): void {
    this.#taraf.setBridgeAdmittance(k);
  }

  /** Reset all strings, sympathetic bank, and body resonance. */
  reset(): void {
    this.#baj.reset();
    for (let i = 0; i < this.#chikari.length; i++) {
      this.#chikari[i].reset();
    }
    this.#taraf.reset();
    this.#body.reset();
    this.#warmthLp = 0.0;
    this.#javaEnv = 0.0;
  }

  /** Render one Sarod audio sample. */
  processSample(): number {
    const [, bajAudio] = this.#baj.tickWithExcitation(0.0);
    let chikariSum = 0.0;
    for (let i = 0; i < this.#chikari.length; i++) {
      chikariSum += this.#chikari[i].processSample();
    }
    const tarafOut = this.#taraf.processSample(bajAudio);

    const javaClick = this.#javaEnv * 0.18;
    this.#javaEnv = flushDenormalUnchecked(this.#javaEnv * this.#javaDecay);

    const rawMix = bajAudio * 0.72 + chikariSum * 0.20 + tarafOut * 0.35 + javaClick;
    const bodyOut = this.#body.processSample(rawMix);
    this.#warmthLp = flushDenormalUnchecked(
      (1.0 - this.#warmthCoeff) * bodyOut + this.#warmthCoeff * this.#warmthLp,
    );
    return flushDenormalUnchecked(Math.max(-1.0, Math.min(1.0, this.#warmthLp)));
  }

  /** Render a block of Sarod audio samples (`output.length <= MAX_BLOCK_SAMPLES`). */
  renderBlock(output: Float64Array): void {
    const out = validateMutableOutputBlock(output);
    renderStagedInto(
      out,
      () => ({
        baj: this.#baj.clone(),
        chikari: this.#chikari.map((s) => s.clone()),
        taraf: this.#taraf.clone(),
        body: this.#body.clone(),
        warmthLp: this.#warmthLp,
        javaEnv: this.#javaEnv,
      }),
      (backup) => {
        this.#baj = backup.baj;
        this.#chikari = backup.chikari;
        this.#taraf = backup.taraf;
        this.#body = backup.body;
        this.#warmthLp = backup.warmthLp;
        this.#javaEnv = backup.javaEnv;
      },
      () => this.processSample(),
    );
  }
}

// ============================================================================
// Rudra / Saraswati Veena
// ============================================================================

/** Configuration for `VeenaSynth`. */
export interface VeenaConfig {
  /** Rudra or Saraswati Veena body voicing. */
  variant: VeenaVariant;
  /** Tonic *Sa* frequency in Hz. */
  saHz: number;
  /** Initial melody string pitch in Hz. */
  melodyFreqHz: number;
  /** *Tala* / *chikari* drone string frequencies in Hz. */
  talaFreqsHz: number[];
  /** Bridge configuration. */
  jawari: JawariConfig;
  /** *Gamaka* / *kampita* deflection modulation rate in Hz (`[0.0, 25.0]`). */
  gamakaRateHz: number;
  /** *Gamaka* / *kampita* deflection depth in cents (`[0.0, 700.0]`). */
  gamakaDepthCents: number;
  /** *Tumbi* modal body mix in `[0.0, 1.0]`. */
  bodyResonance: number;
  /** Deterministic PRNG seed (`bigint` or non-negative safe integer). */
  seed: bigint | number;
}

/** Return preset for Rudra or Saraswati Veena tuned to `saHz`. */
export function defaultVeenaConfig(variant: VeenaVariant, saHz: number): VeenaConfig {
  if (typeof variant !== "string" || !VALID_VEENA_VARIANTS.has(variant)) {
    throw new InvalidInputError(`invalid VeenaVariant: ${safeFormatValue(variant)}`);
  }
  const sa = validateFreqHz("sa_hz", saHz);
  return {
    variant,
    saHz: sa,
    melodyFreqHz: sa,
    talaFreqsHz: [clampStringFreqHz(sa * 1.5), clampStringFreqHz(sa * 2.0), sa],
    jawari: veenaJawariConfig(),
    gamakaRateHz: 4.5,
    gamakaDepthCents: 45.0,
    bodyResonance: 0.55,
    seed: 0xbee4_a001n,
  };
}

/**
 * Rudra / Saraswati Veena waveguide synthesizer with *gamaka* / *kampita* deflection
 * modulation and hollow *tumbi* modal gourd body resonator.
 */
export class VeenaSynth {
  readonly #sampleRateHz: number;
  readonly #variant: VeenaVariant;
  #melody: PluckedString;
  #tala: PluckedString[];
  #body: ModalBodyResonator;
  #gamakaRateHz: number;
  #gamakaDepthCents: number;
  #gamakaPhase: number;
  #baseBendCents: number;

  /** Construct a validated `VeenaSynth`. */
  constructor(sampleRateHz: number, config: VeenaConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validateConfigObject("VeenaConfig", config);
    const rawVariant = readOwn(cfg, "variant");
    if (typeof rawVariant !== "string" || !VALID_VEENA_VARIANTS.has(rawVariant)) {
      throw new InvalidInputError(`invalid VeenaVariant: ${safeFormatValue(rawVariant)}`);
    }
    const variant = rawVariant as VeenaVariant;

    validateFrequency("sa_hz", readOwn(cfg, "saHz"), sr);
    const talaFreqsHz = validateNumberArray("tala_freq_hz", readOwn(cfg, "talaFreqsHz"));
    const total = 1 + talaFreqsHz.length;
    validateStringCount("veena_total_strings", total);

    const gamakaRateHz = validateRange("gamaka_rate_hz", readOwn(cfg, "gamakaRateHz"), 0.0, 25.0);
    const gamakaDepthCents = validateRange(
      "gamaka_depth_cents",
      readOwn(cfg, "gamakaDepthCents"),
      0.0,
      700.0,
    );
    const bodyRes = validateUnitInterval("body_resonance", readOwn(cfg, "bodyResonance"));
    const jawari = validateJawariConfig(readOwn(cfg, "jawari"));
    const seedU64 = validateSeed(readOwn(cfg, "seed"));

    const melody = new PluckedString(
      sr,
      {
        freqHz: readOwn(cfg, "melodyFreqHz") as number,
        decay: 0.9972,
        damping: 0.24,
        pluckPos: 0.18,
        bendSmoothingSeconds: 0.0,
        jawari,
      },
      seedU64,
    );

    const tala: PluckedString[] = [];
    for (let i = 0; i < talaFreqsHz.length; i++) {
      const tSeed = seedU64 ^ BigInt.asUintN(64, (BigInt(i) + 1n) * 0x9e37_79b9n);
      tala.push(
        new PluckedString(
          sr,
          {
            freqHz: talaFreqsHz[i],
            decay: 0.9960,
            damping: 0.26,
            pluckPos: 0.16,
            bendSmoothingSeconds: 0.0,
            jawari,
          },
          tSeed,
        ),
      );
    }

    const body = ModalBodyResonator.veenaTumbi(sr, variant, bodyRes);

    this.#sampleRateHz = sr;
    this.#variant = variant;
    this.#melody = melody;
    this.#tala = tala;
    this.#body = body;
    this.#gamakaRateHz = gamakaRateHz;
    this.#gamakaDepthCents = gamakaDepthCents;
    this.#gamakaPhase = 0.0;
    this.#baseBendCents = 0.0;
  }

  /** Configured sample rate in Hz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Configured Veena variant (`Rudra` or `Saraswati`). */
  get variant(): VeenaVariant {
    return this.#variant;
  }

  /** Current effective melody pitch in Hz (including *gamaka* deflection). */
  get effectiveMelodyFreqHz(): number {
    return this.#melody.effectiveFreqHz();
  }

  /** Number of modes in the *tumbi* body resonator. */
  get bodyModeCount(): number {
    return this.#body.modeCount;
  }

  /**
   * Configure *gamaka* / *kampita* deflection modulation rate (`[0, 25]` Hz) and depth (`[0, 700]` cents).
   *
   * Transactional: validates both parameters before mutating state.
   */
  setGamaka(rateHz: number, depthCents: number): void {
    const rate = validateRange("gamaka_rate_hz", rateHz, 0.0, 25.0);
    const depth = validateRange("gamaka_depth_cents", depthCents, 0.0, 700.0);
    this.#gamakaRateHz = rate;
    this.#gamakaDepthCents = depth;
  }

  /** Set steady upward string deflection bias in `[0.0, 700.0]` cents. */
  setBaseDeflectionCents(cents: number): void {
    this.#baseBendCents = validateRange("base_deflection_cents", cents, 0.0, 700.0);
  }

  /**
   * Pluck the main Veena string at `freqHz`.
   *
   * Transactional: validates both parameters before mutating state.
   */
  pluckMelody(freqHz: number, velocity: number): void {
    const freq = validateFrequency("freq_hz", freqHz, this.#sampleRateHz);
    const vel = validateUnitInterval("velocity", velocity);
    this.#melody.setTargetFrequency(freq, 0.0);
    this.#melody.pluck(vel, null, 0.70);
  }

  /** Strum *tala* drone strings. */
  strumTala(velocity: number): void {
    const vel = validateUnitInterval("velocity", velocity);
    for (let i = 0; i < this.#tala.length; i++) {
      this.#tala[i].pluck(vel * 0.7, null, 0.60);
    }
  }

  /** Reset all strings, *gamaka* phase, and *tumbi* resonator. */
  reset(): void {
    this.#melody.reset();
    for (let i = 0; i < this.#tala.length; i++) {
      this.#tala[i].reset();
    }
    this.#body.reset();
    this.#gamakaPhase = 0.0;
  }

  /** Render one Veena audio sample. */
  processSample(): number {
    const lfo = 0.5 * (1.0 - Math.cos(2.0 * Math.PI * this.#gamakaPhase));
    const totalCents = Math.max(
      0.0,
      Math.min(700.0, this.#baseBendCents + this.#gamakaDepthCents * lfo),
    );
    this.#melody.setPitchBendImmediateBounded(totalCents, 0.0, 700.0);
    this.#gamakaPhase += this.#gamakaRateHz / this.#sampleRateHz;
    if (this.#gamakaPhase >= 1.0) {
      this.#gamakaPhase -= Math.floor(this.#gamakaPhase);
    }

    const melodyOut = this.#melody.processSample();
    let talaSum = 0.0;
    for (let i = 0; i < this.#tala.length; i++) {
      talaSum += this.#tala[i].processSample();
    }
    const mix = melodyOut * 0.78 + talaSum * 0.18;
    return flushDenormalUnchecked(Math.max(-1.0, Math.min(1.0, this.#body.processSample(mix))));
  }

  /** Render a block of Veena samples (`output.length <= MAX_BLOCK_SAMPLES`). */
  renderBlock(output: Float64Array): void {
    const out = validateMutableOutputBlock(output);
    renderStagedInto(
      out,
      () => ({
        melody: this.#melody.clone(),
        tala: this.#tala.map((s) => s.clone()),
        body: this.#body.clone(),
        gamakaPhase: this.#gamakaPhase,
      }),
      (backup) => {
        this.#melody = backup.melody;
        this.#tala = backup.tala;
        this.#body = backup.body;
        this.#gamakaPhase = backup.gamakaPhase;
      },
      () => this.processSample(),
    );
  }
}

// ============================================================================
// Santoor
// ============================================================================

/** Specification for one multi-string course on a `SantoorSynth`. */
export interface SantoorCourse {
  /** Nominal course pitch in Hz. */
  freqHz: number;
  /** Number of unison-detuned strings in this course (`1..=4`). */
  stringsInCourse: number;
  /** Symmetric course detune spread in cents (`[0.0, 25.0]`). */
  detuneCents: number;
}

/** Configuration for `SantoorSynth`. */
export interface SantoorConfig {
  /** Hammered string courses (total strings across courses must be `1..=MAX_STRINGS`). */
  courses: SantoorCourse[];
  /** Dual-strike *mezrab* mallet bounce delay in seconds (`[0.0005, 0.02]`). */
  dualStrikeDelaySeconds: number;
  /** Secondary *mezrab* strike amplitude ratio in `[0.0, 0.8]`. */
  dualStrikeRatio: number;
  /** Box resonator mix in `[0.0, 1.0]`. */
  bodyResonance: number;
  /** Deterministic PRNG seed (`bigint` or non-negative safe integer). */
  seed: bigint | number;
}

/** Return standard 10-course triple-string Kashmiri Santoor preset (30 strings <= `MAX_STRINGS`). */
export function standard10CoursesSantoorConfig(saHz: number): SantoorConfig {
  const sa = validateFreqHz("sa_hz", saHz);
  const ratios = [1.0, 9.0 / 8.0, 5.0 / 4.0, 4.0 / 3.0, 3.0 / 2.0, 5.0 / 3.0, 15.0 / 8.0, 2.0, 9.0 / 4.0, 5.0 / 2.0];
  const courses: SantoorCourse[] = ratios.map((r) => ({
    freqHz: clampStringFreqHz(sa * r),
    stringsInCourse: 3,
    detuneCents: 3.0,
  }));
  return {
    courses,
    dualStrikeDelaySeconds: 0.0028,
    dualStrikeRatio: 0.48,
    bodyResonance: 0.36,
    seed: 0x5a47_0001n,
  };
}

interface CourseSlot {
  readonly startIdx: number;
  readonly count: number;
  pendingBounceSamples: number | null;
  pendingBounceVelocity: number;
}

/**
 * Hammered box-zither Santoor synthesizer with multi-course detune shimmer,
 * dual-strike *mezrab* excitation, short bright decay, and wooden box resonance.
 */
export class SantoorSynth {
  readonly #sampleRateHz: number;
  #strings: PluckedString[];
  readonly #courses: CourseSlot[];
  #body: ModalBodyResonator;
  readonly #dualStrikeSamples: number;
  readonly #dualStrikeRatio: number;
  readonly #normScale: number;

  /** Construct a validated `SantoorSynth`. */
  constructor(sampleRateHz: number, config: SantoorConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const cfg = validateConfigObject("SantoorConfig", config);
    const rawCourses = readOwn(cfg, "courses");
    if (!Array.isArray(rawCourses)) {
      throw new InvalidInputError(
        `courses must be an array of SantoorCourse; got ${safeFormatValue(rawCourses)}`,
      );
    }
    if (rawCourses.length === 0) {
      throw new EmptyInputError("courses");
    }

    const dualDelay = validateRange(
      "dual_strike_delay_seconds",
      readOwn(cfg, "dualStrikeDelaySeconds"),
      0.0005,
      0.02,
    );
    const dualRatio = validateRange("dual_strike_ratio", readOwn(cfg, "dualStrikeRatio"), 0.0, 0.8);
    const bodyRes = validateUnitInterval("body_resonance", readOwn(cfg, "bodyResonance"));
    const seedU64 = validateSeed(readOwn(cfg, "seed"));

    let totalStrings = 0;
    const validatedCourses: SantoorCourse[] = [];
    for (let i = 0; i < rawCourses.length; i++) {
      const c = validateConfigObject("SantoorCourse", readOwn(rawCourses, String(i)));
      const n = validateSafeNonNegInt("strings_in_course", readOwn(c, "stringsInCourse"));
      if (n === 0 || n > 4) {
        throw new OutOfRangeError("strings_in_course", `must be in [1, 4], got ${n}`);
      }
      const freqHz = validateFrequency("course_freq_hz", readOwn(c, "freqHz"), sr);
      const detuneCents = validateRange("detune_cents", readOwn(c, "detuneCents"), 0.0, 25.0);
      totalStrings += n;
      if (totalStrings > MAX_STRINGS) {
        throw new LimitExceededError("MAX_STRINGS", totalStrings, MAX_STRINGS);
      }
      validatedCourses.push({ freqHz, stringsInCourse: n, detuneCents });
    }
    validateStringCount("santoor_total_strings", totalStrings);

    const maxFreq = Math.min(sr * 0.45, MAX_STRING_FREQ_HZ);
    const strings: PluckedString[] = [];
    const courses: CourseSlot[] = [];
    let seedCounter = 1n;

    for (let ci = 0; ci < validatedCourses.length; ci++) {
      const c = validatedCourses[ci];
      const startIdx = strings.length;
      const n = c.stringsInCourse;
      for (let i = 0; i < n; i++) {
        const offsetCents = n === 1 ? 0.0 : ((i / (n - 1)) * 2.0 - 1.0) * c.detuneCents;
        const f = Math.max(
          MIN_STRING_FREQ_HZ,
          Math.min(maxFreq, c.freqHz * Math.pow(2.0, offsetCents / 1200.0)),
        );
        const strSeed = seedU64 ^ BigInt.asUintN(64, seedCounter * 0x9e37_79b9n);
        strings.push(
          new PluckedString(
            sr,
            {
              freqHz: f,
              decay: 0.9922,
              damping: 0.08,
              pluckPos: 0.22,
              bendSmoothingSeconds: 0.0,
              jawari: null,
            },
            strSeed,
          ),
        );
        seedCounter += 1n;
      }
      courses.push({
        startIdx,
        count: n,
        pendingBounceSamples: null,
        pendingBounceVelocity: 0.0,
      });
    }

    const body = ModalBodyResonator.santoorBox(sr, bodyRes);
    const dualStrikeSamples = Math.max(1, Math.round(dualDelay * sr));
    const normScale = 1.0 / Math.sqrt(strings.length);

    this.#sampleRateHz = sr;
    this.#strings = strings;
    this.#courses = courses;
    this.#body = body;
    this.#dualStrikeSamples = dualStrikeSamples;
    this.#dualStrikeRatio = dualRatio;
    this.#normScale = normScale;
  }

  /** Configured sample rate in Hz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Number of multi-string courses. */
  get courseCount(): number {
    return this.#courses.length;
  }

  /** Total physical strings across all courses (`<= MAX_STRINGS`). */
  get totalStrings(): number {
    return this.#strings.length;
  }

  /**
   * Strike a course with *mezrab* mallet excitation (triggers primary hit + scheduled dual-strike bounce).
   *
   * Transactional: validates `courseIndex` and `velocity` before mutating state.
   */
  strikeCourse(courseIndex: number, velocity: number): void {
    const idx = validateSafeNonNegInt("course_index", courseIndex);
    const vel = validateUnitInterval("velocity", velocity);
    const courseLen = this.#courses.length;
    if (idx >= courseLen) {
      throw new OutOfRangeError(
        "course_index",
        `index ${idx} out of bounds for ${courseLen} courses`,
      );
    }
    const slot = this.#courses[idx];
    for (let i = slot.startIdx; i < slot.startIdx + slot.count; i++) {
      this.#strings[i].pluck(vel, 0.24, 0.92);
      this.#strings[i].injectTransient(0.22 * vel);
    }
    if (this.#dualStrikeRatio > 0.0 && vel > 0.0) {
      slot.pendingBounceSamples = this.#dualStrikeSamples;
      slot.pendingBounceVelocity = vel * this.#dualStrikeRatio;
    }
  }

  /** Reset all courses, pending bounces, and box resonator. */
  reset(): void {
    for (let i = 0; i < this.#strings.length; i++) {
      this.#strings[i].reset();
    }
    for (let i = 0; i < this.#courses.length; i++) {
      this.#courses[i].pendingBounceSamples = null;
      this.#courses[i].pendingBounceVelocity = 0.0;
    }
    this.#body.reset();
  }

  /** Render one Santoor audio sample. */
  processSample(): number {
    for (let ci = 0; ci < this.#courses.length; ci++) {
      const c = this.#courses[ci];
      if (c.pendingBounceSamples !== null) {
        if (c.pendingBounceSamples === 0) {
          const bvel = c.pendingBounceVelocity;
          for (let i = c.startIdx; i < c.startIdx + c.count; i++) {
            this.#strings[i].pluck(bvel, 0.18, 0.95);
          }
          c.pendingBounceSamples = null;
        } else {
          c.pendingBounceSamples -= 1;
        }
      }
    }

    let sum = 0.0;
    for (let i = 0; i < this.#strings.length; i++) {
      sum += this.#strings[i].processSample();
    }
    const mixed = sum * this.#normScale * 1.6;
    return flushDenormalUnchecked(Math.max(-1.0, Math.min(1.0, this.#body.processSample(mixed))));
  }

  /** Render a block of Santoor samples (`output.length <= MAX_BLOCK_SAMPLES`). */
  renderBlock(output: Float64Array): void {
    const out = validateMutableOutputBlock(output);
    renderStagedInto(
      out,
      () => ({
        strings: this.#strings.map((s) => s.clone()),
        courses: this.#courses.map((c) => ({ ...c })),
        body: this.#body.clone(),
      }),
      (backup) => {
        this.#strings = backup.strings;
        for (let i = 0; i < this.#courses.length; i++) {
          this.#courses[i].pendingBounceSamples = backup.courses[i].pendingBounceSamples;
          this.#courses[i].pendingBounceVelocity = backup.courses[i].pendingBounceVelocity;
        }
        this.#body = backup.body;
      },
      () => this.processSample(),
    );
  }
}
