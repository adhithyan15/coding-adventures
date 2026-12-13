/**
 * Validated studio project domain model (`StudioProject`, `TrackSpec`,
 * `StudioClip`, `StudioNote`, `TrackFxConfig`, and the 18 `InstrumentKind`s).
 *
 * All track and clip ID lookup tables are stored exclusively in ES `Map`
 * instances (`CWE-1321` prototype-pollution immunity).
 */

import { parseBols } from "@coding-adventures/indian-percussion";

import {
  MAX_CLIPS,
  MAX_GAIN_DB,
  MAX_NOTES_PER_CLIP,
  MAX_PITCH_BEND_CENTS,
  MAX_PPQN,
  MAX_TEMPO_BPM,
  MAX_TICK,
  MAX_TRACKS,
  MIN_GAIN_DB,
  MIN_PPQN,
  MIN_TEMPO_BPM,
} from "./constants.js";
import {
  WebHostError,
  safeFormatValue,
  validateBolString,
  validateBoolean,
  validateDisplayName,
  validateFiniteInRange,
  validateIdentifier,
  validateSafeIntInRange,
  validateSessionSampleRate,
} from "./errors.js";

/** All 18 instrument kinds supported by `StudioSession` (`DAW07`). */
export const InstrumentKind = Object.freeze({
  // Western Synths
  Subtractive: "Subtractive",
  FmWavetable: "FmWavetable",
  PhysicalGranular: "PhysicalGranular",
  // Indian Plucked & Drone
  Tanpura: "Tanpura",
  Sitar: "Sitar",
  Sarod: "Sarod",
  Veena: "Veena",
  Santoor: "Santoor",
  // Indian Wind, Reed & Bowed
  Bansuri: "Bansuri",
  Shehnai: "Shehnai",
  Harmonium: "Harmonium",
  Sarangi: "Sarangi",
  // Indian Percussion
  Tabla: "Tabla",
  Mridangam: "Mridangam",
  Pakhawaj: "Pakhawaj",
  Ghatam: "Ghatam",
  Kanjira: "Kanjira",
  Dholak: "Dholak",
} as const);

export type InstrumentKind = (typeof InstrumentKind)[keyof typeof InstrumentKind];

const VALID_INSTRUMENTS: ReadonlySet<string> = new Set(Object.values(InstrumentKind));

/** Return true if `kind` is one of the 18 valid `InstrumentKind` values. */
export function isValidInstrumentKind(kind: unknown): kind is InstrumentKind {
  return typeof kind === "string" && VALID_INSTRUMENTS.has(kind);
}

/** Validate `kind` as an `InstrumentKind`, throwing `WebHostError` otherwise. */
export function validateInstrumentKind(kind: unknown): InstrumentKind {
  if (!isValidInstrumentKind(kind)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `unknown InstrumentKind: ${safeFormatValue(kind)}`,
    );
  }
  return kind;
}

/** Per-track FX chain configuration (`DAW05` EQ/Compressor + `DAW06` Delay/Reverb). */
export interface TrackFxConfig {
  readonly eqLowGainDb: number;
  readonly eqMidGainDb: number;
  readonly eqHighGainDb: number;
  readonly compThresholdDb: number;
  readonly compRatio: number;
  readonly delayMix: number;
  readonly delaySeconds: number;
  readonly delayFeedback: number;
  readonly reverbMix: number;
  readonly reverbRt60: number;
}

/** Return a fresh neutral `TrackFxConfig` (unity EQ, gentle compressor, dry delay/reverb). */
export function defaultTrackFxConfig(): TrackFxConfig {
  return Object.freeze({
    eqLowGainDb: 0.0,
    eqMidGainDb: 0.0,
    eqHighGainDb: 0.0,
    compThresholdDb: -18.0,
    compRatio: 2.0,
    delayMix: 0.0,
    delaySeconds: 0.25,
    delayFeedback: 0.35,
    reverbMix: 0.0,
    reverbRt60: 1.5,
  });
}

