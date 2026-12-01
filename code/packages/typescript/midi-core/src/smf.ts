/**
 * Standard MIDI File (SMF Type 0 / 1 / 2) parser and encoder (DAW03).
 *
 * # Security Guarantees
 * - **Iterative Only (CWE-674 / CWE-835)**: Zero recursion; every loop advances
 *   the byte cursor strictly monotonically and checks `MAX_TRACKS` and `MAX_EVENTS`.
 * - **Allocation Bomb Defense (CWE-400 / CWE-125)**: Every chunk header (`MThd` /
 *   `MTrk`) and variable-length event payload (`SysEx`, `Meta`) validates its
 *   declared byte length against remaining input bytes and package limits before
 *   any buffer allocation.
 * - **Strict Running Status (CWE-20)**: Running status is initialized to `null`
 *   at the start of each `MTrk`, cleared whenever SysEx (`0xF0`/`0xF7`) or Meta
 *   (`0xFF`) is encountered, and fails closed with `MissingStatusByteError`
 *   if a data byte arrives while running status is unset.
 */

import {
  ArithmeticOverflowError,
  InvalidDataByteError,
  InvalidHeaderError,
  InvalidParameterError,
  InvalidStatusByteError,
  InvalidTrackHeaderError,
  LimitExceededError,
  MAX_EVENTS,
  MAX_META_BYTES,
  MAX_MIDI_BYTES,
  MAX_PPQN,
  MAX_SYSEX_BYTES,
  MAX_TRACKS,
  MAX_VLQ_VALUE,
  MIN_PPQN,
  MissingStatusByteError,
  TrackLengthMismatchError,
  UnexpectedEofError,
  inspectUint8Array,
  readOwn,
  requireSafeIntInRange,
  safeFormatValue,
} from "./error.js";
import {
  ChannelMessage,
  MidiEvent,
  MidiEventKind,
  SysExKind,
  decodeChannelMessageWithStatus,
} from "./midi.js";
import { decodeVlqSlice, encodeVlqInto } from "./vlq.js";

const MTHD_HEADER_LEN = 6;
const CHUNK_PREFIX_LEN = 8;

/** Standard MIDI File format type (`0`, `1`, or `2`). */
export enum SmfFormat {
  /** Format 0: single multi-channel track (`tracks.length === 1`). */
  SingleTrack = 0,
  /** Format 1: multiple synchronous tracks sharing a common tempo/time map. */
  MultiTrackSync = 1,
  /** Format 2: multiple independent asynchronous tracks. */
  MultiTrackAsync = 2,
}

/** Parse an SMF header format integer (`0`, `1`, or `2`). */
export function smfFormatFromU16(raw: number): SmfFormat {
  if (raw === 0) return SmfFormat.SingleTrack;
  if (raw === 1) return SmfFormat.MultiTrackSync;
  if (raw === 2) return SmfFormat.MultiTrackAsync;
  throw new InvalidHeaderError(
    `unsupported SMF format ${safeFormatValue(raw)} (expected 0, 1, or 2)`
  );
}

/** Validated SMPTE timecode frame rates permitted in SMF division headers. */
export enum SmpteFps {
  /** 24 frames per second (`-24` in SMF header). */
  Fps24 = 24,
  /** 25 frames per second (`-25` in SMF header). */
  Fps25 = 25,
  /** 29.97 drop-frame (`-29` in SMF header). */
  Fps29Drop = 29,
  /** 30 frames per second (`-30` in SMF header). */
  Fps30 = 30,
}

function smpteFpsFromSignedByte(b: number): SmpteFps {
  switch (b) {
    case -24:
      return SmpteFps.Fps24;
    case -25:
      return SmpteFps.Fps25;
    case -29:
      return SmpteFps.Fps29Drop;
    case -30:
      return SmpteFps.Fps30;
    default:
      throw new InvalidHeaderError(
        `invalid SMPTE frame rate byte ${b} (expected -24, -25, -29, -30)`
      );
  }
}

function smpteFpsToSignedByte(fps: SmpteFps): number {
  switch (fps) {
    case SmpteFps.Fps24:
      return -24;
    case SmpteFps.Fps25:
      return -25;
    case SmpteFps.Fps29Drop:
      return -29;
    case SmpteFps.Fps30:
      return -30;
    default:
      throw new InvalidHeaderError(`invalid SMPTE fps: ${safeFormatValue(fps)}`);
  }
}

