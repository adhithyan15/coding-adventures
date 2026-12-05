/**
 * **Sarangi** — Bowed fretless lute with 3 main gut strings and up to
 * `MAX_TARAF_STRINGS = 36` sympathetic strings (`IND03`).
 *
 * Combines:
 * - Friedlander/Helmholtz stick-slip bow-string friction interaction across
 *   3 main gut strings (*Baaj*, *Madhyam*, *Kharaj*)
 * - Continuous fingernail-slide *meend* and *gamaka* / *murki* expression
 * - Up to `MAX_TARAF_STRINGS = 36` pre-allocated sympathetic *taraf* strings
 *   coupled passively via a normalized Kelly-Lochbaum scattering bridge
 *   junction (`|k| < 1`, strictly dissipative when unbowed)
 * - Passive skin-and-wood belly `FormantBank` (`<= MAX_FORMANTS = 16`, `|p| < 1`)
 */

import { flushDenormalUnchecked, readOwn, safeFormatValue } from "./_internal.js";
import { validateConfigObject, validateU64Seed, validateVoiceIndex } from "./_validate.js";
import {
  DcBlocker,
  FormantBank,
  OnePoleLoss,
  PitchExpression,
  SplitMix64,
  WaveguideDelay,
  validateFormantSpec,
  type FormantSpec,
} from "./bore.js";
import {
  InvalidInputError,
  LimitExceededError,
  MAX_FORMANTS,
  MAX_MAIN_STRINGS,
  MAX_POLE_RADIUS,
  MAX_TARAF_STRINGS,
  MIN_FREQ_HZ,
  NonFiniteOutputError,
  OutOfRangeError,
  ShapeMismatchError,
  safeSoftClip,
  validateBridgeCoupling,
  validateFrequencyHz,
  validateOutputBuffer,
  validatePoleRadius,
  validateRangeFinite,
  validateSampleRate,
} from "./error.js";

/** Configuration for a single sympathetic *taraf* string. */
export interface TarafStringConfig {
  /** Resonant frequency in Hz (`[20.0, (sr * 0.45).min(20_000.0)]`). */
  freqHz: number;
  /** String reflection lowpass damping pole (`[0.0, MAX_POLE_RADIUS]`). */
  damping: number;
  /** Passive bridge coupling admittance scale (`[-MAX_BRIDGE_COUPLING, MAX_BRIDGE_COUPLING]`, `|k| < 1`). */
  coupling: number;
}

/** Validate and canonicalize a `TarafStringConfig` against `sampleRateHz`. */
export function validateTarafStringConfig(
  config: unknown,
  sampleRateHz: unknown,
): TarafStringConfig {
  const sr = validateSampleRate(sampleRateHz);
  const obj = validateConfigObject("TarafStringConfig", config);
  const freqHz = validateFrequencyHz("taraf.freq_hz", readOwn(obj, "freqHz"), sr);
  const damping = validatePoleRadius("taraf.damping", readOwn(obj, "damping"));
  if (damping < 0.0) {
    throw new OutOfRangeError("taraf.damping", `must be >= 0.0, got ${damping}`);
  }
  const coupling = validateBridgeCoupling("taraf.coupling", readOwn(obj, "coupling"));
  return { freqHz, damping, coupling };
}

/** Configuration for a `Sarangi` bowed fretless lute. */
export interface SarangiConfig {
  /** Sample rate in Hz (`[8_000.0, 384_000.0]`). */
  sampleRateHz: number;
  /** Base tuning of the 3 main gut strings (`Baaj`, `Madhyam`, `Kharaj`). */
  mainStringFreqsHz: [number, number, number];
  /** Initial active main string index (`0..2`). */
  activeString: number;
  /** Bow downward force (`[0.0, 2.0]`). */
  bowForce: number;
  /** Bow velocity (`[-2.0, 2.0]`). */
  bowVelocity: number;
  /** Bow contact position ratio along string (`[0.02, 0.45]`). */
  bowPosition: number;
  /** Main gut string reflection damping (`[0.0, MAX_POLE_RADIUS]`). */
  stringDamping: number;
  /** Global passive bridge coupling (`[0.0, MAX_BRIDGE_COUPLING]`, `|k| < 1`). */
  bridgeCoupling: number;
  /** Continuous fingernail-slide *meend* glide time in seconds (`[0.0, MAX_GLIDE_SECONDS]`). */
  meendGlideSeconds: number;
  /** *Gamaka* vibrato rate in Hz (`[0.0, 30.0]`). */
  gamakaRateHz: number;
  /** *Gamaka* vibrato depth in cents (`[0.0, MAX_ORNAMENT_CENTS]`). */
  gamakaDepthCents: number;
  /** Sympathetic *taraf* string bank (`<= MAX_TARAF_STRINGS = 36`). */
  tarafStrings: TarafStringConfig[];
  /** Skin-and-wood body formant bank (`<= MAX_FORMANTS = 16`). */
  bodyFormants: FormantSpec[];
  /** Deterministic PRNG seed for subtle bow-hair rosin micro-texture. */
  seed: bigint | number;
}

