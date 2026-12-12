/**
 * Non-destructive clip sources, piano-roll MIDI/MPE note events, and clip
 * placement operations (`DAW04`).
 *
 * ## Non-Destructive Editing Architecture
 *
 * Source buffers (`ClipSource`: `MidiClip`, `AudioClip`, `AutomationClip`) are
 * immutable once registered in a timeline. Track arrangements hold
 * `ClipInstance` descriptors that reference a `sourceId` together with
 * timeline placement (`timelineStartTick`, `timelineDurationTicks`), source
 * start offset (`sourceOffsetTicks`), and optional clip-level loop window
 * (`loopEnabled`, `loopStartTick`, `loopLengthTicks`):
 *
 * ```text
 * Source Buffer (immutable, length = L):
 *   [0 ............................................................ L)
 *    |<--- loopStart --->|<------ loopLength ------->|
 *
 * ClipInstance (timelineStart, timelineDuration, sourceOffset):
 *   split / trim / slip only update ClipInstance metadata;
 *   the underlying ClipSource buffer is NEVER mutated.
 * ```
 */

import {
  isPlainRecord,
  readOwnIndex,
  readOwnProp,
  registerAutomationClipInternal,
  registerMidiClipEvents,
} from "./_internal.js";
import {
  ArithmeticOverflowError,
  InvalidParameterError,
  LimitExceededError,
  MAX_AUDIO_SAMPLES,
  MAX_CLIP_GAIN,
  MAX_EVENTS_PER_CLIP,
  MAX_PITCH_BEND_CENTS,
  OverlapError,
  checkedAddU64,
  safeFormatValue,
  validateBoolean,
  validateFiniteRange,
  validateFloat64Array,
  validatePositiveU64,
  validateSafeIntRange,
  validateSampleRate,
  validateU64,
} from "./errors.js";

/**
 * Piano-roll MIDI / MPE note event with per-note continuous expression.
 *
 * Enforces:
 * - `durationTicks >= 1n` (zero-duration guard),
 * - `startTick + durationTicks <= U64_MAX` (overflow guard),
 * - `channel in 0..=15`, `note in 0..=127`, `velocity in 0..=127`,
 * - `pitchBendCents in [-9600.0, 9600.0]`, `timbre in [0.0, 1.0]`,
 *   `pressure in [0.0, 1.0]`, with raw bounds checked before FTZ canonicalization.
 */
export class NoteEvent {
  readonly startTick: bigint;
  readonly durationTicks: bigint;
  readonly channel: number;
  readonly note: number;
  readonly velocity: number;
  readonly pitchBendCents: number;
  readonly timbre: number;
  readonly pressure: number;

  constructor(
    startTick: bigint,
    durationTicks: bigint,
    channel: number,
    note: number,
    velocity: number,
    pitchBendCents: number = 0.0,
    timbre: number = 0.0,
    pressure: number = 0.0,
  ) {
    const validStart = validateU64("start_tick", startTick);
    const validDur = validatePositiveU64("duration_ticks", durationTicks);
    checkedAddU64(validStart, validDur, "NoteEvent::endTick");

    const validChannel = validateSafeIntRange("channel", channel, 0, 15);
    const validNote = validateSafeIntRange("note", note, 0, 127);
    const validVelocity = validateSafeIntRange("velocity", velocity, 0, 127);
    const validBend = validateFiniteRange(
      "pitch_bend_cents",
      pitchBendCents,
      -MAX_PITCH_BEND_CENTS,
      MAX_PITCH_BEND_CENTS,
    );
    const validTimbre = validateFiniteRange("timbre", timbre, 0.0, 1.0);
    const validPressure = validateFiniteRange("pressure", pressure, 0.0, 1.0);

    this.startTick = validStart;
    this.durationTicks = validDur;
    this.channel = validChannel;
    this.note = validNote;
    this.velocity = validVelocity;
    this.pitchBendCents = validBend;
    this.timbre = validTimbre;
    this.pressure = validPressure;
    Object.freeze(this);
  }

