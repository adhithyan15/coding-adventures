/**
 * MIDI 1.0 channel voice, SysEx, and Meta event types (DAW03).
 *
 * Every message type validates MIDI channel bounds (`0..=15`), 7-bit data bytes
 * (`0..=127`), 14-bit pitch-bend values (`0..=16_383`), and SysEx/Meta byte
 * payload bounds (`MAX_SYSEX_BYTES` / `MAX_META_BYTES`) with defensive copying
 * of caller-supplied `Uint8Array` buffers so external mutations cannot corrupt
 * validated event state.
 */

import {
  InvalidDataByteError,
  InvalidParameterError,
  InvalidStatusByteError,
  LimitExceededError,
  MAX_META_BYTES,
  MAX_SYSEX_BYTES,
  MAX_TEMPO_US_PER_QUARTER,
  MAX_VLQ_VALUE,
  MIN_TEMPO_US_PER_QUARTER,
  PITCH_BEND_MAX,
  UnexpectedEofError,
  VlqOverflowError,
  copyBoundedUint8Array,
  inspectUint8Array,
  readOwn,
  requireSafeIntInRange,
  safeFormatValue,
} from "./error.js";

/** Validate that a MIDI channel index is a safe integer in `0..=15`. */
export function validateChannel(channel: number): number {
  return requireSafeIntInRange("channel", channel, 0, 15);
}

/** Validate that a 7-bit MIDI data value is a safe integer in `0..=127`. */
export function validateData7(field: string, value: number): number {
  return requireSafeIntInRange(field, value, 0, 127);
}

/** Validate a 14-bit MIDI pitch-bend value (`0..=16_383`). */
export function validatePitchBend14(value: number): number {
  return requireSafeIntInRange("pitch_bend", value, 0, PITCH_BEND_MAX);
}

// ---------------------------------------------------------------------------
// Channel Voice Messages (0x80..=0xEF)
// ---------------------------------------------------------------------------

/** MIDI 1.0 Channel Voice message union (status `0x80..=0xEF`). */
export type ChannelMessage =
  | {
      readonly kind: "NoteOff";
      readonly channel: number;
      readonly note: number;
      readonly velocity: number;
    }
  | {
      readonly kind: "NoteOn";
      /** Note: velocity `0` is preserved verbatim. */
      readonly channel: number;
      readonly note: number;
      readonly velocity: number;
    }
  | {
      readonly kind: "PolyAftertouch";
      readonly channel: number;
      readonly note: number;
      readonly pressure: number;
    }
  | {
      readonly kind: "ControlChange";
      readonly channel: number;
      readonly controller: number;
      readonly value: number;
    }
  | {
      readonly kind: "ProgramChange";
      readonly channel: number;
      readonly program: number;
    }
  | {
      readonly kind: "ChannelPressure";
      readonly channel: number;
      readonly pressure: number;
    }
  | {
      readonly kind: "PitchBend";
      /** 14-bit Pitch Bend (`0..=16383`), centered at `8192`. */
      readonly channel: number;
      readonly value: number;
    };

function requireObject(field: string, value: unknown): Record<string, unknown> {
  if (value === null || value === undefined || typeof value !== "object") {
    throw new InvalidParameterError(field, `${field} must be an object, got ${safeFormatValue(value)}`);
  }
  return value as Record<string, unknown>;
}

