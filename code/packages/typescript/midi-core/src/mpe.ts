/**
 * MIDI Polyphonic Expression (MPE) configuration, per-note state, and
 * microtonal glide helpers (DAW03).
 *
 * MPE partitions the 16 MIDI channels into a **Lower Zone** (master channel `0`
 * / MIDI 1, member channels `1..=memberCount`) and/or an **Upper Zone** (master
 * channel `15` / MIDI 16, member channels `(15 - memberCount)..=14`). Each
 * sounding note receives its own member channel so 14-bit pitch-bend, CC74
 * slide/timbre, and channel pressure evolve independently—essential for MPE
 * controllers and Indian *meend* / *gamaka* microtonal trajectories.
 */

import {
  DEFAULT_MPE_BEND_RANGE_SEMITONES,
  InvalidParameterError,
  LimitExceededError,
  MAX_EVENTS,
  MAX_MPE_BEND_RANGE_SEMITONES,
  MAX_VLQ_VALUE,
  PITCH_BEND_CENTER,
  PITCH_BEND_MAX,
  VlqOverflowError,
  flushSubnormal,
  readOwn,
  requireFiniteFloat,
  requireSafeIntInRange,
  safeFormatValue,
} from "./error.js";
import { ChannelMessage, MidiEvent, MidiEventKind, validateChannel } from "./midi.js";

/** MPE zone side (Lower starts at MIDI channel 1 / index 0; Upper at MIDI channel 16 / index 15). */
export enum MpeZoneKind {
  /** Lower Zone: Master channel 0, member channels `1..=memberChannels`. */
  Lower = "Lower",
  /** Upper Zone: Master channel 15, member channels `(15 - memberChannels)..=14`. */
  Upper = "Upper",
}

/** Validate an MPE pitch-bend range in semitones (`0..=96`). */
export function validateBendRange(semitones: number): number {
  return requireSafeIntInRange(
    "bend_range_semitones",
    semitones,
    0,
    MAX_MPE_BEND_RANGE_SEMITONES
  );
}

/** Configuration for one MPE Zone (Lower or Upper). */
export class MpeZoneConfig {
  /** Which side of the MIDI channel space this zone occupies. */
  readonly kind: MpeZoneKind;
  /** Number of member channels allocated to this zone (`0..=15`; `0` disables the zone). */
  readonly memberChannels: number;
  /** Per-note member channel pitch-bend range in semitones (`0..=96`, default `48`). */
  readonly memberPitchBendRangeSemitones: number;
  /** Zone master channel pitch-bend range in semitones (`0..=96`, default `2`). */
  readonly masterPitchBendRangeSemitones: number;

  constructor(
    kind: MpeZoneKind,
    memberChannels: number,
    memberPitchBendRangeSemitones: number = DEFAULT_MPE_BEND_RANGE_SEMITONES,
    masterPitchBendRangeSemitones: number = 2
  ) {
    if (kind !== MpeZoneKind.Lower && kind !== MpeZoneKind.Upper) {
      throw new InvalidParameterError(
        "kind",
        `MPE zone kind must be Lower or Upper, got ${safeFormatValue(kind)}`
      );
    }
    const members = requireSafeIntInRange("member_channels", memberChannels, 0, 15);
    const memberRange = validateBendRange(memberPitchBendRangeSemitones);
    const masterRange = validateBendRange(masterPitchBendRangeSemitones);
    this.kind = kind;
    this.memberChannels = members;
    this.memberPitchBendRangeSemitones = memberRange;
    this.masterPitchBendRangeSemitones = masterRange;
    Object.freeze(this);
  }

  /** Construct a zone with default MPE pitch-bend ranges (`±48` member, `±2` master). */
  static create(kind: MpeZoneKind, memberChannels: number): MpeZoneConfig {
    return new MpeZoneConfig(kind, memberChannels);
  }

  /** Return a new `MpeZoneConfig` with custom member and master pitch-bend ranges (`0..=96`). */
  withBendRanges(memberSemitones: number, masterSemitones: number): MpeZoneConfig {
    return new MpeZoneConfig(
      this.kind,
      this.memberChannels,
      memberSemitones,
      masterSemitones
    );
  }