  /** Validate and construct a `NoteEvent` from an untrusted value. */
  static from(raw: unknown): NoteEvent {
    if (!isPlainRecord(raw)) {
      throw new InvalidParameterError(
        "event",
        `NoteEvent must be an object, got ${safeFormatValue(raw)}`,
      );
    }
    return new NoteEvent(
      readOwnProp(raw, "startTick") as bigint,
      readOwnProp(raw, "durationTicks") as bigint,
      readOwnProp(raw, "channel") as number,
      readOwnProp(raw, "note") as number,
      readOwnProp(raw, "velocity") as number,
      readOwnProp(raw, "pitchBendCents") as number,
      readOwnProp(raw, "timbre") as number,
      readOwnProp(raw, "pressure") as number,
    );
  }

  /** Exclusive end tick (`startTick + durationTicks`), checked against `u64` overflow. */
  endTick(): bigint {
    return checkedAddU64(this.startTick, this.durationTicks, "NoteEvent::endTick");
  }

  /** Return a fresh immutable copy of this `NoteEvent`. */
  clone(): NoteEvent {
    return new NoteEvent(
      this.startTick,
      this.durationTicks,
      this.channel,
      this.note,
      this.velocity,
      this.pitchBendCents,
      this.timbre,
      this.pressure,
    );
  }
}

function compareNoteEvents(a: NoteEvent, b: NoteEvent): number {
  if (a.startTick < b.startTick) return -1;
  if (a.startTick > b.startTick) return 1;
  if (a.channel !== b.channel) return a.channel - b.channel;
  return a.note - b.note;
}

/**
 * Validated, sorted, overlap-free piano-roll MIDI/MPE clip.
 *
 * Rejects:
 * - `lengthTicks == 0n`,
 * - `events.length > MAX_EVENTS_PER_CLIP`,
 * - any note extending past `lengthTicks`,
 * - any overlapping notes on the same `(channel, note)` pair.
 */
export class MidiClip {
  readonly #lengthTicks: bigint;
  readonly #events: NoteEvent[];

  constructor(lengthTicks: bigint, events: readonly NoteEvent[]) {
    const validLen = validatePositiveU64("length_ticks", lengthTicks);
    if (!Array.isArray(events)) {
      throw new InvalidParameterError(
        "events",
        `events must be an Array, got ${safeFormatValue(events)}`,
      );
    }
    if (events.length > MAX_EVENTS_PER_CLIP) {
      throw new LimitExceededError(
        "MAX_EVENTS_PER_CLIP",
        events.length,
        MAX_EVENTS_PER_CLIP,
      );
    }

    const validated: NoteEvent[] = [];
    for (let i = 0; i < events.length; i++) {
      const clean = NoteEvent.from(readOwnIndex(events, i));
      const end = clean.endTick();
      if (end > validLen) {
        throw new InvalidParameterError(
          "events",
          `note ends at tick ${end.toString()} past clip length ${validLen.toString()}`,
        );
      }
      validated.push(clean);
    }

    validated.sort(compareNoteEvents);

    // O(N) same-(channel, note) overlap detection using a Map (CWE-1321 immune).
    const activeEnd = new Map<number, bigint>();
    for (let i = 0; i < validated.length; i++) {
      const ev = validated[i];
      const slot = ev.channel * 128 + ev.note;
      const prevEnd = activeEnd.get(slot);
      if (prevEnd !== undefined && ev.startTick < prevEnd) {
        throw new OverlapError("MidiClip same-(channel, note) notes");
      }
      activeEnd.set(slot, ev.endTick());
    }

    this.#lengthTicks = validLen;
    this.#events = validated;
    registerMidiClipEvents(this, this.#events);
    Object.freeze(this);
  }

  /** Clip length in ticks (`>= 1n`). */
  get lengthTicks(): bigint {
    return this.#lengthTicks;
  }

  /** Number of notes in this clip. */
  get eventCount(): number {
    return this.#events.length;
  }

  /** Defensive copy of sorted, non-overlapping piano-roll events. */
  events(): NoteEvent[] {
    const out: NoteEvent[] = new Array(this.#events.length);
    for (let i = 0; i < this.#events.length; i++) {
      out[i] = this.#events[i].clone();
    }
    return out;
  }

  /**
   * Transactionally add a note to the clip, checking capacity, bounds, and
   * same-`(channel, note)` overlap before mutating `this`.
   */
  addNote(event: NoteEvent): void {
    if (this.#events.length >= MAX_EVENTS_PER_CLIP) {
      throw new LimitExceededError(
        "MAX_EVENTS_PER_CLIP",
        this.#events.length + 1,
        MAX_EVENTS_PER_CLIP,
      );
    }
    const clean = NoteEvent.from(event);
    const newEnd = clean.endTick();
    if (newEnd > this.#lengthTicks) {
      throw new InvalidParameterError(
        "event",
        `note ends at tick ${newEnd.toString()} past clip length ${this.#lengthTicks.toString()}`,
      );
    }
    for (let i = 0; i < this.#events.length; i++) {
      const existing = this.#events[i];
      if (existing.channel === clean.channel && existing.note === clean.note) {
        const existingEnd = existing.endTick();
        if (clean.startTick < existingEnd && existing.startTick < newEnd) {
          throw new OverlapError("MidiClip::addNote same-(channel, note)");
        }
      }
    }

    // Binary search insertion position preserving (startTick, channel, note) order.
    let lo = 0;
    let hi = this.#events.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (compareNoteEvents(this.#events[mid], clean) <= 0) {
        lo = mid + 1;
      } else {
        hi = mid;
      }
    }
    this.#events.splice(lo, 0, clean);
  }