function validateChannelMessage(msg: unknown): ChannelMessage {
  const raw = requireObject("channelMessage", msg);
  const kind = readOwn(raw, "kind");
  switch (kind) {
    case "NoteOff": {
      const channel = validateChannel(readOwn(raw, "channel") as number);
      const note = validateData7("note", readOwn(raw, "note") as number);
      const velocity = validateData7("velocity", readOwn(raw, "velocity") as number);
      return Object.freeze({ kind: "NoteOff", channel, note, velocity });
    }
    case "NoteOn": {
      const channel = validateChannel(readOwn(raw, "channel") as number);
      const note = validateData7("note", readOwn(raw, "note") as number);
      const velocity = validateData7("velocity", readOwn(raw, "velocity") as number);
      return Object.freeze({ kind: "NoteOn", channel, note, velocity });
    }
    case "PolyAftertouch": {
      const channel = validateChannel(readOwn(raw, "channel") as number);
      const note = validateData7("note", readOwn(raw, "note") as number);
      const pressure = validateData7("pressure", readOwn(raw, "pressure") as number);
      return Object.freeze({ kind: "PolyAftertouch", channel, note, pressure });
    }
    case "ControlChange": {
      const channel = validateChannel(readOwn(raw, "channel") as number);
      const controller = validateData7("controller", readOwn(raw, "controller") as number);
      const value = validateData7("value", readOwn(raw, "value") as number);
      return Object.freeze({ kind: "ControlChange", channel, controller, value });
    }
    case "ProgramChange": {
      const channel = validateChannel(readOwn(raw, "channel") as number);
      const program = validateData7("program", readOwn(raw, "program") as number);
      return Object.freeze({ kind: "ProgramChange", channel, program });
    }
    case "ChannelPressure": {
      const channel = validateChannel(readOwn(raw, "channel") as number);
      const pressure = validateData7("pressure", readOwn(raw, "pressure") as number);
      return Object.freeze({ kind: "ChannelPressure", channel, pressure });
    }
    case "PitchBend": {
      const channel = validateChannel(readOwn(raw, "channel") as number);
      const value = validatePitchBend14(readOwn(raw, "value") as number);
      return Object.freeze({ kind: "PitchBend", channel, value });
    }
    default:
      throw new InvalidParameterError(
        "channelMessage",
        `unknown ChannelMessage kind: ${safeFormatValue(kind)}`
      );
  }
}

/**
 * Internal helper to decode a channel voice message given a validated status byte
 * (`0x80..=0xEF`) and byte range `[offset, end)` inside `bytes`.
 * Not re-exported from `index.ts`.
 *
 * `baseOffset` is the track-relative offset of `offset` for diagnostics.
 */
export function decodeChannelMessageWithStatus(
  status: number,
  bytes: Uint8Array,
  offset: number,
  end: number,
  baseOffset: number
): [ChannelMessage, number] {
  const { bytes: verified, length } = inspectUint8Array("bytes", bytes);
  const off = requireSafeIntInRange("offset", offset, 0, length);
  const sliceEnd = requireSafeIntInRange("end", end, off, length);
  const baseOff = requireSafeIntInRange("base_offset", baseOffset, 0, Number.MAX_SAFE_INTEGER);
  if (typeof status !== "number" || !Number.isSafeInteger(status) || status < 0 || status > 255) {
    throw new InvalidStatusByteError(status, baseOff);
  }
  const kind = status & 0xf0;
  const channel = status & 0x0f;
  const rem = sliceEnd - off;

  switch (kind) {
    case 0x80:
    case 0x90:
    case 0xa0:
    case 0xb0:
    case 0xe0: {
      if (rem < 2) {
        throw new UnexpectedEofError("2-byte MIDI channel message");
      }
      const d0 = verified[off];
      const d1 = verified[off + 1];
      if (d0 >= 0x80) {
        throw new InvalidDataByteError(d0, baseOff);
      }
      if (d1 >= 0x80) {
        throw new InvalidDataByteError(d1, baseOff + 1);
      }
      let msg: ChannelMessage;
      switch (kind) {
        case 0x80:
          msg = Object.freeze({ kind: "NoteOff", channel, note: d0, velocity: d1 });
          break;
        case 0x90:
          msg = Object.freeze({ kind: "NoteOn", channel, note: d0, velocity: d1 });
          break;
        case 0xa0:
          msg = Object.freeze({ kind: "PolyAftertouch", channel, note: d0, pressure: d1 });
          break;
        case 0xb0:
          msg = Object.freeze({ kind: "ControlChange", channel, controller: d0, value: d1 });
          break;
        default:
          msg = Object.freeze({ kind: "PitchBend", channel, value: d0 | (d1 << 7) });
          break;
      }
      return [msg, 2];
    }
    case 0xc0:
    case 0xd0: {
      if (rem < 1) {
        throw new UnexpectedEofError("1-byte MIDI channel message");
      }
      const d0 = verified[off];
      if (d0 >= 0x80) {
        throw new InvalidDataByteError(d0, baseOff);
      }
      const msg: ChannelMessage =
        kind === 0xc0
          ? Object.freeze({ kind: "ProgramChange", channel, program: d0 })
          : Object.freeze({ kind: "ChannelPressure", channel, pressure: d0 });
      return [msg, 1];
    }
    default:
      throw new InvalidStatusByteError(status, baseOff);
  }
}

