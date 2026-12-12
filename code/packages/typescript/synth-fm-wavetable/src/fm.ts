/**
 * 6-Operator Phase Modulation (DX7-style FM) Synthesis Engine (`SYN02`).
 *
 * Implements:
 * - All 32 classic DX7 routing algorithms (`1..=32`) as strict DAGs (`src > dst`),
 * - Validated custom `6x6` modulation matrix with per-operator self-feedback,
 * - Per-operator Ratio or Fixed-Hz tuning, cents detune, output level, modulation index,
 *   velocity sensitivity, key-rate scaling, and 5-stage/ADSR envelope,
 * - Self-feedback with clamped `|fb| <= 1.0` and 2-sample averaging filter
 *   `0.5 * (y[n-1] + y[n-2])` placing a spectral zero at Nyquist to suppress hunting,
 * - Finite `remEuclid(TAU)` phase wrapping with zero `NaN` / `±Inf`.
 */

import {
  ENVELOPE_INTERNALS,
  FM_VOICE_INTERNALS,
  clampFloat,
  flushDenormalUnchecked,
  remEuclid,
} from "./_internal.js";
import {
  OperatorEnvelope,
  type OperatorEnvelopeConfig,
  defaultOperatorEnvelopeConfig,
  validateOperatorEnvelopeConfig,
} from "./envelope.js";
import {
  InvalidAlgorithmError,
  InvalidInputError,
  MAX_DETUNE_CENTS,
  MAX_DX7_ALGORITHMS,
  MAX_FEEDBACK,
  MAX_MOD_INDEX,
  MAX_OP_FIXED_HZ,
  MAX_OP_RATIO,
  NUM_OPERATORS,
  TAU,
  readOwn,
  safeFormatValue,
  validateBipolar,
  validateConfigObject,
  validateFinite,
  validateMidiNote,
  validateRange,
  validateSafeInt,
  validateSampleRate,
  validateUnit,
} from "./error.js";

/** Operator frequency tuning mode. */
export type FreqMode =
  | { readonly kind: "Ratio"; readonly ratio: number }
  | { readonly kind: "FixedHz"; readonly hz: number };

/** Construct a validated harmonic/inharmonic ratio `FreqMode` (`0.0..=64.0`). */
export function freqRatio(ratio: number): FreqMode {
  const r = validateRange("op_ratio", ratio, 0.0, MAX_OP_RATIO);
  return Object.freeze({ kind: "Ratio", ratio: r });
}

/** Construct a validated fixed-Hz `FreqMode` (`0.0..=190000.0`). */
export function freqFixedHz(hz: number): FreqMode {
  const f = validateRange("op_fixed_hz", hz, 0.0, MAX_OP_FIXED_HZ);
  return Object.freeze({ kind: "FixedHz", hz: f });
}

/** Validate and normalize a `FreqMode` (**CWE-1321**). */
export function validateFreqMode(mode: unknown): FreqMode {
  const obj = validateConfigObject("freq_mode", mode);
  const kind = readOwn(obj, "kind");
  if (kind === "Ratio") {
    return freqRatio(readOwn(obj, "ratio") as number);
  }
  if (kind === "FixedHz") {
    return freqFixedHz(readOwn(obj, "hz") as number);
  }
  throw new InvalidInputError(`invalid FreqMode kind: ${safeFormatValue(kind)}`);
}

/** Configuration for one FM operator (`OP1..OP6`). */
export interface FmOperatorConfig {
  /** Ratio or fixed-Hz frequency tuning. */
  freqMode: FreqMode;
  /** Fine detune in cents (`-1200.0..=1200.0`). */
  detuneCents: number;
  /** Operator output level (`0.0..=1.0`). */
  level: number;
  /** Phase modulation depth in radians when acting as a modulator (`0.0..=16.0`). */
  modIndex: number;
  /** Velocity sensitivity (`0.0..=1.0`; `0.0` = fixed, `1.0` = linear velocity scaling). */
  velocitySensitivity: number;
  /** Key-rate scaling (`0.0..=1.0`; scales envelope rates with MIDI note height). */
  keyRateScaling: number;
  /** 5-stage or ADSR operator amplitude envelope. */
  envelope: OperatorEnvelopeConfig;
}

