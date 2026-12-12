/**
 * **Harmonium** — Indian hand-pumped free-reed aerophone (`IND03`).
 *
 * Combines:
 * - Coupled leaky bellows pressure reservoir (`pumpBellows`, `setPumpRate`)
 * - Switchable **22-Shruti** (just-intonation Bharata ratios) and **12-TET** tuning
 * - Up to `MAX_VOICES = 32` pre-allocated polyphonic voices (zero heap
 *   allocation during `noteOn` / `noteOff` / `processSample`)
 * - Single / Dual / Triple free-reed bank with subtle reed-beat detune and
 *   optional octave coupler
 * - Up to `MAX_DRONE_STOPS = 4` independent drone coupler stops
 * - Passive wooden cabinet `FormantBank` (`<= MAX_FORMANTS = 16`, `|p| < 1`)
 */

import { flushDenormalUnchecked, readOwn, safeFormatValue } from "./_internal.js";
import {
  validateBoolean,
  validateConfigObject,
  validateSafeIntRange,
  validateVoiceIndex,
} from "./_validate.js";
import { DcBlocker, FormantBank, validateFormantSpec, type FormantSpec } from "./bore.js";
import {
  InvalidInputError,
  LimitExceededError,
  MAX_DETUNE_CENTS,
  MAX_DRONE_STOPS,
  MAX_FORMANTS,
  MAX_VOICES,
  NonFiniteOutputError,
  centsToRatio,
  clampDerivedFreqHz,
  safeSoftClip,
  validateFrequencyHz,
  validateOutputBuffer,
  validatePositiveRangeFinite,
  validateRangeFinite,
  validateSampleRate,
} from "./error.js";

/** Canonical 22-Shruti just-intonation ratios relative to Shadja (`Sa = 1/1`). */
export const SHRUTI_22_RATIOS: readonly number[] = Object.freeze([
  1.0, // 0: Sa
  256.0 / 243.0, // 1: Ati-komal Re
  16.0 / 15.0, // 2: Komal Re
  10.0 / 9.0, // 3: Shuddha Re (low)
  9.0 / 8.0, // 4: Shuddha Re (high)
  32.0 / 27.0, // 5: Komal Ga (low)
  6.0 / 5.0, // 6: Komal Ga (high)
  5.0 / 4.0, // 7: Shuddha Ga (low)
  81.0 / 64.0, // 8: Shuddha Ga (high)
  4.0 / 3.0, // 9: Shuddha Ma (low)
  27.0 / 20.0, // 10: Shuddha Ma (high)
  45.0 / 32.0, // 11: Tivra Ma (low)
  729.0 / 512.0, // 12: Tivra Ma (high)
  3.0 / 2.0, // 13: Pa
  128.0 / 81.0, // 14: Komal Dha (low)
  8.0 / 5.0, // 15: Komal Dha (high)
  5.0 / 3.0, // 16: Shuddha Dha (low)
  27.0 / 16.0, // 17: Shuddha Dha (high)
  16.0 / 9.0, // 18: Komal Ni (low)
  9.0 / 5.0, // 19: Komal Ni (high)
  15.0 / 8.0, // 20: Shuddha Ni (low)
  243.0 / 128.0, // 21: Shuddha Ni (high)
]);

/** Pitch tuning system for `Harmonium`. */
export const TuningSystem = Object.freeze({
  /** 12-tone equal temperament (`0..11` semitones per octave). */
  TwelveTet: "TwelveTet",
  /** Bharata 22-Shruti just intonation (`0..21` shrutis per octave). */
  Shruti22: "Shruti22",
} as const);

export type TuningSystem = (typeof TuningSystem)[keyof typeof TuningSystem];

const VALID_TUNING_SYSTEMS = new Set<string>(Object.values(TuningSystem));

/** Free-reed multiplicity per key voice. */
export const ReedBankMode = Object.freeze({
  /** One free reed per voice. */
  Single: "Single",
  /** Two free reeds with subtle reed-beat detune (`±0.5 * detune`). */
  Dual: "Dual",
  /** Three free reeds (center + `±detune`). */
  Triple: "Triple",
} as const);

