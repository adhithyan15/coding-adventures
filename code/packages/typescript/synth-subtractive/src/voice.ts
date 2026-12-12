/**
 * Deterministic polyphonic voice allocator (`VoiceAllocator`, `StealPolicy`)
 * supporting up to `MAX_VOICES` (`64`) voices with MPE per-channel
 * expression metadata.
 */

import {
  allocatorInternals,
  flushCoeff,
  validateEnumValue,
  validateSafeNonNegInt,
} from "./_internal.js";
import {
  MAX_PITCH_BEND_SEMITONES,
  OutOfRangeError,
  validateMidiChannel,
  validateMidiNote,
  validateRange,
  validateUnit,
  validateVoices,
} from "./error.js";

/** Voice stealing policy applied when all polyphonic voice slots are active. */
export const StealPolicy = Object.freeze({
  /** Steal the earliest triggered active voice (smallest monotonic `age`). */
  Oldest: "Oldest",
  /**
   * Steal the voice with the lowest instantaneous amplitude envelope level
   * (tie-broken by oldest `age`, then lowest slot index).
   */
  Quietest: "Quietest",
  /**
   * Steal the voice playing the lowest MIDI note number
   * (tie-broken by oldest `age`, then lowest slot index).
   */
  Lowest: "Lowest",
  /**
   * Steal the voice playing the highest MIDI note number
   * (tie-broken by oldest `age`, then lowest slot index).
   */
  Highest: "Highest",
} as const);

export type StealPolicy = (typeof StealPolicy)[keyof typeof StealPolicy];

const VALID_STEAL_POLICIES = new Set<string>(Object.values(StealPolicy));

/** Publicly observable state of an allocated polyphonic voice slot. */
export interface VoiceSlot {
  /** True while the voice is sounding (held or in envelope release). */
  readonly active: boolean;
  /** True while the MIDI key is held (`noteOn` without matching `noteOff`). */
  readonly held: boolean;
  /** MIDI channel (`0..=15`) for MPE per-channel expression routing. */
  readonly channel: number;
  /** MIDI note number (`0..=127`). */
  readonly note: number;
  /** Normalized note-on velocity (`0.0..=1.0`). */
  readonly velocity: number;
  /** Normalized channel/polyphonic aftertouch (`0.0..=1.0`). */
  readonly aftertouch: number;
  /** Normalized MPE CC#74 brightness / slide (`0.0..=1.0`). */
  readonly cc74: number;
  /** MPE per-channel pitch bend in semitones (`-96.0..=96.0`). */
  readonly pitchBendSemitones: number;
  /** Current amplitude envelope level (`0.0..=1.0`), updated by the synth engine. */
  readonly ampLevel: number;
  /** Monotonic trigger sequence number used for deterministic tie-breaking. */
  readonly age: bigint;
}

interface MutableVoiceSlot {
  active: boolean;
  held: boolean;
  channel: number;
  note: number;
  velocity: number;
  aftertouch: number;
  cc74: number;
  pitchBendSemitones: number;
  ampLevel: number;
  age: bigint;
}

function defaultMutableSlot(): MutableVoiceSlot {
  return {
    active: false,
    held: false,
    channel: 0,
    note: 60,
    velocity: 0.0,
    aftertouch: 0.0,
    cc74: 0.0,
    pitchBendSemitones: 0.0,
    ampLevel: 0.0,
    age: 0n,
  };
}

/** Return a fresh default frozen `VoiceSlot`. */
export function defaultVoiceSlot(): VoiceSlot {
  return Object.freeze(defaultMutableSlot());
}

/**
 * Deterministic fixed-capacity polyphonic voice allocator (`1..=MAX_VOICES`).
 */
export class VoiceAllocator {
  #maxVoices: number;
  #stealPolicy: StealPolicy;
  #slots: MutableVoiceSlot[];
  #nextAge: bigint;
  #channelBend: Float64Array;
  #channelAftertouch: Float64Array;
  #channelCc74: Float64Array;

  constructor(maxVoices: number, stealPolicy: StealPolicy) {
    const count = validateVoices(maxVoices);
    const policy = validateEnumValue<StealPolicy>(
      "steal_policy",
      stealPolicy,
      VALID_STEAL_POLICIES,
    );

    this.#maxVoices = count;
    this.#stealPolicy = policy;
    this.#slots = [];
    for (let i = 0; i < count; i++) {
      this.#slots.push(defaultMutableSlot());
    }
    this.#nextAge = 1n;
    this.#channelBend = new Float64Array(16);
    this.#channelAftertouch = new Float64Array(16);
    this.#channelCc74 = new Float64Array(16);
    allocatorInternals.set(this, () => this.#slots);
  }

  /** Returns the configured maximum voice polyphony. */
  get maxVoices(): number {
    return this.#maxVoices;
  }

  /** Returns the active voice-stealing policy. */
  get stealPolicy(): StealPolicy {
    return this.#stealPolicy;
  }

  /** Updates the voice-stealing policy. */
  setStealPolicy(policy: StealPolicy): void {
    this.#stealPolicy = validateEnumValue<StealPolicy>(
      "steal_policy",
      policy,
      VALID_STEAL_POLICIES,
    );
  }