/** Validate and normalize a `TrackFxConfig`. */
export function validateTrackFxConfig(raw: unknown): TrackFxConfig {
  if (raw === null || typeof raw !== "object" || Array.isArray(raw)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `fx config must be an object, got ${safeFormatValue(raw)}`,
    );
  }
  const obj = raw as Record<string, unknown>;
  return Object.freeze({
    eqLowGainDb: validateFiniteInRange("fx.eqLowGainDb", obj.eqLowGainDb, -24.0, 24.0),
    eqMidGainDb: validateFiniteInRange("fx.eqMidGainDb", obj.eqMidGainDb, -24.0, 24.0),
    eqHighGainDb: validateFiniteInRange("fx.eqHighGainDb", obj.eqHighGainDb, -24.0, 24.0),
    compThresholdDb: validateFiniteInRange("fx.compThresholdDb", obj.compThresholdDb, -60.0, 0.0),
    compRatio: validateFiniteInRange("fx.compRatio", obj.compRatio, 1.0, 20.0),
    delayMix: validateFiniteInRange("fx.delayMix", obj.delayMix, 0.0, 1.0),
    delaySeconds: validateFiniteInRange("fx.delaySeconds", obj.delaySeconds, 0.001, 2.0),
    delayFeedback: validateFiniteInRange("fx.delayFeedback", obj.delayFeedback, 0.0, 0.95),
    reverbMix: validateFiniteInRange("fx.reverbMix", obj.reverbMix, 0.0, 1.0),
    reverbRt60: validateFiniteInRange("fx.reverbRt60", obj.reverbRt60, 0.1, 10.0),
  });
}

/** Single MIDI/MPE note event inside a `StudioClip` (tick offsets are relative to the clip). */
export interface StudioNote {
  readonly startTick: number;
  readonly durationTicks: number;
  readonly note: number;
  readonly velocity: number;
  readonly pitchBendCents: number;
}

/** Validate a `StudioNote` against DAW07 bounds. */
export function validateStudioNote(raw: unknown, _clipDurationTicks?: number): StudioNote {
  if (raw === null || typeof raw !== "object" || Array.isArray(raw)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `note must be an object, got ${safeFormatValue(raw)}`,
    );
  }
  const obj = raw as Record<string, unknown>;
  const startTick = validateSafeIntInRange("note.startTick", obj.startTick, 0, MAX_TICK);
  const durationTicks = validateSafeIntInRange(
    "note.durationTicks",
    obj.durationTicks,
    1,
    MAX_TICK,
  );
  if (!Number.isSafeInteger(startTick + durationTicks)) {
    throw new WebHostError("INVALID_PARAMETER", "note endTick overflows safe integer");
  }
  const note = validateSafeIntInRange("note.note", obj.note, 0, 127);
  const velocity = validateSafeIntInRange("note.velocity", obj.velocity, 1, 127);
  const rawBend = obj.pitchBendCents === undefined ? 0.0 : obj.pitchBendCents;
  const pitchBendCents = validateFiniteInRange(
    "note.pitchBendCents",
    rawBend,
    -MAX_PITCH_BEND_CENTS,
    MAX_PITCH_BEND_CENTS,
  );
  return Object.freeze({
    startTick,
    durationTicks,
    note,
    velocity,
    pitchBendCents,
  });
}

/** Clip placement on a track holding MIDI notes and/or percussion *Bol* notation. */
export interface StudioClip {
  readonly id: string;
  readonly startTick: number;
  readonly durationTicks: number;
  readonly notes: readonly StudioNote[];
  readonly bols?: string;
}

/** Validate a `StudioClip` including note capacity (`<= 4096`) and *Bol* syntax. */
export function validateStudioClip(raw: unknown): StudioClip {
  if (raw === null || typeof raw !== "object" || Array.isArray(raw)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `clip must be an object, got ${safeFormatValue(raw)}`,
    );
  }
  const obj = raw as Record<string, unknown>;
  const id = validateIdentifier("clip.id", obj.id);
  const startTick = validateSafeIntInRange("clip.startTick", obj.startTick, 0, MAX_TICK);
  const durationTicks = validateSafeIntInRange(
    "clip.durationTicks",
    obj.durationTicks,
    1,
    MAX_TICK,
  );
  if (!Number.isSafeInteger(startTick + durationTicks)) {
    throw new WebHostError("INVALID_PARAMETER", "clip endTick overflows safe integer");
  }
  if (!Array.isArray(obj.notes)) {
    throw new WebHostError("INVALID_PARAMETER", "clip.notes must be an array");
  }
  if (obj.notes.length > MAX_NOTES_PER_CLIP) {
    throw new WebHostError(
      "LIMIT_EXCEEDED",
      `clip.notes length ${obj.notes.length} exceeds MAX_NOTES_PER_CLIP=${MAX_NOTES_PER_CLIP}`,
    );
  }
  const notes: StudioNote[] = [];
  for (let i = 0; i < obj.notes.length; i += 1) {
    notes.push(validateStudioNote(obj.notes[i], durationTicks));
  }

  let bols: string | undefined;
  if (obj.bols !== undefined) {
    bols = validateBolString(obj.bols);
    if (bols.length > 0) {
      try {
        parseBols(bols);
      } catch (err: unknown) {
        throw new WebHostError(
          "INVALID_PARAMETER",
          `invalid clip.bols notation: ${safeFormatValue(err)}`,
        );
      }
    }
  }

  const clip: StudioClip =
    bols !== undefined
      ? { id, startTick, durationTicks, notes: Object.freeze(notes), bols }
      : { id, startTick, durationTicks, notes: Object.freeze(notes) };
  return Object.freeze(clip);
}