/** Companion constructors and operations for `ChannelMessage`. */
export const ChannelMessage = Object.freeze({
  noteOff(channel: number, note: number, velocity: number): ChannelMessage {
    return validateChannelMessage({ kind: "NoteOff", channel, note, velocity });
  },
  noteOn(channel: number, note: number, velocity: number): ChannelMessage {
    return validateChannelMessage({ kind: "NoteOn", channel, note, velocity });
  },
  polyAftertouch(channel: number, note: number, pressure: number): ChannelMessage {
    return validateChannelMessage({ kind: "PolyAftertouch", channel, note, pressure });
  },
  controlChange(channel: number, controller: number, value: number): ChannelMessage {
    return validateChannelMessage({ kind: "ControlChange", channel, controller, value });
  },
  programChange(channel: number, program: number): ChannelMessage {
    return validateChannelMessage({ kind: "ProgramChange", channel, program });
  },
  channelPressure(channel: number, pressure: number): ChannelMessage {
    return validateChannelMessage({ kind: "ChannelPressure", channel, pressure });
  },
  pitchBend(channel: number, value: number): ChannelMessage {
    return validateChannelMessage({ kind: "PitchBend", channel, value });
  },
  validate(msg: ChannelMessage): ChannelMessage {
    return validateChannelMessage(msg);
  },
  statusByte(msg: ChannelMessage): number {
    const v = validateChannelMessage(msg);
    switch (v.kind) {
      case "NoteOff":
        return 0x80 | v.channel;
      case "NoteOn":
        return 0x90 | v.channel;
      case "PolyAftertouch":
        return 0xa0 | v.channel;
      case "ControlChange":
        return 0xb0 | v.channel;
      case "ProgramChange":
        return 0xc0 | v.channel;
      case "ChannelPressure":
        return 0xd0 | v.channel;
      case "PitchBend":
        return 0xe0 | v.channel;
    }
  },
  channel(msg: ChannelMessage): number {
    return validateChannelMessage(msg).channel;
  },
  encodeInto(msg: ChannelMessage, out: number[]): void {
    if (!Array.isArray(out)) {
      throw new InvalidParameterError("out", "output target must be a number array");
    }
    const v = validateChannelMessage(msg);
    const status = ChannelMessage.statusByte(v);
    out.push(status);
    switch (v.kind) {
      case "NoteOff":
      case "NoteOn":
        out.push(v.note, v.velocity);
        break;
      case "PolyAftertouch":
        out.push(v.note, v.pressure);
        break;
      case "ControlChange":
        out.push(v.controller, v.value);
        break;
      case "ProgramChange":
        out.push(v.program);
        break;
      case "ChannelPressure":
        out.push(v.pressure);
        break;
      case "PitchBend":
        out.push(v.value & 0x7f, (v.value >>> 7) & 0x7f);
        break;
    }
  },
});

// ---------------------------------------------------------------------------
// SysEx & Meta Events
// ---------------------------------------------------------------------------