/** Default skin-and-wood body formants adapted for `sampleRateHz`. */
export function defaultSarangiBodyFormants(sampleRateHz: number): FormantSpec[] {
  const sr = validateSampleRate(sampleRateHz);
  const nyqSafe = Math.min(sr * 0.42, 20_000.0);
  const specs: FormantSpec[] = [
    { freqHz: 260.0, bandwidthHz: 85.0, gain: 1.15 },
    { freqHz: 540.0, bandwidthHz: 130.0, gain: 1.35 },
    { freqHz: 1_180.0, bandwidthHz: 190.0, gain: 1.2 },
    { freqHz: 2_350.0, bandwidthHz: 280.0, gain: 0.9 },
  ];
  return specs.filter((s) => s.freqHz <= nyqSafe);
}

/** Sensible default Sarangi configuration with 11 sympathetic *taraf* strings. */
export function defaultSarangiConfig(sampleRateHz: number): SarangiConfig {
  const sr = validateSampleRate(sampleRateHz);
  const sa = Math.min(261.625_565_300_598_6, sr * 0.35);
  const ratios = [
    1.0,
    9.0 / 8.0,
    5.0 / 4.0,
    4.0 / 3.0,
    3.0 / 2.0,
    5.0 / 3.0,
    15.0 / 8.0,
    2.0,
    2.0 * (9.0 / 8.0),
    2.0 * (5.0 / 4.0),
    2.0 * (3.0 / 2.0),
  ];
  const nyqSafe = Math.min(sr * 0.42, 20_000.0);
  const tarafStrings: TarafStringConfig[] = ratios.map((r) => ({
    freqHz: Math.min(nyqSafe, Math.max(MIN_FREQ_HZ, sa * r)),
    damping: 0.12,
    coupling: 0.75,
  }));
  return {
    sampleRateHz: sr,
    mainStringFreqsHz: [sa, Math.max(MIN_FREQ_HZ, sa * 0.75), Math.max(MIN_FREQ_HZ, sa * 0.5)],
    activeString: 0,
    bowForce: 0.85,
    bowVelocity: 0.42,
    bowPosition: 0.21,
    stringDamping: 0.04,
    bridgeCoupling: 0.65,
    meendGlideSeconds: 0.045,
    gamakaRateHz: 5.8,
    gamakaDepthCents: 14.0,
    tarafStrings,
    bodyFormants: defaultSarangiBodyFormants(sr),
    seed: 0x5a2a_0001_0000_0001n,
  };
}

/**
 * Validate and canonicalize all fields, rejecting `tarafStrings.length > MAX_TARAF_STRINGS`
 * and `bodyFormants.length > MAX_FORMANTS`.
 */