export type ReedBankMode = (typeof ReedBankMode)[keyof typeof ReedBankMode];

const VALID_REED_MODES = new Set<string>(Object.values(ReedBankMode));

function validateTuningSystem(tuning: unknown): TuningSystem {
  if (typeof tuning !== "string" || !VALID_TUNING_SYSTEMS.has(tuning)) {
    throw new InvalidInputError(`invalid TuningSystem: ${safeFormatValue(tuning)}`);
  }
  return tuning as TuningSystem;
}

function validateReedBankMode(mode: unknown): ReedBankMode {
  if (typeof mode !== "string" || !VALID_REED_MODES.has(mode)) {
    throw new InvalidInputError(`invalid ReedBankMode: ${safeFormatValue(mode)}`);
  }
  return mode as ReedBankMode;
}

/** Configuration for one of the 4 independent drone coupler stops. */
export interface DroneStop {
  /** Whether this drone stop is engaged. */
  enabled: boolean;
  /** Scale degree (`0..11` for TwelveTet, `0..21` for Shruti22). */
  degree: number;
  /** Octave shift relative to `saFreqHz` (`-3..=3`). */
  octaveOffset: number;
  /** Drone stop level (`[0.0, 1.0]`). */
  gain: number;
}

/** Validate drone stop parameters against `tuning`. */
export function validateDroneStop(stop: unknown, tuning: TuningSystem): DroneStop {
  const validTuning = validateTuningSystem(tuning);
  const obj = validateConfigObject("DroneStop", stop);
  const enabled = validateBoolean("drone_stop.enabled", readOwn(obj, "enabled"));
  const maxDeg = validTuning === TuningSystem.TwelveTet ? 12 : 22;
  const degree = validateSafeIntRange(
    "drone_stop.degree",
    readOwn(obj, "degree"),
    0,
    maxDeg - 1,
  );
  const octaveOffset = validateSafeIntRange(
    "drone_stop.octave_offset",
    readOwn(obj, "octaveOffset"),
    -3,
    3,
  );
  const gain = validateRangeFinite("drone_stop.gain", readOwn(obj, "gain"), 0.0, 1.0);
  return { enabled, degree, octaveOffset, gain };
}

/** Configuration for a `Harmonium` free-reed synthesizer. */
export interface HarmoniumConfig {
  /** Sample rate in Hz (`[8_000.0, 384_000.0]`). */
  sampleRateHz: number;
  /** Tonic *Sa* reference frequency in Hz (`[20.0, (sr * 0.45).min(20_000.0)]`). */
  saFreqHz: number;
  /** Tuning system (`Shruti22` or `TwelveTet`). */
  tuning: TuningSystem;
  /** Free-reed bank mode (`Single`, `Dual`, `Triple`). */
  reedMode: ReedBankMode;
  /** Subtle reed-beat detune in cents (`[0.0, MAX_DETUNE_CENTS]`). */
  reedDetuneCents: number;
  /** Whether the octave coupler (-1 octave bass reed) is engaged. */
  octaveCoupler: boolean;
  /** Bellows capacity scaling air decay (`[0.1, 4.0]`). */
  bellowsCapacity: number;
  /** Natural bellows bleed rate per second (`[0.01, 5.0]`). */
  bellowsLeakRate: number;
  /** Passive wooden cabinet formant resonators (`<= MAX_FORMANTS = 16`). */
  boxFormants: FormantSpec[];
  /** Blend of wooden cabinet resonance (`[0.0, 1.0]`). */
  boxMix: number;
}

/** Default wooden box formants adapted for `sampleRateHz`. */
export function defaultHarmoniumBoxFormants(sampleRateHz: number): FormantSpec[] {
  const sr = validateSampleRate(sampleRateHz);
  const nyqSafe = Math.min(sr * 0.42, 20_000.0);
  const specs: FormantSpec[] = [
    { freqHz: 220.0, bandwidthHz: 90.0, gain: 0.9 },
    { freqHz: 490.0, bandwidthHz: 140.0, gain: 1.25 },
    { freqHz: 1_100.0, bandwidthHz: 210.0, gain: 1.1 },
    { freqHz: 2_150.0, bandwidthHz: 320.0, gain: 0.85 },
  ];
  return specs.filter((s) => s.freqHz <= nyqSafe);
}