  /** Return the 0-based master channel (`0` for Lower, `15` for Upper). */
  masterChannel(): number {
    return this.kind === MpeZoneKind.Lower ? 0 : 15;
  }

  /** Return `true` if 0-based `channel` is an active member channel of this zone. */
  containsMember(channel: number): boolean {
    if (
      this.memberChannels === 0 ||
      typeof channel !== "number" ||
      !Number.isSafeInteger(channel) ||
      channel < 0 ||
      channel > 15
    ) {
      return false;
    }
    if (this.kind === MpeZoneKind.Lower) {
      return channel >= 1 && channel <= this.memberChannels;
    }
    const low = 15 - this.memberChannels;
    return channel >= low && channel <= 14;
  }
}

function snapshotZone(
  field: "lower" | "upper",
  expectedKind: MpeZoneKind,
  zone: unknown
): MpeZoneConfig | null {
  if (zone === null || zone === undefined) {
    return null;
  }
  if (typeof zone !== "object") {
    throw new InvalidParameterError(field, `${field} zone must be an MpeZoneConfig or null`);
  }
  if (readOwn(zone, "kind") !== expectedKind) {
    throw new InvalidParameterError(
      field,
      `${field} zone must have MpeZoneKind.${expectedKind}`
    );
  }
  const copy = new MpeZoneConfig(
    expectedKind,
    readOwn(zone, "memberChannels") as number,
    readOwn(zone, "memberPitchBendRangeSemitones") as number,
    readOwn(zone, "masterPitchBendRangeSemitones") as number
  );
  return copy.memberChannels > 0 ? copy : null;
}

/** Dual-zone MPE configuration ensuring Lower and Upper zones never overlap. */
export class MpeConfiguration {
  /** Optional Lower Zone (master channel 0). */
  readonly lower: MpeZoneConfig | null;
  /** Optional Upper Zone (master channel 15). */
  readonly upper: MpeZoneConfig | null;

  constructor(lower: MpeZoneConfig | null = null, upper: MpeZoneConfig | null = null) {
    const cleanLower = snapshotZone("lower", MpeZoneKind.Lower, lower);
    const cleanUpper = snapshotZone("upper", MpeZoneKind.Upper, upper);
    const lCount = cleanLower ? cleanLower.memberChannels : 0;
    const uCount = cleanUpper ? cleanUpper.memberChannels : 0;
    if (lCount > 0 && uCount > 0 && lCount + uCount > 14) {
      throw new InvalidParameterError(
        "mpe_zones",
        `overlapping MPE zones: lower (${lCount}) + upper (${uCount}) exceeds 14 shared channels`
      );
    }
    this.lower = cleanLower;
    this.upper = cleanUpper;
    Object.freeze(this);
  }

  /** Construct and validate a non-overlapping `MpeConfiguration`. */
  static create(
    lower: MpeZoneConfig | null = null,
    upper: MpeZoneConfig | null = null
  ): MpeConfiguration {
    return new MpeConfiguration(lower, upper);
  }

  /** Standard single-zone MPE Lower configuration with 15 member channels (`ch 1..=15`). */
  static defaultLower15(): MpeConfiguration {
    return new MpeConfiguration(MpeZoneConfig.create(MpeZoneKind.Lower, 15), null);
  }

  /** Look up the effective pitch-bend range (in semitones) for 0-based `channel`. */
  bendRangeForChannel(channel: number): number {
    const ch = validateChannel(channel);
    if (this.lower !== null) {
      if (ch === 0) {
        return this.lower.masterPitchBendRangeSemitones;
      }
      if (this.lower.containsMember(ch)) {
        return this.lower.memberPitchBendRangeSemitones;
      }
    }
    if (this.upper !== null) {
      if (ch === 15) {
        return this.upper.masterPitchBendRangeSemitones;
      }
      if (this.upper.containsMember(ch)) {
        return this.upper.memberPitchBendRangeSemitones;
      }
    }
    return 2;
  }