export function validateSarangiConfig(config: unknown): SarangiConfig {
  const obj = validateConfigObject("SarangiConfig", config);
  const sampleRateHz = validateSampleRate(readOwn(obj, "sampleRateHz"));

  const rawMainFreqs = readOwn(obj, "mainStringFreqsHz");
  if (!Array.isArray(rawMainFreqs)) {
    throw new InvalidInputError(
      `mainStringFreqsHz must be an array of 3 numbers; got ${safeFormatValue(rawMainFreqs)}`,
    );
  }
  if (rawMainFreqs.length !== MAX_MAIN_STRINGS) {
    throw new ShapeMismatchError(
      `mainStringFreqsHz must have length ${MAX_MAIN_STRINGS}, got ${rawMainFreqs.length}`,
    );
  }
  const mainStringFreqsHz: [number, number, number] = [
    validateFrequencyHz("main_string_freqs_hz", readOwn(rawMainFreqs, "0"), sampleRateHz),
    validateFrequencyHz("main_string_freqs_hz", readOwn(rawMainFreqs, "1"), sampleRateHz),
    validateFrequencyHz("main_string_freqs_hz", readOwn(rawMainFreqs, "2"), sampleRateHz),
  ];

  const activeString = validateVoiceIndex(
    "active_string",
    readOwn(obj, "activeString"),
    MAX_MAIN_STRINGS,
  );
  const bowForce = validateRangeFinite("bow_force", readOwn(obj, "bowForce"), 0.0, 2.0);
  const bowVelocity = validateRangeFinite("bow_velocity", readOwn(obj, "bowVelocity"), -2.0, 2.0);
  const bowPosition = validateRangeFinite("bow_position", readOwn(obj, "bowPosition"), 0.02, 0.45);
  const stringDamping = validatePoleRadius("string_damping", readOwn(obj, "stringDamping"));
  if (stringDamping < 0.0) {
    throw new OutOfRangeError("string_damping", `must be >= 0.0, got ${stringDamping}`);
  }
  const bridgeCoupling = validateBridgeCoupling(
    "bridge_coupling",
    readOwn(obj, "bridgeCoupling"),
  );
  if (bridgeCoupling < 0.0) {
    throw new OutOfRangeError("bridge_coupling", `must be >= 0.0, got ${bridgeCoupling}`);
  }

  const rawGlide = readOwn(obj, "meendGlideSeconds");
  const rawRate = readOwn(obj, "gamakaRateHz");
  const rawDepth = readOwn(obj, "gamakaDepthCents");
  new PitchExpression(
    sampleRateHz,
    mainStringFreqsHz[0],
    rawGlide as number,
    rawRate as number,
    rawDepth as number,
  );

  const rawTaraf = readOwn(obj, "tarafStrings");
  if (!Array.isArray(rawTaraf)) {
    throw new InvalidInputError(
      `tarafStrings must be an array; got ${safeFormatValue(rawTaraf)}`,
    );
  }
  if (rawTaraf.length > MAX_TARAF_STRINGS) {
    throw new LimitExceededError("MAX_TARAF_STRINGS", rawTaraf.length, MAX_TARAF_STRINGS);
  }
  const tarafStrings: TarafStringConfig[] = [];
  for (let i = 0; i < rawTaraf.length; i++) {
    tarafStrings.push(validateTarafStringConfig(readOwn(rawTaraf, String(i)), sampleRateHz));
  }

  const rawFormants = readOwn(obj, "bodyFormants");
  if (!Array.isArray(rawFormants)) {
    throw new InvalidInputError(
      `bodyFormants must be an array; got ${safeFormatValue(rawFormants)}`,
    );
  }
  if (rawFormants.length > MAX_FORMANTS) {
    throw new LimitExceededError("MAX_FORMANTS", rawFormants.length, MAX_FORMANTS);
  }
  const bodyFormants: FormantSpec[] = [];
  for (let i = 0; i < rawFormants.length; i++) {
    bodyFormants.push(validateFormantSpec(readOwn(rawFormants, String(i)), sampleRateHz));
  }

  const seed = validateU64Seed("seed", readOwn(obj, "seed"));

  return {
    sampleRateHz,
    mainStringFreqsHz,
    activeString,
    bowForce,
    bowVelocity,
    bowPosition,
    stringDamping,
    bridgeCoupling,
    meendGlideSeconds: flushDenormalUnchecked(rawGlide as number),
    gamakaRateHz: flushDenormalUnchecked(rawRate as number),
    gamakaDepthCents: flushDenormalUnchecked(rawDepth as number),
    tarafStrings,
    bodyFormants,
    seed,
  };
}

interface MainString {
  nutOut: WaveguideDelay;
  nutIn: WaveguideDelay;
  bridgeOut: WaveguideDelay;
  bridgeIn: WaveguideDelay;
  nutLoss: OnePoleLoss;
  bridgeLoss: OnePoleLoss;
  gNut: number;
  gBridge: number;
  expr: PitchExpression;
}