/** Sensible default Harmonium configuration tuned to C4 *Sa* (`261.63 Hz`). */
export function defaultHarmoniumConfig(sampleRateHz: number): HarmoniumConfig {
  const sr = validateSampleRate(sampleRateHz);
  return {
    sampleRateHz: sr,
    saFreqHz: Math.min(261.625_565_300_598_6, sr * 0.4),
    tuning: TuningSystem.Shruti22,
    reedMode: ReedBankMode.Dual,
    reedDetuneCents: 4.5,
    octaveCoupler: false,
    bellowsCapacity: 1.0,
    bellowsLeakRate: 0.45,
    boxFormants: defaultHarmoniumBoxFormants(sr),
    boxMix: 0.55,
  };
}

/** Validate and canonicalize all fields (`-0.0` / subnormals flushed). */
export function validateHarmoniumConfig(config: unknown): HarmoniumConfig {
  const obj = validateConfigObject("HarmoniumConfig", config);
  const sampleRateHz = validateSampleRate(readOwn(obj, "sampleRateHz"));
  const saFreqHz = validateFrequencyHz("sa_freq_hz", readOwn(obj, "saFreqHz"), sampleRateHz);
  const tuning = validateTuningSystem(readOwn(obj, "tuning"));
  const reedMode = validateReedBankMode(readOwn(obj, "reedMode"));
  const reedDetuneCents = validateRangeFinite(
    "reed_detune_cents",
    readOwn(obj, "reedDetuneCents"),
    0.0,
    MAX_DETUNE_CENTS,
  );
  const octaveCoupler = validateBoolean("octave_coupler", readOwn(obj, "octaveCoupler"));
  const bellowsCapacity = validatePositiveRangeFinite(
    "bellows_capacity",
    readOwn(obj, "bellowsCapacity"),
    0.1,
    4.0,
  );
  const bellowsLeakRate = validatePositiveRangeFinite(
    "bellows_leak_rate",
    readOwn(obj, "bellowsLeakRate"),
    0.01,
    5.0,
  );
  const boxMix = validateRangeFinite("box_mix", readOwn(obj, "boxMix"), 0.0, 1.0);

  const rawFormants = readOwn(obj, "boxFormants");
  if (!Array.isArray(rawFormants)) {
    throw new InvalidInputError(
      `boxFormants must be an array; got ${safeFormatValue(rawFormants)}`,
    );
  }
  if (rawFormants.length > MAX_FORMANTS) {
    throw new LimitExceededError("MAX_FORMANTS", rawFormants.length, MAX_FORMANTS);
  }
  const boxFormants: FormantSpec[] = [];
  for (let i = 0; i < rawFormants.length; i++) {
    boxFormants.push(validateFormantSpec(readOwn(rawFormants, String(i)), sampleRateHz));
  }

  return {
    sampleRateHz,
    saFreqHz,
    tuning,
    reedMode,
    reedDetuneCents,
    octaveCoupler,
    bellowsCapacity,
    bellowsLeakRate,
    boxFormants,
    boxMix,
  };
}

interface HarmoniumVoice {
  active: boolean;
  releasing: boolean;
  degree: number;
  octaveOffset: number;
  baseFreqHz: number;
  velocity: number;
  envelope: number;
  age: number;
  phases: Float64Array;
}

function emptyVoice(): HarmoniumVoice {
  return {
    active: false,
    releasing: false,
    degree: 0,
    octaveOffset: 0,
    baseFreqHz: 261.625_565_300_598_6,
    velocity: 0.0,
    envelope: 0.0,
    age: 0,
    phases: new Float64Array(4),
  };
}

function cloneVoice(v: HarmoniumVoice): HarmoniumVoice {
  return {
    active: v.active,
    releasing: v.releasing,
    degree: v.degree,
    octaveOffset: v.octaveOffset,
    baseFreqHz: v.baseFreqHz,
    velocity: v.velocity,
    envelope: v.envelope,
    age: v.age,
    phases: new Float64Array(v.phases),
  };
}

interface DroneSlot {
  stop: DroneStop;
  freqHz: number;
  phases: Float64Array;
}