/** SMF SysEx event framing prefix (`0xF0` normal SysEx or `0xF7` escaped/continuation). */
export enum SysExKind {
  /** Normal SMF SysEx (`0xF0 <len> <payload...>`). */
  F0 = "F0",
  /** Escaped/continuation SMF SysEx (`0xF7 <len> <payload...>`). */
  F7 = "F7",
}

/** Structured view of common SMF Meta events (`0xFF <type> <len> <data...>`). */
export type MetaEvent =
  | { readonly kind: "EndOfTrack" }
  | { readonly kind: "SetTempo"; readonly microsecondsPerQuarter: number }
  | {
      readonly kind: "TimeSignature";
      readonly numerator: number;
      readonly denominatorPow2: number;
      readonly clocksPerClick: number;
      readonly thirtySecondsPerQuarter: number;
    }
  | {
      readonly kind: "KeySignature";
      readonly sharpsFlats: number;
      readonly isMinor: boolean;
    }
  | { readonly kind: "TrackName"; readonly data: Uint8Array }
  | { readonly kind: "Other"; readonly metaType: number; readonly data: Uint8Array };

function validateMetaEvent(event: unknown): MetaEvent {
  const raw = requireObject("metaEvent", event);
  const kind = readOwn(raw, "kind");
  switch (kind) {
    case "EndOfTrack":
      return Object.freeze({ kind: "EndOfTrack" });
    case "SetTempo": {
      const us = requireSafeIntInRange(
        "microseconds_per_quarter",
        readOwn(raw, "microsecondsPerQuarter"),
        MIN_TEMPO_US_PER_QUARTER,
        MAX_TEMPO_US_PER_QUARTER
      );
      return Object.freeze({ kind: "SetTempo", microsecondsPerQuarter: us });
    }
    case "TimeSignature": {
      const numerator = requireSafeIntInRange("numerator", readOwn(raw, "numerator"), 0, 255);
      const denominatorPow2 = requireSafeIntInRange(
        "denominatorPow2",
        readOwn(raw, "denominatorPow2"),
        0,
        255
      );
      const clocksPerClick = requireSafeIntInRange(
        "clocksPerClick",
        readOwn(raw, "clocksPerClick"),
        0,
        255
      );
      const thirtySecondsPerQuarter = requireSafeIntInRange(
        "thirtySecondsPerQuarter",
        readOwn(raw, "thirtySecondsPerQuarter"),
        0,
        255
      );
      return Object.freeze({
        kind: "TimeSignature",
        numerator,
        denominatorPow2,
        clocksPerClick,
        thirtySecondsPerQuarter,
      });
    }
    case "KeySignature": {
      const sharpsFlats = requireSafeIntInRange("sharps_flats", readOwn(raw, "sharpsFlats"), -7, 7);
      const isMinor = readOwn(raw, "isMinor");
      if (typeof isMinor !== "boolean") {
        throw new InvalidParameterError(
          "is_minor",
          `isMinor must be a boolean, got ${safeFormatValue(isMinor)}`
        );
      }
      return Object.freeze({
        kind: "KeySignature",
        sharpsFlats,
        isMinor,
      });
    }
    case "TrackName": {
      const data = copyBoundedUint8Array("data", readOwn(raw, "data"), "MAX_META_BYTES", MAX_META_BYTES);
      return Object.freeze({ kind: "TrackName", data });
    }
    case "Other": {
      const metaType = requireSafeIntInRange("meta_type", readOwn(raw, "metaType"), 0, 127);
      const data = copyBoundedUint8Array("data", readOwn(raw, "data"), "MAX_META_BYTES", MAX_META_BYTES);
      return Object.freeze({ kind: "Other", metaType, data });
    }
    default:
      throw new InvalidParameterError(
        "metaEvent",
        `unknown MetaEvent kind: ${safeFormatValue(kind)}`
      );
  }
}