function createMainString(
  cfg: SarangiConfig,
  baseFreqHz: number,
  maxDelay: number,
): MainString {
  const gNut = cfg.stringDamping;
  const gBridge = Math.min(0.9999, cfg.stringDamping * 0.7);
  return {
    nutOut: new WaveguideDelay(maxDelay),
    nutIn: new WaveguideDelay(maxDelay),
    bridgeOut: new WaveguideDelay(maxDelay),
    bridgeIn: new WaveguideDelay(maxDelay),
    nutLoss: new OnePoleLoss(gNut),
    bridgeLoss: new OnePoleLoss(gBridge),
    gNut,
    gBridge,
    expr: new PitchExpression(
      cfg.sampleRateHz,
      baseFreqHz,
      cfg.meendGlideSeconds,
      cfg.gamakaRateHz,
      cfg.gamakaDepthCents,
    ),
  };
}

function cloneMainString(s: MainString): MainString {
  return {
    nutOut: s.nutOut.clone(),
    nutIn: s.nutIn.clone(),
    bridgeOut: s.bridgeOut.clone(),
    bridgeIn: s.bridgeIn.clone(),
    nutLoss: s.nutLoss.clone(),
    bridgeLoss: s.bridgeLoss.clone(),
    gNut: s.gNut,
    gBridge: s.gBridge,
    expr: s.expr.clone(),
  };
}

function resetMainString(s: MainString): void {
  s.nutOut.reset();
  s.nutIn.reset();
  s.bridgeOut.reset();
  s.bridgeIn.reset();
  s.nutLoss.reset();
  s.bridgeLoss.reset();
  s.expr.reset();
}

function phaseDelaySamples(s: MainString, freqHz: number, sr: number): number {
  const w = (2.0 * Math.PI * freqHz) / sr;
  if (w <= 0.0) {
    return 0.0;
  }
  const dNut =
    s.gNut > 0.0 ? Math.atan2(s.gNut * Math.sin(w), 1.0 - s.gNut * Math.cos(w)) / w : 0.0;
  const dBridge =
    s.gBridge > 0.0
      ? Math.atan2(s.gBridge * Math.sin(w), 1.0 - s.gBridge * Math.cos(w)) / w
      : 0.0;
  return dNut + dBridge;
}

interface TarafString {
  config: TarafStringConfig;
  delay: WaveguideDelay;
  loss: OnePoleLoss;
  delaySamples: number;
  lastWave: number;
}

function createTarafString(
  config: TarafStringConfig,
  maxDelay: number,
  sampleRateHz: number,
): TarafString {
  const delay = new WaveguideDelay(maxDelay);
  const wT = (2.0 * Math.PI * config.freqHz) / sampleRateHz;
  const lossDel =
    config.damping > 0.0 && wT > 0.0
      ? Math.atan2(config.damping * Math.sin(wT), 1.0 - config.damping * Math.cos(wT)) / wT
      : 0.0;
  const delaySamples = Math.min(delay.maxDelay, Math.max(1.0, sampleRateHz / config.freqHz - lossDel));
  return {
    config: { ...config },
    delay,
    loss: new OnePoleLoss(config.damping),
    delaySamples,
    lastWave: 0.0,
  };
}

function cloneTarafString(t: TarafString): TarafString {
  return {
    config: { ...t.config },
    delay: t.delay.clone(),
    loss: t.loss.clone(),
    delaySamples: t.delaySamples,
    lastWave: t.lastWave,
  };
}

function resetTarafString(t: TarafString): void {
  t.delay.reset();
  t.loss.reset();
  t.lastWave = 0.0;
}

/** Bowed fretless Sarangi synthesizer with 3 main strings and up to 36 sympathetic *taraf* strings. */
export class Sarangi {
  readonly #config: SarangiConfig;
  readonly #sampleRateHz: number;
  #activeString: number;
  #bowForce: number;
  #bowVelocity: number;
  #bowPosition: number;
  #bridgeCoupling: number;
  #mainStrings: [MainString, MainString, MainString];
  #tarafStrings: TarafString[];
  #bodyFormants: FormantBank;
  #bridgeDc: DcBlocker;
  #dcBlocker: DcBlocker;
  #rng: SplitMix64;
  readonly #seed: bigint;
  readonly #fromNutScratch: Float64Array;
  readonly #fromBridgeScratch: Float64Array;
  readonly #mainBridgeInScratch: Float64Array;
  readonly #tarafInScratch: Float64Array;