  /** Encode an MPE Configuration Message (`RPN 0x0006`) sequence for a zone. */
  static encodeMcmMessages(zone: MpeZoneConfig): ChannelMessage[] {
    if (zone === null || zone === undefined || typeof zone !== "object") {
      throw new InvalidParameterError("zone", "zone must be an MpeZoneConfig");
    }
    const kind = readOwn(zone, "kind");
    if (kind !== MpeZoneKind.Lower && kind !== MpeZoneKind.Upper) {
      throw new InvalidParameterError("kind", `invalid zone kind: ${safeFormatValue(kind)}`);
    }
    const validated = new MpeZoneConfig(
      kind,
      readOwn(zone, "memberChannels") as number,
      readOwn(zone, "memberPitchBendRangeSemitones") as number,
      readOwn(zone, "masterPitchBendRangeSemitones") as number
    );
    const ch = validated.masterChannel();
    return [
      ChannelMessage.controlChange(ch, 101, 0),
      ChannelMessage.controlChange(ch, 100, 6),
      ChannelMessage.controlChange(ch, 6, validated.memberChannels),
    ];
  }
}

/** Validated MPE pitch-bend offset in millicents (`1/1000` cent). */
export interface Millicents {
  /** Signed offset in millicents (`100_000` per semitone). */
  readonly centsX1000: number;
}

/**
 * Exact integer conversion from 14-bit pitch-bend to millicents (`1/1000` cent,
 * i.e., `100_000` per semitone).
 *
 * Computes `trunc(((bend14 - 8192) * bendRangeSemitones * 100_000) / 8192)`.
 * Because `|centered| <= 8192` and `bendRangeSemitones <= 96`, the intermediate
 * product is at most `78_643_200_000` (well within IEEE-754 53-bit safe
 * integer range), giving exact parity with Rust `i64` truncating division.
 * Rejects `bend14 > 16_383` or `bendRangeSemitones > 96` (CWE-20).
 */
export function mpePitchBendCentsX1000(
  bend14: number,
  bendRangeSemitones: number
): number {
  const b = requireSafeIntInRange("bend_14", bend14, 0, PITCH_BEND_MAX);
  const range = validateBendRange(bendRangeSemitones);
  const centered = b - PITCH_BEND_CENTER;
  const scaled = centered * range * 100_000;
  const result = Math.trunc(scaled / PITCH_BEND_CENTER);
  return result === 0 ? 0 : result;
}

/** Checked wrapper returning a frozen `Millicents` record for Warrant composite binding. */
export function mpePitchBendMillicents(
  bend14: number,
  bendRangeSemitones: number
): Millicents {
  return Object.freeze({
    centsX1000: mpePitchBendCentsX1000(bend14, bendRangeSemitones),
  });
}

/** Convert a 14-bit pitch-bend value and semitone range into a finite `number` semitone offset. */
export function mpePitchBendSemitones(
  bend14: number,
  bendRangeSemitones: number
): number {
  const millicents = mpePitchBendCentsX1000(bend14, bendRangeSemitones);
  const semis = millicents / 100_000;
  return semis === 0 ? 0 : semis;
}

/**
 * Convert MIDI note (`0..=127`), 14-bit pitch-bend (`0..=16383`), bend range
 * (`0..=96`), and finite positive `a4Hz` reference tuning into a finite
 * frequency in Hertz.
 */
