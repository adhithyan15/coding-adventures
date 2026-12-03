/**
 * Deterministic polyphonic voice allocator with MPE channel isolation (`SYN02`).
 *
 * Enforces `1 <= maxVoices <= MAX_VOICES (64)` and tracks per-channel MPE
 * defaults (`channelBend`, `channelAftertouch`, `channelCc74`) inside the
 * allocator so slot reuse never leaks stale MPE state across channels and
 * polyphonic key aftertouch on held notes is never clobbered by new `noteOn`
 * events on the same channel.
 */

import {
  VOICE_ALLOCATOR_INTERNALS,
  flushCoeffUnchecked,
  flushDenormalUnchecked,
} from "./_internal.js";
import {
  InvalidInputError,
  InvalidVoiceCountError,
  MAX_PITCH_BEND_SEMITONES,
  MAX_VOICES,
  OutOfRangeError,
  safeFormatValue,
  validateMidiChannel,
  validateMidiNote,
  validateRange,
  validateSafeNonNegInt,
  validateUnit,
} from "./error.js";

/** Voice stealing policy when all voice slots are active. */
export const StealPolicy = Object.freeze({
  Oldest: "Oldest",
  Quietest: "Quietest",
  Lowest: "Lowest",
  Highest: "Highest",
} as const);

export type StealPolicy = (typeof StealPolicy)[keyof typeof StealPolicy];

const VALID_STEAL_POLICIES = new Set<string>(Object.values(StealPolicy));

/** Lifecycle state of an individual voice slot. */
export const VoiceState = Object.freeze({
  Idle: "Idle",
  Active: "Active",
  Releasing: "Releasing",
} as const);

export type VoiceState = (typeof VoiceState)[keyof typeof VoiceState];

/** Allocation metadata for a single polyphonic voice slot. */
export interface VoiceSlot {
  readonly state: VoiceState;
  readonly channel: number;
  readonly note: number;
  readonly velocity: number;
  readonly age: number;
  readonly ampLevel: number;
  readonly pitchBendSemitones: number;
  readonly aftertouch: number;
  readonly cc74: number;
}

/** Allocation result returned by `VoiceAllocator.allocate`. */
export interface AllocationOutcome {
  readonly slot: number;
  readonly stolen: boolean;
}

interface MutableVoiceSlot {
  state: VoiceState;
  channel: number;
  note: number;
  velocity: number;
  age: number;
  ampLevel: number;
  pitchBendSemitones: number;
  aftertouch: number;
  cc74: number;
}

function makeDefaultSlot(): MutableVoiceSlot {
  return {
    state: VoiceState.Idle,
    channel: 0,
    note: 0,
    velocity: 0.0,
    age: 0,
    ampLevel: 0.0,
    pitchBendSemitones: 0.0,
    aftertouch: 0.0,
    cc74: 0.5,
  };
}

function copyMutableSlot(dst: MutableVoiceSlot, src: MutableVoiceSlot): void {
  dst.state = src.state;
  dst.channel = src.channel;
  dst.note = src.note;
  dst.velocity = src.velocity;
  dst.age = src.age;
  dst.ampLevel = src.ampLevel;
  dst.pitchBendSemitones = src.pitchBendSemitones;
  dst.aftertouch = src.aftertouch;
  dst.cc74 = src.cc74;
}

/** Validate a `StealPolicy` enum value. */
export function validateStealPolicy(policy: unknown): StealPolicy {
  if (typeof policy !== "string" || !VALID_STEAL_POLICIES.has(policy)) {
    throw new InvalidInputError(`invalid StealPolicy: ${safeFormatValue(policy)}`);
  }
  return policy as StealPolicy;
}

/** Deterministic polyphonic voice allocator (`1..=64` voices). */
export class VoiceAllocator {
  #maxVoices: number;
  #policy: StealPolicy;
  #slots: MutableVoiceSlot[];
  #nextAge: number;
  #channelBend: Float64Array;
  #channelAftertouch: Float64Array;
  #channelCc74: Float64Array;