/** SMF header timing division. */
export type TimeDivision =
  | { readonly kind: "TicksPerQuarter"; readonly ppqn: number }
  | { readonly kind: "Smpte"; readonly fps: SmpteFps; readonly ticksPerFrame: number };

function validateTimeDivision(div: unknown): TimeDivision {
  if (div === null || div === undefined || typeof div !== "object") {
    throw new InvalidHeaderError(`division must be a TimeDivision object`);
  }
  const kind = readOwn(div, "kind");
  if (kind === "TicksPerQuarter") {
    const ppqn = readOwn(div, "ppqn");
    if (
      typeof ppqn !== "number" ||
      !Number.isSafeInteger(ppqn) ||
      ppqn < MIN_PPQN ||
      ppqn > MAX_PPQN
    ) {
      throw new InvalidHeaderError(
        `SMF PPQN division ${safeFormatValue(ppqn)} out of ${MIN_PPQN}..=${MAX_PPQN}`
      );
    }
    return Object.freeze({ kind: "TicksPerQuarter", ppqn });
  }
  if (kind === "Smpte") {
    const fps = readOwn(div, "fps") as SmpteFps;
    smpteFpsToSignedByte(fps);
    const tpf = readOwn(div, "ticksPerFrame");
    if (typeof tpf !== "number" || !Number.isSafeInteger(tpf) || tpf < 1 || tpf > 255) {
      throw new InvalidHeaderError("SMPTE ticks_per_frame must be in 1..=255");
    }
    return Object.freeze({ kind: "Smpte", fps, ticksPerFrame: tpf });
  }
  throw new InvalidHeaderError(`unknown TimeDivision kind: ${safeFormatValue(kind)}`);
}

/** Companion constructors and 16-bit SMF header word codecs for `TimeDivision`. */
export const TimeDivision = Object.freeze({
  ticksPerQuarter(ppqn: number): TimeDivision {
    return validateTimeDivision({ kind: "TicksPerQuarter", ppqn });
  },
  smpte(fps: SmpteFps, ticksPerFrame: number): TimeDivision {
    return validateTimeDivision({ kind: "Smpte", fps, ticksPerFrame });
  },
  /** Decode a 16-bit SMF header division word. */
  fromU16(raw: number): TimeDivision {
    const word = requireSafeIntInRange("division", raw, 0, 0xffff);
    if ((word & 0x8000) === 0) {
      const ppqn = word & 0x7fff;
      if (ppqn < MIN_PPQN || ppqn > MAX_PPQN) {
        throw new InvalidHeaderError(
          `SMF PPQN division must be in ${MIN_PPQN}..=${MAX_PPQN}, got ${ppqn}`
        );
      }
      return Object.freeze({ kind: "TicksPerQuarter", ppqn });
    }
    const fpsU8 = (word >>> 8) & 0xff;
    const fpsByte = fpsU8 >= 128 ? fpsU8 - 256 : fpsU8;
    const ticksPerFrame = word & 0x00ff;
    const fps = smpteFpsFromSignedByte(fpsByte);
    if (ticksPerFrame === 0) {
      throw new InvalidHeaderError("SMPTE ticks_per_frame must be non-zero");
    }
    return Object.freeze({ kind: "Smpte", fps, ticksPerFrame });
  },
  /** Encode a `TimeDivision` as a 16-bit SMF header division word. */
  toU16(division: TimeDivision): number {
    const v = validateTimeDivision(division);
    if (v.kind === "TicksPerQuarter") {
      return v.ppqn;
    }
    const hi = smpteFpsToSignedByte(v.fps) & 0xff;
    return (hi << 8) | v.ticksPerFrame;
  },
});

/** A single SMF `MTrk` track containing validated timed events. */
export class MidiTrack {
  /** Ordered frozen array of events (normally ending with `Meta(0x2F, [])`). */
  readonly events: readonly MidiEvent[];