/** Validate and normalize an `FmOperatorConfig` (**CWE-1321**). */
export function validateFmOperatorConfig(cfg: unknown): FmOperatorConfig {
  const obj = validateConfigObject("fm_operator_config", cfg);
  return Object.freeze({
    freqMode: validateFreqMode(readOwn(obj, "freqMode")),
    detuneCents: validateRange("detune_cents", readOwn(obj, "detuneCents"), -MAX_DETUNE_CENTS, MAX_DETUNE_CENTS),
    level: validateUnit("op_level", readOwn(obj, "level")),
    modIndex: validateRange("mod_index", readOwn(obj, "modIndex"), 0.0, MAX_MOD_INDEX),
    velocitySensitivity: validateUnit("velocity_sensitivity", readOwn(obj, "velocitySensitivity")),
    keyRateScaling: validateUnit("key_rate_scaling", readOwn(obj, "keyRateScaling")),
    envelope: validateOperatorEnvelopeConfig(readOwn(obj, "envelope")),
  });
}

/** Default configuration for a single FM operator. */
export function defaultFmOperatorConfig(): FmOperatorConfig {
  return Object.freeze({
    freqMode: freqRatio(1.0),
    detuneCents: 0.0,
    level: 1.0,
    modIndex: 2.5,
    velocitySensitivity: 0.5,
    keyRateScaling: 0.25,
    envelope: defaultOperatorEnvelopeConfig(),
  });
}

/** Custom `6x6` FM routing matrix (`matrix[dst][src]` in radians) and carrier output weights. */
export interface CustomFmRouting {
  /** Modulation weights `matrix[dst][src]` in `[-16.0, 16.0]` radians (`src -> dst`, `src != dst`). */
  matrix: readonly (readonly number[])[];
  /** Carrier output mix weight per operator (`0.0..=1.0`). */
  carrierWeights: readonly number[];
  /** Per-operator self-feedback coefficient (`-1.0..=1.0`). */
  feedback: readonly number[];
}

