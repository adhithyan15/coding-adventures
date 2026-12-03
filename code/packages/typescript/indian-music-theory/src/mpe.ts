/**
 * Self-Contained MIDI 1.0 / MPE Event Exporter (`IND01`).
 *
 * Exports microtonal Indian classical performances and ornament trajectories
 * as standard **MIDI Polyphonic Expression (MPE)** byte streams (`Uint8Array`):
 *
 * - Master Channel (`0` / MIDI Ch 1) MPE Configuration Message (`MCM`, RPN `00 06`)
 *   and Pitch Bend Sensitivity (`RPN 00 00`, default `±48` semitones).
 * - Member Channels (`1..=15` / MIDI Ch 2..16) with per-note Note-On, 14-bit
 *   Pitch Bend (`0xE0..0xEF`), `CC74` Slide/Timbre (`0xB0..0xBF`), Channel
 *   Pressure (`0xD0..0xDF`), and Note-Off (`0x80..0x8F`).
 * - Strict output bounds (`MAX_MPE_EVENTS`, `MAX_MPE_BYTES`) preventing `CWE-400`.
 */

import { VALID_CURVE_POINT_BRAND, VALID_MPE_EVENT_BRAND } from "./_internal.js";
import {
  CapacityExceededError,
  InvalidInputError,
  readOwn,
  safeFormatValue,
  validateFinite,
  validateI64,
  validatePlainObject,
  validateRange,
  validateSafeIntRange,
} from "./error.js";
import { CurvePoint, MAX_ORNAMENT_CENTS } from "./ornament.js";

/** Default MPE Pitch Bend range in semitones (`±48` semitones = `±4800` cents). */
export const DEFAULT_MPE_BEND_RANGE_SEMITONES = 48;

/** Maximum supported MPE Pitch Bend range in semitones (`±96` semitones). */
export const MAX_MPE_BEND_RANGE_SEMITONES = 96;

/** Neutral 14-bit MIDI Pitch Bend center value (`0x2000` = `8192`). */
export const MIDI_PITCH_BEND_CENTER = 8192;

/** Maximum 14-bit MIDI Pitch Bend value (`0x3FFF` = `16383`). */
export const MIDI_PITCH_BEND_MAX = 16383;

/** Maximum MPE events exported in a single stream (`CWE-400`). */
export const MAX_MPE_EVENTS = 65_536;

/** Maximum serialized MIDI 1.0 byte length emitted by `encodeMidiMessages` (`CWE-400`). */
export const MAX_MPE_BYTES = 1_048_576;

/** Validated 14-bit MIDI Pitch Bend value in `[0, 16383]` (Warrant-bound composite). */
export class PitchBend14 {
  readonly #value: number;

  constructor(value: number) {
    this.#value = validateSafeIntRange("value", value, 0, MIDI_PITCH_BEND_MAX);
    Object.freeze(this);
  }

  get value(): number {
    return this.#value;
  }

  equals(other: unknown): boolean {
    if (typeof other !== "object" || other === null || !(other instanceof PitchBend14)) {
      return false;
    }
    return this.#value === other.#value;
  }
}

/**
 * Convert a signed integer cent offset to a 14-bit MIDI Pitch Bend value `[0, 16383]` (Warrant-bound).
 */
export function mpePitchBend14bit(
  cents: number | bigint,
  bendRangeSemitones: number,
): number {
  const range = validateSafeIntRange(
    "bend_range_semitones",
    bendRangeSemitones,
    1,
    MAX_MPE_BEND_RANGE_SEMITONES,
  );
  const c = validateI64("cents", cents);
  const maxCents = BigInt(range) * 100n;
  if (c < -maxCents || c > maxCents) {
    throw new InvalidInputError(`cents ${c} out of range [-${maxCents}, ${maxCents}]`);
  }
  const delta = (c * 8192n) / maxCents;
  const raw = 8192n + delta;
  const clamped = raw < 0n ? 0n : raw > BigInt(MIDI_PITCH_BEND_MAX) ? BigInt(MIDI_PITCH_BEND_MAX) : raw;
  return Number(clamped);
}