  constructor(events: readonly MidiEvent[]) {
    if (!Array.isArray(events)) {
      throw new InvalidParameterError("events", "track events must be an array");
    }
    if (events.length > MAX_EVENTS) {
      throw new LimitExceededError("MAX_EVENTS", events.length, MAX_EVENTS);
    }
    const copied: MidiEvent[] = [];
    for (let i = 0; i < events.length; i++) {
      const ev = events[i];
      if (ev === null || ev === undefined || typeof ev !== "object") {
        throw new InvalidParameterError("events", `track event ${i} must be a MidiEvent`);
      }
      copied.push(
        new MidiEvent(
          readOwn(ev, "deltaTicks") as number,
          readOwn(ev, "kind") as MidiEventKind
        )
      );
    }
    this.events = Object.freeze(copied);
    Object.freeze(this);
  }
}

/**
 * Validate any `MidiFile` instance or structural shape upfront and return a
 * deep-copied, frozen `MidiFile` snapshot immune to TOCTOU and caller mutation.
 */
export function validateMidiFile(file: unknown): MidiFile {
  if (file === null || file === undefined || typeof file !== "object") {
    throw new InvalidHeaderError("SMF file must be a MidiFile object");
  }
  const format = readOwn(file, "format") as SmfFormat;
  const division = readOwn(file, "division") as TimeDivision;
  const tracks = readOwn(file, "tracks") as readonly MidiTrack[];
  return new MidiFile(format, division, tracks);
}

/** Parsed or constructible Standard MIDI File (Type 0, 1, or 2). */
export class MidiFile {
  /** SMF file format (`0`, `1`, or `2`). */
  readonly format: SmfFormat;
  /** Header timing division (PPQN or SMPTE). */
  readonly division: TimeDivision;
  /** Ordered `MTrk` tracks (`1..=MAX_TRACKS`). */
  readonly tracks: readonly MidiTrack[];

  constructor(
    format: SmfFormat,
    division: TimeDivision,
    tracks: readonly MidiTrack[]
  ) {
    const fmt = smfFormatFromU16(format as number);
    const div = validateTimeDivision(division);
    if (!Array.isArray(tracks)) {
      throw new InvalidHeaderError("SMF tracks must be an array");
    }
    if (tracks.length === 0) {
      throw new InvalidHeaderError("SMF must contain at least 1 track");
    }
    if (tracks.length > MAX_TRACKS) {
      throw new LimitExceededError("MAX_TRACKS", tracks.length, MAX_TRACKS);
    }
    if (fmt === SmfFormat.SingleTrack && tracks.length !== 1) {
      throw new InvalidHeaderError(
        `SMF Format 0 requires exactly 1 track, got ${tracks.length}`
      );
    }
    let totalEvents = 0;
    const copiedTracks: MidiTrack[] = [];
    for (let trackIdx = 0; trackIdx < tracks.length; trackIdx++) {
      const tr = tracks[trackIdx];
      if (tr === null || tr === undefined || typeof tr !== "object") {
        throw new InvalidTrackHeaderError(trackIdx, "track must be a MidiTrack");
      }
      const rawEvents = readOwn(tr, "events");
      if (!Array.isArray(rawEvents)) {
        throw new InvalidTrackHeaderError(trackIdx, "track must have an events array");
      }
      if (rawEvents.length === 0) {
        throw new TrackLengthMismatchError(trackIdx, "track has no events (missing EndOfTrack)");
      }
      const copiedEvents: MidiEvent[] = [];
      for (let evIdx = 0; evIdx < rawEvents.length; evIdx++) {
        totalEvents += 1;
        if (totalEvents > MAX_EVENTS) {
          throw new LimitExceededError("MAX_EVENTS", totalEvents, MAX_EVENTS);
        }
        const rawEv = rawEvents[evIdx];
        if (rawEv === null || rawEv === undefined || typeof rawEv !== "object") {
          throw new InvalidParameterError("events", `track event ${evIdx} must be a MidiEvent`);
        }
        const ev = new MidiEvent(
          readOwn(rawEv, "deltaTicks") as number,
          readOwn(rawEv, "kind") as MidiEventKind
        );
        const isEot =
          ev.kind.kind === "Meta" &&
          ev.kind.metaType === 0x2f &&
          inspectUint8Array("data", ev.kind.data).length === 0;
        const isLast = evIdx + 1 === rawEvents.length;
        if (isEot && !isLast) {
          throw new TrackLengthMismatchError(
            trackIdx,
            "EndOfTrack (FF 2F 00) appeared before end of track"
          );
        }
        if (isLast && !isEot) {
          throw new TrackLengthMismatchError(
            trackIdx,
            "track missing terminating EndOfTrack (FF 2F 00)"
          );
        }
        copiedEvents.push(ev);
      }
      copiedTracks.push(new MidiTrack(copiedEvents));
    }
    this.format = fmt;
    this.division = div;
    this.tracks = Object.freeze(copiedTracks);
    Object.freeze(this);
  }