/** Default custom `6x6` FM routing (`OP2 -> OP1` at `2.5` rad, `OP1` carrier). */
export function defaultCustomFmRouting(): CustomFmRouting {
  const matrix: (readonly number[])[] = [];
  for (let i = 0; i < NUM_OPERATORS; i++) {
    const row = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    if (i === 0) {
      row[1] = 2.5;
    }
    matrix.push(Object.freeze(row));
  }
  return Object.freeze({
    matrix: Object.freeze(matrix),
    carrierWeights: Object.freeze([1.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    feedback: Object.freeze([0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
  });
}

/** Validate and deep-clone a `CustomFmRouting` (**CWE-1321**). */
export function validateCustomFmRouting(cfg: unknown): CustomFmRouting {
  const obj = validateConfigObject("custom_fm_routing", cfg);
  const rawMatrix = readOwn(obj, "matrix");
  const rawWeights = readOwn(obj, "carrierWeights");
  const rawFeedback = readOwn(obj, "feedback");

  if (!Array.isArray(rawMatrix) || rawMatrix.length !== NUM_OPERATORS) {
    throw new InvalidInputError(`custom_fm_routing.matrix must be a 6x6 array`);
  }
  if (!Array.isArray(rawWeights) || rawWeights.length !== NUM_OPERATORS) {
    throw new InvalidInputError(`custom_fm_routing.carrierWeights must be a 6-element array`);
  }
  if (!Array.isArray(rawFeedback) || rawFeedback.length !== NUM_OPERATORS) {
    throw new InvalidInputError(`custom_fm_routing.feedback must be a 6-element array`);
  }

  const matrix: (readonly number[])[] = [];
  for (let dst = 0; dst < NUM_OPERATORS; dst++) {
    const rawRow = readOwn(rawMatrix, String(dst));
    if (!Array.isArray(rawRow) || rawRow.length !== NUM_OPERATORS) {
      throw new InvalidInputError(`custom_fm_routing.matrix[${dst}] must be a 6-element array`);
    }
    const row: number[] = [];
    for (let src = 0; src < NUM_OPERATORS; src++) {
      const cell = readOwn(rawRow, String(src));
      const label = dst !== src ? "custom_mod_matrix" : "custom_mod_diag";
      row.push(validateRange(label, cell, -MAX_MOD_INDEX, MAX_MOD_INDEX));
    }
    matrix.push(Object.freeze(row));
  }

  const carrierWeights: number[] = [];
  const feedback: number[] = [];
  for (let i = 0; i < NUM_OPERATORS; i++) {
    carrierWeights.push(validateUnit("carrier_weight", readOwn(rawWeights, String(i))));
    feedback.push(validateBipolar("custom_feedback", readOwn(rawFeedback, String(i))));
  }

  return Object.freeze({
    matrix: Object.freeze(matrix),
    carrierWeights: Object.freeze(carrierWeights),
    feedback: Object.freeze(feedback),
  });
}

/** FM routing selection: either a classic DX7 algorithm (`1..=32`) or a custom `6x6` matrix. */
export type FmRouting =
  | { readonly kind: "Dx7"; readonly algorithmId: number }
  | { readonly kind: "Custom"; readonly custom: CustomFmRouting };

/** Construct a validated classic DX7 routing (`1..=32`). */
export function dx7Routing(algorithmId: number): FmRouting {
  if (typeof algorithmId !== "number" || !Number.isFinite(algorithmId) || !Number.isSafeInteger(algorithmId)) {
    throw new InvalidAlgorithmError(safeFormatValue(algorithmId));
  }
  if (algorithmId < 1 || algorithmId > MAX_DX7_ALGORITHMS) {
    throw new InvalidAlgorithmError(String(algorithmId));
  }
  return Object.freeze({ kind: "Dx7", algorithmId });
}

/** Construct a validated custom `6x6` FM routing. */
export function customFmRouting(custom: CustomFmRouting): FmRouting {
  return Object.freeze({ kind: "Custom", custom: validateCustomFmRouting(custom) });
}

/** Validate and normalize an `FmRouting` (**CWE-1321**). */
export function validateFmRouting(routing: unknown): FmRouting {
  const obj = validateConfigObject("fm_routing", routing);
  const kind = readOwn(obj, "kind");
  if (kind === "Dx7") {
    return dx7Routing(readOwn(obj, "algorithmId") as number);
  }
  if (kind === "Custom") {
    return customFmRouting(readOwn(obj, "custom") as CustomFmRouting);
  }
  throw new InvalidInputError(`invalid FmRouting kind: ${safeFormatValue(kind)}`);
}

/** Complete 6-operator FM patch configuration. */
export interface FmPatchConfig {
  routing: FmRouting;
  /** Self-feedback coefficient for the active DX7 algorithm's feedback operator (`-1.0..=1.0`). */
  feedback: number;
  operators: readonly FmOperatorConfig[];
}

/** Default musical electric-piano / bell patch on DX7 Algorithm 1. */
export function defaultFmPatchConfig(): FmPatchConfig {
  const env = defaultOperatorEnvelopeConfig();
  const op0: FmOperatorConfig = Object.freeze({
    ...defaultFmOperatorConfig(),
    level: 0.9,
  });
  const op1: FmOperatorConfig = Object.freeze({
    ...defaultFmOperatorConfig(),
    freqMode: freqRatio(1.0),
    modIndex: 2.2,
    envelope: Object.freeze({
      delaySeconds: 0.0,
      attackSeconds: 0.002,
      decay1Seconds: 0.35,
      breakLevel: 0.2,
      decay2Seconds: 0.0,
      sustainLevel: 0.2,
      releaseSeconds: 0.25,
    }),
  });
  const op2: FmOperatorConfig = Object.freeze({
    ...defaultFmOperatorConfig(),
    level: 0.7,
  });
  const op3: FmOperatorConfig = Object.freeze({
    ...defaultFmOperatorConfig(),
    freqMode: freqRatio(2.0),
    modIndex: 1.8,
    envelope: Object.freeze({
      delaySeconds: 0.0,
      attackSeconds: 0.002,
      decay1Seconds: 0.2,
      breakLevel: 0.1,
      decay2Seconds: 0.0,
      sustainLevel: 0.1,
      releaseSeconds: 0.2,
    }),
  });
  const op4: FmOperatorConfig = Object.freeze({
    ...defaultFmOperatorConfig(),
    freqMode: freqRatio(3.0),
    level: 0.5,
    modIndex: 1.2,
    envelope: env,
  });
  const op5: FmOperatorConfig = Object.freeze({
    ...defaultFmOperatorConfig(),
    freqMode: freqRatio(7.0),
    level: 0.4,
    modIndex: 1.0,
    envelope: env,
  });

  return Object.freeze({
    routing: dx7Routing(1),
    feedback: 0.2,
    operators: Object.freeze([op0, op1, op2, op3, op4, op5]),
  });
}

/** Validate and normalize an `FmPatchConfig` (**CWE-1321**). */
export function validateFmPatchConfig(cfg: unknown): FmPatchConfig {
  const obj = validateConfigObject("fm_patch", cfg);
  const routing = validateFmRouting(readOwn(obj, "routing"));
  const feedback = validateRange("fm_feedback", readOwn(obj, "feedback"), -MAX_FEEDBACK, MAX_FEEDBACK);
  const rawOps = readOwn(obj, "operators");
  if (!Array.isArray(rawOps) || rawOps.length !== NUM_OPERATORS) {
    throw new InvalidInputError("fm_patch.operators must be a 6-element array");
  }
  const operators: FmOperatorConfig[] = [];
  for (let i = 0; i < NUM_OPERATORS; i++) {
    operators.push(validateFmOperatorConfig(readOwn(rawOps, String(i))));
  }
  return Object.freeze({
    routing,
    feedback,
    operators: Object.freeze(operators),
  });
}

/** Static topology descriptor for one classic DX7 algorithm (`1..=32`). */
export interface Dx7Topology {
  /** Bitmask of carrier operators (`bit i = 1` => operator `i` sums to output). */
  readonly carriersMask: number;
  /** Bitmask of modulators feeding operator `dst`: `(modMasks[dst] >> src) & 1`. */
  readonly modMasks: readonly number[];
  /** 0-indexed self-feedback operator (`0..6`). */
  readonly feedbackOp: number;
}

function opBit(op1Based: number): number {
  return 1 << (op1Based - 1);
}

function popCount6(mask: number): number {
  let c = 0;
  for (let i = 0; i < NUM_OPERATORS; i++) {
    if ((mask & (1 << i)) !== 0) {
      c++;
    }
  }
  return c;
}

function buildDx7Topology(
  carriers: readonly number[],
  edges: readonly (readonly [number, number])[],
  feedbackOp1Based: number,
): Dx7Topology & { readonly carrierCount: number } {
  let carriersMask = 0;
  for (let i = 0; i < carriers.length; i++) {
    carriersMask |= opBit(carriers[i]);
  }
  const modMasks = [0, 0, 0, 0, 0, 0];
  for (let e = 0; e < edges.length; e++) {
    const [src, dst] = edges[e];
    modMasks[dst - 1] |= opBit(src);
  }
  return Object.freeze({
    carriersMask,
    modMasks: Object.freeze(modMasks),
    feedbackOp: feedbackOp1Based - 1,
    carrierCount: Math.max(1, popCount6(carriersMask)),
  });
}

const INTERNAL_TOPOLOGIES = Object.freeze([
  buildDx7Topology([1, 3], [[6, 5], [5, 4], [4, 3], [2, 1]], 6),
  buildDx7Topology([1, 3], [[6, 5], [5, 4], [4, 3], [2, 1]], 2),
  buildDx7Topology([1, 4], [[6, 5], [5, 4], [3, 2], [2, 1]], 6),
  buildDx7Topology([1, 4], [[6, 5], [5, 4], [3, 2], [2, 1]], 4),
  buildDx7Topology([1, 3, 5], [[6, 5], [4, 3], [2, 1]], 6),
  buildDx7Topology([1, 3, 5], [[6, 5], [4, 3], [2, 1]], 5),
  buildDx7Topology([1, 3], [[6, 5], [5, 3], [4, 3], [2, 1]], 6),
  buildDx7Topology([1, 3], [[6, 5], [5, 3], [4, 3], [2, 1]], 4),
  buildDx7Topology([1, 3], [[6, 5], [5, 3], [4, 3], [2, 1]], 2),
  buildDx7Topology([1, 4], [[6, 4], [5, 4], [3, 2], [2, 1]], 3),
  buildDx7Topology([1, 4], [[6, 4], [5, 4], [3, 2], [2, 1]], 6),
  buildDx7Topology([1, 3], [[6, 3], [5, 3], [4, 3], [2, 1]], 2),
  buildDx7Topology([1, 3], [[6, 3], [5, 3], [4, 3], [2, 1]], 6),
  buildDx7Topology([1, 3], [[6, 4], [5, 4], [4, 3], [2, 1]], 6),
  buildDx7Topology([1, 3], [[6, 4], [5, 4], [4, 3], [2, 1]], 2),
  buildDx7Topology([1], [[6, 5], [5, 3], [4, 3], [3, 1], [2, 1]], 6),
  buildDx7Topology([1], [[6, 5], [5, 3], [4, 3], [3, 1], [2, 1]], 2),
  buildDx7Topology([1], [[6, 5], [5, 4], [4, 3], [3, 1], [2, 1]], 3),
  buildDx7Topology([1, 4, 5], [[6, 5], [6, 4], [3, 2], [2, 1]], 6),
  buildDx7Topology([1, 2, 4], [[6, 4], [5, 4], [3, 2], [3, 1]], 3),
  buildDx7Topology([1, 2, 4, 5], [[6, 5], [6, 4], [3, 2], [3, 1]], 3),
  buildDx7Topology([1, 3, 4, 5], [[6, 5], [6, 4], [6, 3], [2, 1]], 6),
  buildDx7Topology([1, 2, 4, 5], [[6, 5], [6, 4], [3, 2]], 6),
  buildDx7Topology([1, 2, 3, 4, 5], [[6, 5], [6, 4], [6, 3]], 6),
  buildDx7Topology([1, 2, 3, 4, 5], [[6, 5], [6, 4]], 6),
  buildDx7Topology([1, 2, 4], [[6, 4], [5, 4], [3, 2]], 6),
  buildDx7Topology([1, 2, 4], [[6, 4], [5, 4], [3, 2]], 3),
  buildDx7Topology([1, 3, 6], [[5, 4], [4, 3], [2, 1]], 5),
  buildDx7Topology([1, 2, 3, 5], [[6, 5], [4, 3]], 6),
  buildDx7Topology([1, 2, 3, 6], [[5, 4], [4, 3]], 5),
  buildDx7Topology([1, 2, 3, 4, 5], [[6, 5]], 6),
  buildDx7Topology([1, 2, 3, 4, 5, 6], [], 6),
]);

/** All 32 classic DX7 routing topologies (frozen, 0-indexed). */
export const DX7_TOPOLOGIES: readonly Dx7Topology[] = Object.freeze(
  INTERNAL_TOPOLOGIES.map((t) =>
    Object.freeze({
      carriersMask: t.carriersMask,
      modMasks: t.modMasks,
      feedbackOp: t.feedbackOp,
    }),
  ),
);

/** Look up a validated DX7 topology (`1..=32`). */
export function dx7Topology(algorithmId: number): Dx7Topology {
  if (
    typeof algorithmId !== "number" ||
    !Number.isFinite(algorithmId) ||
    !Number.isSafeInteger(algorithmId) ||
    algorithmId < 1 ||
    algorithmId > MAX_DX7_ALGORITHMS
  ) {
    throw new InvalidAlgorithmError(safeFormatValue(algorithmId));
  }
  return DX7_TOPOLOGIES[algorithmId - 1];
}

/** Complete 6-operator FM / PM voice state (zero allocations during rendering). */
export class FmVoice {
  #sampleRateHz: number;
  #phases: Float64Array;
  #yPrev1: Float64Array;
  #yPrev2: Float64Array;
  #envelopes: readonly OperatorEnvelope[];
  #currOut: Float64Array;
  #opAmps: Float64Array;

  constructor(sampleRateHz: number, patch: FmPatchConfig) {
    const sr = validateSampleRate(sampleRateHz);
    const validPatch = validateFmPatchConfig(patch);
    this.#sampleRateHz = sr;
    this.#phases = new Float64Array(NUM_OPERATORS);
    this.#yPrev1 = new Float64Array(NUM_OPERATORS);
    this.#yPrev2 = new Float64Array(NUM_OPERATORS);
    const envs: OperatorEnvelope[] = [];
    for (let i = 0; i < NUM_OPERATORS; i++) {
      envs.push(new OperatorEnvelope(sr, validPatch.operators[i].envelope));
    }
    this.#envelopes = envs;
    this.#currOut = new Float64Array(NUM_OPERATORS);
    this.#opAmps = new Float64Array(NUM_OPERATORS);

    FM_VOICE_INTERNALS.set(this, {
      applyValidated: (nextSr: number, nextPatch: FmPatchConfig) => {
        this.#applyValidatedInternal(nextSr, nextPatch);
      },
      noteOnUnchecked: (note: number, nextPatch: FmPatchConfig) => {
        this.#noteOnInternal(note, nextPatch);
      },
      noteOffUnchecked: () => {
        this.noteOff();
      },
      resetUnchecked: () => {
        this.reset();
      },
      isActiveUnchecked: () => this.isActive(),
      carrierEnvelopeLevelUnchecked: (nextPatch: FmPatchConfig) =>
        this.#carrierEnvelopeLevelInternal(nextPatch),
      processSampleUnchecked: (
        noteHz: number,
        velocity: number,
        modIndexScale: number,
        nextPatch: FmPatchConfig,
      ) => this.#processSampleInternal(noteHz, velocity, modIndexScale, nextPatch),
      copyFrom: (other: FmVoice) => {
        this.#copyFromInternal(other);
      },
    });
  }

  #applyValidatedInternal(sr: number, patch: FmPatchConfig): void {
    this.#sampleRateHz = sr;
    for (let i = 0; i < NUM_OPERATORS; i++) {
      const envInt = ENVELOPE_INTERNALS.get(this.#envelopes[i])!;
      envInt.setSampleRateUnchecked(sr);
      envInt.setConfigValidated(patch.operators[i].envelope);
    }
  }

  #noteOnInternal(note: number, patch: FmPatchConfig): void {
    for (let i = 0; i < NUM_OPERATORS; i++) {
      this.#phases[i] = 0.0;
      this.#yPrev1[i] = 0.0;
      this.#yPrev2[i] = 0.0;
      const envInt = ENVELOPE_INTERNALS.get(this.#envelopes[i])!;
      envInt.setConfigValidated(patch.operators[i].envelope);
      envInt.triggerUnchecked(note, patch.operators[i].keyRateScaling);
    }
  }

  #copyFromInternal(other: FmVoice): void {
    this.#sampleRateHz = other.#sampleRateHz;
    this.#phases.set(other.#phases);
    this.#yPrev1.set(other.#yPrev1);
    this.#yPrev2.set(other.#yPrev2);
    for (let i = 0; i < NUM_OPERATORS; i++) {
      ENVELOPE_INTERNALS.get(this.#envelopes[i])!.copyFrom(other.#envelopes[i]);
    }
  }

  #carrierEnvelopeLevelInternal(patch: FmPatchConfig): number {
    let peak = 0.0;
    if (patch.routing.kind === "Dx7") {
      const algIdx = clampFloat(patch.routing.algorithmId, 1, MAX_DX7_ALGORITHMS) - 1;
      const topo = INTERNAL_TOPOLOGIES[algIdx];
      for (let i = 0; i < NUM_OPERATORS; i++) {
        if ((topo.carriersMask & (1 << i)) !== 0) {
          const lvl =
            ENVELOPE_INTERNALS.get(this.#envelopes[i])!.currentLevelUnchecked() *
            patch.operators[i].level;
          if (lvl > peak) peak = lvl;
        }
      }
    } else {
      const cwArr = patch.routing.custom.carrierWeights;
      for (let i = 0; i < NUM_OPERATORS; i++) {
        const cw = clampFloat(cwArr[i], 0.0, 1.0);
        if (cw > 0.0) {
          const lvl =
            ENVELOPE_INTERNALS.get(this.#envelopes[i])!.currentLevelUnchecked() *
            patch.operators[i].level *
            cw;
          if (lvl > peak) peak = lvl;
        }
      }
    }
    return clampFloat(flushDenormalUnchecked(peak), 0.0, 1.0);
  }

  #processSampleInternal(
    noteHz: number,
    velocity: number,
    modIndexScale: number,
    patch: FmPatchConfig,
  ): number {
    const sr = this.#sampleRateHz;
    const vel = Number.isFinite(velocity) ? clampFloat(velocity, 0.0, 1.0) : 0.0;
    const modScale = Number.isFinite(modIndexScale) ? clampFloat(modIndexScale, 0.0, 4.0) : 1.0;
    const baseHz = Number.isFinite(noteHz) && noteHz > 0.0 ? noteHz : 0.0;

    const currOut = this.#currOut;
    const opAmps = this.#opAmps;
    currOut.fill(0.0);

    for (let i = 0; i < NUM_OPERATORS; i++) {
      const cfg = patch.operators[i];
      const envLvl = ENVELOPE_INTERNALS.get(this.#envelopes[i])!.nextSampleUnchecked();
      const velScale = (1.0 - cfg.velocitySensitivity) + cfg.velocitySensitivity * vel;
      let amp = flushDenormalUnchecked(cfg.level * velScale * envLvl);

      const detuneMul = Math.pow(2.0, cfg.detuneCents / 1200.0);
      const opHz =
        cfg.freqMode.kind === "Ratio"
          ? baseHz * cfg.freqMode.ratio * detuneMul
          : cfg.freqMode.hz * detuneMul;

      let phaseInc = 0.0;
      if (!Number.isFinite(opHz) || opHz <= 0.0 || opHz >= 0.495 * sr) {
        amp = 0.0;
      } else {
        phaseInc = (TAU * opHz) / sr;
      }
      opAmps[i] = amp;

      const nextPhase = remEuclid(this.#phases[i] + phaseInc, TAU);
      this.#phases[i] = Number.isFinite(nextPhase) ? nextPhase : 0.0;
    }

    if (patch.routing.kind === "Dx7") {
      const algIdx = clampFloat(patch.routing.algorithmId, 1, MAX_DX7_ALGORITHMS) - 1;
      const topo = INTERNAL_TOPOLOGIES[algIdx];
      const fbClamped = clampFloat(patch.feedback, -MAX_FEEDBACK, MAX_FEEDBACK);

      for (let i = NUM_OPERATORS - 1; i >= 0; i--) {
        let modSum = 0.0;
        if (i === topo.feedbackOp && fbClamped !== 0.0) {
          const avg = 0.5 * (this.#yPrev1[i] + this.#yPrev2[i]);
          modSum += fbClamped * avg;
        }
        const mask = topo.modMasks[i];
        for (let j = 0; j < NUM_OPERATORS; j++) {
          if ((mask & (1 << j)) !== 0) {
            const idxJ = clampFloat(patch.operators[j].modIndex * modScale, 0.0, MAX_MOD_INDEX);
            const sig = j > i ? currOut[j] : this.#yPrev1[j];
            modSum += idxJ * sig;
          }
        }
        currOut[i] =
          opAmps[i] === 0.0
            ? 0.0
            : flushDenormalUnchecked(opAmps[i] * Math.sin(this.#phases[i] + modSum));
      }

      for (let i = 0; i < NUM_OPERATORS; i++) {
        this.#yPrev2[i] = this.#yPrev1[i];
        this.#yPrev1[i] = currOut[i];
      }

      let sum = 0.0;
      for (let i = 0; i < NUM_OPERATORS; i++) {
        if ((topo.carriersMask & (1 << i)) !== 0) {
          sum += currOut[i];
        }
      }
      return flushDenormalUnchecked(sum / topo.carrierCount);
    }

    const custom = patch.routing.custom;
    for (let i = NUM_OPERATORS - 1; i >= 0; i--) {
      let modSum = 0.0;
      const fbI = clampFloat(custom.feedback[i], -MAX_FEEDBACK, MAX_FEEDBACK);
      if (fbI !== 0.0) {
        const avg = 0.5 * (this.#yPrev1[i] + this.#yPrev2[i]);
        modSum += fbI * avg;
      }
      const row = custom.matrix[i];
      for (let j = 0; j < NUM_OPERATORS; j++) {
        if (j === i) continue;
        const w = clampFloat(row[j] * modScale, -MAX_MOD_INDEX, MAX_MOD_INDEX);
        if (w !== 0.0) {
          const sig = j > i ? currOut[j] : this.#yPrev1[j];
          modSum += w * sig;
        }
      }
      currOut[i] =
        opAmps[i] === 0.0
          ? 0.0
          : flushDenormalUnchecked(opAmps[i] * Math.sin(this.#phases[i] + modSum));
    }

    for (let i = 0; i < NUM_OPERATORS; i++) {
      this.#yPrev2[i] = this.#yPrev1[i];
      this.#yPrev1[i] = currOut[i];
    }

    let weightSum = 0.0;
    let outSum = 0.0;
    for (let i = 0; i < NUM_OPERATORS; i++) {
      const cw = clampFloat(custom.carrierWeights[i], 0.0, 1.0);
      if (cw > 0.0) {
        weightSum += cw;
        outSum += cw * currOut[i];
      }
    }
    if (weightSum <= 0.0) {
      return 0.0;
    }
    return flushDenormalUnchecked(outSum / (weightSum > 1.0 ? weightSum : 1.0));
  }

  /** Update envelope configs and sample rate without reallocating (transactional). */
  applyPatch(sampleRateHz: number, patch: FmPatchConfig): void {
    const sr = validateSampleRate(sampleRateHz);
    const validPatch = validateFmPatchConfig(patch);
    this.#applyValidatedInternal(sr, validPatch);
  }

  /** Trigger note-on for all 6 operators with key-rate scaling. */
  noteOn(midiNote: number, patch: FmPatchConfig): void {
    const note = validateMidiNote(midiNote);
    const validPatch = validateFmPatchConfig(patch);
    this.#noteOnInternal(note, validPatch);
  }

  /** Trigger release across all 6 operator envelopes. */
  noteOff(): void {
    for (let i = 0; i < NUM_OPERATORS; i++) {
      ENVELOPE_INTERNALS.get(this.#envelopes[i])!.releaseUnchecked();
    }
  }

  /** Reset all operator phases, feedback delays, and envelopes immediately. */
  reset(): void {
    this.#phases.fill(0.0);
    this.#yPrev1.fill(0.0);
    this.#yPrev2.fill(0.0);
    for (let i = 0; i < NUM_OPERATORS; i++) {
      ENVELOPE_INTERNALS.get(this.#envelopes[i])!.resetUnchecked();
    }
  }

  /** Whether any operator envelope remains active. */
  isActive(): boolean {
    for (let i = 0; i < NUM_OPERATORS; i++) {
      if (ENVELOPE_INTERNALS.get(this.#envelopes[i])!.isActiveUnchecked()) {
        return true;
      }
    }
    return false;
  }

  /** Maximum instantaneous weighted carrier envelope level in `[0.0, 1.0]`. */
  carrierEnvelopeLevel(patch: FmPatchConfig): number {
    const validPatch = validateFmPatchConfig(patch);
    return this.#carrierEnvelopeLevelInternal(validPatch);
  }

  /** Deep-clone this FM voice including phases, feedback delays, and operator envelopes. */
  clone(): FmVoice {
    const copy = new FmVoice(this.#sampleRateHz, defaultFmPatchConfig());
    copy.#copyFromInternal(this);
    return copy;
  }

  /**
   * Render one sample of 6-operator PM/FM audio (validates inputs at entry).
   */
  processSample(
    noteHz: number,
    velocity: number,
    modIndexScale: number,
    patch: FmPatchConfig,
  ): number {
    const hz = validateFinite("note_hz", noteHz);
    const vel = validateFinite("velocity", velocity);
    const modScale = validateFinite("mod_index_scale", modIndexScale);
    const validPatch = validateFmPatchConfig(patch);
    return this.#processSampleInternal(hz, vel, modScale, validPatch);
  }
}