/**
 * Convert a signed integer cent offset to a `PitchBend14` record (Warrant-bound).
 */
export function mpePitchBend14bitRecord(
  cents: number | bigint,
  bendRangeSemitones: number,
): PitchBend14 {
  return new PitchBend14(mpePitchBend14bit(cents, bendRangeSemitones));
}

/**
 * Convert a finite floating-point cent offset to a 14-bit MIDI Pitch Bend value `[0, 16383]`.
 */
export function mpePitchBend14bitF64(
  cents: number,
  bendRangeSemitones: number,
): number {
  const c = validateFinite("cents", cents);
  const range = validateSafeIntRange(
    "bend_range_semitones",
    bendRangeSemitones,
    1,
    MAX_MPE_BEND_RANGE_SEMITONES,
  );
  const maxCents = range * 100.0;
  if (Math.abs(c) > maxCents) {
    throw new InvalidInputError(`cents ${c} exceeds ±${maxCents}`);
  }
  const scaled = 8192.0 + (c / maxCents) * 8192.0;
  const rounded = Math.round(scaled);
  const clamped = rounded < 0 ? 0 : rounded > MIDI_PITCH_BEND_MAX ? MIDI_PITCH_BEND_MAX : rounded;
  return clamped === 0 ? 0 : clamped;
}

/** Discriminator for `MpeEvent` variants. */
export const MpeEventKind = Object.freeze({
  MpeConfiguration: "MpeConfiguration",
  RpnPitchBendRange: "RpnPitchBendRange",
  NoteOn: "NoteOn",
  NoteOff: "NoteOff",
  PitchBend: "PitchBend",
  SlideCc74: "SlideCc74",
  ChannelPressure: "ChannelPressure",
} as const);

export type MpeEventKind = (typeof MpeEventKind)[keyof typeof MpeEventKind];

function validateChannel(ch: unknown): number {
  return validateSafeIntRange("MIDI channel", ch, 0, 15);
}

function validateData7(name: string, val: unknown): number {
  return validateSafeIntRange(name, val, 0, 127);
}

const INTERNAL_MPE_EVENT = Symbol("MpeEvent.internal");

/** Standard MIDI 1.0 / MPE channel event (immutable & validated). */
export class MpeEvent {
  readonly #kind: MpeEventKind;
  readonly #channel: number;
  readonly #a: number;
  readonly #b: number;

  constructor(token: symbol, kind: MpeEventKind, channel: number, a: number, b: number) {
    if (token !== INTERNAL_MPE_EVENT) {
      throw new InvalidInputError("use MpeEvent factory methods to construct MpeEvent");
    }
    this.#kind = kind;
    this.#channel = channel;
    this.#a = a;
    this.#b = b;
    VALID_MPE_EVENT_BRAND.add(this);
    Object.freeze(this);
  }

  /** MPE Configuration Message (RPN `00 06`) on `masterChannel` (`0` or `15`). */
  static mpeConfiguration(masterChannel: number, memberChannels: number): MpeEvent {
    const master = validateSafeIntRange("master_channel", masterChannel, 0, 15);
    if (master !== 0 && master !== 15) {
      throw new InvalidInputError("MPE master_channel must be 0 or 15");
    }
    const members = validateSafeIntRange("member_channels", memberChannels, 0, 15);
    return new MpeEvent(INTERNAL_MPE_EVENT, MpeEventKind.MpeConfiguration, master, members, 0);
  }

  /** RPN `00 00` Pitch Bend Sensitivity on `channel`. */
  static rpnPitchBendRange(channel: number, semitones: number, cents: number): MpeEvent {
    return new MpeEvent(
      INTERNAL_MPE_EVENT,
      MpeEventKind.RpnPitchBendRange,
      validateChannel(channel),
      validateData7("semitones", semitones),
      validateData7("cents", cents),
    );
  }