export function mpeNoteFrequencyHz(
  note: number,
  bend14: number,
  bendRangeSemitones: number,
  a4Hz: number
): number {
  const n = requireSafeIntInRange("note", note, 0, 127);
  const rawA4 = requireFiniteFloat("a4_hz", a4Hz);
  if (rawA4 <= 0 || rawA4 > 100_000) {
    throw new InvalidParameterError(
      "a4_hz",
      `reference frequency a4_hz must be finite in (0, 100000], got ${rawA4}`
    );
  }
  const cleanA4 = flushSubnormal(rawA4);
  if (cleanA4 <= 0) {
    throw new InvalidParameterError(
      "a4_hz",
      `reference frequency a4_hz below subnormal FTZ threshold, got ${rawA4}`
    );
  }
  const bendSemis = mpePitchBendSemitones(bend14, bendRangeSemitones);
  const totalSemitones = n - 69 + bendSemis;
  const freq = cleanA4 * Math.pow(2.0, totalSemitones / 12.0);
  if (!Number.isFinite(freq) || freq <= 0) {
    throw new InvalidParameterError(
      "frequency",
      "computed MPE note frequency was non-finite"
    );
  }
  return freq;
}

/** Quantize a finite semitone offset into a clamped 14-bit MIDI pitch-bend value (`0..=16383`). */
export function semitonesToPitchBend14(
  semitonesOffset: number,
  bendRangeSemitones: number
): number {
  const rawOffset = requireFiniteFloat("semitones_offset", semitonesOffset);
  const offset = flushSubnormal(rawOffset);
  const range = requireSafeIntInRange(
    "bend_range_semitones",
    bendRangeSemitones,
    1,
    MAX_MPE_BEND_RANGE_SEMITONES
  );
  const ratio = offset / range;
  const norm = ratio < -1.0 ? -1.0 : ratio > 1.0 ? 1.0 : ratio;
  const raw = Math.round(PITCH_BEND_CENTER + norm * PITCH_BEND_CENTER);
  if (raw <= 0) {
    return 0;
  }
  if (raw >= PITCH_BEND_MAX) {
    return PITCH_BEND_MAX;
  }
  return raw;
}

/**
 * Generate a discrete MPE pitch-bend trajectory between two semitone offsets
 * for Indian *meend* / *gamaka* slides.
 */
export function encodeMeendGlide(
  channel: number,
  startSemitones: number,
  endSemitones: number,
  bendRangeSemitones: number,
  steps: number,
  stepDeltaTicks: number
): MidiEvent[] {
  const ch = validateChannel(channel);
  const start = flushSubnormal(requireFiniteFloat("start_semitones", startSemitones));
  const end = flushSubnormal(requireFiniteFloat("end_semitones", endSemitones));
  if (typeof steps !== "number" || !Number.isSafeInteger(steps) || steps <= 0) {
    throw new InvalidParameterError(
      "steps",
      steps === 0 ? "steps must be >= 1" : `steps must be a positive safe integer, got ${safeFormatValue(steps)}`
    );
  }
  if (steps > MAX_EVENTS) {
    throw new LimitExceededError("MAX_EVENTS", steps, MAX_EVENTS);
  }
  if (
    typeof stepDeltaTicks !== "number" ||
    !Number.isSafeInteger(stepDeltaTicks) ||
    stepDeltaTicks < 0
  ) {
    throw new InvalidParameterError(
      "step_delta_ticks",
      `step_delta_ticks must be a non-negative safe integer, got ${safeFormatValue(stepDeltaTicks)}`
    );
  }
  if (stepDeltaTicks > MAX_VLQ_VALUE) {
    throw new VlqOverflowError(stepDeltaTicks);
  }
  // Validate bendRangeSemitones upfront before allocating the event vector.
  semitonesToPitchBend14(start, bendRangeSemitones);

  const events: MidiEvent[] = [];
  const denom = steps <= 1 ? 1.0 : steps - 1;
  for (let i = 0; i < steps; i++) {
    let offset: number;
    if (steps === 1 || i + 1 === steps) {
      offset = end;
    } else if (i === 0) {
      offset = start;
    } else {
      const t = i / denom;
      const span = end - start;
      if (Number.isFinite(span)) {
        offset = start + span * t;
      } else {
        offset = (1.0 - t) * start + t * end;
      }
    }
    const bend14 = semitonesToPitchBend14(offset, bendRangeSemitones);
    const delta = i === 0 ? 0 : stepDeltaTicks;
    events.push(
      new MidiEvent(
        delta,
        MidiEventKind.channel(ChannelMessage.pitchBend(ch, bend14))
      )
    );
  }
  return events;
}