  constructor(maxVoices: number, policy: StealPolicy) {
    if (
      typeof maxVoices !== "number" ||
      !Number.isFinite(maxVoices) ||
      !Number.isSafeInteger(maxVoices) ||
      maxVoices <= 0 ||
      maxVoices > MAX_VOICES
    ) {
      throw new InvalidVoiceCountError(safeFormatValue(maxVoices));
    }
    const validPolicy = validateStealPolicy(policy);
    this.#maxVoices = maxVoices;
    this.#policy = validPolicy;
    this.#slots = [];
    for (let i = 0; i < maxVoices; i++) {
      this.#slots.push(makeDefaultSlot());
    }
    this.#nextAge = 1;
    this.#channelBend = new Float64Array(16);
    this.#channelAftertouch = new Float64Array(16);
    this.#channelCc74 = new Float64Array(16).fill(0.5);

    VOICE_ALLOCATOR_INTERNALS.set(this, {
      copyFrom: (other: VoiceAllocator) => {
        this.#copyFromInternal(other);
      },
      setPolicyUnchecked: (nextPolicy: string) => {
        this.#policy = nextPolicy as StealPolicy;
      },
      setAmpLevelUnchecked: (slot: number, level: number) => {
        this.#slots[slot].ampLevel = flushCoeffUnchecked(level);
      },
      markIdleUnchecked: (slot: number) => {
        this.#slots[slot].state = VoiceState.Idle;
        this.#slots[slot].ampLevel = 0.0;
      },
      slotStateAt: (slot: number) => this.#slots[slot].state,
      slotChannelAt: (slot: number) => this.#slots[slot].channel,
      slotNoteAt: (slot: number) => this.#slots[slot].note,
      slotVelocityAt: (slot: number) => this.#slots[slot].velocity,
      slotPitchBendAt: (slot: number) => this.#slots[slot].pitchBendSemitones,
      slotAftertouchAt: (slot: number) => this.#slots[slot].aftertouch,
      slotCc74At: (slot: number) => this.#slots[slot].cc74,
    });
  }

  #copyFromInternal(other: VoiceAllocator): void {
    this.#maxVoices = other.#maxVoices;
    this.#policy = other.#policy;
    this.#nextAge = other.#nextAge;
    this.#channelBend.set(other.#channelBend);
    this.#channelAftertouch.set(other.#channelAftertouch);
    this.#channelCc74.set(other.#channelCc74);
    if (this.#slots.length === other.#slots.length) {
      for (let i = 0; i < this.#slots.length; i++) {
        copyMutableSlot(this.#slots[i], other.#slots[i]);
      }
    } else {
      const next: MutableVoiceSlot[] = [];
      for (let i = 0; i < other.#slots.length; i++) {
        const s = makeDefaultSlot();
        copyMutableSlot(s, other.#slots[i]);
        next.push(s);
      }
      this.#slots = next;
    }
  }

  #assignSlot(idx: number, channel: number, note: number, velocity: number): void {
    const age = this.#nextAge;
    if (this.#nextAge < Number.MAX_SAFE_INTEGER) {
      this.#nextAge += 1;
    }
    const s = this.#slots[idx];
    s.state = VoiceState.Active;
    s.channel = channel;
    s.note = note;
    s.velocity = velocity;
    s.age = age;
    s.ampLevel = velocity;
    s.pitchBendSemitones = this.#channelBend[channel];
    s.aftertouch = this.#channelAftertouch[channel];
    s.cc74 = this.#channelCc74[channel];
  }

  #pickStealCandidate(preferReleasing: boolean): number {
    let bestIdx = 0;
    let found = false;