  /** Deep-copy this `MidiClip`. */
  clone(): MidiClip {
    return new MidiClip(this.#lengthTicks, this.#events);
  }
}

/**
 * Immutable audio source clip holding a defensively copied `Float64Array`
 * interleaved sample buffer and validated metadata.
 *
 * Enforces:
 * - `samples instanceof Float64Array` (rejects `null`, `undefined`, plain
 *   arrays, `DataView`, and other typed views),
 * - `samples.length` divisible by `channels`, `1 <= samples.length <= MAX_AUDIO_SAMPLES`,
 * - finite floats canonicalized against `-0.0` and subnormals,
 * - `sampleRateHz in [8000.0, 384000.0]`, `channels in 1..=8`.
 */
export class AudioClip {
  readonly #lengthTicks: bigint;
  readonly #samples: Float64Array;
  readonly #sourceFrames: bigint;
  readonly #sampleRateHz: number;
  readonly #channels: number;

  constructor(
    lengthTicks: bigint,
    samples: Float64Array,
    sampleRateHz: number,
    channels: number,
  ) {
    const validLen = validatePositiveU64("length_ticks", lengthTicks);
    const validChannels = validateSafeIntRange("channels", channels, 1, 8);
    const validSr = validateSampleRate(sampleRateHz);
    const copy = validateFloat64Array(samples, "samples", MAX_AUDIO_SAMPLES);
    if (copy.length % validChannels !== 0) {
      throw new InvalidParameterError(
        "samples",
        `sample length ${copy.length} is not divisible by channels (${validChannels})`,
      );
    }

    this.#lengthTicks = validLen;
    this.#samples = copy;
    this.#sourceFrames = BigInt(copy.length / validChannels);
    this.#sampleRateHz = validSr;
    this.#channels = validChannels;
    Object.freeze(this);
  }

  /**
   * Construct a silent (zero-filled `Float64Array`) `AudioClip` with `sourceFrames`
   * frames, bounded by `MAX_AUDIO_SAMPLES` before allocation (CWE-400).
   */
  static silence(
    lengthTicks: bigint,
    sourceFrames: bigint,
    sampleRateHz: number,
    channels: number,
  ): AudioClip {
    const validLen = validatePositiveU64("length_ticks", lengthTicks);
    const validFrames = validatePositiveU64("source_frames", sourceFrames);
    const validChannels = validateSafeIntRange("channels", channels, 1, 8);
    const validSr = validateSampleRate(sampleRateHz);
    const totalSamples = validFrames * BigInt(validChannels);
    if (totalSamples > BigInt(MAX_AUDIO_SAMPLES)) {
      throw new LimitExceededError(
        "MAX_AUDIO_SAMPLES",
        Number(totalSamples > BigInt(Number.MAX_SAFE_INTEGER) ? Number.MAX_SAFE_INTEGER : totalSamples),
        MAX_AUDIO_SAMPLES,
      );
    }
    const buf = new Float64Array(Number(totalSamples));
    return new AudioClip(validLen, buf, validSr, validChannels);
  }