/** Per-channel expressive state tracked by `MpeProcessor`. */
export interface MpeMemberState {
  /** 0-based MIDI channel (`0..=15`). */
  readonly channel: number;
  /** Whether a note is currently sounding on this channel. */
  readonly active: boolean;
  /** Active (or most recent) MIDI note number (`0..=127`). */
  readonly note: number;
  /** Active NoteOn velocity (`0..=127`). */
  readonly velocity: number;
  /** Current 14-bit pitch bend (`0..=16383`, default `8192`). */
  readonly pitchBend14: number;
  /** Current CC74 slide / timbre value (`0..=127`, default `64`). */
  readonly slideCc74: number;
  /** Current channel pressure / aftertouch (`0..=127`, default `0`). */
  readonly pressure: number;
}

interface MutableMemberState {
  readonly channel: number;
  active: boolean;
  note: number;
  velocity: number;
  pitchBend14: number;
  slideCc74: number;
  pressure: number;
  rpnMsb: number;
  rpnLsb: number;
}

function freezeMemberState(st: MutableMemberState): MpeMemberState {
  return Object.freeze({
    channel: st.channel,
    active: st.active,
    note: st.note,
    velocity: st.velocity,
    pitchBend14: st.pitchBend14,
    slideCc74: st.slideCc74,
    pressure: st.pressure,
  });
}

/**
 * Stateful MIDI 1.0 + MPE expression processor tracking zone configuration,
 * per-channel RPN state, and per-note pitch-bend, CC74 slide, and pressure.
 */
export class MpeProcessor {
  #config: MpeConfiguration;
  readonly #channels: MutableMemberState[];