/** Companion constructors and raw SMF converters for `MetaEvent`. */
export const MetaEvent = Object.freeze({
  endOfTrack(): MetaEvent {
    return Object.freeze({ kind: "EndOfTrack" });
  },
  setTempo(microsecondsPerQuarter: number): MetaEvent {
    return validateMetaEvent({ kind: "SetTempo", microsecondsPerQuarter });
  },
  timeSignature(
    numerator: number,
    denominatorPow2: number,
    clocksPerClick: number,
    thirtySecondsPerQuarter: number
  ): MetaEvent {
    return validateMetaEvent({
      kind: "TimeSignature",
      numerator,
      denominatorPow2,
      clocksPerClick,
      thirtySecondsPerQuarter,
    });
  },
  keySignature(sharpsFlats: number, isMinor: boolean): MetaEvent {
    return validateMetaEvent({ kind: "KeySignature", sharpsFlats, isMinor });
  },
  trackName(data: Uint8Array): MetaEvent {
    return validateMetaEvent({ kind: "TrackName", data });
  },
  other(metaType: number, data: Uint8Array): MetaEvent {
    return validateMetaEvent({ kind: "Other", metaType, data });
  },
  /** Encode a structured `MetaEvent` into `{ metaType, data }` after validation. */
  toRaw(event: MetaEvent): { readonly metaType: number; readonly data: Uint8Array } {
    const v = validateMetaEvent(event);
    switch (v.kind) {
      case "EndOfTrack":
        return Object.freeze({ metaType: 0x2f, data: new Uint8Array(0) });
      case "SetTempo": {
        const us = v.microsecondsPerQuarter;
        return Object.freeze({
          metaType: 0x51,
          data: new Uint8Array([(us >>> 16) & 0xff, (us >>> 8) & 0xff, us & 0xff]),
        });
      }
      case "TimeSignature":
        return Object.freeze({
          metaType: 0x58,
          data: new Uint8Array([
            v.numerator,
            v.denominatorPow2,
            v.clocksPerClick,
            v.thirtySecondsPerQuarter,
          ]),
        });
      case "KeySignature":
        return Object.freeze({
          metaType: 0x59,
          data: new Uint8Array([v.sharpsFlats & 0xff, v.isMinor ? 1 : 0]),
        });
      case "TrackName":
        return Object.freeze({ metaType: 0x03, data: v.data });
      case "Other":
        return Object.freeze({ metaType: v.metaType, data: v.data });
    }
  },
  /** Decode a raw SMF Meta event `(metaType, data)` into a structured `MetaEvent`. */
  fromRaw(metaType: number, data: Uint8Array): MetaEvent {
    const mt = requireSafeIntInRange("meta_type", metaType, 0, 127);
    const copied = copyBoundedUint8Array("data", data, "MAX_META_BYTES", MAX_META_BYTES);
    switch (mt) {
      case 0x2f: {
        if (copied.length !== 0) {
          throw new InvalidParameterError(
            "end_of_track",
            `EndOfTrack meta event must be empty, got ${copied.length} bytes`
          );
        }
        return Object.freeze({ kind: "EndOfTrack" });
      }
      case 0x51: {
        if (copied.length !== 3) {
          throw new InvalidParameterError(
            "set_tempo",
            `SetTempo meta event must be 3 bytes, got ${copied.length}`
          );
        }
        const us = (copied[0] << 16) | (copied[1] << 8) | copied[2];
        if (us < MIN_TEMPO_US_PER_QUARTER) {
          throw new InvalidParameterError(
            "microseconds_per_quarter",
            "SetTempo value cannot be zero"
          );
        }
        return Object.freeze({ kind: "SetTempo", microsecondsPerQuarter: us });
      }
      case 0x58: {
        if (copied.length !== 4) {
          throw new InvalidParameterError(
            "time_signature",
            `TimeSignature meta event must be 4 bytes, got ${copied.length}`
          );
        }
        return Object.freeze({
          kind: "TimeSignature",
          numerator: copied[0],
          denominatorPow2: copied[1],
          clocksPerClick: copied[2],
          thirtySecondsPerQuarter: copied[3],
        });
      }
      case 0x59: {
        if (copied.length !== 2) {
          throw new InvalidParameterError(
            "key_signature",
            `KeySignature meta event must be 2 bytes, got ${copied.length}`
          );
        }
        const rawSf = copied[0];
        const sharpsFlats = rawSf >= 128 ? rawSf - 256 : rawSf;
        if (sharpsFlats < -7 || sharpsFlats > 7) {
          throw new InvalidParameterError(
            "sharps_flats",
            `key signature sharps_flats ${sharpsFlats} out of -7..=7`
          );
        }
        if (copied[1] > 1) {
          throw new InvalidParameterError(
            "is_minor",
            `key signature mode byte ${copied[1]} must be 0 or 1`
          );
        }
        return Object.freeze({
          kind: "KeySignature",
          sharpsFlats,
          isMinor: copied[1] !== 0,
        });
      }
      case 0x03:
        return Object.freeze({ kind: "TrackName", data: copied });
      default:
        return Object.freeze({ kind: "Other", metaType: mt, data: copied });
    }
  },
});