  /** Construct and pre-allocate a `Sarangi` from a validated `SarangiConfig`. */
  constructor(config: SarangiConfig) {
    const cfg = validateSarangiConfig(config);
    const maxDelay = Math.max(16, Math.ceil(cfg.sampleRateHz / MIN_FREQ_HZ));

    const s0 = createMainString(cfg, cfg.mainStringFreqsHz[0], maxDelay);
    const s1 = createMainString(cfg, cfg.mainStringFreqsHz[1], maxDelay);
    const s2 = createMainString(cfg, cfg.mainStringFreqsHz[2], maxDelay);

    const tarafStrings: TarafString[] = [];
    for (let i = 0; i < cfg.tarafStrings.length; i++) {
      const tc = cfg.tarafStrings[i];
      const tMax = Math.min(
        maxDelay,
        Math.max(16, Math.ceil(cfg.sampleRateHz / tc.freqHz) + 8),
      );
      tarafStrings.push(createTarafString(tc, tMax, cfg.sampleRateHz));
    }

    this.#config = cfg;
    this.#sampleRateHz = cfg.sampleRateHz;
    this.#activeString = cfg.activeString;
    this.#bowForce = cfg.bowForce;
    this.#bowVelocity = cfg.bowVelocity;
    this.#bowPosition = cfg.bowPosition;
    this.#bridgeCoupling = cfg.bridgeCoupling;
    this.#mainStrings = [s0, s1, s2];
    this.#tarafStrings = tarafStrings;
    this.#bodyFormants = new FormantBank(cfg.bodyFormants, cfg.sampleRateHz);
    this.#bridgeDc = new DcBlocker(0.992);
    this.#dcBlocker = new DcBlocker(0.995);
    this.#seed = cfg.seed as bigint;
    this.#rng = new SplitMix64(this.#seed);
    this.#fromNutScratch = new Float64Array(MAX_MAIN_STRINGS);
    this.#fromBridgeScratch = new Float64Array(MAX_MAIN_STRINGS);
    this.#mainBridgeInScratch = new Float64Array(MAX_MAIN_STRINGS);
    this.#tarafInScratch = new Float64Array(MAX_TARAF_STRINGS);
  }

  /** Configured sample rate in Hz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Active bowed main string index (`0..2`). */
  get activeString(): number {
    return this.#activeString;
  }

  /** Number of sympathetic *taraf* strings (`<= MAX_TARAF_STRINGS = 36`). */
  get tarafCount(): number {
    return this.#tarafStrings.length;
  }

  /** Current global passive bridge coupling `k in [0.0, MAX_BRIDGE_COUPLING]`. */
  get bridgeCoupling(): number {
    return this.#bridgeCoupling;
  }