/** Complete track specification inside a `StudioProject`. */
export interface TrackSpec {
  readonly id: string;
  readonly name: string;
  readonly instrument: InstrumentKind;
  readonly midiChannel: number;
  readonly gainDb: number;
  readonly pan: number;
  readonly mute: boolean;
  readonly solo: boolean;
  readonly fx: TrackFxConfig;
  readonly clips: readonly StudioClip[];
}

/** Validate a `TrackSpec`. */
export function validateTrackSpec(raw: unknown): TrackSpec {
  if (raw === null || typeof raw !== "object" || Array.isArray(raw)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `track must be an object, got ${safeFormatValue(raw)}`,
    );
  }
  const obj = raw as Record<string, unknown>;
  const id = validateIdentifier("track.id", obj.id);
  const name = validateDisplayName("track.name", obj.name);
  const instrument = validateInstrumentKind(obj.instrument);
  const midiChannel = validateSafeIntInRange("track.midiChannel", obj.midiChannel, 0, 15);
  const gainDb = validateFiniteInRange("track.gainDb", obj.gainDb, MIN_GAIN_DB, MAX_GAIN_DB);
  const pan = validateFiniteInRange("track.pan", obj.pan, -1.0, 1.0);
  const mute = validateBoolean("track.mute", obj.mute);
  const solo = validateBoolean("track.solo", obj.solo);
  const fx = obj.fx === undefined ? defaultTrackFxConfig() : validateTrackFxConfig(obj.fx);

  if (!Array.isArray(obj.clips)) {
    throw new WebHostError("INVALID_PARAMETER", "track.clips must be an array");
  }
  if (obj.clips.length > MAX_CLIPS) {
    throw new WebHostError(
      "LIMIT_EXCEEDED",
      `track.clips length ${obj.clips.length} exceeds MAX_CLIPS=${MAX_CLIPS}`,
    );
  }
  const clips: StudioClip[] = [];
  for (let i = 0; i < obj.clips.length; i += 1) {
    clips.push(validateStudioClip(obj.clips[i]));
  }

  return Object.freeze({
    id,
    name,
    instrument,
    midiChannel,
    gainDb,
    pan,
    mute,
    solo,
    fx,
    clips: Object.freeze(clips),
  });
}

/** Initializer shape for `StudioProject`. */
export interface StudioProjectInit {
  readonly id?: string;
  readonly name?: string;
  readonly sampleRateHz: number;
  readonly tempoBpm: number;
  readonly ppqn: number;
  readonly timeSigNum?: number;
  readonly timeSigDen?: number;
  readonly tracks: readonly TrackSpec[];
}

const VALID_TIME_SIG_DENS: ReadonlySet<number> = new Set([1, 2, 4, 8, 16, 32]);

/**
 * Validated, immutable DAW07 studio project model with `Map`-only ID lookup tables.
 */
export class StudioProject {
  readonly id: string;
  readonly name: string;
  readonly sampleRateHz: number;
  readonly tempoBpm: number;
  readonly ppqn: number;
  readonly timeSigNum: number;
  readonly timeSigDen: number;
  readonly tracks: readonly TrackSpec[];
  readonly #trackMap: Map<string, TrackSpec>;
  readonly #clipMap: Map<string, StudioClip>;