  /** Construct and validate a `MidiFile`. */
  static create(
    format: SmfFormat,
    division: TimeDivision,
    tracks: readonly MidiTrack[]
  ): MidiFile {
    return new MidiFile(format, division, tracks);
  }

  /** Validate SMF structural, security, and event invariants. */
  validate(): void {
    validateMidiFile(this);
  }
}

function readU16Be(bytes: Uint8Array, pos: number): number {
  return (bytes[pos] << 8) | bytes[pos + 1];
}

function readU32Be(bytes: Uint8Array, pos: number): number {
  return (
    ((bytes[pos] << 24) |
      (bytes[pos + 1] << 16) |
      (bytes[pos + 2] << 8) |
      bytes[pos + 3]) >>>
    0
  );
}

function writeU16Be(out: number[], value: number): void {
  out.push((value >>> 8) & 0xff, value & 0xff);
}

function writeU32Be(out: number[], value: number): void {
  out.push(
    (value >>> 24) & 0xff,
    (value >>> 16) & 0xff,
    (value >>> 8) & 0xff,
    value & 0xff
  );
}

function hasMagic(bytes: Uint8Array, pos: number, b0: number, b1: number, b2: number, b3: number): boolean {
  return (
    bytes[pos] === b0 &&
    bytes[pos + 1] === b1 &&
    bytes[pos + 2] === b2 &&
    bytes[pos + 3] === b3
  );
}

function parseTrack(
  trackIdx: number,
  bytes: Uint8Array,
  trackStart: number,
  trackEnd: number,
  totalEventsRef: { count: number }
): MidiTrack {
  let cursor = trackStart;
  let runningStatus: number | null = null;
  let sawEndOfTrack = false;
  const events: MidiEvent[] = [];

  while (cursor < trackEnd) {
    if (sawEndOfTrack) {
      throw new TrackLengthMismatchError(
        trackIdx,
        `trailing ${trackEnd - cursor} bytes after EndOfTrack (FF 2F 00)`
      );
    }
    if (totalEventsRef.count >= MAX_EVENTS) {
      throw new LimitExceededError("MAX_EVENTS", totalEventsRef.count + 1, MAX_EVENTS);
    }
    const [deltaTicks, vlqLen] = decodeVlqSlice(bytes, cursor, trackEnd);
    cursor += vlqLen;

    if (cursor >= trackEnd) {
      throw new UnexpectedEofError("MIDI event status byte");
    }

    const first = bytes[cursor];
    let kind: MidiEventKind;

    if (first < 0x80) {
      if (runningStatus === null) {
        throw new MissingStatusByteError(trackIdx, cursor - trackStart);
      }
      const [msg, used] = decodeChannelMessageWithStatus(
        runningStatus,
        bytes,
        cursor,
        trackEnd,
        cursor - trackStart
      );
      cursor += used;
      kind = Object.freeze({ kind: "Channel", message: msg });
    } else {
      cursor += 1;
      if (first >= 0x80 && first <= 0xef) {
        runningStatus = first;
        const [msg, used] = decodeChannelMessageWithStatus(
          first,
          bytes,
          cursor,
          trackEnd,
          cursor - trackStart
        );
        cursor += used;
        kind = Object.freeze({ kind: "Channel", message: msg });
      } else if (first === 0xf0 || first === 0xf7) {
        // MIDI 1.0 / SMF spec: SysEx strictly clears running status.
        runningStatus = null;
        const [len, lenVlq] = decodeVlqSlice(bytes, cursor, trackEnd);
        cursor += lenVlq;
        if (len > MAX_SYSEX_BYTES) {
          throw new LimitExceededError("MAX_SYSEX_BYTES", len, MAX_SYSEX_BYTES);
        }
        const rem = trackEnd - cursor;
        if (len > rem) {
          throw new UnexpectedEofError("SysEx payload");
        }
        const payload = Uint8Array.prototype.slice.call(bytes, cursor, cursor + len);
        cursor += len;
        kind = Object.freeze({
          kind: "SysEx",
          sysexKind: first === 0xf0 ? SysExKind.F0 : SysExKind.F7,
          data: payload,
        });
      } else if (first === 0xff) {
        // MIDI 1.0 / SMF spec: Meta events strictly clear running status.
        runningStatus = null;
        if (cursor >= trackEnd) {
          throw new UnexpectedEofError("Meta event type");
        }
        const metaType = bytes[cursor];
        if (metaType >= 0x80) {
          throw new InvalidDataByteError(metaType, cursor - trackStart);
        }
        cursor += 1;
        const [len, lenVlq] = decodeVlqSlice(bytes, cursor, trackEnd);
        cursor += lenVlq;
        if (len > MAX_META_BYTES) {
          throw new LimitExceededError("MAX_META_BYTES", len, MAX_META_BYTES);
        }
        const rem = trackEnd - cursor;
        if (len > rem) {
          throw new UnexpectedEofError("Meta event payload");
        }
        if (metaType === 0x2f) {
          if (len !== 0) {
            throw new TrackLengthMismatchError(
              trackIdx,
              `EndOfTrack must have length 0, got ${len}`
            );
          }
          sawEndOfTrack = true;
        }
        const payload = Uint8Array.prototype.slice.call(bytes, cursor, cursor + len);
        cursor += len;
        kind = Object.freeze({
          kind: "Meta",
          metaType,
          data: payload,
        });
      } else {
        throw new InvalidStatusByteError(first, cursor - 1 - trackStart);
      }
    }

    totalEventsRef.count += 1;
    events.push(new MidiEvent(deltaTicks, kind));
  }

  if (!sawEndOfTrack) {
    throw new TrackLengthMismatchError(
      trackIdx,
      "MTrk ended without EndOfTrack (FF 2F 00)"
    );
  }

  return new MidiTrack(events);
}

