/**
 * Harmonic chord generator and deterministic arpeggiator capped at
 * `MAX_EVENTS` for `@coding-adventures/audio-midi-editing` (`AUD09`).
 *
 * Uses `Map`-only interval tables (zero plain-object dynamic lookups),
 * `WeakSet`-branded immutable config types, and upfront `WorkBudget` +
 * `validateEventBudgetNat` checks before pool or sequence allocation.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  ELEMENT_BYTES_NOTE,
  MAX_CHORD_VOICES,
  MAX_EVENTS,
  MAX_HUMANIZE_DURATION_TICKS,
  MAX_TICK,
  MidiEditError,
  copyDenseArray,
  rustRound,
  safeFormatValue,
  validateChannel,
  validateData7,
  validatePositiveFinite,
  validateSafeInt,
  validateTick,
  validateU64,
} from "./error.js";
import { PianoRollNote, validateNoteSlice } from "./note.js";
import { SplitMix64 } from "./rng.js";
import { validateEventBudgetNat } from "./warrant_ops.js";

const CHORD_INTERVAL_MAP = new Map<string, readonly number[]>([
  ["Major", [0, 4, 7]],
  ["Minor", [0, 3, 7]],
  ["Diminished", [0, 3, 6]],
  ["Augmented", [0, 4, 8]],
  ["Sus2", [0, 2, 7]],
  ["Sus4", [0, 5, 7]],
  ["Dominant7", [0, 4, 7, 10]],
  ["Major7", [0, 4, 7, 11]],
  ["Minor7", [0, 3, 7, 10]],
  ["Minor7Flat5", [0, 3, 6, 10]],
  ["Diminished7", [0, 3, 6, 9]],
  ["Add9", [0, 4, 7, 14]],
  ["Power5", [0, 7]],
]);

const ARP_KINDS = new Set<string>([
  "Up",
  "Down",
  "UpDown",
  "DownUp",
  "AsPlayed",
  "Random",
]);

const validChordQualities = new WeakSet<ChordQuality>();
const validArpDirections = new WeakSet<ArpDirection>();
const validArpConfigs = new WeakSet<ArpConfig>();

/** Standard harmonic chord qualities plus bounded custom semitone voicings. */
export class ChordQuality {
  readonly kind: string;
  readonly #customIntervals: readonly number[];

  private constructor(kind: string, customIntervals: readonly number[] = []) {
    this.kind = kind;
    this.#customIntervals = Object.freeze(customIntervals.slice());
    validChordQualities.add(this);
    Object.freeze(this);
  }

  static readonly Major = new ChordQuality("Major");
  static readonly Minor = new ChordQuality("Minor");
  static readonly Diminished = new ChordQuality("Diminished");
  static readonly Augmented = new ChordQuality("Augmented");
  static readonly Sus2 = new ChordQuality("Sus2");
  static readonly Sus4 = new ChordQuality("Sus4");
  static readonly Dominant7 = new ChordQuality("Dominant7");
  static readonly Major7 = new ChordQuality("Major7");
  static readonly Minor7 = new ChordQuality("Minor7");
  static readonly Minor7Flat5 = new ChordQuality("Minor7Flat5");
  static readonly Diminished7 = new ChordQuality("Diminished7");
  static readonly Add9 = new ChordQuality("Add9");
  static readonly Power5 = new ChordQuality("Power5");

  /** Construct a validated custom chord voicing (`1..=MAX_CHORD_VOICES`, `-48..=48`). */
  static custom(intervals: readonly number[]): ChordQuality {
    const raw = copyDenseArray(
      intervals,
      "chord_intervals",
      MAX_CHORD_VOICES,
      "MAX_CHORD_VOICES",
    );
    if (raw.length === 0) {
      throw MidiEditError.invalidParameter(
        "chord_intervals",
        "custom chord must have at least 1 interval",
      );
    }
    const validated: number[] = new Array(raw.length);
    for (let i = 0; i < raw.length; i++) {
      const s = validateSafeInt(`chord_intervals[${i}]`, raw[i]);
      if (s < -48 || s > 48) {
        throw MidiEditError.invalidParameter(
          "chord_intervals",
          `interval ${s} out of -48..=48 semitones`,
        );
      }
      validated[i] = s;
    }
    return new ChordQuality("Custom", validated);
  }