  constructor(config: MpeConfiguration = new MpeConfiguration()) {
    if (config === null || config === undefined || typeof config !== "object") {
      throw new InvalidParameterError("config", "config must be an MpeConfiguration");
    }
    this.#config = new MpeConfiguration(
      readOwn(config, "lower") as MpeZoneConfig | null,
      readOwn(config, "upper") as MpeZoneConfig | null
    );
    this.#channels = [];
    for (let idx = 0; idx < 16; idx++) {
      this.#channels.push({
        channel: idx,
        active: false,
        note: 0,
        velocity: 0,
        pitchBend14: PITCH_BEND_CENTER,
        slideCc74: 64,
        pressure: 0,
        rpnMsb: 127,
        rpnLsb: 127,
      });
    }
    Object.freeze(this);
  }

  /** Return the current `MpeConfiguration`. */
  config(): MpeConfiguration {
    return this.#config;
  }

  /** Return a frozen snapshot of the expressive state for 0-based `channel` (`0..=15`). */
  channelState(channel: number): MpeMemberState {
    const ch = validateChannel(channel);
    return freezeMemberState(this.#channels[ch]);
  }

  /** Return frozen snapshots of all active MPE channel states. */
  activeChannels(): MpeMemberState[] {
    const active: MpeMemberState[] = [];
    for (let i = 0; i < 16; i++) {
      if (this.#channels[i].active) {
        active.push(freezeMemberState(this.#channels[i]));
      }
    }
    return active;
  }

  /** Process a validated `ChannelMessage`, updating MPE zones and per-channel expression atomically. */
  processMessage(msg: ChannelMessage): void {
    const validated = ChannelMessage.validate(msg);
    const ch = validated.channel;
    const slot = this.#channels[ch];

    switch (validated.kind) {
      case "NoteOn":
        if (validated.velocity === 0) {
          slot.active = false;
          slot.velocity = 0;
        } else {
          slot.active = true;
          slot.note = validated.note;
          slot.velocity = validated.velocity;
        }
        break;
      case "NoteOff":
        slot.active = false;
        slot.velocity = 0;
        break;
      case "PitchBend":
        slot.pitchBend14 = validated.value;
        break;
      case "ChannelPressure":
        slot.pressure = validated.pressure;
        break;
      case "ControlChange":
        switch (validated.controller) {
          case 74:
            slot.slideCc74 = validated.value;
            break;
          case 98:
          case 99:
            // NRPN selection clears active RPN so subsequent Data Entry (CC 6)
            // cannot mutate MPE configuration or pitch-bend sensitivity.
            slot.rpnMsb = 127;
            slot.rpnLsb = 127;
            break;
          case 101:
            slot.rpnMsb = validated.value;
            break;
          case 100:
            slot.rpnLsb = validated.value;
            break;
          case 6:
            this.#applyRpnDataMsb(ch, validated.value);
            break;
          case 123:
            slot.active = false;
            break;
          default:
            break;
        }
        break;
      case "PolyAftertouch":
      case "ProgramChange":
        break;
    }
  }

  #applyRpnDataMsb(channel: number, value: number): void {
    const slot = this.#channels[channel];
    const msb = slot.rpnMsb;
    const lsb = slot.rpnLsb;
    if (msb === 0 && lsb === 6) {
      // RPN 0x0006: MPE Configuration Message on master channel 0 or 15
      if (channel === 0) {
        const nextLower =
          value === 0 ? null : MpeZoneConfig.create(MpeZoneKind.Lower, Math.min(value, 15));
        let nextUpper = this.#config.upper;
        if (nextLower !== null && nextUpper !== null) {
          if (nextLower.memberChannels + nextUpper.memberChannels > 14) {
            const avail = Math.max(0, 14 - nextLower.memberChannels);
            nextUpper =
              avail === 0
                ? null
                : new MpeZoneConfig(
                    MpeZoneKind.Upper,
                    avail,
                    nextUpper.memberPitchBendRangeSemitones,
                    nextUpper.masterPitchBendRangeSemitones
                  );
          }
        }
        this.#config = new MpeConfiguration(nextLower, nextUpper);
      } else if (channel === 15) {
        const nextUpper =
          value === 0 ? null : MpeZoneConfig.create(MpeZoneKind.Upper, Math.min(value, 15));
        let nextLower = this.#config.lower;
        if (nextLower !== null && nextUpper !== null) {
          if (nextLower.memberChannels + nextUpper.memberChannels > 14) {
            const avail = Math.max(0, 14 - nextUpper.memberChannels);
            nextLower =
              avail === 0
                ? null
                : new MpeZoneConfig(
                    MpeZoneKind.Lower,
                    avail,
                    nextLower.memberPitchBendRangeSemitones,
                    nextLower.masterPitchBendRangeSemitones
                  );
          }
        }
        this.#config = new MpeConfiguration(nextLower, nextUpper);
      }
    } else if (msb === 0 && lsb === 0) {
      // RPN 0x0000: Pitch Bend Sensitivity (semitones)
      const clamped = Math.min(value, MAX_MPE_BEND_RANGE_SEMITONES);
      let nextLower = this.#config.lower;
      let nextUpper = this.#config.upper;
      if (nextLower !== null) {
        if (channel === 0) {
          nextLower = new MpeZoneConfig(
            MpeZoneKind.Lower,
            nextLower.memberChannels,
            nextLower.memberPitchBendRangeSemitones,
            clamped
          );
        } else if (nextLower.containsMember(channel)) {
          nextLower = new MpeZoneConfig(
            MpeZoneKind.Lower,
            nextLower.memberChannels,
            clamped,
            nextLower.masterPitchBendRangeSemitones
          );
        }
      }
      if (nextUpper !== null) {
        if (channel === 15) {
          nextUpper = new MpeZoneConfig(
            MpeZoneKind.Upper,
            nextUpper.memberChannels,
            nextUpper.memberPitchBendRangeSemitones,
            clamped
          );
        } else if (nextUpper.containsMember(channel)) {
          nextUpper = new MpeZoneConfig(
            MpeZoneKind.Upper,
            nextUpper.memberChannels,
            clamped,
            nextUpper.masterPitchBendRangeSemitones
          );
        }
      }
      this.#config = new MpeConfiguration(nextLower, nextUpper);
    }
  }
}