// ---------------------------------------------------------------------------
// Timed MidiEventKind & MidiEvent
// ---------------------------------------------------------------------------

/** Payload of a timed SMF event. */
export type MidiEventKind =
  | { readonly kind: "Channel"; readonly message: ChannelMessage }
  | { readonly kind: "SysEx"; readonly sysexKind: SysExKind; readonly data: Uint8Array }
  | { readonly kind: "Meta"; readonly metaType: number; readonly data: Uint8Array };

function validateAndCopyEventKind(kind: unknown): MidiEventKind {
  const raw = requireObject("kind", kind);
  const tag = readOwn(raw, "kind");
  switch (tag) {
    case "Channel": {
      const message = validateChannelMessage(readOwn(raw, "message"));
      return Object.freeze({ kind: "Channel", message });
    }
    case "SysEx": {
      const sysexKind = readOwn(raw, "sysexKind");
      if (sysexKind !== SysExKind.F0 && sysexKind !== SysExKind.F7) {
        throw new InvalidParameterError(
          "sysexKind",
          `sysexKind must be SysExKind.F0 or SysExKind.F7, got ${safeFormatValue(sysexKind)}`
        );
      }
      const data = copyBoundedUint8Array("data", readOwn(raw, "data"), "MAX_SYSEX_BYTES", MAX_SYSEX_BYTES);
      return Object.freeze({ kind: "SysEx", sysexKind, data });
    }
    case "Meta": {
      const metaType = requireSafeIntInRange("meta_type", readOwn(raw, "metaType"), 0, 127);
      const data = copyBoundedUint8Array("data", readOwn(raw, "data"), "MAX_META_BYTES", MAX_META_BYTES);
      if (metaType === 0x2f && data.length !== 0) {
        throw new InvalidParameterError(
          "end_of_track",
          "EndOfTrack meta payload must have length 0"
        );
      }
      return Object.freeze({ kind: "Meta", metaType, data });
    }
    default:
      throw new InvalidParameterError(
        "kind",
        `unknown MidiEventKind: ${safeFormatValue(tag)}`
      );
  }
}

