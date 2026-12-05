/**
 * Internal, non-exported runtime helpers and WeakMap capabilities for
 * `@coding-adventures/synth-fm-wavetable` (`SYN02`).
 *
 * This module is NOT re-exported from `src/index.ts` or `package.json` `"exports"`.
 */

import type {
  EnvelopeStage,
  Lfo,
  LfoConfig,
  OperatorEnvelope,
  OperatorEnvelopeConfig,
} from "./envelope.js";
import type { FmPatchConfig, FmVoice } from "./fm.js";
import type { VoiceAllocator } from "./voice.js";
import type { WavetableBank, WavetableConfig, WavetableVoiceState } from "./wavetable.js";

/** Flush-to-zero threshold eliminating IEEE-754 subnormals (`1.0e-30`). */
export const INTERNAL_SUBNORMAL_THRESHOLD = 1.0e-30;

/**
 * Unchecked FTZ helper for internal hot loops: flushes non-finite values, `-0.0`,
 * and magnitudes `< 1e-30` to `+0.0`.
 */
export function flushDenormalUnchecked(x: number): number {
  if (!Number.isFinite(x) || x === 0.0 || Math.abs(x) < INTERNAL_SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/**
 * Unchecked non-negative coefficient FTZ helper for internal hot loops:
 * flushes non-finite, `<= 0`, or `< 1e-30` to `+0.0`.
 */
export function flushCoeffUnchecked(x: number): number {
  if (!Number.isFinite(x) || x <= 0.0 || x < INTERNAL_SUBNORMAL_THRESHOLD) {
    return 0.0;
  }
  return x;
}

/** Clamp `x` into `[lo, hi]`. */
export function clampFloat(x: number, lo: number, hi: number): number {
  if (x < lo) return lo;
  if (x > hi) return hi;
  return x;
}

/** Euclidean remainder matching Rust `f64::rem_euclid(m)` for positive finite `m`. */
export function remEuclid(a: number, m: number): number {
  const r = a % m;
  const out = r < 0.0 ? r + m : r;
  return out === 0.0 ? 0.0 : out;
}

/** Internal capability view for `OperatorEnvelope`. */
export interface OperatorEnvelopeInternal {
  setSampleRateUnchecked(sr: number): void;
  setConfigValidated(cfg: OperatorEnvelopeConfig): void;
  triggerUnchecked(note: number, keyRateScaling: number): void;
  releaseUnchecked(): void;
  resetUnchecked(): void;
  nextSampleUnchecked(): number;
  currentLevelUnchecked(): number;
  isActiveUnchecked(): boolean;
  stageUnchecked(): EnvelopeStage;
  copyFrom(other: OperatorEnvelope): void;
}

export const ENVELOPE_INTERNALS = new WeakMap<OperatorEnvelope, OperatorEnvelopeInternal>();

/** Internal capability view for `Lfo`. */
export interface LfoInternal {
  setSampleRateUnchecked(sr: number): void;
  setConfigValidated(cfg: LfoConfig): void;
  triggerUnchecked(): void;
  nextSampleUnchecked(): number;
  copyFrom(other: Lfo): void;
}

export const LFO_INTERNALS = new WeakMap<Lfo, LfoInternal>();

/** Internal capability view for `FmVoice`. */
export interface FmVoiceInternal {
  applyValidated(sr: number, patch: FmPatchConfig): void;
  noteOnUnchecked(note: number, patch: FmPatchConfig): void;
  noteOffUnchecked(): void;
  resetUnchecked(): void;
  isActiveUnchecked(): boolean;
  carrierEnvelopeLevelUnchecked(patch: FmPatchConfig): number;
  processSampleUnchecked(
    noteHz: number,
    velocity: number,
    modIndexScale: number,
    patch: FmPatchConfig,
  ): number;
  copyFrom(other: FmVoice): void;
}

export const FM_VOICE_INTERNALS = new WeakMap<FmVoice, FmVoiceInternal>();

/** Internal capability view for `WavetableBank`. */
export interface WavetableBankInternal {
  sampleBandlimitedUnchecked(
    wtPos: number,
    phase: number,
    freqHz: number,
    sampleRateHz: number,
    interp: string,
  ): number;
}

export const WAVETABLE_BANK_INTERNALS = new WeakMap<WavetableBank, WavetableBankInternal>();

/** Internal capability view for `WavetableVoiceState`. */
export interface WavetableVoiceInternal {
  setSampleRateUnchecked(sr: number): void;
  noteOnUnchecked(unisonVoices: number): void;
  resetUnchecked(): void;
  processSampleUnchecked(
    bank: WavetableBank,
    cfg: WavetableConfig,
    noteHz: number,
    wtPosOffset: number,
    outStereo: Float64Array,
  ): void;
  copyFrom(other: WavetableVoiceState): void;
}

export const WAVETABLE_VOICE_INTERNALS = new WeakMap<
  WavetableVoiceState,
  WavetableVoiceInternal
>();

/** Internal capability view for `VoiceAllocator`. */
export interface VoiceAllocatorInternal {
  copyFrom(other: VoiceAllocator): void;
  setPolicyUnchecked(policy: string): void;
  setAmpLevelUnchecked(slot: number, level: number): void;
  markIdleUnchecked(slot: number): void;
  slotStateAt(slot: number): string;
  slotChannelAt(slot: number): number;
  slotNoteAt(slot: number): number;
  slotVelocityAt(slot: number): number;
  slotPitchBendAt(slot: number): number;
  slotAftertouchAt(slot: number): number;
  slotCc74At(slot: number): number;
}

export const VOICE_ALLOCATOR_INTERNALS = new WeakMap<VoiceAllocator, VoiceAllocatorInternal>();