  /** Returns the number of currently active voices. */
  get activeCount(): number {
    let count = 0;
    for (let i = 0; i < this.#slots.length; i++) {
      if (this.#slots[i].active) {
        count++;
      }
    }
    return count;
  }

  /** Returns an immutable defensive snapshot of all voice slots. */
  slots(): readonly VoiceSlot[] {
    const out: VoiceSlot[] = [];
    for (let i = 0; i < this.#slots.length; i++) {
      out.push(Object.freeze({ ...this.#slots[i] }));
    }
    return Object.freeze(out);
  }

  /** Resets all voice slots and per-channel MPE state to defaults. */
  reset(): void {
    for (let i = 0; i < this.#slots.length; i++) {
      this.#slots[i] = defaultMutableSlot();
    }
    this.#nextAge = 1n;
    this.#channelBend.fill(0.0);
    this.#channelAftertouch.fill(0.0);
    this.#channelCc74.fill(0.0);
  }

  /** Returns a deep copy of this voice allocator including all slots and MPE state. */
  clone(): VoiceAllocator {
    const copy = new VoiceAllocator(this.#maxVoices, this.#stealPolicy);
    for (let i = 0; i < this.#slots.length; i++) {
      copy.#slots[i] = { ...this.#slots[i] };
    }
    copy.#nextAge = this.#nextAge;
    copy.#channelBend.set(this.#channelBend);
    copy.#channelAftertouch.set(this.#channelAftertouch);
    copy.#channelCc74.set(this.#channelCc74);
    return copy;
  }

  /**
   * Allocates a voice slot for `(channel, note, velocity)`.
   *
   * Returns `[slotIndex, wasStolen]`:
   * 1. If an active held voice already owns `(channel, note)`, reuses it (`wasStolen = false`).
   * 2. Otherwise, claims the lowest-index inactive slot (`wasStolen = false`).
   * 3. Otherwise, steals a victim strictly according to `StealPolicy` (`wasStolen = true`).
   */
  allocate(channel: number, note: number, velocity: number): [number, boolean] {
    const ch = validateMidiChannel(channel);
    const n = validateMidiNote(note);
    const vel = validateUnit("velocity", velocity);
    if (vel === 0.0) {
      throw new OutOfRangeError(
        "velocity",
        "allocate requires velocity > 0.0; use release() for note-off",
      );
    }

    const age = this.#nextAge;
    this.#nextAge = BigInt.asUintN(64, this.#nextAge + 1n);

    for (let i = 0; i < this.#slots.length; i++) {
      const s = this.#slots[i];
      if (s.active && s.held && s.channel === ch && s.note === n) {
        this.#assignSlot(i, ch, n, vel, age);
        return [i, false];
      }
    }

    for (let i = 0; i < this.#slots.length; i++) {
      if (!this.#slots[i].active) {
        this.#assignSlot(i, ch, n, vel, age);
        return [i, false];
      }
    }

    const victim = this.#selectVictim();
    this.#assignSlot(victim, ch, n, vel, age);
    return [victim, true];
  }

  #assignSlot(
    idx: number,
    channel: number,
    note: number,
    velocity: number,
    age: bigint,
  ): void {
    const slot = this.#slots[idx];
    slot.active = true;
    slot.held = true;
    slot.channel = channel;
    slot.note = note;
    slot.velocity = flushCoeff(velocity);
    slot.aftertouch = this.#channelAftertouch[channel];
    slot.cc74 = this.#channelCc74[channel];
    slot.pitchBendSemitones = this.#channelBend[channel];
    slot.age = age;
  }

  #selectVictim(): number {
    let bestIdx = 0;
    for (let idx = 1; idx < this.#slots.length; idx++) {
      const cand = this.#slots[idx];
      const best = this.#slots[bestIdx];
      let better = false;
      switch (this.#stealPolicy) {
        case StealPolicy.Oldest:
          better = cand.age < best.age;
          break;
        case StealPolicy.Quietest:
          better =
            cand.ampLevel !== best.ampLevel
              ? cand.ampLevel < best.ampLevel
              : cand.age < best.age;
          break;
        case StealPolicy.Lowest:
          better =
            cand.note !== best.note ? cand.note < best.note : cand.age < best.age;
          break;
        case StealPolicy.Highest:
          better =
            cand.note !== best.note ? cand.note > best.note : cand.age < best.age;
          break;
      }
      if (better) {
        bestIdx = idx;
      }
    }
    return bestIdx;
  }

  /**
   * Marks any active held voices matching `(channel, note)` as released (`held = false`),
   * returning the slot indices transitioned to release.
   */
  release(channel: number, note: number): number[] {
    const ch = validateMidiChannel(channel);
    const n = validateMidiNote(note);
    const released: number[] = [];
    for (let i = 0; i < this.#slots.length; i++) {
      const slot = this.#slots[i];
      if (slot.active && slot.held && slot.channel === ch && slot.note === n) {
        slot.held = false;
        released.push(i);
      }
    }
    return released;
  }

  /** Marks all currently held voices as released (`held = false`), returning their indices. */
  releaseAll(): number[] {
    const released: number[] = [];
    for (let i = 0; i < this.#slots.length; i++) {
      const slot = this.#slots[i];
      if (slot.active && slot.held) {
        slot.held = false;
        released.push(i);
      }
    }
    return released;
  }

  /** Updates a slot's cached amplitude envelope level (used by `StealPolicy.Quietest`). */
  setAmpLevel(slot: number, level: number): void {
    const idx = validateSafeNonNegInt("slot", slot);
    if (idx >= this.#maxVoices) {
      throw new OutOfRangeError("slot", `${idx} >= max_voices ${this.#maxVoices}`);
    }
    const valid = flushCoeff(validateUnit("amp_level", level));
    this.#slots[idx].ampLevel = valid;
  }

  /** Marks a slot idle once its amplitude envelope finishes releasing. */
  markIdle(slot: number): void {
    const idx = validateSafeNonNegInt("slot", slot);
    if (idx < this.#slots.length) {
      const s = this.#slots[idx];
      s.active = false;
      s.held = false;
      s.ampLevel = 0.0;
    }
  }

  /**
   * Applies MPE per-channel pitch bend (`-96.0..=96.0` semitones) to `channel`
   * and updates all active voices on `channel`.
   */
  setChannelPitchBend(channel: number, semitones: number): void {
    const ch = validateMidiChannel(channel);
    const bend = flushCoeff(
      validateRange(
        "pitch_bend_semitones",
        semitones,
        -MAX_PITCH_BEND_SEMITONES,
        MAX_PITCH_BEND_SEMITONES,
      ),
    );
    this.#channelBend.fill(bend, ch, ch + 1);
    for (let i = 0; i < this.#slots.length; i++) {
      const slot = this.#slots[i];
      if (slot.active && slot.channel === ch) {
        slot.pitchBendSemitones = bend;
      }
    }
  }

  /**
   * Applies per-channel aftertouch (`0.0..=1.0`) to `channel`
   * and updates all active voices on `channel`.
   */
  setChannelAftertouch(channel: number, value: number): void {
    const ch = validateMidiChannel(channel);
    const at = flushCoeff(validateUnit("aftertouch", value));
    this.#channelAftertouch.fill(at, ch, ch + 1);
    for (let i = 0; i < this.#slots.length; i++) {
      const slot = this.#slots[i];
      if (slot.active && slot.channel === ch) {
        slot.aftertouch = at;
      }
    }
  }

  /** Applies polyphonic key aftertouch (`0.0..=1.0`) to active voices matching `(channel, note)`. */
  setNoteAftertouch(channel: number, note: number, value: number): void {
    const ch = validateMidiChannel(channel);
    const n = validateMidiNote(note);
    const at = flushCoeff(validateUnit("aftertouch", value));
    for (let i = 0; i < this.#slots.length; i++) {
      const slot = this.#slots[i];
      if (slot.active && slot.channel === ch && slot.note === n) {
        slot.aftertouch = at;
      }
    }
  }

  /**
   * Applies MPE CC#74 timbre/slide (`0.0..=1.0`) to `channel`
   * and updates all active voices on `channel`.
   */
  setChannelCc74(channel: number, value: number): void {
    const ch = validateMidiChannel(channel);
    const cc = flushCoeff(validateUnit("cc74", value));
    this.#channelCc74.fill(cc, ch, ch + 1);
    for (let i = 0; i < this.#slots.length; i++) {
      const slot = this.#slots[i];
      if (slot.active && slot.channel === ch) {
        slot.cc74 = cc;
      }
    }
  }
}