/** Validate an event payload without allocating a copy when checking existing events. */
export function validateEventKindInPlace(kind: unknown): MidiEventKind {
  const raw = requireObject("kind", kind);
  const tag = readOwn(raw, "kind");
  switch (tag) {
    case "Channel":
      return Object.freeze({ kind: "Channel", message: validateChannelMessage(readOwn(raw, "message")) });
    case "SysEx": {
      const sysexKind = readOwn(raw, "sysexKind");
      if (sysexKind !== SysExKind.F0 && sysexKind !== SysExKind.F7) {
        throw new InvalidParameterError(
          "sysexKind",
          `sysexKind must be SysExKind.F0 or SysExKind.F7, got ${safeFormatValue(sysexKind)}`
        );
      }
      const { bytes, length } = inspectUint8Array("data", readOwn(raw, "data"));
      if (length > MAX_SYSEX_BYTES) {
        throw new LimitExceededError("MAX_SYSEX_BYTES", length, MAX_SYSEX_BYTES);
      }
      return Object.freeze({ kind: "SysEx", sysexKind, data: bytes });
    }
    case "Meta": {
      const metaType = requireSafeIntInRange("meta_type", readOwn(raw, "metaType"), 0, 127);
      const { bytes, length } = inspectUint8Array("data", readOwn(raw, "data"));
      if (length > MAX_META_BYTES) {
        throw new LimitExceededError("MAX_META_BYTES", length, MAX_META_BYTES);
      }
      if (metaType === 0x2f && length !== 0) {
        throw new InvalidParameterError(
          "end_of_track",
          "EndOfTrack meta payload must have length 0"
        );
      }
      return Object.freeze({ kind: "Meta", metaType, data: bytes });
    }
    default:
      throw new InvalidParameterError(
        "kind",
        `unknown MidiEventKind: ${safeFormatValue(tag)}`
      );
  }
}

/** Companion constructors and helpers for `MidiEventKind`. */
export const MidiEventKind = Object.freeze({
  channel(message: ChannelMessage): MidiEventKind {
    return validateAndCopyEventKind({ kind: "Channel", message });
  },
  sysex(sysexKind: SysExKind, data: Uint8Array): MidiEventKind {
    return validateAndCopyEventKind({ kind: "SysEx", sysexKind, data });
  },
  meta(metaType: number, data: Uint8Array): MidiEventKind {
    return validateAndCopyEventKind({ kind: "Meta", metaType, data });
  },
  validate(kind: MidiEventKind): void {
    validateAndCopyEventKind(kind);
  },
  asMeta(kind: MidiEventKind): MetaEvent | null {
    const v = validateEventKindInPlace(kind);
    if (v.kind === "Meta") {
      return MetaEvent.fromRaw(v.metaType, v.data);
    }
    return null;
  },
});

/** A single SMF track event with its 28-bit delta-time in ticks. */
export class MidiEvent {
  /** Delta-time in ticks since the previous event on this track (`0..=0x0FFF_FFFF`). */
  readonly deltaTicks: number;
  /** Validated event payload (with defensively copied `Uint8Array` bytes). */
  readonly kind: MidiEventKind;

  constructor(deltaTicks: number, kind: MidiEventKind) {
    if (typeof deltaTicks !== "number" || !Number.isSafeInteger(deltaTicks) || deltaTicks < 0) {
      throw new InvalidParameterError(
        "delta_ticks",
        `delta_ticks must be a non-negative safe integer, got ${safeFormatValue(deltaTicks)}`
      );
    }
    if (deltaTicks > MAX_VLQ_VALUE) {
      throw new VlqOverflowError(deltaTicks);
    }
    this.deltaTicks = deltaTicks;
    this.kind = validateAndCopyEventKind(kind);
    Object.freeze(this);
  }

  /** Construct and validate a `MidiEvent`. */
  static create(deltaTicks: number, kind: MidiEventKind): MidiEvent {
    return new MidiEvent(deltaTicks, kind);
  }

  /** Re-validate this event's invariants (including payload length and byte bounds). */
  validate(): void {
    if (
      typeof this.deltaTicks !== "number" ||
      !Number.isSafeInteger(this.deltaTicks) ||
      this.deltaTicks < 0
    ) {
      throw new InvalidParameterError(
        "delta_ticks",
        `delta_ticks must be a non-negative safe integer, got ${safeFormatValue(this.deltaTicks)}`
      );
    }
    if (this.deltaTicks > MAX_VLQ_VALUE) {
      throw new VlqOverflowError(this.deltaTicks);
    }
    validateEventKindInPlace(this.kind);
  }
}