    for (let i = 0; i < this.#slots.length; i++) {
      const slot = this.#slots[i];
      if (preferReleasing && slot.state !== VoiceState.Releasing) {
        continue;
      }
      if (!found) {
        bestIdx = i;
        found = true;
        continue;
      }
      const best = this.#slots[bestIdx];
      let better = false;
      switch (this.#policy) {
        case StealPolicy.Oldest:
          better = slot.age < best.age;
          break;
        case StealPolicy.Quietest:
          better =
            slot.ampLevel < best.ampLevel ||
            (slot.ampLevel === best.ampLevel && slot.age < best.age);
          break;
        case StealPolicy.Lowest:
          better =
            slot.note < best.note || (slot.note === best.note && slot.age < best.age);
          break;
        case StealPolicy.Highest:
          better =
            slot.note > best.note || (slot.note === best.note && slot.age < best.age);
          break;
      }
      if (better) {
        bestIdx = i;
      }
    }
    return bestIdx;
  }

  /** Configured voice capacity (`1..=64`). */
  maxVoices(): number {
    return this.#maxVoices;
  }

  /** Active steal policy. */
  policy(): StealPolicy {
    return this.#policy;
  }

  /** Update steal policy (validates first). */
  setPolicy(policy: StealPolicy): void {
    this.#policy = validateStealPolicy(policy);
  }

  /** Frozen defensive snapshot of all voice slots. */
  slots(): readonly VoiceSlot[] {
    const out: VoiceSlot[] = [];
    for (let i = 0; i < this.#slots.length; i++) {
      const s = this.#slots[i];
      out.push(
        Object.freeze({
          state: s.state,
          channel: s.channel,
          note: s.note,
          velocity: s.velocity,
          age: s.age,
          ampLevel: s.ampLevel,
          pitchBendSemitones: s.pitchBendSemitones,
          aftertouch: s.aftertouch,
          cc74: s.cc74,
        }),
      );
    }
    return Object.freeze(out);
  }

  /** Number of non-idle voices. */
  activeCount(): number {
    let count = 0;
    for (let i = 0; i < this.#slots.length; i++) {
      if (this.#slots[i].state !== VoiceState.Idle) {
        count++;
      }
    }
    return count;
  }

  /** Reset all voice slots and channel MPE defaults. */
  reset(): void {
    for (let i = 0; i < this.#slots.length; i++) {
      this.#slots[i] = makeDefaultSlot();
    }
    this.#nextAge = 1;
    this.#channelBend.fill(0.0);
    this.#channelAftertouch.fill(0.0);
    this.#channelCc74.fill(0.5);
  }

  /** Allocate or steal a slot for `(channel, note, velocity)`. */
  allocate(channel: number, note: number, velocity: number): AllocationOutcome {
    const ch = validateMidiChannel(channel);
    const n = validateMidiNote(note);
    const vel = flushCoeffUnchecked(validateUnit("velocity", velocity));

    for (let i = 0; i < this.#slots.length; i++) {
      const s = this.#slots[i];
      if (s.state !== VoiceState.Idle && s.channel === ch && s.note === n) {
        this.#assignSlot(i, ch, n, vel);
        return Object.freeze({ slot: i, stolen: false });
      }
    }

    for (let i = 0; i < this.#slots.length; i++) {
      if (this.#slots[i].state === VoiceState.Idle) {
        this.#assignSlot(i, ch, n, vel);
        return Object.freeze({ slot: i, stolen: false });
      }
    }

    let releasingExists = false;
    for (let i = 0; i < this.#slots.length; i++) {
      if (this.#slots[i].state === VoiceState.Releasing) {
        releasingExists = true;
        break;
      }
    }
    const idx = this.#pickStealCandidate(releasingExists);
    this.#assignSlot(idx, ch, n, vel);
    return Object.freeze({ slot: idx, stolen: true });
  }

  /** Mark active voices matching `(channel, note)` as releasing. Returns count released. */
  releaseNote(channel: number, note: number): number {
    const ch = validateMidiChannel(channel);
    const n = validateMidiNote(note);
    let count = 0;
    for (let i = 0; i < this.#slots.length; i++) {
      const s = this.#slots[i];
      if (s.state === VoiceState.Active && s.channel === ch && s.note === n) {
        s.state = VoiceState.Releasing;
        count++;
      }
    }
    return count;
  }

  /** Update instantaneous envelope level on slot for `StealPolicy.Quietest`. */
  setAmpLevel(slot: number, level: number): void {
    const idx = validateSafeNonNegInt("voice_slot", slot);
    if (idx >= this.#maxVoices) {
      throw new OutOfRangeError("voice_slot", `slot ${idx} >= maxVoices ${this.#maxVoices}`);
    }
    const clean = flushCoeffUnchecked(validateUnit("amp_level", level));
    this.#slots[idx].ampLevel = clean;
  }

  /** Mark a slot as idle when its envelopes finish releasing. */
  markIdle(slot: number): void {
    const idx = validateSafeNonNegInt("voice_slot", slot);
    if (idx >= this.#maxVoices) {
      throw new OutOfRangeError("voice_slot", `slot ${idx} >= maxVoices ${this.#maxVoices}`);
    }
    this.#slots[idx].state = VoiceState.Idle;
    this.#slots[idx].ampLevel = 0.0;
  }

  /** Set channel pitch bend in semitones (`-96.0..=96.0`). */
  setChannelPitchBend(channel: number, semitones: number): void {
    const ch = validateMidiChannel(channel);
    const bend = flushDenormalUnchecked(
      validateRange(
        "pitch_bend_semitones",
        semitones,
        -MAX_PITCH_BEND_SEMITONES,
        MAX_PITCH_BEND_SEMITONES,
      ),
    );
    this.#channelBend[ch | 0] = bend;
    for (let i = 0; i < this.#slots.length; i++) {
      const s = this.#slots[i];
      if (s.state !== VoiceState.Idle && s.channel === ch) {
        s.pitchBendSemitones = bend;
      }
    }
  }

  /** Set channel-wide aftertouch (`0.0..=1.0`). */
  setChannelAftertouch(channel: number, value: number): void {
    const ch = validateMidiChannel(channel);
    const at = flushCoeffUnchecked(validateUnit("aftertouch", value));
    this.#channelAftertouch[ch | 0] = at;
    for (let i = 0; i < this.#slots.length; i++) {
      const s = this.#slots[i];
      if (s.state !== VoiceState.Idle && s.channel === ch) {
        s.aftertouch = at;
      }
    }
  }

  /** Set polyphonic key aftertouch for `(channel, note)` without disturbing other notes. */
  setNoteAftertouch(channel: number, note: number, value: number): void {
    const ch = validateMidiChannel(channel);
    const n = validateMidiNote(note);
    const at = flushCoeffUnchecked(validateUnit("aftertouch", value));
    for (let i = 0; i < this.#slots.length; i++) {
      const s = this.#slots[i];
      if (s.state !== VoiceState.Idle && s.channel === ch && s.note === n) {
        s.aftertouch = at;
      }
    }
  }

  /** Set channel CC74 brightness / morph controller (`0.0..=1.0`). */
  setChannelCc74(channel: number, value: number): void {
    const ch = validateMidiChannel(channel);
    const cc = flushCoeffUnchecked(validateUnit("cc74", value));
    this.#channelCc74[ch | 0] = cc;
    for (let i = 0; i < this.#slots.length; i++) {
      const s = this.#slots[i];
      if (s.state !== VoiceState.Idle && s.channel === ch) {
        s.cc74 = cc;
      }
    }
  }

  /** Deep-clone this voice allocator including MPE state and slots. */
  clone(): VoiceAllocator {
    const copy = new VoiceAllocator(this.#maxVoices, this.#policy);
    copy.#copyFromInternal(this);
    return copy;
  }
}