  /** Note On (`0x90 | channel`). */
  static noteOn(channel: number, note: number, velocity: number): MpeEvent {
    return new MpeEvent(
      INTERNAL_MPE_EVENT,
      MpeEventKind.NoteOn,
      validateChannel(channel),
      validateData7("note", note),
      validateData7("velocity", velocity),
    );
  }

  /** Note Off (`0x80 | channel`). */
  static noteOff(channel: number, note: number, velocity: number): MpeEvent {
    return new MpeEvent(
      INTERNAL_MPE_EVENT,
      MpeEventKind.NoteOff,
      validateChannel(channel),
      validateData7("note", note),
      validateData7("velocity", velocity),
    );
  }

  /** 14-bit Pitch Bend (`0xE0 | channel`, value in `0..=16383`). */
  static pitchBend(channel: number, value14bit: number): MpeEvent {
    return new MpeEvent(
      INTERNAL_MPE_EVENT,
      MpeEventKind.PitchBend,
      validateChannel(channel),
      validateSafeIntRange("14-bit pitch bend", value14bit, 0, MIDI_PITCH_BEND_MAX),
      0,
    );
  }

  /** MPE Slide / Timbre (`CC74`). */
  static slideCc74(channel: number, value: number): MpeEvent {
    return new MpeEvent(
      INTERNAL_MPE_EVENT,
      MpeEventKind.SlideCc74,
      validateChannel(channel),
      validateData7("cc74", value),
      0,
    );
  }

  /** Channel Pressure / Aftertouch (`0xD0 | channel`). */
  static channelPressure(channel: number, value: number): MpeEvent {
    return new MpeEvent(
      INTERNAL_MPE_EVENT,
      MpeEventKind.ChannelPressure,
      validateChannel(channel),
      validateData7("pressure", value),
      0,
    );
  }

  get kind(): MpeEventKind {
    return this.#kind;
  }

  get channel(): number {
    return this.#channel;
  }

  get masterChannel(): number | undefined {
    return this.#kind === MpeEventKind.MpeConfiguration ? this.#channel : undefined;
  }

  get memberChannels(): number | undefined {
    return this.#kind === MpeEventKind.MpeConfiguration ? this.#a : undefined;
  }

  get semitones(): number | undefined {
    return this.#kind === MpeEventKind.RpnPitchBendRange ? this.#a : undefined;
  }

  get cents(): number | undefined {
    return this.#kind === MpeEventKind.RpnPitchBendRange ? this.#b : undefined;
  }

  get note(): number | undefined {
    return this.#kind === MpeEventKind.NoteOn || this.#kind === MpeEventKind.NoteOff
      ? this.#a
      : undefined;
  }

  get velocity(): number | undefined {
    return this.#kind === MpeEventKind.NoteOn || this.#kind === MpeEventKind.NoteOff
      ? this.#b
      : undefined;
  }

  get value14bit(): number | undefined {
    return this.#kind === MpeEventKind.PitchBend ? this.#a : undefined;
  }

  get value(): number | undefined {
    return this.#kind === MpeEventKind.SlideCc74 || this.#kind === MpeEventKind.ChannelPressure
      ? this.#a
      : undefined;
  }

  equals(other: unknown): boolean {
    if (
      typeof other !== "object" ||
      other === null ||
      !(other instanceof MpeEvent) ||
      !VALID_MPE_EVENT_BRAND.has(other)
    ) {
      return false;
    }
    return (
      this.#kind === other.#kind &&
      this.#channel === other.#channel &&
      this.#a === other.#a &&
      this.#b === other.#b
    );
  }
}

/**
 * Emit Lower-Zone MPE configuration and `±bendRangeSemitones` sensitivity setup events.
 */
