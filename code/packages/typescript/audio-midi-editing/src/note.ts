/**
 * Headless piano-roll note model and self-contained Standard MIDI File (SMF
 * Type 0/1/2) + MPE codec for `@coding-adventures/audio-midi-editing` (`AUD09`).
 *
 * All MIDI VLQ, channel voice, SysEx, meta, SMF chunk, MPE zone/RPN, and
 * tempo-map codecs are implemented directly on `Uint8Array` and `DataView`
 * with zero external dependencies, zero `Buffer`, and strict upfront bounds
 * against **CWE-20**, **CWE-125**, **CWE-190**, **CWE-400**, **CWE-674**,
 * **CWE-835**, and **CWE-1321**.
 */

import { WorkBudget, assertWorkBudget, resolveWorkBudget } from "./budget.js";
import {
  DEFAULT_MPE_BEND_RANGE_SEMITONES,
  ELEMENT_BYTES_MIDI_EVENT,
  ELEMENT_BYTES_NOTE,
  ELEMENT_BYTES_TIMED_MSG,
  MAX_EVENTS,
  MAX_META_BYTES,
  MAX_MIDI_BYTES,
  MAX_MPE_BEND_RANGE_SEMITONES,
  MAX_PITCH_BEND_CENTS,
  MAX_PPQN,
  MAX_SYSEX_BYTES,
  MAX_TEMPO_US_PER_QUARTER,
  MAX_TICK,
  MAX_TRACKS,
  MAX_VLQ_BYTES,
  MAX_VLQ_VALUE,
  MIN_PPQN,
  MIN_TEMPO_US_PER_QUARTER,
  MidiEditError,
  PITCH_BEND_CENTER,
  PITCH_BEND_MAX,
  assertPlainRecord,
  canonicalizeF64,
  copyDenseArray,
  readDenseElement,
  readOwnProp,
  rustRound,
  safeFormatValue,
  validateBoolStrict,
  validateBpm,
  validateBytesInput,
  validateChannel,
  validateData7,
  validateFiniteRange,
  validatePlainArrayLength,
  validatePpqn,
  validateSafeInt,
  validateTick,
} from "./error.js";
import { validateEventBudgetNat, validateMidiNoteNat } from "./warrant_ops.js";

const MTHD_MAGIC_0 = 0x4d; // 'M'
const MTHD_MAGIC_1 = 0x54; // 'T'
const MTHD_MAGIC_2 = 0x68; // 'h'
const MTHD_MAGIC_3 = 0x64; // 'd'
const MTRK_MAGIC_0 = 0x4d; // 'M'
const MTRK_MAGIC_1 = 0x54; // 'T'
const MTRK_MAGIC_2 = 0x72; // 'r'
const MTRK_MAGIC_3 = 0x6b; // 'k'
const MTHD_HEADER_LEN = 6;
const CHUNK_PREFIX_LEN = 8;
const SMPTE_RATES = new Set<number>([-24, -25, -29, -30]);

const validTimeDivisions = new WeakSet<TimeDivision>();
const validChannelMessages = new WeakSet<ChannelMessage>();
const validMidiEvents = new WeakSet<MidiEvent>();
const validMidiTracks = new WeakSet<MidiTrack>();
const validMidiFiles = new WeakSet<MidiFile>();
const validMpeZoneConfigs = new WeakSet<MpeZoneConfig>();
const validMpeConfigurations = new WeakSet<MpeConfiguration>();
const validMpeMemberStates = new WeakSet<MpeMemberState>();
const validMpeProcessors = new WeakSet<MpeProcessor>();
const validPianoRollNotes = new WeakSet<PianoRollNote>();

function validatePitchBend14(value: unknown): number {
  const v = validateSafeInt("pitch_bend", value);
  if (v < 0 || v > PITCH_BEND_MAX) {
    throw MidiEditError.invalidParameter(
      "pitch_bend",
      `14-bit pitch bend ${v} out of 0..=${PITCH_BEND_MAX}`,
    );
  }
  return v;
}

function validateBendRange(semitones: unknown, allowZero: boolean): number {
  const br = validateSafeInt("bend_range_semitones", semitones);
  const lo = allowZero ? 0 : 1;
  if (br < lo || br > MAX_MPE_BEND_RANGE_SEMITONES) {
    throw MidiEditError.invalidParameter(
      "bend_range_semitones",
      `bend_range_semitones ${br} out of ${lo}..=${MAX_MPE_BEND_RANGE_SEMITONES}`,
    );
  }
  return br;
}

/** Encode a 28-bit unsigned integer into canonical 1..=4 byte MIDI VLQ. */
export function encodeVlq(value: number): Uint8Array {
  const v = validateSafeInt("vlq_value", value);
  if (v < 0 || v > MAX_VLQ_VALUE) {
    throw MidiEditError.invalidParameter(
      "vlq_value",
      `VLQ value ${v} out of 0..=${MAX_VLQ_VALUE}`,
    );
  }
  if (v < 0x80) {
    return new Uint8Array([v]);
  }
  if (v < 0x4000) {
    return new Uint8Array([((v >> 7) & 0x7f) | 0x80, v & 0x7f]);
  }
  if (v < 0x20_0000) {
    return new Uint8Array([
      ((v >> 14) & 0x7f) | 0x80,
      ((v >> 7) & 0x7f) | 0x80,
      v & 0x7f,
    ]);
  }
  return new Uint8Array([
    ((v >> 21) & 0x7f) | 0x80,
    ((v >> 14) & 0x7f) | 0x80,
    ((v >> 7) & 0x7f) | 0x80,
    v & 0x7f,
  ]);
}

/** Decode a strict 1..=4 byte MIDI VLQ starting at `offset`. */
export function decodeVlq(
  data: Uint8Array,
  offset = 0,
): readonly [number, number] {
  const buf = validateBytesInput(data, "vlq", MAX_MIDI_BYTES);
  const off = validateSafeInt("offset", offset);
  if (off < 0) {
    throw MidiEditError.invalidParameter("offset", "offset must be >= 0");
  }
  const end = Math.min(buf.byteLength, off + MAX_VLQ_BYTES);
  let value = 0;
  for (let idx = off; idx < end; idx++) {
    const b = buf[idx];
    value = (value << 7) | (b & 0x7f);
    if ((b & 0x80) === 0) {
      return Object.freeze([value, idx - off + 1] as const);
    }
    if (idx - off + 1 === MAX_VLQ_BYTES) {
      throw MidiEditError.invalidParameter(
        "vlq",
        `VLQ exceeded maximum of ${MAX_VLQ_BYTES} bytes`,
      );
    }
  }
  throw MidiEditError.outOfBounds("unexpected end of MIDI input while reading VLQ");
}

/** Convert finite positive BPM to 24-bit microseconds per quarter note. */
export function bpmToUsPerQuarter(bpm: number): number {
  const b = validateBpm(bpm);
  const us = rustRound(60_000_000.0 / b);
  if (us < MIN_TEMPO_US_PER_QUARTER || us > MAX_TEMPO_US_PER_QUARTER) {
    throw MidiEditError.invalidParameter(
      "bpm",
      `BPM ${b} yields out-of-range MIDI tempo ${us} us/quarter`,
    );
  }
  return us;
}

/** Exact integer conversion from 14-bit pitch bend to millicents (1/1000 cent). */
export function mpePitchBendCentsX1000(
  bend14: number,
  bendRangeSemitones: number,
): number {
  const b14 = validatePitchBend14(bend14);
  const br = validateBendRange(bendRangeSemitones, true);
  const centered = BigInt(b14 - PITCH_BEND_CENTER);
  const scaled = centered * BigInt(br) * 100_000n;
  // BigInt division truncates toward zero, matching Rust signed integer division.
  return Number(scaled / BigInt(PITCH_BEND_CENTER));
}

/** Convert 14-bit pitch bend and semitone range into finite semitone offset. */
export function mpePitchBendSemitones(
  bend14: number,
  bendRangeSemitones: number,
): number {
  const millicents = mpePitchBendCentsX1000(bend14, bendRangeSemitones);
  return canonicalizeF64("semitones", millicents / 100_000.0);
}