/** Parse a Standard MIDI File `Uint8Array` into a validated `MidiFile`. */
export function parseSmf(input: Uint8Array): MidiFile {
  const { bytes, length } = inspectUint8Array("bytes", input);
  if (length > MAX_MIDI_BYTES) {
    throw new LimitExceededError("MAX_MIDI_BYTES", length, MAX_MIDI_BYTES);
  }
  if (length < CHUNK_PREFIX_LEN + MTHD_HEADER_LEN) {
    throw new UnexpectedEofError("MThd header");
  }
  // "MThd" = 0x4D 0x54 0x68 0x64
  if (!hasMagic(bytes, 0, 0x4d, 0x54, 0x68, 0x64)) {
    throw new InvalidHeaderError("missing 'MThd' magic bytes");
  }
  const headerLen = readU32Be(bytes, 4);
  if (headerLen !== MTHD_HEADER_LEN) {
    throw new InvalidHeaderError(`MThd chunk length must be 6, got ${headerLen}`);
  }
  const format = smfFormatFromU16(readU16Be(bytes, 8));
  const trackCount = readU16Be(bytes, 10);
  if (trackCount === 0) {
    throw new InvalidHeaderError("SMF header declares 0 tracks");
  }
  if (trackCount > MAX_TRACKS) {
    throw new LimitExceededError("MAX_TRACKS", trackCount, MAX_TRACKS);
  }
  if (format === SmfFormat.SingleTrack && trackCount !== 1) {
    throw new InvalidHeaderError(
      `SMF Format 0 must declare exactly 1 track, got ${trackCount}`
    );
  }
  const division = TimeDivision.fromU16(readU16Be(bytes, 12));

  let pos = 14;
  const totalEventsRef = { count: 0 };
  const tracks: MidiTrack[] = [];

  for (let trackIdx = 0; trackIdx < trackCount; trackIdx++) {
    const remaining = length - pos;
    if (remaining < CHUNK_PREFIX_LEN) {
      throw new UnexpectedEofError("MTrk chunk header");
    }
    // "MTrk" = 0x4D 0x54 0x72 0x6B
    if (!hasMagic(bytes, pos, 0x4d, 0x54, 0x72, 0x6b)) {
      throw new InvalidTrackHeaderError(trackIdx, `expected 'MTrk' magic at offset ${pos}`);
    }
    const declaredLen = readU32Be(bytes, pos + 4);
    pos += CHUNK_PREFIX_LEN;

    const avail = length - pos;
    if (declaredLen > avail) {
      throw new TrackLengthMismatchError(
        trackIdx,
        `declared MTrk length ${declaredLen} exceeds remaining ${avail} bytes`
      );
    }
    const trackStart = pos;
    const trackEnd = pos + declaredLen;
    pos = trackEnd;

    tracks.push(parseTrack(trackIdx, bytes, trackStart, trackEnd, totalEventsRef));
  }

  if (pos !== length) {
    throw new InvalidTrackHeaderError(
      trackCount,
      `unexpected ${length - pos} trailing bytes after final MTrk`
    );
  }

  return new MidiFile(format, division, tracks);
}