  constructor(init: StudioProjectInit) {
    if (init === null || typeof init !== "object" || Array.isArray(init)) {
      throw new WebHostError(
        "INVALID_PARAMETER",
        `project init must be an object, got ${safeFormatValue(init)}`,
      );
    }
    const id = init.id === undefined ? "studio-project" : validateIdentifier("project.id", init.id);
    const name =
      init.name === undefined ? "Untitled Session" : validateDisplayName("project.name", init.name);
    const sampleRateHz = validateSessionSampleRate(init.sampleRateHz);
    const tempoBpm = validateFiniteInRange(
      "tempoBpm",
      init.tempoBpm,
      MIN_TEMPO_BPM,
      MAX_TEMPO_BPM,
    );
    const ppqn = validateSafeIntInRange("ppqn", init.ppqn, MIN_PPQN, MAX_PPQN);
    const timeSigNum =
      init.timeSigNum === undefined
        ? 4
        : validateSafeIntInRange("timeSigNum", init.timeSigNum, 1, 64);
    const timeSigDen =
      init.timeSigDen === undefined
        ? 4
        : validateSafeIntInRange("timeSigDen", init.timeSigDen, 1, 32);
    if (!VALID_TIME_SIG_DENS.has(timeSigDen)) {
      throw new WebHostError(
        "INVALID_PARAMETER",
        `timeSigDen ${timeSigDen} must be a power of two in {1,2,4,8,16,32}`,
      );
    }

    if (!Array.isArray(init.tracks)) {
      throw new WebHostError("INVALID_PARAMETER", "tracks must be an array");
    }
    if (init.tracks.length > MAX_TRACKS) {
      throw new WebHostError(
        "LIMIT_EXCEEDED",
        `track count ${init.tracks.length} exceeds MAX_TRACKS=${MAX_TRACKS}`,
      );
    }

    const tracks: TrackSpec[] = [];
    const trackMap = new Map<string, TrackSpec>();
    const clipMap = new Map<string, StudioClip>();
    let totalClips = 0;

    for (let t = 0; t < init.tracks.length; t += 1) {
      const track = validateTrackSpec(init.tracks[t]);
      if (trackMap.has(track.id)) {
        throw new WebHostError("INVALID_PARAMETER", `duplicate track id '${track.id}'`);
      }
      totalClips += track.clips.length;
      if (totalClips > MAX_CLIPS) {
        throw new WebHostError(
          "LIMIT_EXCEEDED",
          `total clip count ${totalClips} exceeds MAX_CLIPS=${MAX_CLIPS}`,
        );
      }
      for (let c = 0; c < track.clips.length; c += 1) {
        const clip = track.clips[c];
        if (clipMap.has(clip.id)) {
          throw new WebHostError("INVALID_PARAMETER", `duplicate clip id '${clip.id}'`);
        }
        clipMap.set(clip.id, clip);
      }
      trackMap.set(track.id, track);
      tracks.push(track);
    }

    this.id = id;
    this.name = name;
    this.sampleRateHz = sampleRateHz;
    this.tempoBpm = tempoBpm;
    this.ppqn = ppqn;
    this.timeSigNum = timeSigNum;
    this.timeSigDen = timeSigDen;
    this.tracks = Object.freeze(tracks);
    this.#trackMap = trackMap;
    this.#clipMap = clipMap;
    Object.freeze(this);
  }

  /** Total tracks in this project (`0..=64`). */
  get trackCount(): number {
    return this.tracks.length;
  }

  /** Total clips across all tracks (`0..=4096`). */
  get clipCount(): number {
    return this.#clipMap.size;
  }

  /** Look up a track by ID via CWE-1321-safe `Map`. */
  getTrack(id: string): TrackSpec | undefined {
    const validId = validateIdentifier("trackId", id);
    return this.#trackMap.get(validId);
  }

  /** Look up a clip by ID via CWE-1321-safe `Map`. */
  getClip(id: string): StudioClip | undefined {
    const validId = validateIdentifier("clipId", id);
    return this.#clipMap.get(validId);
  }

  /** Return all track IDs in project order. */
  trackIds(): readonly string[] {
    return Array.from(this.#trackMap.keys());
  }

  /** Return all clip IDs in insertion order. */
  clipIds(): readonly string[] {
    return Array.from(this.#clipMap.keys());
  }

  /** Return a fresh validated copy of this `StudioProject`. */
  clone(): StudioProject {
    return new StudioProject({
      id: this.id,
      name: this.name,
      sampleRateHz: this.sampleRateHz,
      tempoBpm: this.tempoBpm,
      ppqn: this.ppqn,
      timeSigNum: this.timeSigNum,
      timeSigDen: this.timeSigDen,
      tracks: this.tracks,
    });
  }
}