/** Quantize finite semitone offset into clamped 14-bit pitch bend `0..=16383`. */
export function semitonesToPitchBend14(
  semitonesOffset: number,
  bendRangeSemitones: number,
): number {
  const off = canonicalizeF64("semitones_offset", semitonesOffset);
  const br = validateBendRange(bendRangeSemitones, false);
  const norm = Math.max(-1.0, Math.min(1.0, off / br));
  const raw = rustRound(PITCH_BEND_CENTER + norm * PITCH_BEND_CENTER);
  if (raw <= 0) return 0;
  if (raw >= PITCH_BEND_MAX) return PITCH_BEND_MAX;
  return raw;
}

/** Standard MIDI File format type (0, 1, or 2). */
export enum SmfFormat {
  SingleTrack = 0,
  MultiTrackSync = 1,
  MultiTrackAsync = 2,
}

/** SMF header timing division (metrical PPQN or SMPTE timecode). */
export class TimeDivision {
  readonly kind: "ppqn" | "smpte";
  readonly ppqn: number;
  readonly fps: number;
  readonly ticksPerFrame: number;

  private constructor(
    kind: "ppqn" | "smpte",
    ppqn: number,
    fps: number,
    ticksPerFrame: number,
  ) {
    this.kind = kind;
    this.ppqn = ppqn;
    this.fps = fps;
    this.ticksPerFrame = ticksPerFrame;
    validTimeDivisions.add(this);
    Object.freeze(this);
  }

  /** Construct a metrical PPQN time division (`1..=MAX_PPQN`). */
  static ticksPerQuarter(ppqn: number): TimeDivision {
    const p = validatePpqn(ppqn);
    return new TimeDivision("ppqn", p, -24, 1);
  }

  /** Construct an SMPTE timecode division (`fps in {-24,-25,-29,-30}`). */
  static smpte(fps: number, ticksPerFrame: number): TimeDivision {
    const f = validateSafeInt("fps", fps);
    if (!SMPTE_RATES.has(f)) {
      throw MidiEditError.invalidParameter(
        "fps",
        `invalid SMPTE frame rate ${f} (expected -24, -25, -29, -30)`,
      );
    }
    const tpf = validateSafeInt("ticks_per_frame", ticksPerFrame);
    if (tpf < 1 || tpf > 255) {
      throw MidiEditError.invalidParameter(
        "ticks_per_frame",
        "SMPTE ticks_per_frame must be in 1..=255",
      );
    }
    return new TimeDivision("smpte", 480, f, tpf);
  }

  /** Encode as 16-bit SMF header division word. */
  toU16(): number {
    if (this.kind === "ppqn") {
      return this.ppqn;
    }
    const hi = this.fps & 0xff;
    return (hi << 8) | this.ticksPerFrame;
  }

  /** Decode 16-bit SMF header division word. */
  static fromU16(raw: number): TimeDivision {
    const r = validateSafeInt("division", raw);
    if (r < 0 || r > 0xffff) {
      throw MidiEditError.invalidParameter(
        "division",
        "division word out of 0..=65535",
      );
    }
    if ((r & 0x8000) === 0) {
      const ppqn = r & 0x7fff;
      if (ppqn < MIN_PPQN || ppqn > MAX_PPQN) {
        throw MidiEditError.invalidParameter(
          "division",
          `SMF PPQN division must be in ${MIN_PPQN}..=${MAX_PPQN}, got ${ppqn}`,
        );
      }
      return TimeDivision.ticksPerQuarter(ppqn);
    }
    const fpsByte = (r >> 8) & 0xff;
    const fpsSigned = fpsByte >= 128 ? fpsByte - 256 : fpsByte;
    return TimeDivision.smpte(fpsSigned, r & 0xff);
  }
}