export function configureLowerZone(
  memberChannels: number,
  bendRangeSemitones: number,
): MpeEvent[] {
  const members = validateSafeIntRange("member_channels", memberChannels, 1, 15);
  const range = validateSafeIntRange(
    "bend_range_semitones",
    bendRangeSemitones,
    1,
    MAX_MPE_BEND_RANGE_SEMITONES,
  );
  const events: MpeEvent[] = [
    MpeEvent.mpeConfiguration(0, members),
    MpeEvent.rpnPitchBendRange(0, 2, 0),
  ];
  for (let ch = 1; ch <= members; ch++) {
    events.push(MpeEvent.rpnPitchBendRange(ch, range, 0));
  }
  return events;
}

function readCurvePoint(raw: unknown, idx: number): {
  pitchCents: number;
  timbreCc74: number;
  pressure: number;
} {
  if (
    typeof raw === "object" &&
    raw !== null &&
    raw instanceof CurvePoint &&
    VALID_CURVE_POINT_BRAND.has(raw)
  ) {
    return {
      pitchCents: raw.pitchCents,
      timbreCc74: raw.timbreCc74,
      pressure: raw.pressure,
    };
  }
  const obj = validatePlainObject(`curve[${idx}]`, raw);
  const pitchCents = validateRange(
    "pitch_cents",
    readOwn(obj, "pitchCents"),
    -MAX_ORNAMENT_CENTS,
    MAX_ORNAMENT_CENTS,
  );
  const timbreCc74 = validateData7("timbre_cc74", readOwn(obj, "timbreCc74"));
  const pressure = validateData7("pressure", readOwn(obj, "pressure"));
  return { pitchCents, timbreCc74, pressure };
}

/**
 * Convert an ornament `CurvePoint` sequence into a bounded sequence of MPE channel events.
 */
export function exportOrnamentNote(
  memberChannel: number,
  baseMidiNote: number,
  velocity: number,
  curve: readonly CurvePoint[],
  bendRangeSemitones: number,
): MpeEvent[] {
  const ch = validateSafeIntRange("member_channel", memberChannel, 1, 15);
  const note = validateData7("base_midi_note", baseMidiNote);
  const vel = validateData7("velocity", velocity);
  if (!Array.isArray(curve)) {
    throw new InvalidInputError(`curve must be an array; got ${safeFormatValue(curve)}`);
  }
  if (curve.length === 0) {
    throw new InvalidInputError("ornament curve cannot be empty");
  }
  const estimatedEvents = curve.length * 3 + 2;
  if (!Number.isSafeInteger(estimatedEvents) || estimatedEvents > MAX_MPE_EVENTS) {
    throw new CapacityExceededError(
      `exported event count ${estimatedEvents} exceeds MAX_MPE_EVENTS (${MAX_MPE_EVENTS})`,
    );
  }
  const range = validateSafeIntRange(
    "bend_range_semitones",
    bendRangeSemitones,
    1,
    MAX_MPE_BEND_RANGE_SEMITONES,
  );

  const firstPt = readCurvePoint(readOwn(curve, "0"), 0);
  const firstBend = mpePitchBend14bitF64(firstPt.pitchCents, range);
  const events: MpeEvent[] = [
    MpeEvent.pitchBend(ch, firstBend),
    MpeEvent.noteOn(ch, note, vel),
  ];

  for (let i = 0; i < curve.length; i++) {
    const pt = readCurvePoint(readOwn(curve, String(i)), i);
    const bend = mpePitchBend14bitF64(pt.pitchCents, range);
    events.push(MpeEvent.pitchBend(ch, bend));
    events.push(MpeEvent.slideCc74(ch, pt.timbreCc74));
    events.push(MpeEvent.channelPressure(ch, pt.pressure));
  }

  events.push(MpeEvent.noteOff(ch, note, 0));
  return events;
}

function assertMpeEvent(raw: unknown, idx: number): MpeEvent {
  if (
    typeof raw === "object" &&
    raw !== null &&
    raw instanceof MpeEvent &&
    VALID_MPE_EVENT_BRAND.has(raw)
  ) {
    return raw;
  }
  throw new InvalidInputError(
    `events[${idx}] must be a valid MpeEvent; got ${safeFormatValue(raw)}`,
  );
}