  /** Read instantaneous sympathetic wave amplitude on *taraf* string `index` (for diagnostics/tests). */
  tarafWaveAmplitude(index: number): number {
    const idx = validateVoiceIndex("taraf_index", index, this.#tarafStrings.length);
    return Math.abs(this.#tarafStrings[idx].lastWave);
  }

  /** Transactionally select which of the 3 main gut strings (`0..2`) is bowed. */
  selectMainString(index: number): void {
    this.#activeString = validateVoiceIndex("main_string_index", index, MAX_MAIN_STRINGS);
  }

  /** Transactionally set bow force (`[0.0, 2.0]`) and velocity (`[-2.0, 2.0]`). */
  setBow(force: number, velocity: number): void {
    const f = validateRangeFinite("bow_force", force, 0.0, 2.0);
    const v = validateRangeFinite("bow_velocity", velocity, -2.0, 2.0);
    this.#bowForce = f;
    this.#bowVelocity = v;
  }

  /** Transactionally set bow position along the string (`[0.02, 0.45]`). */
  setBowPosition(position: number): void {
    this.#bowPosition = validateRangeFinite("bow_position", position, 0.02, 0.45);
  }

  /** Transactionally set passive bridge coupling (`[0.0, MAX_BRIDGE_COUPLING]`, `|k| < 1`). */
  setBridgeCoupling(coupling: number): void {
    const k = validateBridgeCoupling("bridge_coupling", coupling);
    if (k < 0.0) {
      throw new OutOfRangeError("bridge_coupling", `must be >= 0.0, got ${k}`);
    }
    this.#bridgeCoupling = k;
  }

  /** Transactionally set continuous fingernail-slide *meend* target frequency on the active string. */
  setTargetFrequency(freqHz: number): void {
    this.#mainStrings[this.#activeString].expr.setTargetFrequency(freqHz);
  }

  /** Transactionally set continuous *meend* bend in cents on the active string (`[-2400, 2400]`). */
  setMeendCents(cents: number): void {
    this.#mainStrings[this.#activeString].expr.setMeendCents(cents);
  }

  /** Transactionally configure *gamaka* vibrato on the active string. */
  setGamaka(rateHz: number, depthCents: number): void {
    this.#mainStrings[this.#activeString].expr.setGamaka(rateHz, depthCents);
  }

  /** Transactionally trigger a *murki* ornament on the active string. */
  triggerMurki(depthCents: number, durationSeconds: number): void {
    this.#mainStrings[this.#activeString].expr.triggerMurki(depthCents, durationSeconds);
  }

  /** Transactionally reconfigure the sympathetic *taraf* string bank (`<= MAX_TARAF_STRINGS = 36`). */
  setTarafStrings(configs: readonly TarafStringConfig[]): void {
    if (!Array.isArray(configs)) {
      throw new InvalidInputError(
        `tarafStrings must be an array; got ${safeFormatValue(configs)}`,
      );
    }
    if (configs.length > MAX_TARAF_STRINGS) {
      throw new LimitExceededError("MAX_TARAF_STRINGS", configs.length, MAX_TARAF_STRINGS);
    }
    const maxDelay = Math.max(16, Math.ceil(this.#sampleRateHz / MIN_FREQ_HZ));
    const built: TarafString[] = [];
    for (let i = 0; i < configs.length; i++) {
      const validated = validateTarafStringConfig(readOwn(configs, String(i)), this.#sampleRateHz);
      const tMax = Math.min(
        maxDelay,
        Math.max(16, Math.ceil(this.#sampleRateHz / validated.freqHz) + 8),
      );
      built.push(createTarafString(validated, tMax, this.#sampleRateHz));
    }
    this.#tarafStrings = built;
  }

  /** Reset all strings, sympathetic bank, body formants, and PRNG state without reallocating. */
  reset(): void {
    for (let i = 0; i < MAX_MAIN_STRINGS; i++) {
      resetMainString(this.#mainStrings[i]);
    }
    for (let i = 0; i < this.#tarafStrings.length; i++) {
      resetTarafString(this.#tarafStrings[i]);
    }
    this.#bodyFormants.reset();
    this.#bridgeDc.reset();
    this.#dcBlocker.reset();
    this.#rng.reset(this.#seed);
  }

  /** Deep-clone this `Sarangi` preserving main strings, *taraf* bank, body formants, and PRNG. */
  clone(): Sarangi {
    const copy = new Sarangi(this.#config);
    copy.#restoreFrom(this);
    return copy;
  }

  #restoreFrom(src: Sarangi): void {
    this.#activeString = src.#activeString;
    this.#bowForce = src.#bowForce;
    this.#bowVelocity = src.#bowVelocity;
    this.#bowPosition = src.#bowPosition;
    this.#bridgeCoupling = src.#bridgeCoupling;
    this.#mainStrings = [
      cloneMainString(src.#mainStrings[0]),
      cloneMainString(src.#mainStrings[1]),
      cloneMainString(src.#mainStrings[2]),
    ];
    this.#tarafStrings = src.#tarafStrings.map(cloneTarafString);
    this.#bodyFormants = src.#bodyFormants.clone();
    this.#bridgeDc = src.#bridgeDc.clone();
    this.#dcBlocker = src.#dcBlocker.clone();
    this.#rng = src.#rng.clone();
  }

  /** Synthesize one audio sample with zero heap allocation. */
  processSample(): number {
    const sr = this.#sampleRateHz;
    const activeIdx = this.#activeString;
    const bowPos = this.#bowPosition;
    const bowForce = this.#bowForce;
    const bowVel = this.#bowVelocity;
    const kGlobal = this.#bridgeCoupling;

    const fromNut = this.#fromNutScratch;
    const fromBridge = this.#fromBridgeScratch;
    const mainBridgeIn = this.#mainBridgeInScratch;

    for (let i = 0; i < MAX_MAIN_STRINGS; i++) {
      const s = this.#mainStrings[i];
      const freqHz = s.expr.nextFreqHz();
      const lossDelay = phaseDelaySamples(s, freqHz, sr);
      const totalDelay = Math.max(4.0, sr / freqHz - lossDelay);
      const bridgeOneWay = Math.max(1.0, 0.5 * totalDelay * bowPos);
      const nutOneWay = Math.max(1.0, 0.5 * totalDelay * (1.0 - bowPos));

      fromNut[i] = s.nutIn.readFractional(nutOneWay);
      fromBridge[i] = s.bridgeIn.readFractional(bridgeOneWay);

      const atNut = s.nutOut.readFractional(nutOneWay);
      const nutReflected = -0.994 * s.nutLoss.process(atNut);
      s.nutIn.push(nutReflected);

      const atBridge = s.bridgeOut.readFractional(bridgeOneWay);
      mainBridgeIn[i] = s.bridgeLoss.process(atBridge);
    }

    const tarafIn = this.#tarafInScratch;
    const nTaraf = this.#tarafStrings.length;

    const bridgeLossAdm = 10.0;
    const mainAdm = 0.08;
    let totalAdm = bridgeLossAdm + MAX_MAIN_STRINGS * mainAdm;
    const mainDriveRaw = mainBridgeIn[0] + mainBridgeIn[1] + mainBridgeIn[2];
    const mainDrive = this.#bridgeDc.process(mainDriveRaw);
    let weightedSum = mainAdm * mainDrive;

    for (let i = 0; i < nTaraf; i++) {
      const t = this.#tarafStrings[i];
      const raw = t.delay.readFractional(t.delaySamples);
      const damped = t.loss.process(raw);
      const yI = kGlobal * Math.abs(t.config.coupling) * 0.015;
      const pol = t.config.coupling >= 0.0 ? 1.0 : -1.0;
      tarafIn[i] = damped;
      totalAdm += yI;
      weightedSum += yI * (pol * damped);
    }

    const vJunction = (2.0 * weightedSum) / totalAdm;
    if (!Number.isFinite(vJunction)) {
      throw new NonFiniteOutputError();
    }

    for (let i = 0; i < nTaraf; i++) {
      const t = this.#tarafStrings[i];
      let outgoing: number;
      if (kGlobal === 0.0 || t.config.coupling === 0.0) {
        outgoing = 0.996 * tarafIn[i];
      } else {
        const pol = t.config.coupling >= 0.0 ? 1.0 : -1.0;
        outgoing = flushDenormalUnchecked(
          Math.min(2.0, Math.max(-2.0, tarafIn[i] - pol * vJunction)),
        );
      }
      t.lastWave = outgoing;
      t.delay.push(outgoing);
    }

    const rosinJitter = this.#rng.nextBipolarF64() * 0.004 * bowForce;
    for (let i = 0; i < MAX_MAIN_STRINGS; i++) {
      const s = this.#mainStrings[i];
      const vBridgeReflected =
        kGlobal === 0.0 ? -0.992 * mainBridgeIn[i] : (vJunction - mainBridgeIn[i]) * 0.992;
      s.bridgeIn.push(safeSoftClip(vBridgeReflected));

      let nutPush: number;
      let bridgePush: number;
      if (i === activeIdx && bowForce > 0.0) {
        const vH = fromNut[i] + fromBridge[i];
        const vRel = bowVel + rosinJitter - vH;
        if (!Number.isFinite(vRel)) {
          throw new NonFiniteOutputError();
        }
        const slope = Math.min(1.15, Math.max(0.3, 1.15 - 0.42 * bowForce));
        const xBow = Math.abs(vRel * slope) + 0.68;
        const bowRefl =
          Math.min(0.98, Math.max(0.02, Math.pow(xBow, -4))) * (bowForce / (0.18 + bowForce));
        const vDelta = bowRefl * vRel;
        nutPush = safeSoftClip(fromBridge[i] + vDelta);
        bridgePush = safeSoftClip(fromNut[i] + vDelta);
      } else {
        nutPush = safeSoftClip(fromBridge[i]);
        bridgePush = safeSoftClip(fromNut[i]);
      }

      s.nutOut.push(nutPush);
      s.bridgeOut.push(bridgePush);
    }

    let tarafAvg = 0.0;
    if (nTaraf > 0) {
      let sum = 0.0;
      for (let i = 0; i < nTaraf; i++) {
        sum += this.#tarafStrings[i].lastWave;
      }
      tarafAvg = sum / Math.sqrt(nTaraf);
    }
    const bridgeTap = 0.72 * mainDrive + 0.28 * tarafAvg * kGlobal;
    const body = this.#bodyFormants.process(bridgeTap);
    const mixed = 0.45 * bridgeTap + 0.55 * body;
    const blocked = this.#dcBlocker.process(mixed);
    return safeSoftClip(blocked * 1.25);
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