export function assertTimeDivision(value: unknown): TimeDivision {
  if (!(value instanceof TimeDivision) || !validTimeDivisions.has(value)) {
    throw MidiEditError.invalidParameter(
      "division",
      `expected TimeDivision, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** MIDI 1.0 Channel Voice message discriminant. */
export type ChannelMessageKind =
  | "NoteOff"
  | "NoteOn"
  | "PolyAftertouch"
  | "ControlChange"
  | "ProgramChange"
  | "ChannelPressure"
  | "PitchBend";

const STATUS_BASE = new Map<ChannelMessageKind, number>([
  ["NoteOff", 0x80],
  ["NoteOn", 0x90],
  ["PolyAftertouch", 0xa0],
  ["ControlChange", 0xb0],
  ["ProgramChange", 0xc0],
  ["ChannelPressure", 0xd0],
  ["PitchBend", 0xe0],
]);

/** MIDI 1.0 Channel Voice message (`0x80..=0xEF`). */
export class ChannelMessage {
  readonly kind: ChannelMessageKind;
  readonly channel: number;
  readonly data1: number;
  readonly data2: number;

  constructor(
    kind: ChannelMessageKind,
    channel: number,
    data1 = 0,
    data2 = 0,
  ) {
    const ch = validateChannel(channel);
    let d1: number;
    let d2: number;
    if (
      kind === "NoteOff" ||
      kind === "NoteOn" ||
      kind === "PolyAftertouch" ||
      kind === "ControlChange"
    ) {
      d1 = validateData7("data1", data1);
      d2 = validateData7("data2", data2);
    } else if (kind === "ProgramChange" || kind === "ChannelPressure") {
      d1 = validateData7("data1", data1);
      d2 = validateSafeInt("data2", data2);
    } else if (kind === "PitchBend") {
      d1 = validatePitchBend14(data1);
      d2 = validateSafeInt("data2", data2);
    } else {
      throw MidiEditError.invalidParameter(
        "kind",
        `unsupported ChannelMessage kind ${safeFormatValue(kind)}`,
      );
    }
    this.kind = kind;
    this.channel = ch;
    this.data1 = d1;
    this.data2 = d2;
    validChannelMessages.add(this);
    Object.freeze(this);
  }

  static noteOff(channel: number, note: number, velocity: number): ChannelMessage {
    return new ChannelMessage("NoteOff", channel, note, velocity);
  }

  static noteOn(channel: number, note: number, velocity: number): ChannelMessage {
    return new ChannelMessage("NoteOn", channel, note, velocity);
  }

  static polyAftertouch(
    channel: number,
    note: number,
    pressure: number,
  ): ChannelMessage {
    return new ChannelMessage("PolyAftertouch", channel, note, pressure);
  }

  static controlChange(
    channel: number,
    controller: number,
    value: number,
  ): ChannelMessage {
    return new ChannelMessage("ControlChange", channel, controller, value);
  }

  static programChange(channel: number, program: number): ChannelMessage {
    return new ChannelMessage("ProgramChange", channel, program, 0);
  }

  static channelPressure(channel: number, pressure: number): ChannelMessage {
    return new ChannelMessage("ChannelPressure", channel, pressure, 0);
  }

  static pitchBend(channel: number, value: number): ChannelMessage {
    return new ChannelMessage("PitchBend", channel, value, 0);
  }

  get note(): number {
    return this.data1;
  }

  get velocity(): number {
    return this.data2;
  }

  get controller(): number {
    return this.data1;
  }

  get value(): number {
    return this.kind === "PitchBend" ? this.data1 : this.data2;
  }

  get pressure(): number {
    return this.kind === "ChannelPressure" ? this.data1 : this.data2;
  }

  statusByte(): number {
    const base = STATUS_BASE.get(this.kind);
    if (base === undefined) {
      throw MidiEditError.invalidParameter("kind", "invalid ChannelMessage kind");
    }
    return base | this.channel;
  }

  encodeBytes(): Uint8Array {
    const status = this.statusByte();
    if (this.kind === "ProgramChange" || this.kind === "ChannelPressure") {
      return new Uint8Array([status, this.data1]);
    }
    if (this.kind === "PitchBend") {
      return new Uint8Array([
        status,
        this.data1 & 0x7f,
        (this.data1 >> 7) & 0x7f,
      ]);
    }
    return new Uint8Array([status, this.data1, this.data2]);
  }

  static decodeWithStatus(
    status: number,
    data: Uint8Array,
    offset: number,
  ): readonly [ChannelMessage, number] {
    const st = validateSafeInt("status", status);
    const off = validateSafeInt("offset", offset);
    if (off < 0) {
      throw MidiEditError.invalidParameter("offset", "offset must be >= 0");
    }
    const kind = st & 0xf0;
    const ch = st & 0x0f;
    if (
      kind === 0x80 ||
      kind === 0x90 ||
      kind === 0xa0 ||
      kind === 0xb0 ||
      kind === 0xe0
    ) {
      if (off + 2 > data.byteLength) {
        throw MidiEditError.outOfBounds(
          "unexpected end of MIDI input in 2-byte channel message",
        );
      }
      const d0 = data[off];
      const d1 = data[off + 1];
      if (d0 >= 0x80 || d1 >= 0x80) {
        throw MidiEditError.invalidParameter(
          "midi_data",
          `expected 7-bit data byte at offset ${off}`,
        );
      }
      if (kind === 0x80) return Object.freeze([ChannelMessage.noteOff(ch, d0, d1), 2] as const);
      if (kind === 0x90) return Object.freeze([ChannelMessage.noteOn(ch, d0, d1), 2] as const);
      if (kind === 0xa0) {
        return Object.freeze([ChannelMessage.polyAftertouch(ch, d0, d1), 2] as const);
      }
      if (kind === 0xb0) {
        return Object.freeze([ChannelMessage.controlChange(ch, d0, d1), 2] as const);
      }
      return Object.freeze([ChannelMessage.pitchBend(ch, d0 | (d1 << 7)), 2] as const);
    }
    if (kind === 0xc0 || kind === 0xd0) {
      if (off + 1 > data.byteLength) {
        throw MidiEditError.outOfBounds(
          "unexpected end of MIDI input in 1-byte channel message",
        );
      }
      const d0 = data[off];
      if (d0 >= 0x80) {
        throw MidiEditError.invalidParameter(
          "midi_data",
          `expected 7-bit data byte at offset ${off}`,
        );
      }
      if (kind === 0xc0) {
        return Object.freeze([ChannelMessage.programChange(ch, d0), 1] as const);
      }
      return Object.freeze([ChannelMessage.channelPressure(ch, d0), 1] as const);
    }
    throw MidiEditError.invalidParameter(
      "status",
      `invalid MIDI status byte 0x${st.toString(16).padStart(2, "0")}`,
    );
  }
}

export function assertChannelMessage(value: unknown): ChannelMessage {
  if (!(value instanceof ChannelMessage) || !validChannelMessages.has(value)) {
    throw MidiEditError.invalidParameter(
      "channel_msg",
      `expected ChannelMessage, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Single SMF track event with 28-bit delta-time in ticks. */
export class MidiEvent {
  readonly deltaTicks: number;
  readonly kind: "channel" | "sysex" | "meta";
  readonly channelMsg?: ChannelMessage;
  readonly sysexPrefix: number;
  readonly metaType: number;
  readonly #data: Uint8Array;

  private constructor(
    deltaTicks: number,
    kind: "channel" | "sysex" | "meta",
    channelMsg: ChannelMessage | undefined,
    sysexPrefix: number,
    metaType: number,
    data: Uint8Array,
  ) {
    const dt = validateSafeInt("delta_ticks", deltaTicks);
    if (dt < 0 || dt > MAX_VLQ_VALUE) {
      throw MidiEditError.invalidParameter(
        "delta_ticks",
        `delta_ticks ${dt} out of 0..=${MAX_VLQ_VALUE}`,
      );
    }
    this.deltaTicks = dt;
    this.kind = kind;
    this.channelMsg = channelMsg;
    this.sysexPrefix = sysexPrefix;
    this.metaType = metaType;
    this.#data = data;
    validMidiEvents.add(this);
    Object.freeze(this);
  }

  /** Defensive copy of raw SysEx/Meta payload bytes. */
  get data(): Uint8Array {
    return new Uint8Array(this.#data);
  }

  /** Byte length of raw SysEx/Meta payload without copying. */
  get dataLength(): number {
    return this.#data.byteLength;
  }

  static channel(deltaTicks: number, msg: ChannelMessage): MidiEvent {
    const validMsg = assertChannelMessage(msg);
    return new MidiEvent(deltaTicks, "channel", validMsg, 0xf0, 0, new Uint8Array(0));
  }

  static sysex(deltaTicks: number, prefix: number, data: Uint8Array): MidiEvent {
    const sp = validateSafeInt("sysex_prefix", prefix);
    if (sp !== 0xf0 && sp !== 0xf7) {
      throw MidiEditError.invalidParameter(
        "sysex_prefix",
        "sysex_prefix must be 0xF0 or 0xF7",
      );
    }
    const clean = validateBytesInput(data, "sysex_data", MAX_SYSEX_BYTES);
    if (clean.byteLength > MAX_SYSEX_BYTES) {
      throw MidiEditError.limitExceeded(
        "MAX_SYSEX_BYTES",
        clean.byteLength,
        MAX_SYSEX_BYTES,
      );
    }
    return new MidiEvent(
      deltaTicks,
      "sysex",
      undefined,
      sp,
      0,
      new Uint8Array(clean),
    );
  }

  static meta(deltaTicks: number, metaType: number, data: Uint8Array): MidiEvent {
    const mt = validateSafeInt("meta_type", metaType);
    if (mt < 0 || mt >= 0x80) {
      throw MidiEditError.invalidParameter(
        "meta_type",
        `meta_type 0x${mt.toString(16).padStart(2, "0")} must be in 0..=127`,
      );
    }
    const clean = validateBytesInput(data, "meta_data", MAX_META_BYTES);
    if (clean.byteLength > MAX_META_BYTES) {
      throw MidiEditError.limitExceeded(
        "MAX_META_BYTES",
        clean.byteLength,
        MAX_META_BYTES,
      );
    }
    if (mt === 0x2f && clean.byteLength !== 0) {
      throw MidiEditError.invalidParameter(
        "end_of_track",
        `EndOfTrack meta event must have 0 bytes, got ${clean.byteLength}`,
      );
    }
    return new MidiEvent(
      deltaTicks,
      "meta",
      undefined,
      0xf0,
      mt,
      new Uint8Array(clean),
    );
  }

  static setTempo(deltaTicks: number, usPerQuarter: number): MidiEvent {
    const us = validateSafeInt("us_per_quarter", usPerQuarter);
    if (us < MIN_TEMPO_US_PER_QUARTER || us > MAX_TEMPO_US_PER_QUARTER) {
      throw MidiEditError.invalidParameter(
        "us_per_quarter",
        `tempo ${us} out of 1..=${MAX_TEMPO_US_PER_QUARTER}`,
      );
    }
    const payload = new Uint8Array([
      (us >> 16) & 0xff,
      (us >> 8) & 0xff,
      us & 0xff,
    ]);
    return MidiEvent.meta(deltaTicks, 0x51, payload);
  }

  static endOfTrack(deltaTicks = 0): MidiEvent {
    return MidiEvent.meta(deltaTicks, 0x2f, new Uint8Array(0));
  }
}

export function assertMidiEvent(value: unknown): MidiEvent {
  if (!(value instanceof MidiEvent) || !validMidiEvents.has(value)) {
    throw MidiEditError.invalidParameter(
      "event",
      `expected MidiEvent, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Single SMF `MTrk` track containing validated timed events. */
export class MidiTrack {
  readonly events: readonly MidiEvent[];

  constructor(events: readonly MidiEvent[]) {
    const raw = copyDenseArray(events, "events", MAX_EVENTS, "MAX_EVENTS");
    const validated: MidiEvent[] = new Array(raw.length);
    for (let i = 0; i < raw.length; i++) {
      validated[i] = assertMidiEvent(raw[i]);
    }
    this.events = Object.freeze(validated);
    validMidiTracks.add(this);
    Object.freeze(this);
  }
}

export function assertMidiTrack(value: unknown): MidiTrack {
  if (!(value instanceof MidiTrack) || !validMidiTracks.has(value)) {
    throw MidiEditError.invalidParameter(
      "track",
      `expected MidiTrack, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Parsed or constructed Standard MIDI File (Type 0, 1, or 2). */
export class MidiFile {
  readonly format: SmfFormat;
  readonly division: TimeDivision;
  readonly tracks: readonly MidiTrack[];

  constructor(
    format: SmfFormat,
    division: TimeDivision,
    tracks: readonly MidiTrack[],
  ) {
    const fmtInt = validateSafeInt("format", format);
    if (
      fmtInt !== SmfFormat.SingleTrack &&
      fmtInt !== SmfFormat.MultiTrackSync &&
      fmtInt !== SmfFormat.MultiTrackAsync
    ) {
      throw MidiEditError.invalidParameter(
        "format",
        `invalid SmfFormat ${fmtInt}`,
      );
    }
    const div = assertTimeDivision(division);
    const rawTracks = copyDenseArray(tracks, "tracks", MAX_TRACKS, "MAX_TRACKS");
    if (rawTracks.length === 0) {
      throw MidiEditError.invalidParameter(
        "tracks",
        "SMF must contain at least 1 track",
      );
    }
    if (fmtInt === SmfFormat.SingleTrack && rawTracks.length !== 1) {
      throw MidiEditError.invalidParameter(
        "tracks",
        `SMF Format 0 requires exactly 1 track, got ${rawTracks.length}`,
      );
    }
    const validatedTracks: MidiTrack[] = new Array(rawTracks.length);
    let totalEvents = 0;
    for (let tIdx = 0; tIdx < rawTracks.length; tIdx++) {
      const trk = assertMidiTrack(rawTracks[tIdx]);
      if (trk.events.length === 0) {
        throw MidiEditError.invalidParameter(
          `tracks[${tIdx}]`,
          "track has no events (missing EndOfTrack)",
        );
      }
      totalEvents += trk.events.length;
      if (totalEvents > MAX_EVENTS) {
        throw MidiEditError.limitExceeded("MAX_EVENTS", totalEvents, MAX_EVENTS);
      }
      for (let eIdx = 0; eIdx < trk.events.length; eIdx++) {
        const ev = trk.events[eIdx];
        const isEot =
          ev.kind === "meta" && ev.metaType === 0x2f && ev.dataLength === 0;
        const isLast = eIdx + 1 === trk.events.length;
        if (isEot && !isLast) {
          throw MidiEditError.invalidParameter(
            `tracks[${tIdx}]`,
            "EndOfTrack (FF 2F 00) appeared before end of track",
          );
        }
        if (isLast && !isEot) {
          throw MidiEditError.invalidParameter(
            `tracks[${tIdx}]`,
            "track missing terminating EndOfTrack (FF 2F 00)",
          );
        }
      }
      validatedTracks[tIdx] = trk;
    }
    this.format = fmtInt as SmfFormat;
    this.division = div;
    this.tracks = Object.freeze(validatedTracks);
    validMidiFiles.add(this);
    Object.freeze(this);
  }
}

export function assertMidiFile(value: unknown): MidiFile {
  if (!(value instanceof MidiFile) || !validMidiFiles.has(value)) {
    throw MidiEditError.invalidParameter(
      "midi_file",
      `expected MidiFile, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Encode a validated `MidiFile` into canonical Standard MIDI File bytes. */
export function encodeSmf(midiFile: MidiFile): Uint8Array {
  const mf = assertMidiFile(midiFile);
  const trackChunks: Uint8Array[] = [];
  let totalBytes = 14;

  for (let t = 0; t < mf.tracks.length; t++) {
    const trk = mf.tracks[t];
    const encodedEvents: Uint8Array[] = [];
    let trackLen = 0;
    for (let e = 0; e < trk.events.length; e++) {
      const ev = trk.events[e];
      const dtVlq = encodeVlq(ev.deltaTicks);
      encodedEvents.push(dtVlq);
      trackLen += dtVlq.byteLength;

      if (ev.kind === "channel") {
        const msgBytes = assertChannelMessage(ev.channelMsg).encodeBytes();
        encodedEvents.push(msgBytes);
        trackLen += msgBytes.byteLength;
      } else if (ev.kind === "sysex") {
        const payload = ev.data;
        const lenVlq = encodeVlq(payload.byteLength);
        const hdr = new Uint8Array(1 + lenVlq.byteLength);
        hdr[0] = ev.sysexPrefix;
        hdr.set(lenVlq, 1);
        encodedEvents.push(hdr, payload);
        trackLen += hdr.byteLength + payload.byteLength;
      } else {
        const payload = ev.data;
        const lenVlq = encodeVlq(payload.byteLength);
        const hdr = new Uint8Array(2 + lenVlq.byteLength);
        hdr[0] = 0xff;
        hdr[1] = ev.metaType;
        hdr.set(lenVlq, 2);
        encodedEvents.push(hdr, payload);
        trackLen += hdr.byteLength + payload.byteLength;
      }

      const projected = totalBytes + CHUNK_PREFIX_LEN + trackLen;
      if (projected > MAX_MIDI_BYTES) {
        throw MidiEditError.limitExceeded(
          "MAX_MIDI_BYTES",
          projected,
          MAX_MIDI_BYTES,
        );
      }
    }

    const chunk = new Uint8Array(CHUNK_PREFIX_LEN + trackLen);
    chunk[0] = MTRK_MAGIC_0;
    chunk[1] = MTRK_MAGIC_1;
    chunk[2] = MTRK_MAGIC_2;
    chunk[3] = MTRK_MAGIC_3;
    new DataView(chunk.buffer, chunk.byteOffset, chunk.byteLength).setUint32(
      4,
      trackLen,
      false,
    );
    let offset = CHUNK_PREFIX_LEN;
    for (let i = 0; i < encodedEvents.length; i++) {
      chunk.set(encodedEvents[i], offset);
      offset += encodedEvents[i].byteLength;
    }
    trackChunks.push(chunk);
    totalBytes += chunk.byteLength;
  }

  const out = new Uint8Array(totalBytes);
  out[0] = MTHD_MAGIC_0;
  out[1] = MTHD_MAGIC_1;
  out[2] = MTHD_MAGIC_2;
  out[3] = MTHD_MAGIC_3;
  const hdrView = new DataView(out.buffer, out.byteOffset, 14);
  hdrView.setUint32(4, MTHD_HEADER_LEN, false);
  hdrView.setUint16(8, mf.format, false);
  hdrView.setUint16(10, mf.tracks.length, false);
  hdrView.setUint16(12, mf.division.toU16(), false);

  let pos = 14;
  for (let i = 0; i < trackChunks.length; i++) {
    out.set(trackChunks[i], pos);
    pos += trackChunks[i].byteLength;
  }
  return out;
}

/** Parse a Standard MIDI File `Uint8Array` into a validated `MidiFile`. */
export function parseSmf(data: Uint8Array): MidiFile {
  const buf = validateBytesInput(data, "smf", MAX_MIDI_BYTES);
  if (buf.byteLength < CHUNK_PREFIX_LEN + MTHD_HEADER_LEN) {
    throw MidiEditError.outOfBounds("truncated MThd header");
  }
  if (
    buf[0] !== MTHD_MAGIC_0 ||
    buf[1] !== MTHD_MAGIC_1 ||
    buf[2] !== MTHD_MAGIC_2 ||
    buf[3] !== MTHD_MAGIC_3
  ) {
    throw MidiEditError.invalidParameter("smf", "missing 'MThd' magic bytes");
  }
  const hdrView = new DataView(buf.buffer, buf.byteOffset, 14);
  const headerLen = hdrView.getUint32(4, false);
  const fmtRaw = hdrView.getUint16(8, false);
  const trackCount = hdrView.getUint16(10, false);
  const divRaw = hdrView.getUint16(12, false);

  if (headerLen !== MTHD_HEADER_LEN) {
    throw MidiEditError.invalidParameter(
      "smf",
      `MThd chunk length must be 6, got ${headerLen}`,
    );
  }
  if (fmtRaw !== 0 && fmtRaw !== 1 && fmtRaw !== 2) {
    throw MidiEditError.invalidParameter(
      "smf",
      `unsupported SMF format ${fmtRaw}`,
    );
  }
  const fmt = fmtRaw as SmfFormat;
  if (trackCount === 0) {
    throw MidiEditError.invalidParameter("smf", "SMF header declares 0 tracks");
  }
  if (trackCount > MAX_TRACKS) {
    throw MidiEditError.limitExceeded("MAX_TRACKS", trackCount, MAX_TRACKS);
  }
  if (fmt === SmfFormat.SingleTrack && trackCount !== 1) {
    throw MidiEditError.invalidParameter(
      "smf",
      `SMF Format 0 must declare 1 track, got ${trackCount}`,
    );
  }
  const division = TimeDivision.fromU16(divRaw);

  let pos = 14;
  let totalEvents = 0;
  const tracks: MidiTrack[] = [];

  for (let trackIdx = 0; trackIdx < trackCount; trackIdx++) {
    if (buf.byteLength - pos < CHUNK_PREFIX_LEN) {
      throw MidiEditError.outOfBounds("truncated MTrk chunk header");
    }
    if (
      buf[pos] !== MTRK_MAGIC_0 ||
      buf[pos + 1] !== MTRK_MAGIC_1 ||
      buf[pos + 2] !== MTRK_MAGIC_2 ||
      buf[pos + 3] !== MTRK_MAGIC_3
    ) {
      throw MidiEditError.invalidParameter(
        `track[${trackIdx}]`,
        `expected 'MTrk' magic at offset ${pos}`,
      );
    }
    const declaredLen = new DataView(
      buf.buffer,
      buf.byteOffset + pos,
      CHUNK_PREFIX_LEN,
    ).getUint32(4, false);
    pos += CHUNK_PREFIX_LEN;
    if (declaredLen > buf.byteLength - pos) {
      throw MidiEditError.outOfBounds(
        `MTrk ${trackIdx} declared length ${declaredLen} exceeds input`,
      );
    }
    const trackSlice = buf.subarray(pos, pos + declaredLen);
    pos += declaredLen;

    let cursor = 0;
    let runningStatus: number | undefined;
    let sawEot = false;
    const events: MidiEvent[] = [];

    while (cursor < trackSlice.byteLength) {
      if (sawEot) {
        throw MidiEditError.invalidParameter(
          `track[${trackIdx}]`,
          "trailing bytes after EndOfTrack (FF 2F 00)",
        );
      }
      if (totalEvents >= MAX_EVENTS) {
        throw MidiEditError.limitExceeded(
          "MAX_EVENTS",
          totalEvents + 1,
          MAX_EVENTS,
        );
      }
      const [deltaTicks, vlqLen] = decodeVlq(trackSlice, cursor);
      cursor += vlqLen;
      if (cursor >= trackSlice.byteLength) {
        throw MidiEditError.outOfBounds("missing MIDI event status byte");
      }
      const first = trackSlice[cursor];
      let ev: MidiEvent;
      if (first < 0x80) {
        if (runningStatus === undefined) {
          throw MidiEditError.invalidParameter(
            `track[${trackIdx}]`,
            `data byte at offset ${cursor} without running status`,
          );
        }
        const [msg, used] = ChannelMessage.decodeWithStatus(
          runningStatus,
          trackSlice,
          cursor,
        );
        cursor += used;
        ev = MidiEvent.channel(deltaTicks, msg);
      } else {
        cursor += 1;
        if (first >= 0x80 && first <= 0xef) {
          runningStatus = first;
          const [msg, used] = ChannelMessage.decodeWithStatus(
            first,
            trackSlice,
            cursor,
          );
          cursor += used;
          ev = MidiEvent.channel(deltaTicks, msg);
        } else if (first === 0xf0 || first === 0xf7) {
          runningStatus = undefined;
          const [sxLen, lenVlq] = decodeVlq(trackSlice, cursor);
          cursor += lenVlq;
          if (sxLen > MAX_SYSEX_BYTES) {
            throw MidiEditError.limitExceeded(
              "MAX_SYSEX_BYTES",
              sxLen,
              MAX_SYSEX_BYTES,
            );
          }
          if (sxLen > trackSlice.byteLength - cursor) {
            throw MidiEditError.outOfBounds("truncated SysEx payload");
          }
          const payload = trackSlice.subarray(cursor, cursor + sxLen);
          cursor += sxLen;
          ev = MidiEvent.sysex(deltaTicks, first, payload);
        } else if (first === 0xff) {
          runningStatus = undefined;
          if (cursor >= trackSlice.byteLength) {
            throw MidiEditError.outOfBounds("truncated Meta event type");
          }
          const metaType = trackSlice[cursor];
          if (metaType >= 0x80) {
            throw MidiEditError.invalidParameter(
              "meta_type",
              `meta_type 0x${metaType.toString(16)} >= 0x80`,
            );
          }
          cursor += 1;
          const [mLen, lenVlq] = decodeVlq(trackSlice, cursor);
          cursor += lenVlq;
          if (mLen > MAX_META_BYTES) {
            throw MidiEditError.limitExceeded(
              "MAX_META_BYTES",
              mLen,
              MAX_META_BYTES,
            );
          }
          if (mLen > trackSlice.byteLength - cursor) {
            throw MidiEditError.outOfBounds("truncated Meta payload");
          }
          if (metaType === 0x2f) {
            if (mLen !== 0) {
              throw MidiEditError.invalidParameter(
                "end_of_track",
                `EndOfTrack must have length 0, got ${mLen}`,
              );
            }
            sawEot = true;
          }
          const payload = trackSlice.subarray(cursor, cursor + mLen);
          cursor += mLen;
          ev = MidiEvent.meta(deltaTicks, metaType, payload);
        } else {
          throw MidiEditError.invalidParameter(
            "status",
            `invalid SMF status byte 0x${first.toString(16).padStart(2, "0")}`,
          );
        }
      }
      totalEvents += 1;
      events.push(ev);
    }

    if (!sawEot) {
      throw MidiEditError.invalidParameter(
        `track[${trackIdx}]`,
        "MTrk ended without EndOfTrack (FF 2F 00)",
      );
    }
    tracks.push(new MidiTrack(events));
  }

  if (pos !== buf.byteLength) {
    throw MidiEditError.invalidParameter(
      "smf",
      `unexpected ${buf.byteLength - pos} trailing bytes after final MTrk`,
    );
  }
  return new MidiFile(fmt, division, tracks);
}

/** MPE zone side (Lower master ch 0; Upper master ch 15). */
export enum MpeZoneKind {
  Lower = 0,
  Upper = 1,
}

/** Configuration for one MPE zone (Lower or Upper). */
export class MpeZoneConfig {
  readonly kind: MpeZoneKind;
  readonly memberChannels: number;
  readonly memberPitchBendRangeSemitones: number;
  readonly masterPitchBendRangeSemitones: number;

  constructor(
    kind: MpeZoneKind,
    memberChannels: number,
    memberPitchBendRangeSemitones = DEFAULT_MPE_BEND_RANGE_SEMITONES,
    masterPitchBendRangeSemitones = 2,
  ) {
    const k = validateSafeInt("kind", kind);
    if (k !== MpeZoneKind.Lower && k !== MpeZoneKind.Upper) {
      throw MidiEditError.invalidParameter("kind", `invalid MpeZoneKind ${k}`);
    }
    const mc = validateSafeInt("member_channels", memberChannels);
    if (mc < 0 || mc > 15) {
      throw MidiEditError.invalidParameter(
        "member_channels",
        `member_channels ${mc} out of 0..=15`,
      );
    }
    const mbr = validateBendRange(memberPitchBendRangeSemitones, true);
    const mstr = validateBendRange(masterPitchBendRangeSemitones, true);
    this.kind = k as MpeZoneKind;
    this.memberChannels = mc;
    this.memberPitchBendRangeSemitones = mbr;
    this.masterPitchBendRangeSemitones = mstr;
    validMpeZoneConfigs.add(this);
    Object.freeze(this);
  }

  masterChannel(): number {
    return this.kind === MpeZoneKind.Lower ? 0 : 15;
  }

  containsMember(channel: number): boolean {
    const ch = validateSafeInt("channel", channel);
    if (this.memberChannels === 0 || ch < 0 || ch > 15) {
      return false;
    }
    if (this.kind === MpeZoneKind.Lower) {
      return ch >= 1 && ch <= this.memberChannels;
    }
    const low = 15 - this.memberChannels;
    return ch >= low && ch <= 14;
  }
}

export function assertMpeZoneConfig(value: unknown): MpeZoneConfig {
  if (!(value instanceof MpeZoneConfig) || !validMpeZoneConfigs.has(value)) {
    throw MidiEditError.invalidParameter(
      "zone",
      `expected MpeZoneConfig, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Dual-zone MPE configuration ensuring Lower and Upper zones never overlap. */
export class MpeConfiguration {
  readonly lower?: MpeZoneConfig;
  readonly upper?: MpeZoneConfig;

  constructor(lower?: MpeZoneConfig, upper?: MpeZoneConfig) {
    let validLower: MpeZoneConfig | undefined;
    let validUpper: MpeZoneConfig | undefined;
    let lCount = 0;
    let uCount = 0;
    if (lower !== undefined) {
      validLower = assertMpeZoneConfig(lower);
      if (validLower.kind !== MpeZoneKind.Lower) {
        throw MidiEditError.invalidParameter(
          "lower",
          "lower zone must have MpeZoneKind.Lower",
        );
      }
      lCount = validLower.memberChannels;
      if (lCount === 0) validLower = undefined;
    }
    if (upper !== undefined) {
      validUpper = assertMpeZoneConfig(upper);
      if (validUpper.kind !== MpeZoneKind.Upper) {
        throw MidiEditError.invalidParameter(
          "upper",
          "upper zone must have MpeZoneKind.Upper",
        );
      }
      uCount = validUpper.memberChannels;
      if (uCount === 0) validUpper = undefined;
    }
    if (lCount > 0 && uCount > 0 && lCount + uCount > 14) {
      throw MidiEditError.invalidParameter(
        "mpe_zones",
        `overlapping MPE zones: lower (${lCount}) + upper (${uCount}) > 14`,
      );
    }
    this.lower = validLower;
    this.upper = validUpper;
    validMpeConfigurations.add(this);
    Object.freeze(this);
  }

  static defaultLower15(): MpeConfiguration {
    return new MpeConfiguration(
      new MpeZoneConfig(
        MpeZoneKind.Lower,
        15,
        DEFAULT_MPE_BEND_RANGE_SEMITONES,
        2,
      ),
      undefined,
    );
  }

  bendRangeForChannel(channel: number): number {
    const ch = validateChannel(channel);
    if (this.lower !== undefined) {
      if (ch === 0) return this.lower.masterPitchBendRangeSemitones;
      if (this.lower.containsMember(ch)) {
        return this.lower.memberPitchBendRangeSemitones;
      }
    }
    if (this.upper !== undefined) {
      if (ch === 15) return this.upper.masterPitchBendRangeSemitones;
      if (this.upper.containsMember(ch)) {
        return this.upper.memberPitchBendRangeSemitones;
      }
    }
    return 2;
  }

  static encodeMcmMessages(zone: MpeZoneConfig): ChannelMessage[] {
    const z = assertMpeZoneConfig(zone);
    const ch = z.masterChannel();
    return [
      ChannelMessage.controlChange(ch, 101, 0),
      ChannelMessage.controlChange(ch, 100, 6),
      ChannelMessage.controlChange(ch, 6, z.memberChannels),
    ];
  }
}

export function assertMpeConfiguration(value: unknown): MpeConfiguration {
  if (
    !(value instanceof MpeConfiguration) ||
    !validMpeConfigurations.has(value)
  ) {
    throw MidiEditError.invalidParameter(
      "config",
      `expected MpeConfiguration, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Per-channel expressive state snapshot tracked by `MpeProcessor`. */
export class MpeMemberState {
  readonly channel: number;
  readonly active: boolean;
  readonly note: number;
  readonly velocity: number;
  readonly pitchBend14: number;
  readonly slideCc74: number;
  readonly pressure: number;

  constructor(
    channel: number,
    active = false,
    note = 0,
    velocity = 0,
    pitchBend14 = PITCH_BEND_CENTER,
    slideCc74 = 64,
    pressure = 0,
  ) {
    this.channel = validateChannel(channel);
    this.active = validateBoolStrict("active", active);
    this.note = validateData7("note", note);
    this.velocity = validateData7("velocity", velocity);
    this.pitchBend14 = validatePitchBend14(pitchBend14);
    this.slideCc74 = validateData7("slide_cc74", slideCc74);
    this.pressure = validateData7("pressure", pressure);
    validMpeMemberStates.add(this);
    Object.freeze(this);
  }
}

interface MutableChannelState {
  active: boolean;
  note: number;
  velocity: number;
  pitchBend14: number;
  slideCc74: number;
  pressure: number;
}

/** Stateful MIDI 1.0 + MPE expression processor tracking zone and RPN state. */
export class MpeProcessor {
  #config: MpeConfiguration;
  readonly #channels: MutableChannelState[];
  readonly #rpnMsb: Uint8Array;
  readonly #rpnLsb: Uint8Array;

  constructor(config?: MpeConfiguration) {
    this.#config =
      config === undefined
        ? MpeConfiguration.defaultLower15()
        : assertMpeConfiguration(config);
    this.#channels = [];
    for (let i = 0; i < 16; i++) {
      this.#channels.push({
        active: false,
        note: 0,
        velocity: 0,
        pitchBend14: PITCH_BEND_CENTER,
        slideCc74: 64,
        pressure: 0,
      });
    }
    this.#rpnMsb = new Uint8Array(16).fill(127);
    this.#rpnLsb = new Uint8Array(16).fill(127);
    validMpeProcessors.add(this);
  }

  config(): MpeConfiguration {
    return this.#config;
  }

  channelState(channel: number): MpeMemberState {
    const ch = validateChannel(channel);
    const st = this.#channels[ch];
    return new MpeMemberState(
      ch,
      st.active,
      st.note,
      st.velocity,
      st.pitchBend14,
      st.slideCc74,
      st.pressure,
    );
  }

  processMessage(msg: ChannelMessage): void {
    const m = assertChannelMessage(msg);
    const ch = m.channel;
    const state = this.#channels[ch];
    if (m.kind === "NoteOn") {
      if (m.velocity === 0) {
        state.active = false;
        state.velocity = 0;
      } else {
        state.active = true;
        state.note = m.note;
        state.velocity = m.velocity;
      }
    } else if (m.kind === "NoteOff") {
      state.active = false;
      state.velocity = 0;
    } else if (m.kind === "PitchBend") {
      state.pitchBend14 = m.value;
    } else if (m.kind === "ChannelPressure") {
      state.pressure = m.pressure;
    } else if (m.kind === "ControlChange") {
      const cc = m.controller;
      const val = m.value;
      if (cc === 74) {
        state.slideCc74 = val;
      } else if (cc === 98 || cc === 99) {
        this.#rpnMsb[ch] = 127;
        this.#rpnLsb[ch] = 127;
      } else if (cc === 101) {
        this.#rpnMsb[ch] = val;
      } else if (cc === 100) {
        this.#rpnLsb[ch] = val;
      } else if (cc === 6) {
        this.#applyRpnDataMsb(ch, val);
      } else if (cc === 123) {
        state.active = false;
      }
    }
  }

  #applyRpnDataMsb(channel: number, value: number): void {
    const msb = this.#rpnMsb[channel];
    const lsb = this.#rpnLsb[channel];
    if (msb === 0 && lsb === 6) {
      if (channel === 0) {
        const nextLower =
          value === 0
            ? undefined
            : new MpeZoneConfig(MpeZoneKind.Lower, Math.min(value, 15));
        let nextUpper = this.#config.upper;
        if (
          nextLower !== undefined &&
          nextUpper !== undefined &&
          nextLower.memberChannels + nextUpper.memberChannels > 14
        ) {
          const avail = Math.max(0, 14 - nextLower.memberChannels);
          nextUpper =
            avail === 0
              ? undefined
              : new MpeZoneConfig(
                  MpeZoneKind.Upper,
                  avail,
                  nextUpper.memberPitchBendRangeSemitones,
                  nextUpper.masterPitchBendRangeSemitones,
                );
        }
        this.#config = new MpeConfiguration(nextLower, nextUpper);
      } else if (channel === 15) {
        const nextUpper =
          value === 0
            ? undefined
            : new MpeZoneConfig(MpeZoneKind.Upper, Math.min(value, 15));
        let nextLower = this.#config.lower;
        if (
          nextLower !== undefined &&
          nextUpper !== undefined &&
          nextLower.memberChannels + nextUpper.memberChannels > 14
        ) {
          const avail = Math.max(0, 14 - nextUpper.memberChannels);
          nextLower =
            avail === 0
              ? undefined
              : new MpeZoneConfig(
                  MpeZoneKind.Lower,
                  avail,
                  nextLower.memberPitchBendRangeSemitones,
                  nextLower.masterPitchBendRangeSemitones,
                );
        }
        this.#config = new MpeConfiguration(nextLower, nextUpper);
      }
    } else if (msb === 0 && lsb === 0) {
      const clamped = Math.min(value, MAX_MPE_BEND_RANGE_SEMITONES);
      let low = this.#config.lower;
      let up = this.#config.upper;
      if (low !== undefined) {
        if (channel === 0) {
          low = new MpeZoneConfig(
            low.kind,
            low.memberChannels,
            low.memberPitchBendRangeSemitones,
            clamped,
          );
        } else if (low.containsMember(channel)) {
          low = new MpeZoneConfig(
            low.kind,
            low.memberChannels,
            clamped,
            low.masterPitchBendRangeSemitones,
          );
        }
      }
      if (up !== undefined) {
        if (channel === 15) {
          up = new MpeZoneConfig(
            up.kind,
            up.memberChannels,
            up.memberPitchBendRangeSemitones,
            clamped,
          );
        } else if (up.containsMember(channel)) {
          up = new MpeZoneConfig(
            up.kind,
            up.memberChannels,
            clamped,
            up.masterPitchBendRangeSemitones,
          );
        }
      }
      this.#config = new MpeConfiguration(low, up);
    }
  }
}

export function assertMpeProcessor(value: unknown): MpeProcessor {
  if (!(value instanceof MpeProcessor) || !validMpeProcessors.has(value)) {
    throw MidiEditError.invalidParameter(
      "processor",
      `expected MpeProcessor, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** A single headless piano-roll note with optional per-note MPE expression. */
export class PianoRollNote {
  readonly startTick: number;
  readonly durationTicks: number;
  readonly channel: number;
  readonly note: number;
  readonly velocity: number;
  readonly pitchBendCents: number;
  readonly timbreCc74: number;
  readonly pressure: number;

  constructor(
    startTick: number,
    durationTicks: number,
    channel: number,
    note: number,
    velocity: number,
    pitchBendCents = 0.0,
    timbreCc74 = 64,
    pressure = 0,
  ) {
    const st = validateTick("start_tick", startTick);
    const dur = validateTick("duration_ticks", durationTicks);
    if (dur === 0) {
      throw MidiEditError.invalidParameter(
        "duration_ticks",
        "note duration_ticks must be >= 1",
      );
    }
    const end = st + dur;
    if (end > MAX_TICK) {
      throw MidiEditError.limitExceeded("MAX_TICK", end, MAX_TICK);
    }
    const ch = validateChannel(channel);
    const n = validateData7("note", note);
    const v = validateData7("velocity", velocity);
    validateMidiNoteNat(BigInt(n), BigInt(v), BigInt(ch));
    const pbc = validateFiniteRange(
      "pitch_bend_cents",
      pitchBendCents,
      -MAX_PITCH_BEND_CENTS,
      MAX_PITCH_BEND_CENTS,
    );
    const cc74 = validateData7("timbre_cc74", timbreCc74);
    const pres = validateData7("pressure", pressure);

    this.startTick = st;
    this.durationTicks = dur;
    this.channel = ch;
    this.note = n;
    this.velocity = v;
    this.pitchBendCents = pbc;
    this.timbreCc74 = cc74;
    this.pressure = pres;
    validPianoRollNotes.add(this);
    Object.freeze(this);
  }

  /** Construct a standard 12-TET `PianoRollNote` (`pitchBendCents = 0`, `timbreCc74 = 64`, `pressure = 0`). */
  static new(
    startTick: number,
    durationTicks: number,
    channel: number,
    note: number,
    velocity: number,
  ): PianoRollNote {
    return new PianoRollNote(
      startTick,
      durationTicks,
      channel,
      note,
      velocity,
      0.0,
      64,
      0,
    );
  }

  /** Construct an expressive MPE `PianoRollNote`. */
  static withMpe(
    startTick: number,
    durationTicks: number,
    channel: number,
    note: number,
    velocity: number,
    pitchBendCents: number,
    timbreCc74: number,
    pressure: number,
  ): PianoRollNote {
    return new PianoRollNote(
      startTick,
      durationTicks,
      channel,
      note,
      velocity,
      pitchBendCents,
      timbreCc74,
      pressure,
    );
  }

  /** Construct a `PianoRollNote` from a plain record using single-snapshot reads (**CWE-1321**). */
  static fromRecord(record: unknown): PianoRollNote {
    const rec = assertPlainRecord(record, "note");
    const st = readOwnProp(rec, "startTick");
    const dur = readOwnProp(rec, "durationTicks");
    const ch = readOwnProp(rec, "channel");
    const n = readOwnProp(rec, "note");
    const vel = readOwnProp(rec, "velocity");
    const pbc = readOwnProp(rec, "pitchBendCents");
    const cc74 = readOwnProp(rec, "timbreCc74");
    const pres = readOwnProp(rec, "pressure");
    return new PianoRollNote(
      st as number,
      dur as number,
      ch as number,
      n as number,
      vel as number,
      pbc === undefined ? 0.0 : (pbc as number),
      cc74 === undefined ? 64 : (cc74 as number),
      pres === undefined ? 0 : (pres as number),
    );
  }

  /** Re-validate all fields and end-tick bound of `this`. */
  validate(): PianoRollNote {
    return PianoRollNote.withMpe(
      this.startTick,
      this.durationTicks,
      this.channel,
      this.note,
      this.velocity,
      this.pitchBendCents,
      this.timbreCc74,
      this.pressure,
    );
  }

  /** Return checked note-off tick (`startTick + durationTicks <= MAX_TICK`). */
  endTick(): number {
    const valid = this.validate();
    return validateTick("end_tick", valid.startTick + valid.durationTicks);
  }

  /** Convert `pitchBendCents` to 14-bit pitch bend `0..=16383`. */
  pitchBend14(bendRangeSemitones: number): number {
    const valid = this.validate();
    const br = validateBendRange(bendRangeSemitones, false);
    const maxCents = br * 100.0;
    if (Math.abs(valid.pitchBendCents) > maxCents) {
      throw MidiEditError.outOfBounds(
        "pitch_bend_cents exceeds MPE bend_range_semitones",
      );
    }
    return semitonesToPitchBend14(valid.pitchBendCents / 100.0, br);
  }
}

export function assertPianoRollNote(value: unknown): PianoRollNote {
  if (!(value instanceof PianoRollNote) || !validPianoRollNotes.has(value)) {
    throw MidiEditError.invalidParameter(
      "note",
      `expected PianoRollNote, got ${safeFormatValue(value)}`,
    );
  }
  return value.validate();
}

/** Validate a dense array of `PianoRollNote` upfront and charge `WorkBudget` per note. */
export function validateNoteSlice(
  notes: readonly PianoRollNote[],
  budget: WorkBudget,
): PianoRollNote[] {
  const b = assertWorkBudget(budget);
  const len = validatePlainArrayLength(notes, "notes", MAX_EVENTS, "MAX_EVENTS");
  b.checkAvailable(len);
  b.checkAllocItems(len, ELEMENT_BYTES_NOTE);
  const out: PianoRollNote[] = new Array(len);
  const arr = notes as readonly unknown[];
  for (let i = 0; i < len; i++) {
    b.charge(1);
    out[i] = assertPianoRollNote(readDenseElement(arr, i, "notes"));
  }
  return out;
}

interface TimedMsg {
  readonly tick: number;
  readonly prio: number;
  readonly seq: number;
  readonly msg: ChannelMessage;
}

/** Convert `PianoRollNote[]` into a validated SMF Type 0 `MidiFile`. */
export function notesToMidiFile(
  notes: readonly PianoRollNote[],
  ppqn: number,
  bpm: number,
  mpeBendRangeSemitones?: number,
  budget?: WorkBudget,
): MidiFile {
  const b = resolveWorkBudget(budget);
  const ppqnV = validatePpqn(ppqn);
  const bpmV = validateBpm(bpm);
  const usPerQuarter = bpmToUsPerQuarter(bpmV);
  const validNotes = validateNoteSlice(notes, b);

  const bendRange =
    mpeBendRangeSemitones === undefined
      ? DEFAULT_MPE_BEND_RANGE_SEMITONES
      : validateBendRange(mpeBendRangeSemitones, false);

  const setupCount = mpeBendRangeSemitones !== undefined ? 8 : 0;
  const maxMsgCount = validNotes.length * 5 + setupCount + 2;
  validateEventBudgetNat(0n, BigInt(maxMsgCount));

  b.reserveOutput(validNotes.length, ELEMENT_BYTES_NOTE, validNotes.length);
  const sortedNotes = validNotes.slice().sort((a, c) => {
    if (a.startTick !== c.startTick) return a.startTick - c.startTick;
    if (a.channel !== c.channel) return a.channel - c.channel;
    return a.note - c.note;
  });

  b.reserveOutput(maxMsgCount, ELEMENT_BYTES_TIMED_MSG, maxMsgCount);
  const timed: TimedMsg[] = [];
  let seq = 0;

  if (mpeBendRangeSemitones !== undefined) {
    const mpeCfg = MpeConfiguration.defaultLower15();
    if (mpeCfg.lower !== undefined) {
      const mcm = MpeConfiguration.encodeMcmMessages(mpeCfg.lower);
      for (let i = 0; i < mcm.length; i++) {
        timed.push({ tick: 0, prio: 0, seq: seq++, msg: mcm[i] });
      }
    }
    const rpnMsgs: readonly [number, number][] = [
      [101, 0],
      [100, 0],
      [6, bendRange],
      [101, 127],
      [100, 127],
    ];
    for (let i = 0; i < rpnMsgs.length; i++) {
      const [ctrl, val] = rpnMsgs[i];
      timed.push({
        tick: 0,
        prio: 0,
        seq: seq++,
        msg: ChannelMessage.controlChange(1, ctrl, val),
      });
    }
  }

  const lastBend = new Int32Array(16).fill(PITCH_BEND_CENTER);
  const lastCc74 = new Int32Array(16).fill(64);
  const lastPress = new Int32Array(16).fill(0);
  const emitAll = mpeBendRangeSemitones !== undefined;

  for (let i = 0; i < sortedNotes.length; i++) {
    const v = sortedNotes[i];
    const endTick = v.endTick();
    const ch = v.channel;
    const bend14 = v.pitchBend14(bendRange);
    if (emitAll || bend14 !== lastBend[ch]) {
      timed.push({
        tick: v.startTick,
        prio: 1,
        seq: seq++,
        msg: ChannelMessage.pitchBend(ch, bend14),
      });
      lastBend[ch] = bend14;
    }
    if (emitAll || v.timbreCc74 !== lastCc74[ch]) {
      timed.push({
        tick: v.startTick,
        prio: 2,
        seq: seq++,
        msg: ChannelMessage.controlChange(ch, 74, v.timbreCc74),
      });
      lastCc74[ch] = v.timbreCc74;
    }
    if (emitAll || v.pressure !== lastPress[ch]) {
      timed.push({
        tick: v.startTick,
        prio: 3,
        seq: seq++,
        msg: ChannelMessage.channelPressure(ch, v.pressure),
      });
      lastPress[ch] = v.pressure;
    }
    timed.push({
      tick: v.startTick,
      prio: 4,
      seq: seq++,
      msg: ChannelMessage.noteOn(ch, v.note, v.velocity),
    });
    timed.push({
      tick: endTick,
      prio: 0,
      seq: seq++,
      msg: ChannelMessage.noteOff(ch, v.note, 0),
    });
  }

  if (timed.length + 2 > MAX_EVENTS) {
    throw MidiEditError.limitExceeded(
      "MAX_EVENTS",
      timed.length + 2,
      MAX_EVENTS,
    );
  }

  timed.sort((a, c) => {
    if (a.tick !== c.tick) return a.tick - c.tick;
    if (a.prio !== c.prio) return a.prio - c.prio;
    return a.seq - c.seq;
  });
  b.reserveOutput(timed.length + 2, ELEMENT_BYTES_MIDI_EVENT, timed.length);

  const events: MidiEvent[] = [MidiEvent.setTempo(0, usPerQuarter)];
  let prevTick = 0;
  for (let i = 0; i < timed.length; i++) {
    const item = timed[i];
    const delta = item.tick - prevTick;
    if (delta > MAX_VLQ_VALUE) {
      throw MidiEditError.arithmeticOverflow(
        "SMF VLQ delta_ticks exceeds 28-bit VLQ max",
      );
    }
    events.push(MidiEvent.channel(delta, item.msg));
    prevTick = item.tick;
  }
  events.push(MidiEvent.endOfTrack(0));

  return new MidiFile(
    SmfFormat.SingleTrack,
    TimeDivision.ticksPerQuarter(ppqnV),
    [new MidiTrack(events)],
  );
}

interface ActiveNoteEntry {
  readonly startTick: number;
  readonly velocity: number;
  readonly cents: number;
  readonly cc74: number;
  pressure: number;
}

/** Extract `PianoRollNote[]` from a `MidiTrack` with MPE expression in `O(N)`. */
export function midiTrackToNotes(
  track: MidiTrack,
  bendRangeSemitones = DEFAULT_MPE_BEND_RANGE_SEMITONES,
  budget?: WorkBudget,
): PianoRollNote[] {
  const trk = assertMidiTrack(track);
  const br = validateBendRange(bendRangeSemitones, false);
  const b = resolveWorkBudget(budget);
  const events = trk.events;
  if (events.length > MAX_EVENTS) {
    throw MidiEditError.limitExceeded("MAX_EVENTS", events.length, MAX_EVENTS);
  }

  b.checkAvailable(events.length);
  b.reserveOutput(events.length, ELEMENT_BYTES_TIMED_MSG, events.length);

  const chBend = new Int32Array(16).fill(PITCH_BEND_CENTER);
  const chCc74 = new Int32Array(16).fill(64);
  const chPress = new Int32Array(16).fill(0);

  // Intrusive O(1) per-(channel, note) LIFO stacks (16 * 128 = 2048 slots)
  // and per-channel active doubly-linked list for ChannelPressure updates.
  const slotHead = new Int32Array(2048).fill(-1);
  const chActiveHead = new Int32Array(16).fill(-1);
  const active: ActiveNoteEntry[] = [];
  const prevInSlot: number[] = [];
  const chPrev: number[] = [];
  const chNext: number[] = [];
  const notes: PianoRollNote[] = [];

  let absTick = 0;
  for (let i = 0; i < events.length; i++) {
    const ev = events[i];
    absTick = validateTick("abs_tick", absTick + ev.deltaTicks);
    if (ev.kind !== "channel" || ev.channelMsg === undefined) {
      continue;
    }
    const msg = ev.channelMsg;
    if (msg.kind === "PitchBend") {
      chBend[msg.channel] = msg.value;
    } else if (msg.kind === "ControlChange") {
      if (msg.controller === 74) {
        chCc74[msg.channel] = msg.value;
      }
    } else if (msg.kind === "ChannelPressure") {
      chPress[msg.channel] = msg.pressure;
      let cur = chActiveHead[msg.channel];
      let steps = 0;
      while (cur !== -1 && steps < active.length) {
        b.charge(1);
        active[cur].pressure = msg.pressure;
        cur = chNext[cur];
        steps++;
      }
    } else if (msg.kind === "NoteOn" && msg.velocity > 0) {
      const millicents = mpePitchBendCentsX1000(chBend[msg.channel], br);
      const cents = millicents / 1000.0;
      const slot = msg.channel * 128 + msg.note;
      const idx = active.length;
      active.push({
        startTick: absTick,
        velocity: msg.velocity,
        cents,
        cc74: chCc74[msg.channel],
        pressure: chPress[msg.channel],
      });
      prevInSlot.push(slotHead[slot]);
      slotHead[slot] = idx;

      const oldHead = chActiveHead[msg.channel];
      chPrev.push(-1);
      chNext.push(oldHead);
      if (oldHead !== -1) {
        chPrev[oldHead] = idx;
      }
      chActiveHead[msg.channel] = idx;
    } else if (
      msg.kind === "NoteOff" ||
      (msg.kind === "NoteOn" && msg.velocity === 0)
    ) {
      const slot = msg.channel * 128 + msg.note;
      const idx = slotHead[slot];
      if (idx !== -1) {
        slotHead[slot] = prevInSlot[idx];
        const p = chPrev[idx];
        const n = chNext[idx];
        if (p !== -1) {
          chNext[p] = n;
        } else {
          chActiveHead[msg.channel] = n;
        }
        if (n !== -1) {
          chPrev[n] = p;
        }
        const entry = active[idx];
        const dur = Math.max(1, absTick - entry.startTick);
        notes.push(
          PianoRollNote.withMpe(
            entry.startTick,
            dur,
            msg.channel,
            msg.note,
            entry.velocity,
            entry.cents,
            entry.cc74,
            entry.pressure,
          ),
        );
      }
    }
  }

  notes.sort((a, c) => {
    if (a.startTick !== c.startTick) return a.startTick - c.startTick;
    if (a.channel !== c.channel) return a.channel - c.channel;
    return a.note - c.note;
  });
  return notes;
}