  /** Return validated semitone offsets relative to the root note. */
  intervals(): number[] {
    if (this.kind === "Custom") {
      return this.#customIntervals.slice();
    }
    const std = CHORD_INTERVAL_MAP.get(this.kind);
    if (std === undefined) {
      throw MidiEditError.invalidParameter(
        "kind",
        `unsupported ChordQuality ${this.kind}`,
      );
    }
    return std.slice();
  }
}

export function assertChordQuality(value: unknown): ChordQuality {
  if (!(value instanceof ChordQuality) || !validChordQualities.has(value)) {
    throw MidiEditError.invalidParameter(
      "quality",
      `expected ChordQuality, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Generate a voiced chord with optional inversion and strum offset. */
export function generateChord(
  rootNote: number,
  quality: ChordQuality,
  inversion: number,
  startTick: number,
  durationTicks: number,
  channel: number,
  velocity: number,
  strumTicks = 0,
  budget?: WorkBudget,
): PianoRollNote[] {
  const root = validateData7("root_note", rootNote);
  const q = assertChordQuality(quality);
  const inv = validateSafeInt("inversion", inversion);
  if (inv < 0) {
    throw MidiEditError.invalidParameter("inversion", "must be >= 0");
  }
  const st = validateTick("start_tick", startTick);
  const dur = validateTick("duration_ticks", durationTicks);
  if (dur === 0) {
    throw MidiEditError.invalidParameter(
      "duration_ticks",
      "duration_ticks must be >= 1",
    );
  }
  const ch = validateChannel(channel);
  const vel = validateData7("velocity", velocity);
  const strum = validateSafeInt("strum_ticks", strumTicks);
  if (strum < 0) {
    throw MidiEditError.invalidParameter("strum_ticks", "must be >= 0");
  }
  if (strum > MAX_HUMANIZE_DURATION_TICKS) {
    throw MidiEditError.limitExceeded(
      "MAX_HUMANIZE_DURATION_TICKS",
      strum,
      MAX_HUMANIZE_DURATION_TICKS,
    );
  }
  const b = resolveWorkBudget(budget);

  const intervals = q.intervals();
  const nVoices = intervals.length;
  if (inv >= nVoices) {
    throw MidiEditError.invalidParameter(
      "inversion",
      `inversion ${inv} >= voice count ${nVoices}`,
    );
  }
  for (let i = 0; i < inv; i++) {
    intervals[i] += 12;
  }
  intervals.sort((a, c) => a - c);

  b.reserveOutput(nVoices, ELEMENT_BYTES_NOTE, nVoices);
  const out: PianoRollNote[] = new Array(nVoices);
  for (let idx = 0; idx < nVoices; idx++) {
    const midiNote = root + intervals[idx];
    if (midiNote < 0 || midiNote > 127) {
      throw MidiEditError.outOfBounds("chord voice MIDI note out of 0..=127");
    }
    const voiceStart = st + idx * strum;
    const voiceEnd = voiceStart + dur;
    if (voiceEnd > MAX_TICK) {
      throw MidiEditError.limitExceeded("MAX_TICK", voiceEnd, MAX_TICK);
    }
    out[idx] = PianoRollNote.new(voiceStart, dur, ch, midiNote, vel);
  }
  return out;
}

/** Arpeggiator traversal order. */
export class ArpDirection {
  readonly kind: string;
  readonly seed: bigint;

  private constructor(kind: string, seed = 0n) {
    if (!ARP_KINDS.has(kind)) {
      throw MidiEditError.invalidParameter(
        "kind",
        `unsupported ArpDirection ${kind}`,
      );
    }
    this.kind = kind;
    this.seed = validateU64("seed", seed);
    validArpDirections.add(this);
    Object.freeze(this);
  }

  static readonly Up = new ArpDirection("Up");
  static readonly Down = new ArpDirection("Down");
  static readonly UpDown = new ArpDirection("UpDown");
  static readonly DownUp = new ArpDirection("DownUp");
  static readonly AsPlayed = new ArpDirection("AsPlayed");

  /** Deterministic `SplitMix64` random draw from the expanded pitch pool. */
  static random(seed: bigint | number): ArpDirection {
    let s: bigint;
    if (typeof seed === "number") {
      const si = validateSafeInt("seed", seed);
      if (si < 0) {
        throw MidiEditError.invalidParameter("seed", "must be >= 0");
      }
      s = BigInt(si);
    } else {
      s = validateU64("seed", seed);
    }
    return new ArpDirection("Random", s);
  }
}

export function assertArpDirection(value: unknown): ArpDirection {
  if (!(value instanceof ArpDirection) || !validArpDirections.has(value)) {
    throw MidiEditError.invalidParameter(
      "direction",
      `expected ArpDirection, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Configuration for `arpeggiate`. */
export class ArpConfig {
  readonly direction: ArpDirection;
  readonly octaveRange: number;
  readonly rateTicks: number;
  readonly gate: number;
  readonly totalSteps: number;
  readonly startTick: number;
  readonly velocityOverride?: number;

  constructor(
    direction: ArpDirection,
    octaveRange: number,
    rateTicks: number,
    gate: number,
    totalSteps: number,
    startTick = 0,
    velocityOverride?: number,
  ) {
    const dir = assertArpDirection(direction);
    const octR = validateSafeInt("octave_range", octaveRange);
    if (octR < 1 || octR > 8) {
      throw MidiEditError.invalidParameter(
        "octave_range",
        `octave_range ${octR} out of 1..=8`,
      );
    }
    const rateRaw = validateSafeInt("rate_ticks", rateTicks);
    if (rateRaw < 0) {
      throw MidiEditError.invalidParameter("rate_ticks", "must be >= 0");
    }
    if (rateRaw === 0) {
      throw MidiEditError.zeroDivision("rate_ticks");
    }
    const rate = validateTick("rate_ticks", rateRaw);
    const gateV = validatePositiveFinite("gate", gate, 2.0);
    const steps = validateSafeInt("total_steps", totalSteps);
    if (steps <= 0) {
      throw MidiEditError.invalidParameter(
        "total_steps",
        "total_steps must be >= 1",
      );
    }
    validateEventBudgetNat(0n, BigInt(steps));
    const st = validateTick("start_tick", startTick);
    const vel =
      velocityOverride === undefined
        ? undefined
        : validateData7("velocity_override", velocityOverride);

    this.direction = dir;
    this.octaveRange = octR;
    this.rateTicks = rate;
    this.gate = gateV;
    this.totalSteps = steps;
    this.startTick = st;
    this.velocityOverride = vel;
    validArpConfigs.add(this);
    Object.freeze(this);
  }

  validate(): ArpConfig {
    return new ArpConfig(
      this.direction,
      this.octaveRange,
      this.rateTicks,
      this.gate,
      this.totalSteps,
      this.startTick,
      this.velocityOverride,
    );
  }
}

export function assertArpConfig(value: unknown): ArpConfig {
  if (!(value instanceof ArpConfig) || !validArpConfigs.has(value)) {
    throw MidiEditError.invalidParameter(
      "config",
      `expected ArpConfig, got ${safeFormatValue(value)}`,
    );
  }
  return value.validate();
}

/** Generate a bounded sequence (`<= MAX_EVENTS`) of arpeggiated notes. */
export function arpeggiate(
  inputNotes: readonly PianoRollNote[],
  config: ArpConfig,
  budget?: WorkBudget,
): PianoRollNote[] {
  const cfg = assertArpConfig(config);
  const b = resolveWorkBudget(budget);
  const validNotes = validateNoteSlice(inputNotes, b);
  if (validNotes.length === 0) {
    throw MidiEditError.invalidParameter(
      "input_notes",
      "arpeggiate requires at least 1 input note",
    );
  }

  const maxPool = validNotes.length * cfg.octaveRange;
  if (maxPool > MAX_EVENTS) {
    throw MidiEditError.limitExceeded("MAX_EVENTS", maxPool, MAX_EVENTS);
  }

  b.reserveOutput(maxPool, ELEMENT_BYTES_NOTE, maxPool);
  const pool: PianoRollNote[] = [];
  for (let octIdx = 0; octIdx < cfg.octaveRange; octIdx++) {
    const shift = octIdx * 12;
    for (let i = 0; i < validNotes.length; i++) {
      const n = validNotes[i];
      const shifted = n.note + shift;
      if (shifted >= 0 && shifted <= 127) {
        pool.push(
          PianoRollNote.withMpe(
            n.startTick,
            n.durationTicks,
            n.channel,
            shifted,
            n.velocity,
            n.pitchBendCents,
            n.timbreCc74,
            n.pressure,
          ),
        );
      }
    }
  }

  if (pool.length === 0) {
    throw MidiEditError.outOfBounds("arpeggiate produced empty pitch pool");
  }

  const kind = cfg.direction.kind;
  if (kind === "Up" || kind === "UpDown") {
    pool.sort((a, c) => {
      if (a.note !== c.note) return a.note - c.note;
      if (a.startTick !== c.startTick) return a.startTick - c.startTick;
      return a.channel - c.channel;
    });
  } else if (kind === "Down" || kind === "DownUp") {
    pool.sort((a, c) => {
      if (a.note !== c.note) return c.note - a.note;
      if (a.startTick !== c.startTick) return a.startTick - c.startTick;
      return a.channel - c.channel;
    });
  }

  const durRaw = rustRound(cfg.rateTicks * cfg.gate);
  if (durRaw > MAX_TICK) {
    throw MidiEditError.limitExceeded("MAX_TICK", durRaw, MAX_TICK);
  }
  const durTicks = Math.max(1, durRaw);

  b.reserveOutput(cfg.totalSteps, ELEMENT_BYTES_NOTE, cfg.totalSteps);
  const out: PianoRollNote[] = new Array(cfg.totalSteps);
  const poolLen = pool.length;
  const rng = kind === "Random" ? new SplitMix64(cfg.direction.seed) : undefined;
  const bounceCycle = poolLen >= 2 ? (poolLen - 1) * 2 : 1;

  for (let step = 0; step < cfg.totalSteps; step++) {
    let srcIdx: number;
    if (kind === "Up" || kind === "Down" || kind === "AsPlayed") {
      srcIdx = step % poolLen;
    } else if (kind === "UpDown" || kind === "DownUp") {
      if (poolLen === 1) {
        srcIdx = 0;
      } else {
        const pos = step % bounceCycle;
        srcIdx = pos < poolLen ? pos : bounceCycle - pos;
      }
    } else {
      srcIdx = rng!.bounded(poolLen);
    }

    const base = pool[srcIdx];
    const noteStart = cfg.startTick + step * cfg.rateTicks;
    const noteEnd = noteStart + durTicks;
    if (noteEnd > MAX_TICK) {
      throw MidiEditError.limitExceeded("MAX_TICK", noteEnd, MAX_TICK);
    }

    const vel =
      cfg.velocityOverride !== undefined ? cfg.velocityOverride : base.velocity;
    out[step] = PianoRollNote.withMpe(
      noteStart,
      durTicks,
      base.channel,
      base.note,
      vel,
      base.pitchBendCents,
      base.timbreCc74,
      base.pressure,
    );
  }

  return out;
}