function emptyDroneSlot(): DroneSlot {
  return {
    stop: { enabled: false, degree: 0, octaveOffset: 0, gain: 0.0 },
    freqHz: 261.625_565_300_598_6,
    phases: new Float64Array(3),
  };
}

function cloneDroneSlot(d: DroneSlot): DroneSlot {
  return {
    stop: { ...d.stop },
    freqHz: d.freqHz,
    phases: new Float64Array(d.phases),
  };
}

function evalFreeReed(
  phases: Float64Array,
  idx: number,
  freqHz: number,
  sr: number,
  pressure: number,
): number {
  const nextPhase = (phases[idx] + freqHz / sr) % 1.0;
  phases[idx] = nextPhase;
  const w = 2.0 * Math.PI * nextPhase;
  const s1 = Math.sin(w);
  const s2 = Math.sin(2.0 * w);
  const s3 = Math.sin(3.0 * w);
  const brightness = Math.min(1.0, Math.max(0.0, pressure * 0.75));
  const raw = s1 + 0.4 * brightness * s2 + 0.22 * brightness * s3;
  return flushDenormalUnchecked(raw * 0.62);
}

/** Polyphonic hand-pumped Indian Harmonium synthesizer. */
export class Harmonium {
  readonly #config: HarmoniumConfig;
  readonly #sampleRateHz: number;
  readonly #saFreqHz: number;
  #tuning: TuningSystem;
  #reedMode: ReedBankMode;
  #reedDetuneCents: number;
  #octaveCoupler: boolean;
  readonly #bellowsCapacity: number;
  readonly #bellowsLeakRate: number;
  #bellowsPressure: number;
  #pumpRate: number;
  readonly #boxMix: number;
  #voices: HarmoniumVoice[];
  #drones: DroneSlot[];
  #boxFormants: FormantBank;
  #dcBlocker: DcBlocker;
  #noteCounter: number;

  /** Construct a pre-allocated `Harmonium` with up to `MAX_VOICES = 32` voices. */
  constructor(config: HarmoniumConfig) {
    const cfg = validateHarmoniumConfig(config);
    this.#config = cfg;
    this.#sampleRateHz = cfg.sampleRateHz;
    this.#saFreqHz = cfg.saFreqHz;
    this.#tuning = cfg.tuning;
    this.#reedMode = cfg.reedMode;
    this.#reedDetuneCents = cfg.reedDetuneCents;
    this.#octaveCoupler = cfg.octaveCoupler;
    this.#bellowsCapacity = cfg.bellowsCapacity;
    this.#bellowsLeakRate = cfg.bellowsLeakRate;
    this.#bellowsPressure = 0.0;
    this.#pumpRate = 0.0;
    this.#boxMix = cfg.boxMix;
    this.#voices = Array.from({ length: MAX_VOICES }, () => emptyVoice());
    this.#drones = Array.from({ length: MAX_DRONE_STOPS }, () => emptyDroneSlot());
    this.#boxFormants = new FormantBank(cfg.boxFormants, cfg.sampleRateHz);
    this.#dcBlocker = new DcBlocker(0.995);
    this.#noteCounter = 0;
  }

  /** Configured sample rate in Hz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Current bellows pressure in `[0.0, 1.5]`. */
  get bellowsPressure(): number {
    return this.#bellowsPressure;
  }

  /** Active tuning system (`Shruti22` or `TwelveTet`). */
  get tuning(): TuningSystem {
    return this.#tuning;
  }