  /** Musical duration of the audio source in ticks (`>= 1n`). */
  get lengthTicks(): bigint {
    return this.#lengthTicks;
  }

  /** Total frames in the underlying immutable audio buffer (`>= 1n`). */
  get sourceFrames(): bigint {
    return this.#sourceFrames;
  }

  /** Source sample rate in Hertz (`[8000.0, 384000.0]`). */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Source channel count (`1..=8`). */
  get channels(): number {
    return this.#channels;
  }

  /** Defensive copy of the interleaved `Float64Array` audio buffer. */
  samples(): Float64Array {
    return new Float64Array(this.#samples);
  }

  /** Deep-copy this `AudioClip`. */
  clone(): AudioClip {
    return new AudioClip(
      this.#lengthTicks,
      this.#samples,
      this.#sampleRateHz,
      this.#channels,
    );
  }
}

/** Normalized automation breakpoint (`value in [0.0, 1.0]`). */
export class AutomationPoint {
  readonly tick: bigint;
  readonly value: number;

  constructor(tick: bigint, value: number) {
    this.tick = validateU64("tick", tick);
    this.value = validateFiniteRange("value", value, 0.0, 1.0);
    Object.freeze(this);
  }

  /** Validate and construct an `AutomationPoint` from an untrusted value. */
  static from(raw: unknown): AutomationPoint {
    if (!isPlainRecord(raw)) {
      throw new InvalidParameterError(
        "points",
        `AutomationPoint must be an object, got ${safeFormatValue(raw)}`,
      );
    }
    return new AutomationPoint(
      readOwnProp(raw, "tick") as bigint,
      readOwnProp(raw, "value") as number,
    );
  }
}

function lowerBoundTicks(ticks: readonly bigint[], targetTick: bigint): number {
  let lo = 0;
  let hi = ticks.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (ticks[mid] < targetTick) {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  return lo;
}

/**
 * Validated, strictly monotonic automation clip storing values in a
 * defensively copied `Float64Array`.
 */
export class AutomationClip {
  readonly #lengthTicks: bigint;
  readonly #ticks: bigint[];
  readonly #values: Float64Array;

  constructor(lengthTicks: bigint, points: readonly AutomationPoint[]) {
    const validLen = validatePositiveU64("length_ticks", lengthTicks);
    if (!Array.isArray(points)) {
      throw new InvalidParameterError(
        "points",
        `points must be an Array, got ${safeFormatValue(points)}`,
      );
    }
    if (points.length > MAX_EVENTS_PER_CLIP) {
      throw new LimitExceededError(
        "MAX_EVENTS_PER_CLIP",
        points.length,
        MAX_EVENTS_PER_CLIP,
      );
    }

    const ticks: bigint[] = new Array(points.length);
    const values = new Float64Array(points.length);
    let prevTick: bigint | null = null;
    for (let i = 0; i < points.length; i++) {
      const p = AutomationPoint.from(readOwnIndex(points, i));
      if (p.tick >= validLen) {
        throw new InvalidParameterError(
          "points",
          `automation point tick ${p.tick.toString()} must be < lengthTicks ${validLen.toString()}`,
        );
      }
      if (prevTick !== null && p.tick <= prevTick) {
        throw new InvalidParameterError(
          "points",
          `automation ticks must be strictly increasing (${p.tick.toString()} <= ${prevTick.toString()})`,
        );
      }
      prevTick = p.tick;
      ticks[i] = p.tick;
      values[i] = p.value;
    }

    this.#lengthTicks = validLen;
    this.#ticks = ticks;
    this.#values = values;
    registerAutomationClipInternal(this, {
      tickAt: (index: number) => this.#ticks[index],
      valueAt: (index: number) => this.#values[index],
      lowerBound: (targetTick: bigint) => lowerBoundTicks(this.#ticks, targetTick),
      findIndexAtTick: (tick: bigint) => {
        const idx = lowerBoundTicks(this.#ticks, tick);
        return idx < this.#ticks.length && this.#ticks[idx] === tick ? idx : -1;
      },
    });
    Object.freeze(this);
  }

  /** Clip length in ticks (`>= 1n`). */
  get lengthTicks(): bigint {
    return this.#lengthTicks;
  }

  /** Number of automation breakpoints. */
  get pointCount(): number {
    return this.#ticks.length;
  }

  /** Return a defensive copy of all strictly monotonic automation points. */
  points(): AutomationPoint[] {
    const out: AutomationPoint[] = new Array(this.#ticks.length);
    for (let i = 0; i < this.#ticks.length; i++) {
      out[i] = new AutomationPoint(this.#ticks[i], this.#values[i]);
    }
    return out;
  }

  /** Return a defensive `Float64Array` copy of breakpoint values. */
  values(): Float64Array {
    return new Float64Array(this.#values);
  }

  /** Deep-copy this `AutomationClip`. */
  clone(): AutomationClip {
    return new AutomationClip(this.#lengthTicks, this.points());
  }
}

/** Typed immutable source clip payload. */
export type ClipSourceKind =
  | { readonly kind: "midi"; readonly clip: MidiClip }
  | { readonly kind: "audio"; readonly clip: AudioClip }
  | { readonly kind: "automation"; readonly clip: AutomationClip };

/** Construct a MIDI `ClipSourceKind` wrapper. */
export function midiSource(clip: MidiClip): ClipSourceKind {
  if (!(clip instanceof MidiClip)) {
    throw new InvalidParameterError("source", "expected MidiClip instance");
  }
  return Object.freeze({ kind: "midi", clip });
}

/** Construct an Audio `ClipSourceKind` wrapper. */
export function audioSource(clip: AudioClip): ClipSourceKind {
  if (!(clip instanceof AudioClip)) {
    throw new InvalidParameterError("source", "expected AudioClip instance");
  }
  return Object.freeze({ kind: "audio", clip });
}

/** Construct an Automation `ClipSourceKind` wrapper. */
export function automationSource(clip: AutomationClip): ClipSourceKind {
  if (!(clip instanceof AutomationClip)) {
    throw new InvalidParameterError("source", "expected AutomationClip instance");
  }
  return Object.freeze({ kind: "automation", clip });
}

/** Total length of the underlying source buffer in ticks. */
export function clipSourceLengthTicks(source: ClipSourceKind): bigint {
  if (!isPlainRecord(source)) {
    throw new InvalidParameterError("source", `invalid ClipSourceKind: ${safeFormatValue(source)}`);
  }
  const kind = readOwnProp(source, "kind");
  const clip = readOwnProp(source, "clip");
  switch (kind) {
    case "midi":
      if (!(clip instanceof MidiClip)) {
        throw new InvalidParameterError("source", "expected MidiClip in midi source");
      }
      return clip.lengthTicks;
    case "audio":
      if (!(clip instanceof AudioClip)) {
        throw new InvalidParameterError("source", "expected AudioClip in audio source");
      }
      return clip.lengthTicks;
    case "automation":
      if (!(clip instanceof AutomationClip)) {
        throw new InvalidParameterError("source", "expected AutomationClip in automation source");
      }
      return clip.lengthTicks;
    default:
      throw new InvalidParameterError(
        "source",
        `unknown clip source kind: ${safeFormatValue(kind)}`,
      );
  }
}

/** Clone a `ClipSourceKind` defensively. */
export function cloneClipSourceKind(source: ClipSourceKind): ClipSourceKind {
  if (!isPlainRecord(source)) {
    throw new InvalidParameterError("source", `invalid ClipSourceKind: ${safeFormatValue(source)}`);
  }
  const kind = readOwnProp(source, "kind");
  const clip = readOwnProp(source, "clip");
  switch (kind) {
    case "midi":
      if (!(clip instanceof MidiClip)) {
        throw new InvalidParameterError("source", "expected MidiClip in midi source");
      }
      return Object.freeze({ kind: "midi", clip: clip.clone() });
    case "audio":
      if (!(clip instanceof AudioClip)) {
        throw new InvalidParameterError("source", "expected AudioClip in audio source");
      }
      return Object.freeze({ kind: "audio", clip: clip.clone() });
    case "automation":
      if (!(clip instanceof AutomationClip)) {
        throw new InvalidParameterError("source", "expected AutomationClip in automation source");
      }
      return Object.freeze({ kind: "automation", clip: clip.clone() });
    default:
      throw new InvalidParameterError(
        "source",
        `unknown clip source kind: ${safeFormatValue(kind)}`,
      );
  }
}

/** Immutable source clip registered in a `Timeline`. */
export interface ClipSource {
  readonly id: bigint;
  readonly source: ClipSourceKind;
}

/** Non-destructive placement of a `ClipSource` on a track. */
export class ClipInstance {
  readonly clipId: bigint;
  readonly sourceId: bigint;
  readonly timelineStartTick: bigint;
  readonly timelineDurationTicks: bigint;
  readonly sourceOffsetTicks: bigint;
  readonly loopEnabled: boolean;
  readonly loopStartTick: bigint;
  readonly loopLengthTicks: bigint;
  readonly gain: number;
  readonly muted: boolean;

  constructor(params: {
    clipId: bigint;
    sourceId: bigint;
    timelineStartTick: bigint;
    timelineDurationTicks: bigint;
    sourceOffsetTicks: bigint;
    loopEnabled: boolean;
    loopStartTick: bigint;
    loopLengthTicks: bigint;
    gain: number;
    muted: boolean;
  }) {
    if (!isPlainRecord(params)) {
      throw new InvalidParameterError(
        "clip_instance",
        `ClipInstance params must be an object, got ${safeFormatValue(params)}`,
      );
    }
    const clipId = validatePositiveU64("clip_id", readOwnProp(params, "clipId"));
    const sourceId = validatePositiveU64("source_id", readOwnProp(params, "sourceId"));
    const timelineStartTick = validateU64(
      "timeline_start_tick",
      readOwnProp(params, "timelineStartTick"),
    );
    const timelineDurationTicks = validatePositiveU64(
      "timeline_duration_ticks",
      readOwnProp(params, "timelineDurationTicks"),
    );
    checkedAddU64(
      timelineStartTick,
      timelineDurationTicks,
      "ClipInstance::timelineEndTick",
    );
    const sourceOffsetTicks = validateU64(
      "source_offset_ticks",
      readOwnProp(params, "sourceOffsetTicks"),
    );
    const loopEnabled = validateBoolean("loop_enabled", readOwnProp(params, "loopEnabled"));
    const loopStartTick = validateU64(
      "loop_start_tick",
      readOwnProp(params, "loopStartTick"),
    );
    const rawLoopLen = readOwnProp(params, "loopLengthTicks");
    const loopLengthTicks = loopEnabled
      ? validatePositiveU64("loop_length_ticks", rawLoopLen)
      : validateU64("loop_length_ticks", rawLoopLen);
    if (loopEnabled) {
      checkedAddU64(loopStartTick, loopLengthTicks, "ClipInstance::loopEnd");
    }
    const gain = ClipInstance.validateGain(readOwnProp(params, "gain") as number);
    const muted = validateBoolean("muted", readOwnProp(params, "muted"));

    this.clipId = clipId;
    this.sourceId = sourceId;
    this.timelineStartTick = timelineStartTick;
    this.timelineDurationTicks = timelineDurationTicks;
    this.sourceOffsetTicks = sourceOffsetTicks;
    this.loopEnabled = loopEnabled;
    this.loopStartTick = loopStartTick;
    this.loopLengthTicks = loopLengthTicks;
    this.gain = gain;
    this.muted = muted;
    Object.freeze(this);
  }

  /** Exclusive end tick on the timeline (`timelineStartTick + timelineDurationTicks`). */
  timelineEndTick(): bigint {
    return checkedAddU64(
      this.timelineStartTick,
      this.timelineDurationTicks,
      "ClipInstance::timelineEndTick",
    );
  }

  /** Validate gain into `[0.0, MAX_CLIP_GAIN]` and canonicalize `-0.0`/subnormals. */
  static validateGain(gain: number): number {
    return validateFiniteRange("gain", gain, 0.0, MAX_CLIP_GAIN);
  }

  /**
   * Map a timeline tick inside `[timelineStartTick, timelineEndTick)` to
   * the corresponding source buffer tick, honoring `sourceOffsetTicks` and
   * optional non-destructive clip-level looping.
   */
  mapTimelineTickToSource(
    timelineTick: bigint,
    sourceLengthTicks: bigint,
  ): bigint | null {
    const tTick = validateU64("timeline_tick", timelineTick);
    const srcLen = validatePositiveU64("source_length_ticks", sourceLengthTicks);
    const end = this.timelineEndTick();
    if (tTick < this.timelineStartTick || tTick >= end) {
      return null;
    }
    const rel = tTick - this.timelineStartTick;
    const rawSrc = checkedAddU64(
      this.sourceOffsetTicks,
      rel,
      "ClipInstance::mapTimelineTickToSource",
    );
    if (this.loopEnabled) {
      if (this.loopLengthTicks === 0n) {
        throw new InvalidParameterError(
          "loop_length_ticks",
          "clip loopLengthTicks must be >= 1",
        );
      }
      const loopEnd = checkedAddU64(
        this.loopStartTick,
        this.loopLengthTicks,
        "ClipInstance loopEnd",
      );
      if (loopEnd > srcLen) {
        throw new InvalidParameterError(
          "loop_length_ticks",
          "clip loop region exceeds source length",
        );
      }
      if (rawSrc < this.loopStartTick) {
        return rawSrc;
      }
      const intoLoop = (rawSrc - this.loopStartTick) % this.loopLengthTicks;
      return this.loopStartTick + intoLoop;
    }
    return rawSrc < srcLen ? rawSrc : null;
  }

  /** Return a fresh copy of this `ClipInstance`. */
  clone(): ClipInstance {
    return new ClipInstance({
      clipId: this.clipId,
      sourceId: this.sourceId,
      timelineStartTick: this.timelineStartTick,
      timelineDurationTicks: this.timelineDurationTicks,
      sourceOffsetTicks: this.sourceOffsetTicks,
      loopEnabled: this.loopEnabled,
      loopStartTick: this.loopStartTick,
      loopLengthTicks: this.loopLengthTicks,
      gain: this.gain,
      muted: this.muted,
    });
  }
}

/**
 * Pure Warrant-bound kernel computing non-destructive clip split geometry.
 *
 * Given `(clipStart, clipDuration, sourceOffset, splitTick)`, verifies:
 * - `clipDuration >= 1n`,
 * - `clipStart + clipDuration` does not overflow `u64`,
 * - `clipStart < splitTick < clipStart + clipDuration`,
 * - `sourceOffset + (splitTick - clipStart)` does not overflow `u64`.
 *
 * Returns `[leftDuration, rightSourceOffset]` without mutating any source buffer.
 */
export function splitClipBounds(
  clipStart: bigint,
  clipDuration: bigint,
  sourceOffset: bigint,
  splitTick: bigint,
): [bigint, bigint] {
  const start = validateU64("clip_start", clipStart);
  const dur = validatePositiveU64("clip_duration", clipDuration);
  const offset = validateU64("source_offset", sourceOffset);
  const split = validateU64("split_tick", splitTick);

  const clipEnd = checkedAddU64(start, dur, "splitClipBounds clipEnd");
  if (split <= start || split >= clipEnd) {
    throw new InvalidParameterError(
      "split_tick",
      `split_tick ${split.toString()} must lie strictly inside (${start.toString()}, ${clipEnd.toString()})`,
    );
  }
  const leftDuration = split - start;
  const rightSourceOffset = checkedAddU64(
    offset,
    leftDuration,
    "splitClipBounds rightSourceOffset",
  );
  if (rightSourceOffset < 0n) {
    throw new ArithmeticOverflowError("splitClipBounds rightSourceOffset");
  }
  return [leftDuration, rightSourceOffset];
}