/** Encode a validated `MidiFile` into canonical Standard MIDI File bytes (`Uint8Array`). */
export function encodeSmf(file: MidiFile): Uint8Array {
  const valid = validateMidiFile(file);
  const divisionU16 = TimeDivision.toU16(valid.division);
  const trackCount = valid.tracks.length;
  if (trackCount > MAX_TRACKS) {
    throw new LimitExceededError("MAX_TRACKS", trackCount, MAX_TRACKS);
  }

  const out: number[] = [];
  // "MThd"
  out.push(0x4d, 0x54, 0x68, 0x64);
  writeU32Be(out, MTHD_HEADER_LEN);
  writeU16Be(out, valid.format);
  writeU16Be(out, trackCount);
  writeU16Be(out, divisionU16);

  for (let trackIdx = 0; trackIdx < trackCount; trackIdx++) {
    const track = valid.tracks[trackIdx];
    const trackBuf: number[] = [];
    for (let evIdx = 0; evIdx < track.events.length; evIdx++) {
      const ev = track.events[evIdx];
      encodeVlqInto(ev.deltaTicks, trackBuf);
      switch (ev.kind.kind) {
        case "Channel":
          ChannelMessage.encodeInto(ev.kind.message, trackBuf);
          break;
        case "SysEx": {
          trackBuf.push(ev.kind.sysexKind === SysExKind.F0 ? 0xf0 : 0xf7);
          const { bytes: dataBytes, length: dataLen } = inspectUint8Array("data", ev.kind.data);
          if (dataLen > MAX_SYSEX_BYTES) {
            throw new LimitExceededError("MAX_SYSEX_BYTES", dataLen, MAX_SYSEX_BYTES);
          }
          encodeVlqInto(dataLen, trackBuf);
          for (let j = 0; j < dataLen; j++) {
            trackBuf.push(dataBytes[j]);
          }
          break;
        }
        case "Meta": {
          trackBuf.push(0xff, ev.kind.metaType);
          const { bytes: dataBytes, length: dataLen } = inspectUint8Array("data", ev.kind.data);
          if (dataLen > MAX_META_BYTES) {
            throw new LimitExceededError("MAX_META_BYTES", dataLen, MAX_META_BYTES);
          }
          encodeVlqInto(dataLen, trackBuf);
          for (let j = 0; j < dataLen; j++) {
            trackBuf.push(dataBytes[j]);
          }
          break;
        }
      }
      const projected = out.length + CHUNK_PREFIX_LEN + trackBuf.length;
      if (!Number.isSafeInteger(projected)) {
        throw new ArithmeticOverflowError("SMF encoded byte size");
      }
      if (projected > MAX_MIDI_BYTES) {
        throw new LimitExceededError("MAX_MIDI_BYTES", projected, MAX_MIDI_BYTES);
      }
    }
    if (trackBuf.length > 0xffff_ffff) {
      throw new TrackLengthMismatchError(trackIdx, "encoded track exceeded 32-bit chunk length");
    }
    // "MTrk"
    out.push(0x4d, 0x54, 0x72, 0x6b);
    writeU32Be(out, trackBuf.length);
    for (let j = 0; j < trackBuf.length; j++) {
      out.push(trackBuf[j]);
    }
  }

  if (out.length > MAX_MIDI_BYTES) {
    throw new LimitExceededError("MAX_MIDI_BYTES", out.length, MAX_MIDI_BYTES);
  }
  return new Uint8Array(out);
}