  /** Inspect one of the `MAX_DRONE_STOPS = 4` drone stop configurations (frozen defensive copy). */
  droneStop(index: number): Readonly<DroneStop> {
    const idx = validateVoiceIndex("drone_stop_index", index, MAX_DRONE_STOPS);
    return Object.freeze({ ...this.#drones[idx].stop });
  }

  /** Count of currently sounding voices (`<= MAX_VOICES = 32`). */
  get activeVoiceCount(): number {
    let count = 0;
    for (let i = 0; i < MAX_VOICES; i++) {
      if (this.#voices[i].active) {
        count += 1;
      }
    }
    return count;
  }

  /**
   * Compute the frequency in Hz for `(degree, octaveOffset)` under the active
   * tuning system (`Shruti22` or `TwelveTet`), clamped to `[MIN_FREQ_HZ, (sr * 0.45).min(MAX_FREQ_HZ)]`.
   */
  tuningFreqHz(degree: number, octaveOffset: number): number {
    const maxDeg = this.#tuning === TuningSystem.TwelveTet ? 12 : 22;
    const deg = validateSafeIntRange("degree", degree, 0, maxDeg - 1);
    const oct = validateSafeIntRange("octave_offset", octaveOffset, -3, 3);
    const ratio =
      this.#tuning === TuningSystem.TwelveTet
        ? Math.pow(2.0, deg / 12.0)
        : SHRUTI_22_RATIOS[deg];
    const octMult = Math.pow(2.0, oct);
    return clampDerivedFreqHz(this.#saFreqHz * ratio * octMult, this.#sampleRateHz);
  }

  /**
   * Transactionally switch between `Shruti22` and `TwelveTet` tuning, retuning
   * valid active voices and drone stops and releasing/disabling any slot whose
   * degree is out of domain (`>= 12`) when switching to `TwelveTet`.
   */
  setTuning(tuning: TuningSystem): void {
    const validTuning = validateTuningSystem(tuning);
    this.#tuning = validTuning;
    const maxDeg = validTuning === TuningSystem.TwelveTet ? 12 : 22;

    for (let i = 0; i < MAX_VOICES; i++) {
      const v = this.#voices[i];
      if (!v.active) {
        continue;
      }
      if (v.degree < maxDeg) {
        v.baseFreqHz = this.tuningFreqHz(v.degree, v.octaveOffset);
      } else {
        v.active = false;
        v.releasing = false;
        v.envelope = 0.0;
      }
    }

    for (let i = 0; i < MAX_DRONE_STOPS; i++) {
      const d = this.#drones[i];
      if (d.stop.degree < maxDeg) {
        d.freqHz = this.tuningFreqHz(d.stop.degree, d.stop.octaveOffset);
      } else {
        d.stop.enabled = false;
        d.stop.degree = 0;
        d.freqHz = this.tuningFreqHz(0, d.stop.octaveOffset);
      }
    }
  }

  /** Transactionally set reed bank multiplicity and detune (`[0.0, MAX_DETUNE_CENTS]`). */
  setReedBank(mode: ReedBankMode, detuneCents: number, octaveCoupler: boolean): void {
    const validMode = validateReedBankMode(mode);
    const detune = validateRangeFinite(
      "reed_detune_cents",
      detuneCents,
      0.0,
      MAX_DETUNE_CENTS,
    );
    const coupler = validateBoolean("octave_coupler", octaveCoupler);
    this.#reedMode = validMode;
    this.#reedDetuneCents = detune;
    this.#octaveCoupler = coupler;
  }

  /** Add an instantaneous bellows hand-pump impulse (`[0.0, 1.5]`), clamping reservoir to `1.5`. */
  pumpBellows(impulse: number): void {
    const imp = validateRangeFinite("bellows_impulse", impulse, 0.0, 1.5);
    this.#bellowsPressure = flushDenormalUnchecked(Math.min(1.5, this.#bellowsPressure + imp));
  }

  /** Set continuous bellows pumping rate (`[0.0, 4.0]`). */
  setPumpRate(rate: number): void {
    this.#pumpRate = validateRangeFinite("pump_rate", rate, 0.0, 4.0);
  }

  /** Transactionally configure one of the `MAX_DRONE_STOPS = 4` drone coupler stops. */
  setDroneStop(index: number, stop: DroneStop): void {
    const idx = validateVoiceIndex("drone_stop_index", index, MAX_DRONE_STOPS);
    const validated = validateDroneStop(stop, this.#tuning);
    const freqHz = this.tuningFreqHz(validated.degree, validated.octaveOffset);
    this.#drones[idx].stop = validated;
    this.#drones[idx].freqHz = freqHz;
  }

  /**
   * Transactionally press a harmonium key (`velocity in [0.0, 1.0]`), allocating
   * within the pre-allocated `MAX_VOICES = 32` pool with deterministic age stealing.
   */
  noteOn(degree: number, octaveOffset: number, velocity: number): void {
    const vel = validateRangeFinite("velocity", velocity, 0.0, 1.0);
    const freqHz = this.tuningFreqHz(degree, octaveOffset);
    const deg = degree === 0 ? 0 : degree;
    const oct = octaveOffset === 0 ? 0 : octaveOffset;

    if (vel === 0.0) {
      this.#releaseMatchingVoice(deg, oct);
      return;
    }

    this.#noteCounter = (this.#noteCounter + 1) % Number.MAX_SAFE_INTEGER;
    const age = this.#noteCounter;

    let targetIdx = -1;
    for (let i = 0; i < MAX_VOICES; i++) {
      const v = this.#voices[i];
      if (v.active && v.degree === deg && v.octaveOffset === oct) {
        targetIdx = i;
        break;
      }
    }
    if (targetIdx === -1) {
      for (let i = 0; i < MAX_VOICES; i++) {
        if (!this.#voices[i].active) {
          targetIdx = i;
          break;
        }
      }
    }
    if (targetIdx === -1) {
      let minAge = Number.POSITIVE_INFINITY;
      for (let i = 0; i < MAX_VOICES; i++) {
        if (this.#voices[i].age < minAge) {
          minAge = this.#voices[i].age;
          targetIdx = i;
        }
      }
    }

    if (targetIdx >= 0) {
      const v = this.#voices[targetIdx];
      v.active = true;
      v.releasing = false;
      v.degree = deg;
      v.octaveOffset = oct;
      v.baseFreqHz = freqHz;
      v.velocity = vel;
      v.age = age;
    }
  }

  /** Release a sounding key cleanly (validates parameters transactionally). */
  noteOff(degree: number, octaveOffset: number): void {
    this.tuningFreqHz(degree, octaveOffset);
    this.#releaseMatchingVoice(degree === 0 ? 0 : degree, octaveOffset === 0 ? 0 : octaveOffset);
  }

  #releaseMatchingVoice(degree: number, octaveOffset: number): void {
    for (let i = 0; i < MAX_VOICES; i++) {
      const v = this.#voices[i];
      if (v.active && v.degree === degree && v.octaveOffset === octaveOffset) {
        v.releasing = true;
      }
    }
  }

  /** Silence all keys, drones, bellows, and cabinet filter state without reallocating. */
  reset(): void {
    for (let i = 0; i < MAX_VOICES; i++) {
      this.#voices[i] = emptyVoice();
    }
    for (let i = 0; i < MAX_DRONE_STOPS; i++) {
      this.#drones[i].phases.fill(0.0);
    }
    this.#bellowsPressure = 0.0;
    this.#pumpRate = 0.0;
    this.#boxFormants.reset();
    this.#dcBlocker.reset();
    this.#noteCounter = 0;
  }

  /** Deep-clone this `Harmonium` preserving voices, drones, bellows, and filter state. */
  clone(): Harmonium {
    const copy = new Harmonium(this.#config);
    copy.#restoreFrom(this);
    return copy;
  }

  #restoreFrom(src: Harmonium): void {
    this.#tuning = src.#tuning;
    this.#reedMode = src.#reedMode;
    this.#reedDetuneCents = src.#reedDetuneCents;
    this.#octaveCoupler = src.#octaveCoupler;
    this.#bellowsPressure = src.#bellowsPressure;
    this.#pumpRate = src.#pumpRate;
    this.#voices = src.#voices.map(cloneVoice);
    this.#drones = src.#drones.map(cloneDroneSlot);
    this.#boxFormants = src.#boxFormants.clone();
    this.#dcBlocker = src.#dcBlocker.clone();
    this.#noteCounter = src.#noteCounter;
  }

  /** Synthesize one audio sample with zero heap allocation. */
  processSample(): number {
    const sr = this.#sampleRateHz;
    const detuneRatioPos = centsToRatio(this.#reedDetuneCents);
    const detuneRatioNeg = centsToRatio(-this.#reedDetuneCents);
    const dualPos = centsToRatio(0.5 * this.#reedDetuneCents);
    const dualNeg = centsToRatio(-0.5 * this.#reedDetuneCents);

    let activeVoices = 0;
    for (let i = 0; i < MAX_VOICES; i++) {
      if (this.#voices[i].active) {
        activeVoices += 1;
      }
    }
    let activeDrones = 0;
    for (let i = 0; i < MAX_DRONE_STOPS; i++) {
      if (this.#drones[i].stop.enabled && this.#drones[i].stop.gain > 0.0) {
        activeDrones += 1;
      }
    }
    const airLoad = activeVoices * 0.09 + activeDrones * 0.06;

    const drain = (this.#bellowsLeakRate + airLoad) * this.#bellowsPressure;
    const nextPressure = Math.min(
      1.5,
      Math.max(0.0, this.#bellowsPressure + (this.#pumpRate - drain) / (sr * this.#bellowsCapacity)),
    );
    this.#bellowsPressure = flushDenormalUnchecked(nextPressure);

    const pEff = this.#bellowsPressure;
    const attackStep = Math.min(1.0, 1.0 / (0.012 * sr));
    const releaseStep = Math.min(1.0, 1.0 / (0.045 * sr));

    let mix = 0.0;

    for (let i = 0; i < MAX_VOICES; i++) {
      const voice = this.#voices[i];
      if (!voice.active) {
        continue;
      }
      if (voice.releasing) {
        voice.envelope = flushDenormalUnchecked(Math.max(0.0, voice.envelope - releaseStep));
        if (voice.envelope === 0.0) {
          voice.active = false;
          voice.releasing = false;
          continue;
        }
      } else {
        voice.envelope = Math.min(1.0, voice.envelope + attackStep);
      }

      const f0 = clampDerivedFreqHz(voice.baseFreqHz, sr);
      let reedSum: number;
      if (this.#reedMode === ReedBankMode.Single) {
        reedSum = evalFreeReed(voice.phases, 0, f0, sr, pEff);
      } else if (this.#reedMode === ReedBankMode.Dual) {
        const fp = clampDerivedFreqHz(f0 * dualPos, sr);
        const fn = clampDerivedFreqHz(f0 * dualNeg, sr);
        reedSum =
          0.5 *
          (evalFreeReed(voice.phases, 0, fp, sr, pEff) +
            evalFreeReed(voice.phases, 1, fn, sr, pEff));
      } else {
        const fp = clampDerivedFreqHz(f0 * detuneRatioPos, sr);
        const fn = clampDerivedFreqHz(f0 * detuneRatioNeg, sr);
        reedSum =
          (evalFreeReed(voice.phases, 0, f0, sr, pEff) +
            evalFreeReed(voice.phases, 1, fp, sr, pEff) +
            evalFreeReed(voice.phases, 2, fn, sr, pEff)) /
          3.0;
      }

      let coupled: number;
      if (this.#octaveCoupler) {
        const fSub = clampDerivedFreqHz(f0 * 0.5, sr);
        coupled = 0.72 * reedSum + 0.28 * evalFreeReed(voice.phases, 3, fSub, sr, pEff);
      } else {
        coupled = reedSum;
      }

      mix += coupled * voice.envelope * voice.velocity * pEff;
    }

    for (let i = 0; i < MAX_DRONE_STOPS; i++) {
      const drone = this.#drones[i];
      if (!drone.stop.enabled || drone.stop.gain === 0.0) {
        continue;
      }
      const f0 = clampDerivedFreqHz(drone.freqHz, sr);
      const fDet = clampDerivedFreqHz(f0 * dualPos, sr);
      const dSig =
        0.5 *
        (evalFreeReed(drone.phases, 0, f0, sr, pEff) +
          evalFreeReed(drone.phases, 1, fDet, sr, pEff));
      mix += dSig * drone.stop.gain * pEff;
    }

    if (!Number.isFinite(mix)) {
      throw new NonFiniteOutputError();
    }

    const scaled = mix * 0.35;
    const boxRes = this.#boxFormants.process(scaled);
    const out = (1.0 - this.#boxMix) * scaled + this.#boxMix * boxRes;
    const blocked = this.#dcBlocker.process(out);
    return safeSoftClip(blocked);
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