function eventByteLength(ev: MpeEvent): number {
  switch (ev.kind) {
    case MpeEventKind.MpeConfiguration:
      return 9;
    case MpeEventKind.RpnPitchBendRange:
      return 12;
    case MpeEventKind.NoteOn:
    case MpeEventKind.NoteOff:
    case MpeEventKind.PitchBend:
    case MpeEventKind.SlideCc74:
      return 3;
    case MpeEventKind.ChannelPressure:
      return 2;
  }
}

/**
 * Encode an array of `MpeEvent`s into standard MIDI 1.0 channel voice bytes (`Uint8Array`, bounded).
 */
export function encodeMidiMessages(events: readonly MpeEvent[]): Uint8Array {
  if (!Array.isArray(events)) {
    throw new InvalidInputError(`events must be an array; got ${safeFormatValue(events)}`);
  }
  if (events.length > MAX_MPE_EVENTS) {
    throw new CapacityExceededError(
      `event count ${events.length} exceeds MAX_MPE_EVENTS (${MAX_MPE_EVENTS})`,
    );
  }

  let totalBytes = 0;
  const validated: MpeEvent[] = [];
  for (let i = 0; i < events.length; i++) {
    const ev = assertMpeEvent(readOwn(events, String(i)), i);
    const len = eventByteLength(ev);
    if (totalBytes + len > MAX_MPE_BYTES) {
      throw new CapacityExceededError(
        `MIDI byte stream exceeds MAX_MPE_BYTES (${MAX_MPE_BYTES})`,
      );
    }
    totalBytes += len;
    validated.push(ev);
  }

  const out = new Uint8Array(totalBytes);
  let offset = 0;

  for (let i = 0; i < validated.length; i++) {
    const ev = validated[i];
    switch (ev.kind) {
      case MpeEventKind.MpeConfiguration: {
        const mc = ev.masterChannel!;
        const members = ev.memberChannels!;
        out[offset++] = 0xb0 | mc;
        out[offset++] = 101;
        out[offset++] = 0;
        out[offset++] = 0xb0 | mc;
        out[offset++] = 100;
        out[offset++] = 6;
        out[offset++] = 0xb0 | mc;
        out[offset++] = 6;
        out[offset++] = members;
        break;
      }
      case MpeEventKind.RpnPitchBendRange: {
        const ch = ev.channel;
        out[offset++] = 0xb0 | ch;
        out[offset++] = 101;
        out[offset++] = 0;
        out[offset++] = 0xb0 | ch;
        out[offset++] = 100;
        out[offset++] = 0;
        out[offset++] = 0xb0 | ch;
        out[offset++] = 6;
        out[offset++] = ev.semitones!;
        out[offset++] = 0xb0 | ch;
        out[offset++] = 38;
        out[offset++] = ev.cents!;
        break;
      }
      case MpeEventKind.NoteOn: {
        out[offset++] = 0x90 | ev.channel;
        out[offset++] = ev.note!;
        out[offset++] = ev.velocity!;
        break;
      }
      case MpeEventKind.NoteOff: {
        out[offset++] = 0x80 | ev.channel;
        out[offset++] = ev.note!;
        out[offset++] = ev.velocity!;
        break;
      }
      case MpeEventKind.PitchBend: {
        const val = ev.value14bit!;
        out[offset++] = 0xe0 | ev.channel;
        out[offset++] = val & 0x7f;
        out[offset++] = (val >> 7) & 0x7f;
        break;
      }
      case MpeEventKind.SlideCc74: {
        out[offset++] = 0xb0 | ev.channel;
        out[offset++] = 74;
        out[offset++] = ev.value!;
        break;
      }
      case MpeEventKind.ChannelPressure: {
        out[offset++] = 0xd0 | ev.channel;
        out[offset++] = ev.value!;
        break;
      }
    }
  }

  return out;
}
