/**
 * Multi-track non-destructive DAW arrangement timeline and sample-accurate
 * block scheduler (`DAW04`).
 *
 * Uses `Map` for all track, source, clip, and scheduler lookup tables
 * (CWE-1321 prototype-pollution immunity) and maintains a per-clip
 * `clipNextTick` cursor with an exhausted sentinel (`CLIP_EXHAUSTED = U64_MAX + 1n`)
 * so finished or future clips are skipped in `O(1)` rather than rescanning
 * `O(clips * frames)` on every audio frame.
 */

import {
  getAutomationClipInternal,
  getMidiClipEvents,
  getTrackInternal,
  getTransportInternal,
  readOwnIndex,
  registerTrackInternal,
} from "./_internal.js";
import {
  ClipInstance,
  ClipSource,
  ClipSourceKind,
  clipSourceLengthTicks,
  cloneClipSourceKind,
  splitClipBounds,
} from "./clip.js";
import {
  ArithmeticOverflowError,
  BufferTooSmallError,
  InvalidParameterError,
  LimitExceededError,
  MAX_CLIPS,
  MAX_SCHEDULED_EVENTS,
  MAX_TRACKS,
  MAX_TRACK_NAME_LEN,
  NotFoundError,
  OverlapError,
  U64_MAX,
  checkedAddU64,
  safeFormatValue,
  utf8ByteLength,
  validateBlockFrames,
  validateBoolean,
  validateI64,
  validatePositiveU64,
  validateU64,
} from "./errors.js";
import { Transport, TransportState, VibhagMarker } from "./transport.js";

/** Sentinel value (`U64_MAX + 1n`) marking a clip as exhausted for the current sweep. */
export const CLIP_EXHAUSTED = U64_MAX + 1n;

/** Track domain kind. */
export const TrackKind = {
  Audio: "Audio",
  Midi: "Midi",
  Instrument: "Instrument",
  Automation: "Automation",
} as const;

export type TrackKind = (typeof TrackKind)[keyof typeof TrackKind];

function validateTrackKind(kind: unknown): TrackKind {
  switch (kind) {
    case TrackKind.Audio:
    case TrackKind.Midi:
    case TrackKind.Instrument:
    case TrackKind.Automation:
      return kind;
    default:
      throw new InvalidParameterError(
        "kind",
        `unknown TrackKind: ${safeFormatValue(kind)}`,
      );
  }
}

function trackKindAccepts(kind: TrackKind, source: ClipSourceKind): boolean {
  return (
    (kind === TrackKind.Audio && source.kind === "audio") ||
    ((kind === TrackKind.Midi || kind === TrackKind.Instrument) &&
      source.kind === "midi") ||
    (kind === TrackKind.Automation && source.kind === "automation")
  );
}

/** Per-track clip overlap policy. */
export const PlacementPolicy = {
  /** Reject overlapping clip placements on the same track. */
  NonOverlapping: "NonOverlapping",
  /** Allow layered / overlapping clip placements on the same track. */
  Layered: "Layered",
} as const;

export type PlacementPolicy =
  (typeof PlacementPolicy)[keyof typeof PlacementPolicy];

function validatePlacementPolicy(policy: unknown): PlacementPolicy {
  switch (policy) {
    case PlacementPolicy.NonOverlapping:
    case PlacementPolicy.Layered:
      return policy;
    default:
      throw new InvalidParameterError(
        "policy",
        `unknown PlacementPolicy: ${safeFormatValue(policy)}`,
      );
  }
}

/** Single arrangement track owning non-destructive `ClipInstance` placements. */
export class Track {
  readonly #id: bigint;
  readonly #name: string;
  readonly #kind: TrackKind;
  #muted: boolean;
  #solo: boolean;
  readonly #policy: PlacementPolicy;
  readonly #clips: ClipInstance[];
  readonly #clipIndexById: Map<bigint, number>;

  constructor(
    id: bigint,
    name: string,
    kind: TrackKind,
    policy: PlacementPolicy,
    muted: boolean = false,
    solo: boolean = false,
    clips: ClipInstance[] = [],
  ) {
    const validId = validatePositiveU64("track_id", id);
    if (typeof name !== "string") {
      throw new InvalidParameterError(
        "name",
        `track name must be a string, got ${safeFormatValue(name)}`,
      );
    }
    const byteLen = utf8ByteLength(name);
    if (byteLen === 0 || byteLen > MAX_TRACK_NAME_LEN) {
      throw new InvalidParameterError(
        "name",
        `track name byte length ${byteLen} out of range 1..=${MAX_TRACK_NAME_LEN}`,
      );
    }
    const validKind = validateTrackKind(kind);
    const validPolicy = validatePlacementPolicy(policy);
    const validMuted = validateBoolean("muted", muted);
    const validSolo = validateBoolean("solo", solo);
    if (!Array.isArray(clips)) {
      throw new InvalidParameterError(
        "clips",
        `clips must be an Array, got ${safeFormatValue(clips)}`,
      );
    }
    if (clips.length > MAX_CLIPS) {
      throw new LimitExceededError("MAX_CLIPS", clips.length, MAX_CLIPS);
    }

    const validatedClips: ClipInstance[] = [];
    const clipIndexById = new Map<bigint, number>();
    for (let i = 0; i < clips.length; i++) {
      const rawClip = readOwnIndex(clips, i);
      if (!(rawClip instanceof ClipInstance)) {
        throw new InvalidParameterError(
          "clips",
          `clip at index ${i} must be a ClipInstance, got ${safeFormatValue(rawClip)}`,
        );
      }
      const c = rawClip.clone();
      if (clipIndexById.has(c.clipId)) {
        throw new InvalidParameterError(
          "clips",
          `duplicate clipId ${c.clipId.toString()} in track clips`,
        );
      }
      if (validPolicy === PlacementPolicy.NonOverlapping) {
        const cEnd = c.timelineEndTick();
        for (let j = 0; j < validatedClips.length; j++) {
          const existing = validatedClips[j];
          const exEnd = existing.timelineEndTick();
          if (c.timelineStartTick < exEnd && existing.timelineStartTick < cEnd) {
            throw new OverlapError("Track NonOverlapping clips");
          }
        }
      }
      clipIndexById.set(c.clipId, validatedClips.length);
      validatedClips.push(c);
    }

    this.#id = validId;
    this.#name = name;
    this.#kind = validKind;
    this.#muted = validMuted;
    this.#solo = validSolo;
    this.#policy = validPolicy;
    this.#clips = validatedClips;
    this.#clipIndexById = clipIndexById;

    registerTrackInternal(this, {
      setMuted: (m: boolean) => {
        this.#muted = m;
      },
      setSolo: (s: boolean) => {
        this.#solo = s;
      },
      clipsView: () => this.#clips,
      pushClip: (clip: ClipInstance) => {
        this.#clipIndexById.set(clip.clipId, this.#clips.length);
        this.#clips.push(clip);
      },
      replaceClip: (index: number, clip: ClipInstance) => {
        this.#clips[index] = clip;
        this.#clipIndexById.set(clip.clipId, index);
      },
      insertClipAfter: (index: number, clip: ClipInstance) => {
        this.#clips.splice(index + 1, 0, clip);
        for (let i = index + 1; i < this.#clips.length; i++) {
          this.#clipIndexById.set(this.#clips[i].clipId, i);
        }
      },
      cloneTrack: () =>
        new Track(
          this.#id,
          this.#name,
          this.#kind,
          this.#policy,
          this.#muted,
          this.#solo,
          this.#clips,
        ),
    });
    Object.freeze(this);
  }

  get id(): bigint {
    return this.#id;
  }

  get name(): string {
    return this.#name;
  }

  get kind(): TrackKind {
    return this.#kind;
  }

  get muted(): boolean {
    return this.#muted;
  }

  get solo(): boolean {
    return this.#solo;
  }

  get policy(): PlacementPolicy {
    return this.#policy;
  }

  /** Defensive copy of clip placements on this track. */
  clips(): ClipInstance[] {
    const out: ClipInstance[] = new Array(this.#clips.length);
    for (let i = 0; i < this.#clips.length; i++) {
      out[i] = this.#clips[i].clone();
    }
    return out;
  }

  /** Number of clip placements on this track. */
  get clipCount(): number {
    return this.#clips.length;
  }

  /** Look up a clip placement index by ID via CWE-1321-safe `Map`. */
  findClipIndex(clipId: bigint): number {
    const validClipId = validateU64("clip_id", clipId);
    const idx = this.#clipIndexById.get(validClipId);
    return idx === undefined ? -1 : idx;
  }
}

/** Sample-accurate event payload emitted by `Timeline.scheduleBlock`. */
export type ScheduledEventKind =
  | {
      readonly type: "NoteOn";
      readonly channel: number;
      readonly note: number;
      readonly velocity: number;
      readonly pitchBendCents: number;
      readonly timbre: number;
      readonly pressure: number;
    }
  | {
      readonly type: "NoteOff";
      readonly channel: number;
      readonly note: number;
    }
  | {
      readonly type: "AutomationValue";
      readonly value: number;
    }
  | {
      readonly type: "AudioSlice";
      readonly sourceId: bigint;
      readonly sourceStartFrame: bigint;
      readonly frameCount: bigint;
      readonly gain: number;
    }
  | {
      readonly type: "LoopWrap";
      readonly fromTick: bigint;
      readonly toTick: bigint;
    }
  | {
      readonly type: "TalaMarker";
      readonly avartan: bigint;
      readonly matra: number;
      readonly vibhag: number;
      readonly marker: VibhagMarker;
    };

/** Sample-accurate event emitted during block scheduling. */
export interface ScheduledEvent {
  /** Frame offset within `[0, blockFrames)`. */
  readonly sampleOffset: number;
  /** Originating track ID (`0n` for transport-level events like `LoopWrap` / `TalaMarker`). */
  readonly trackId: bigint;
  /** Originating clip placement ID (`0n` for transport-level events). */
  readonly clipId: bigint;
  /** Timeline tick at which this event fires. */
  readonly tick: bigint;
  /** Event payload. */
  readonly kind: ScheduledEventKind;
}

interface PendingNoteOff {
  readonly tlOff: bigint;
  readonly channel: number;
  readonly note: number;
}

interface ClipCursor {
  nextTick: bigint;
  // Non-looped MIDI incremental state (avoids O(events * frames) rescans)
  midiNextOnIdx: number;
  midiPendingOffs: PendingNoteOff[];
  // Non-looped Automation incremental state
  autoNextIdx: number;
  // Non-looped Audio emitted flag
  audioEmittedStart: boolean;
}

function saturatingAddU64(a: bigint, b: bigint): bigint {
  const sum = a + b;
  return sum > U64_MAX ? U64_MAX : sum;
}

function saturatingSubU64(a: bigint, b: bigint): bigint {
  return a > b ? a - b : 0n;
}

function kindPriority(kind: ScheduledEventKind): number {
  switch (kind.type) {
    case "NoteOff":
      return 0;
    case "TalaMarker":
      return 1;
    case "AutomationValue":
      return 2;
    case "AudioSlice":
      return 3;
    case "NoteOn":
      return 4;
    case "LoopWrap":
      return 5;
  }
}

function compareScheduledEvents(a: ScheduledEvent, b: ScheduledEvent): number {
  if (a.sampleOffset !== b.sampleOffset) {
    return a.sampleOffset - b.sampleOffset;
  }
  if (a.tick < b.tick) return -1;
  if (a.tick > b.tick) return 1;
  return kindPriority(a.kind) - kindPriority(b.kind);
}

function trackAudibleFlag(track: Track, anySolo: boolean): boolean {
  return anySolo ? track.solo && !track.muted : !track.muted;
}

function cursorUnemitted(tick: bigint, phase: number): bigint {
  if (phase === 0.0) {
    return tick;
  }
  return checkedAddU64(tick, 1n, "scheduleBlock cursorUnemitted");
}

function advanceFramePhase(
  curPhase: number,
  ticksPerFrame: number,
): [bigint, number] {
  const total = curPhase + ticksPerFrame;
  const wholeF = Math.floor(total);
  if (
    !Number.isFinite(wholeF) ||
    wholeF < 0.0 ||
    wholeF >= 18_446_744_073_709_551_616.0
  ) {
    throw new ArithmeticOverflowError("scheduleBlock advanceFramePhase");
  }
  let stepTicks = BigInt(wholeF === 0 ? 0 : wholeF);
  let nextPhase = total - wholeF;
  if (nextPhase < 1.0e-12) {
    nextPhase = 0.0;
  } else if (1.0 - nextPhase < 1.0e-12) {
    stepTicks = checkedAddU64(
      stepTicks,
      1n,
      "scheduleBlock snap stepTicks",
    );
    nextPhase = 0.0;
  }
  return [stepTicks, nextPhase];
}

function sortEpoch(events: ScheduledEvent[], epochStart: number): void {
  if (events.length - epochStart <= 1) {
    return;
  }
  const tail = events.slice(epochStart);
  tail.sort(compareScheduledEvents);
  for (let i = 0; i < tail.length; i++) {
    events[epochStart + i] = tail[i];
  }
}

function pushEvent(
  collected: ScheduledEvent[],
  hasCallerBuffer: boolean,
  capacity: number,
  ev: ScheduledEvent,
): void {
  const nextCount = collected.length + 1;
  if (nextCount > MAX_SCHEDULED_EVENTS && (!hasCallerBuffer || capacity > MAX_SCHEDULED_EVENTS)) {
    throw new LimitExceededError(
      "MAX_SCHEDULED_EVENTS",
      nextCount,
      MAX_SCHEDULED_EVENTS,
    );
  }
  if (hasCallerBuffer && nextCount > capacity) {
    throw new BufferTooSmallError(nextCount, capacity);
  }
  collected.push(ev);
}

function emitLoopWrapNoteOffs(
  tracks: Map<bigint, Track>,
  sources: Map<bigint, ClipSource>,
  sampleOffset: number,
  loopEnd: bigint,
  anySolo: boolean,
  collected: ScheduledEvent[],
  hasCallerBuffer: boolean,
  capacity: number,
): void {
  for (const track of tracks.values()) {
    if (!trackAudibleFlag(track, anySolo)) {
      continue;
    }
    const clips = getTrackInternal(track).clipsView();
    for (let ci = 0; ci < clips.length; ci++) {
      const clip = clips[ci];
      if (clip.muted) {
        continue;
      }
      const clipEnd = clip.timelineEndTick();
      if (loopEnd <= clip.timelineStartTick || loopEnd > clipEnd) {
        continue;
      }
      const src = sources.get(clip.sourceId);
      if (!src || src.source.kind !== "midi") {
        continue;
      }
      const midi = src.source.clip;
      const events = getMidiClipEvents(midi);
      if (!clip.loopEnabled) {
        const clipSrcStart = clip.sourceOffsetTicks;
        for (let i = 0; i < events.length; i++) {
          const ev = events[i];
          if (ev.startTick < clipSrcStart) {
            continue;
          }
          const tlOn = saturatingAddU64(
            clip.timelineStartTick,
            ev.startTick - clipSrcStart,
          );
          if (tlOn >= loopEnd || tlOn >= clipEnd) {
            continue;
          }
          const evEnd = ev.endTick();
          const rawOff = saturatingAddU64(
            clip.timelineStartTick,
            evEnd - clipSrcStart,
          );
          const tlOff = clipEnd < rawOff ? clipEnd : rawOff;
          if (tlOff >= loopEnd) {
            pushEvent(collected, hasCallerBuffer, capacity, {
              sampleOffset,
              trackId: track.id,
              clipId: clip.clipId,
              tick: loopEnd,
              kind: {
                type: "NoteOff",
                channel: ev.channel,
                note: ev.note,
              },
            });
          }
        }
      } else {
        const prevSrc = clip.mapTimelineTickToSource(
          loopEnd - 1n,
          midi.lengthTicks,
        );
        if (prevSrc !== null) {
          for (let i = 0; i < events.length; i++) {
            const ev = events[i];
            if (ev.startTick <= prevSrc && ev.endTick() > prevSrc) {
              pushEvent(collected, hasCallerBuffer, capacity, {
                sampleOffset,
                trackId: track.id,
                clipId: clip.clipId,
                tick: loopEnd,
                kind: {
                  type: "NoteOff",
                  channel: ev.channel,
                  note: ev.note,
                },
              });
            }
          }
        }
      }
    }
  }
}

function emitAudioSlicesAtTick(
  transport: Transport,
  tracks: Map<bigint, Track>,
  sources: Map<bigint, ClipSource>,
  sampleOffset: number,
  tick: bigint,
  remainingFrames: bigint,
  transportLoopEnd: bigint | null,
  anySolo: boolean,
  collected: ScheduledEvent[],
  hasCallerBuffer: boolean,
  capacity: number,
): void {
  const sr = transport.sampleRateHz;
  const ppqn = transport.ppqn;
  const bpm = getTransportInternal(transport).getTempoMap().tempoAtTick(tick);

  for (const track of tracks.values()) {
    if (
      track.kind !== TrackKind.Audio ||
      !trackAudibleFlag(track, anySolo)
    ) {
      continue;
    }
    const clips = getTrackInternal(track).clipsView();
    for (let ci = 0; ci < clips.length; ci++) {
      const clip = clips[ci];
      if (clip.muted) {
        continue;
      }
      const clipEnd = clip.timelineEndTick();
      if (tick < clip.timelineStartTick || tick >= clipEnd) {
        continue;
      }
      const src = sources.get(clip.sourceId);
      if (!src || src.source.kind !== "audio") {
        continue;
      }
      const audio = src.source.clip;
      const srcTick = clip.mapTimelineTickToSource(tick, audio.lengthTicks);
      if (srcTick === null) {
        continue;
      }
      const startFrame = (srcTick * audio.sourceFrames) / audio.lengthTicks;
      if (startFrame > U64_MAX) {
        throw new ArithmeticOverflowError("emitAudioSlices sourceStartFrame");
      }
      const avail = saturatingSubU64(audio.sourceFrames, startFrame);

      let untilTick = clipEnd;
      if (transportLoopEnd !== null && transportLoopEnd > tick) {
        if (transportLoopEnd < untilTick) {
          untilTick = transportLoopEnd;
        }
      }
      if (clip.loopEnabled && clip.loopLengthTicks > 0n) {
        const clipLoopEnd = clip.loopStartTick + clip.loopLengthTicks;
        if (srcTick < clipLoopEnd) {
          const ticksToClipLoop = clipLoopEnd - srcTick;
          const cand = saturatingAddU64(tick, ticksToClipLoop);
          if (cand < untilTick) {
            untilTick = cand;
          }
        }
      }
      const deltaTicks = saturatingSubU64(untilTick, tick);
      let framesToBoundary: bigint;
      if (deltaTicks === 0n) {
        framesToBoundary = 0n;
      } else {
        const fEst = Math.round((Number(deltaTicks) * 60.0 * sr) / (ppqn * bpm));
        if (!Number.isFinite(fEst) || fEst >= 18_446_744_073_709_551_616.0) {
          framesToBoundary = U64_MAX;
        } else {
          const clamped = Math.max(1.0, fEst);
          framesToBoundary = BigInt(clamped);
        }
      }
      let sliceFrames = remainingFrames < avail ? remainingFrames : avail;
      if (framesToBoundary < sliceFrames) {
        sliceFrames = framesToBoundary;
      }
      if (sliceFrames > 0n) {
        pushEvent(collected, hasCallerBuffer, capacity, {
          sampleOffset,
          trackId: track.id,
          clipId: clip.clipId,
          tick,
          kind: {
            type: "AudioSlice",
            sourceId: src.id,
            sourceStartFrame: startFrame,
            frameCount: sliceFrames,
            gain: clip.gain,
          },
        });
      }
    }
  }
}

function emitTickRange(
  transport: Transport,
  tracks: Map<bigint, Track>,
  sources: Map<bigint, ClipSource>,
  emitTalaMarkers: boolean,
  sampleOffset: number,
  loTick: bigint,
  hiTick: bigint,
  remainingFrames: bigint,
  transportLoopEnd: bigint | null,
  skipAudioAtTick: bigint | null,
  anySolo: boolean,
  clipCursors: Map<bigint, ClipCursor>,
  collected: ScheduledEvent[],
  hasCallerBuffer: boolean,
  capacity: number,
): void {
  if (emitTalaMarkers) {
    const tala = getTransportInternal(transport).getTala();
    const matraTicks = tala.matraTicks;
    const firstMatraBoundary =
      loTick % matraTicks === 0n
        ? loTick
        : loTick + (matraTicks - (loTick % matraTicks));
    if (firstMatraBoundary <= U64_MAX) {
      let mTick = firstMatraBoundary;
      while (mTick < hiTick) {
        const pos = tala.positionAtTick(mTick);
        if (pos.isSam || pos.isVibhagStart) {
          pushEvent(collected, hasCallerBuffer, capacity, {
            sampleOffset,
            trackId: 0n,
            clipId: 0n,
            tick: mTick,
            kind: {
              type: "TalaMarker",
              avartan: pos.avartan,
              matra: pos.matra,
              vibhag: pos.vibhag,
              marker: pos.marker,
            },
          });
        }
        const next = mTick + matraTicks;
        if (next > U64_MAX) {
          break;
        }
        mTick = next;
      }
    }
  }

  for (const track of tracks.values()) {
    if (!trackAudibleFlag(track, anySolo)) {
      continue;
    }
    const clips = getTrackInternal(track).clipsView();
    for (let ci = 0; ci < clips.length; ci++) {
      const clip = clips[ci];
      if (clip.muted) {
        continue;
      }

      // Fast O(1) exhausted / future clip guard via clipNextTick sentinel.
      let cursor = clipCursors.get(clip.clipId);
      if (cursor !== undefined && cursor.nextTick >= hiTick) {
        continue;
      }

      const clipEnd = clip.timelineEndTick();
      if (loTick > clipEnd) {
        clipCursors.set(clip.clipId, {
          nextTick: CLIP_EXHAUSTED,
          midiNextOnIdx: 0,
          midiPendingOffs: [],
          autoNextIdx: 0,
          audioEmittedStart: true,
        });
        continue;
      }
      if (hiTick <= clip.timelineStartTick) {
        if (cursor === undefined) {
          clipCursors.set(clip.clipId, {
            nextTick: clip.timelineStartTick,
            midiNextOnIdx: 0,
            midiPendingOffs: [],
            autoNextIdx: 0,
            audioEmittedStart: false,
          });
        } else {
          cursor.nextTick = clip.timelineStartTick;
        }
        continue;
      }

      const overlapLo =
        loTick > clip.timelineStartTick ? loTick : clip.timelineStartTick;
      const overlapHiExclEnd = hiTick < clipEnd ? hiTick : clipEnd;
      const src = sources.get(clip.sourceId);
      if (!src) {
        continue;
      }

      switch (src.source.kind) {
        case "midi": {
          const midi = src.source.clip;
          const events = getMidiClipEvents(midi);
          if (!clip.loopEnabled) {
            const clipSrcStart = clip.sourceOffsetTicks;
            if (cursor === undefined) {
              const pendingOffs: PendingNoteOff[] = [];
              let idx = 0;
              while (idx < events.length) {
                const ev = events[idx];
                if (ev.startTick < clipSrcStart) {
                  idx++;
                  continue;
                }
                const tlOn = saturatingAddU64(
                  clip.timelineStartTick,
                  ev.startTick - clipSrcStart,
                );
                if (tlOn >= clipEnd) {
                  idx = events.length;
                  break;
                }
                if (tlOn >= overlapLo) {
                  break;
                }
                const evEnd = ev.endTick();
                const rawOff = saturatingAddU64(
                  clip.timelineStartTick,
                  evEnd - clipSrcStart,
                );
                const tlOff = clipEnd < rawOff ? clipEnd : rawOff;
                if (tlOff >= loTick) {
                  pendingOffs.push({
                    tlOff,
                    channel: ev.channel,
                    note: ev.note,
                  });
                }
                idx++;
              }
              cursor = {
                nextTick: overlapLo,
                midiNextOnIdx: idx,
                midiPendingOffs: pendingOffs,
                autoNextIdx: 0,
                audioEmittedStart: false,
              };
              clipCursors.set(clip.clipId, cursor);
            }

            // 1. Emit NoteOns in [overlapLo, overlapHiExclEnd) and enqueue future NoteOffs.
            while (cursor.midiNextOnIdx < events.length) {
              const ev = events[cursor.midiNextOnIdx];
              if (ev.startTick < clipSrcStart) {
                cursor.midiNextOnIdx++;
                continue;
              }
              const tlOn = saturatingAddU64(
                clip.timelineStartTick,
                ev.startTick - clipSrcStart,
              );
              if (tlOn >= clipEnd) {
                cursor.midiNextOnIdx = events.length;
                break;
              }
              if (tlOn >= overlapHiExclEnd) {
                break;
              }
              if (tlOn >= overlapLo) {
                pushEvent(collected, hasCallerBuffer, capacity, {
                  sampleOffset,
                  trackId: track.id,
                  clipId: clip.clipId,
                  tick: tlOn,
                  kind: {
                    type: "NoteOn",
                    channel: ev.channel,
                    note: ev.note,
                    velocity: ev.velocity,
                    pitchBendCents: ev.pitchBendCents,
                    timbre: ev.timbre,
                    pressure: ev.pressure,
                  },
                });
              }
              const evEnd = ev.endTick();
              const rawOff = saturatingAddU64(
                clip.timelineStartTick,
                evEnd - clipSrcStart,
              );
              const tlOff = clipEnd < rawOff ? clipEnd : rawOff;
              if (tlOff < hiTick) {
                if (tlOff >= loTick) {
                  pushEvent(collected, hasCallerBuffer, capacity, {
                    sampleOffset,
                    trackId: track.id,
                    clipId: clip.clipId,
                    tick: tlOff,
                    kind: {
                      type: "NoteOff",
                      channel: ev.channel,
                      note: ev.note,
                    },
                  });
                }
              } else {
                cursor.midiPendingOffs.push({
                  tlOff,
                  channel: ev.channel,
                  note: ev.note,
                });
              }
              cursor.midiNextOnIdx++;
            }

            // 2. Emit pending NoteOffs that fall inside [loTick, hiTick) and retain future ones.
            const remainingOffs: PendingNoteOff[] = [];
            let nextTick = CLIP_EXHAUSTED;
            for (let p = 0; p < cursor.midiPendingOffs.length; p++) {
              const off = cursor.midiPendingOffs[p];
              if (off.tlOff < hiTick) {
                if (off.tlOff >= loTick) {
                  pushEvent(collected, hasCallerBuffer, capacity, {
                    sampleOffset,
                    trackId: track.id,
                    clipId: clip.clipId,
                    tick: off.tlOff,
                    kind: {
                      type: "NoteOff",
                      channel: off.channel,
                      note: off.note,
                    },
                  });
                }
              } else {
                remainingOffs.push(off);
                if (off.tlOff < nextTick) {
                  nextTick = off.tlOff;
                }
              }
            }
            cursor.midiPendingOffs = remainingOffs;

            if (cursor.midiNextOnIdx < events.length) {
              const nextEv = events[cursor.midiNextOnIdx];
              const nextOn = saturatingAddU64(
                clip.timelineStartTick,
                nextEv.startTick - clipSrcStart,
              );
              if (nextOn < clipEnd && nextOn < nextTick) {
                nextTick = nextOn;
              }
            }
            cursor.nextTick = nextTick;
          } else {
            // Looped MIDI clip: handle [overlapLo, overlapHiExclEnd) and exact clipEnd.
            const srcLen = midi.lengthTicks;
            for (let tlTick = overlapLo; tlTick < overlapHiExclEnd; tlTick++) {
              const rel = tlTick - clip.timelineStartTick;
              const rawSrc = checkedAddU64(
                clip.sourceOffsetTicks,
                rel,
                "emitTickRange looped midi rawSrc",
              );
              const wrappedNow =
                clip.loopLengthTicks > 0n &&
                rawSrc > clip.loopStartTick &&
                (rawSrc - clip.loopStartTick) % clip.loopLengthTicks === 0n;
              if (wrappedNow) {
                const clipLoopEnd = checkedAddU64(
                  clip.loopStartTick,
                  clip.loopLengthTicks,
                  "emitTickRange clipLoopEnd",
                );
                for (let i = 0; i < events.length; i++) {
                  const ev = events[i];
                  if (
                    ev.startTick < clipLoopEnd &&
                    ev.endTick() >= clipLoopEnd &&
                    ev.startTick >= clip.loopStartTick
                  ) {
                    pushEvent(collected, hasCallerBuffer, capacity, {
                      sampleOffset,
                      trackId: track.id,
                      clipId: clip.clipId,
                      tick: tlTick,
                      kind: {
                        type: "NoteOff",
                        channel: ev.channel,
                        note: ev.note,
                      },
                    });
                  }
                }
              }
              const srcTick = clip.mapTimelineTickToSource(tlTick, srcLen);
              if (srcTick !== null) {
                for (let i = 0; i < events.length; i++) {
                  const ev = events[i];
                  if (ev.startTick === srcTick) {
                    pushEvent(collected, hasCallerBuffer, capacity, {
                      sampleOffset,
                      trackId: track.id,
                      clipId: clip.clipId,
                      tick: tlTick,
                      kind: {
                        type: "NoteOn",
                        channel: ev.channel,
                        note: ev.note,
                        velocity: ev.velocity,
                        pitchBendCents: ev.pitchBendCents,
                        timbre: ev.timbre,
                        pressure: ev.pressure,
                      },
                    });
                  }
                  if (!wrappedNow && ev.endTick() === srcTick) {
                    pushEvent(collected, hasCallerBuffer, capacity, {
                      sampleOffset,
                      trackId: track.id,
                      clipId: clip.clipId,
                      tick: tlTick,
                      kind: {
                        type: "NoteOff",
                        channel: ev.channel,
                        note: ev.note,
                      },
                    });
                  }
                }
              }
            }
            if (loTick <= clipEnd && clipEnd < hiTick) {
              const lastSrc = clip.mapTimelineTickToSource(
                clipEnd - 1n,
                srcLen,
              );
              if (lastSrc !== null) {
                for (let i = 0; i < events.length; i++) {
                  const ev = events[i];
                  if (ev.startTick <= lastSrc && ev.endTick() > lastSrc) {
                    pushEvent(collected, hasCallerBuffer, capacity, {
                      sampleOffset,
                      trackId: track.id,
                      clipId: clip.clipId,
                      tick: clipEnd,
                      kind: {
                        type: "NoteOff",
                        channel: ev.channel,
                        note: ev.note,
                      },
                    });
                  }
                }
              }
            }
            const nextTick = hiTick > clipEnd ? CLIP_EXHAUSTED : hiTick;
            clipCursors.set(clip.clipId, {
              nextTick,
              midiNextOnIdx: 0,
              midiPendingOffs: [],
              autoNextIdx: 0,
              audioEmittedStart: false,
            });
          }
          break;
        }
        case "automation": {
          const auto = src.source.clip;
          const autoInternal = getAutomationClipInternal(auto);
          if (overlapLo >= overlapHiExclEnd) {
            clipCursors.set(clip.clipId, {
              nextTick: CLIP_EXHAUSTED,
              midiNextOnIdx: 0,
              midiPendingOffs: [],
              autoNextIdx: auto.pointCount,
              audioEmittedStart: false,
            });
            continue;
          }
          const srcLen = auto.lengthTicks;
          if (!clip.loopEnabled) {
            const clipSrcStart = clip.sourceOffsetTicks;
            const spanRelLo = overlapLo - clip.timelineStartTick;
            const spanRelHi = overlapHiExclEnd - clip.timelineStartTick;
            const srcLo = saturatingAddU64(clipSrcStart, spanRelLo);
            const rawSrcHi = saturatingAddU64(clipSrcStart, spanRelHi);
            const srcHi = rawSrcHi < srcLen ? rawSrcHi : srcLen;

            if (cursor === undefined) {
              cursor = {
                nextTick: overlapLo,
                midiNextOnIdx: 0,
                midiPendingOffs: [],
                autoNextIdx: autoInternal.lowerBound(srcLo),
                audioEmittedStart: false,
              };
              clipCursors.set(clip.clipId, cursor);
            }
            while (cursor.autoNextIdx < auto.pointCount) {
              const ptTick = autoInternal.tickAt(cursor.autoNextIdx);
              if (ptTick >= srcHi) {
                break;
              }
              if (ptTick >= srcLo) {
                const tlTick = saturatingAddU64(
                  clip.timelineStartTick,
                  ptTick - clipSrcStart,
                );
                pushEvent(collected, hasCallerBuffer, capacity, {
                  sampleOffset,
                  trackId: track.id,
                  clipId: clip.clipId,
                  tick: tlTick,
                  kind: {
                    type: "AutomationValue",
                    value: autoInternal.valueAt(cursor.autoNextIdx),
                  },
                });
              }
              cursor.autoNextIdx++;
            }
            let nextAutoTick = CLIP_EXHAUSTED;
            if (cursor.autoNextIdx < auto.pointCount) {
              const ptTick = autoInternal.tickAt(cursor.autoNextIdx);
              if (ptTick < srcLen) {
                const cand = saturatingAddU64(
                  clip.timelineStartTick,
                  ptTick - clipSrcStart,
                );
                if (cand < clipEnd) {
                  nextAutoTick = cand;
                }
              }
            }
            cursor.nextTick = nextAutoTick;
          } else {
            for (let tlTick = overlapLo; tlTick < overlapHiExclEnd; tlTick++) {
              const srcTick = clip.mapTimelineTickToSource(tlTick, srcLen);
              if (srcTick !== null) {
                const idx = autoInternal.findIndexAtTick(srcTick);
                if (idx >= 0) {
                  pushEvent(collected, hasCallerBuffer, capacity, {
                    sampleOffset,
                    trackId: track.id,
                    clipId: clip.clipId,
                    tick: tlTick,
                    kind: {
                      type: "AutomationValue",
                      value: autoInternal.valueAt(idx),
                    },
                  });
                }
              }
            }
            const nextTick = hiTick >= clipEnd ? CLIP_EXHAUSTED : hiTick;
            clipCursors.set(clip.clipId, {
              nextTick,
              midiNextOnIdx: 0,
              midiPendingOffs: [],
              autoNextIdx: 0,
              audioEmittedStart: false,
            });
          }
          break;
        }
        case "audio": {
          if (overlapLo >= overlapHiExclEnd) {
            clipCursors.set(clip.clipId, {
              nextTick: CLIP_EXHAUSTED,
              midiNextOnIdx: 0,
              midiPendingOffs: [],
              autoNextIdx: 0,
              audioEmittedStart: true,
            });
            continue;
          }
          if (!clip.loopEnabled) {
            if (
              overlapLo === clip.timelineStartTick &&
              skipAudioAtTick !== overlapLo
            ) {
              emitAudioSlicesAtTick(
                transport,
                tracks,
                sources,
                sampleOffset,
                overlapLo,
                remainingFrames,
                transportLoopEnd,
                anySolo,
                collected,
                hasCallerBuffer,
                capacity,
              );
            }
            clipCursors.set(clip.clipId, {
              nextTick: CLIP_EXHAUSTED,
              midiNextOnIdx: 0,
              midiPendingOffs: [],
              autoNextIdx: 0,
              audioEmittedStart: true,
            });
          } else {
            if (
              overlapLo === clip.timelineStartTick &&
              skipAudioAtTick !== overlapLo
            ) {
              emitAudioSlicesAtTick(
                transport,
                tracks,
                sources,
                sampleOffset,
                overlapLo,
                remainingFrames,
                transportLoopEnd,
                anySolo,
                collected,
                hasCallerBuffer,
                capacity,
              );
            } else if (clip.loopLengthTicks > 0n) {
              for (let tlTick = overlapLo; tlTick < overlapHiExclEnd; tlTick++) {
                if (
                  tlTick === skipAudioAtTick ||
                  tlTick === clip.timelineStartTick
                ) {
                  continue;
                }
                const rel = tlTick - clip.timelineStartTick;
                const rawSrc = checkedAddU64(
                  clip.sourceOffsetTicks,
                  rel,
                  "emitTickRange looped audio rawSrc",
                );
                if (
                  rawSrc > clip.loopStartTick &&
                  (rawSrc - clip.loopStartTick) % clip.loopLengthTicks === 0n
                ) {
                  emitAudioSlicesAtTick(
                    transport,
                    tracks,
                    sources,
                    sampleOffset,
                    tlTick,
                    remainingFrames,
                    transportLoopEnd,
                    anySolo,
                    collected,
                    hasCallerBuffer,
                    capacity,
                  );
                }
              }
            }
            // Compute exact next loop boundary tick in O(1)
            let nextAudioTick = CLIP_EXHAUSTED;
            if (clip.loopLengthTicks > 0n && hiTick < clipEnd) {
              const relHi = hiTick - clip.timelineStartTick;
              const rawSrcHi = saturatingAddU64(clip.sourceOffsetTicks, relHi);
              if (rawSrcHi <= clip.loopStartTick) {
                const cand = saturatingAddU64(
                  hiTick,
                  clip.loopStartTick - rawSrcHi + clip.loopLengthTicks,
                );
                if (cand < clipEnd) {
                  nextAudioTick = cand;
                }
              } else {
                const offsetInLoop =
                  (rawSrcHi - clip.loopStartTick) % clip.loopLengthTicks;
                const delta =
                  offsetInLoop === 0n ? 0n : clip.loopLengthTicks - offsetInLoop;
                const cand = saturatingAddU64(hiTick, delta);
                if (cand < clipEnd) {
                  nextAudioTick = cand;
                }
              }
            }
            clipCursors.set(clip.clipId, {
              nextTick: nextAudioTick,
              midiNextOnIdx: 0,
              midiPendingOffs: [],
              autoNextIdx: 0,
              audioEmittedStart: true,
            });
          }
          break;
        }
      }
    }
  }
}

/**
 * Multi-track arrangement timeline and sample-accurate real-time scheduler.
 */
export class Timeline {
  readonly #transport: Transport;
  readonly #tracks: Map<bigint, Track>;
  readonly #sources: Map<bigint, ClipSource>;
  #nextTrackId: bigint;
  #nextSourceId: bigint;
  #nextClipId: bigint;
  #emitTalaMarkers: boolean;

  constructor(ppqn: number, sampleRateHz: number, initialBpm: number) {
    this.#transport = new Transport(ppqn, sampleRateHz, initialBpm);
    this.#tracks = new Map<bigint, Track>();
    this.#sources = new Map<bigint, ClipSource>();
    this.#nextTrackId = 1n;
    this.#nextSourceId = 1n;
    this.#nextClipId = 1n;
    this.#emitTalaMarkers = false;
    Object.freeze(this);
  }

  /** Transport controller for this timeline. */
  get transport(): Transport {
    return this.#transport;
  }

  /** Enable or disable emission of `TalaMarker` events on vibhag/Sam boundaries. */
  setEmitTalaMarkers(enabled: boolean): void {
    this.#emitTalaMarkers = validateBoolean("emit_tala_markers", enabled);
  }

  /** Whether `TalaMarker` emission is currently enabled. */
  get emitTalaMarkers(): boolean {
    return this.#emitTalaMarkers;
  }

  /** Defensive copy of tracks in insertion order. */
  tracks(): Track[] {
    const out: Track[] = [];
    for (const track of this.#tracks.values()) {
      out.push(getTrackInternal(track).cloneTrack());
    }
    return out;
  }

  /** Look up a defensive copy of a track by ID. */
  getTrack(trackId: bigint): Track | undefined {
    const id = validateU64("track_id", trackId);
    const track = this.#tracks.get(id);
    return track ? getTrackInternal(track).cloneTrack() : undefined;
  }

  /** Defensive copy of immutable source clips in registration order. */
  sources(): ClipSource[] {
    const out: ClipSource[] = [];
    for (const src of this.#sources.values()) {
      out.push({ id: src.id, source: cloneClipSourceKind(src.source) });
    }
    return out;
  }

  /** Total clip placements across all tracks. */
  totalClips(): number {
    let total = 0;
    for (const track of this.#tracks.values()) {
      total += track.clipCount;
    }
    return total;
  }

  /** Add a track (bounded by `MAX_TRACKS` and `MAX_TRACK_NAME_LEN`). */
  addTrack(
    name: string,
    kind: TrackKind,
    policy: PlacementPolicy,
  ): bigint {
    if (this.#tracks.size >= MAX_TRACKS) {
      throw new LimitExceededError(
        "MAX_TRACKS",
        this.#tracks.size + 1,
        MAX_TRACKS,
      );
    }
    if (typeof name !== "string") {
      throw new InvalidParameterError(
        "name",
        `track name must be a string, got ${safeFormatValue(name)}`,
      );
    }
    const byteLen = utf8ByteLength(name);
    if (byteLen === 0 || byteLen > MAX_TRACK_NAME_LEN) {
      throw new InvalidParameterError(
        "name",
        `track name byte length ${byteLen} out of range 1..=${MAX_TRACK_NAME_LEN}`,
      );
    }
    const validKind = validateTrackKind(kind);
    const validPolicy = validatePlacementPolicy(policy);
    const id = this.#nextTrackId;
    const nextId = checkedAddU64(id, 1n, "Timeline::addTrack id");

    this.#nextTrackId = nextId;
    this.#tracks.set(id, new Track(id, name, validKind, validPolicy));
    return id;
  }

  /** Set track mute state transactionally. */
  setTrackMute(trackId: bigint, muted: boolean): void {
    const id = validateU64("track_id", trackId);
    const validMuted = validateBoolean("muted", muted);
    const track = this.#tracks.get(id);
    if (!track) {
      throw new NotFoundError("track", id);
    }
    getTrackInternal(track).setMuted(validMuted);
  }

  /** Set track solo state transactionally. */
  setTrackSolo(trackId: bigint, solo: boolean): void {
    const id = validateU64("track_id", trackId);
    const validSolo = validateBoolean("solo", solo);
    const track = this.#tracks.get(id);
    if (!track) {
      throw new NotFoundError("track", id);
    }
    getTrackInternal(track).setSolo(validSolo);
  }

  /** Determine whether `trackId` is audible under DAW solo-in-place rules. */
  isTrackAudible(trackId: bigint): boolean {
    const id = validateU64("track_id", trackId);
    const track = this.#tracks.get(id);
    if (!track) {
      throw new NotFoundError("track", id);
    }
    let anySolo = false;
    for (const t of this.#tracks.values()) {
      if (t.solo) {
        anySolo = true;
        break;
      }
    }
    return trackAudibleFlag(track, anySolo);
  }

  /** Register an immutable source clip in the timeline pool (bounded by `MAX_CLIPS`). */
  registerSource(source: ClipSourceKind): bigint {
    if (this.#sources.size >= MAX_CLIPS) {
      throw new LimitExceededError(
        "MAX_CLIPS",
        this.#sources.size + 1,
        MAX_CLIPS,
      );
    }
    const validated = cloneClipSourceKind(source);
    const id = this.#nextSourceId;
    const nextId = checkedAddU64(id, 1n, "Timeline::registerSource id");

    this.#nextSourceId = nextId;
    this.#sources.set(id, Object.freeze({ id, source: validated }));
    return id;
  }

  /** Look up an immutable source clip by ID (returns defensive clone). */
  getSource(sourceId: bigint): ClipSource | undefined {
    const id = validateU64("source_id", sourceId);
    const found = this.#sources.get(id);
    return found
      ? { id: found.id, source: cloneClipSourceKind(found.source) }
      : undefined;
  }

  /** Place a non-destructive clip instance onto `trackId` referencing `sourceId`. */
  placeClip(
    trackId: bigint,
    sourceId: bigint,
    timelineStartTick: bigint,
    timelineDurationTicks: bigint,
    sourceOffsetTicks: bigint,
    gain: number,
  ): bigint {
    const total = this.totalClips();
    if (total >= MAX_CLIPS) {
      throw new LimitExceededError("MAX_CLIPS", total + 1, MAX_CLIPS);
    }
    const tId = validateU64("track_id", trackId);
    const sId = validateU64("source_id", sourceId);
    const tlStart = validateU64("timeline_start_tick", timelineStartTick);
    const tlDur = validatePositiveU64(
      "timeline_duration_ticks",
      timelineDurationTicks,
    );
    const newEnd = checkedAddU64(tlStart, tlDur, "Timeline::placeClip endTick");
    const srcOffset = validateU64("source_offset_ticks", sourceOffsetTicks);
    const validGain = ClipInstance.validateGain(gain);

    const src = this.#sources.get(sId);
    if (!src) {
      throw new NotFoundError("source", sId);
    }
    const srcLen = clipSourceLengthTicks(src.source);
    if (srcOffset >= srcLen) {
      throw new InvalidParameterError(
        "source_offset_ticks",
        `sourceOffsetTicks ${srcOffset.toString()} must be < source length ${srcLen.toString()}`,
      );
    }

    const track = this.#tracks.get(tId);
    if (!track) {
      throw new NotFoundError("track", tId);
    }
    if (!trackKindAccepts(track.kind, src.source)) {
      throw new InvalidParameterError(
        "source_id",
        "source clip kind does not match track kind",
      );
    }

    const trackInternal = getTrackInternal(track);
    const existingClips = trackInternal.clipsView();
    if (track.policy === PlacementPolicy.NonOverlapping) {
      for (let i = 0; i < existingClips.length; i++) {
        const existing = existingClips[i];
        const exEnd = existing.timelineEndTick();
        if (tlStart < exEnd && existing.timelineStartTick < newEnd) {
          throw new OverlapError("placeClip on NonOverlapping track");
        }
      }
    }

    const clipId = this.#nextClipId;
    const nextId = checkedAddU64(clipId, 1n, "Timeline::placeClip id");

    const instance = new ClipInstance({
      clipId,
      sourceId: sId,
      timelineStartTick: tlStart,
      timelineDurationTicks: tlDur,
      sourceOffsetTicks: srcOffset,
      loopEnabled: false,
      loopStartTick: 0n,
      loopLengthTicks: srcLen,
      gain: validGain,
      muted: false,
    });

    this.#nextClipId = nextId;
    trackInternal.pushClip(instance);
    return clipId;
  }

  /**
   * Non-destructively split `clipId` at `splitTick` into `[leftClipId, rightClipId]`.
   *
   * Never mutates the underlying `ClipSource`. Fails transactionally if
   * `MAX_CLIPS` would be exceeded or `splitTick` is outside `(start, end)`.
   */
  splitClip(
    trackId: bigint,
    clipId: bigint,
    splitTick: bigint,
  ): [bigint, bigint] {
    const total = this.totalClips();
    if (total >= MAX_CLIPS) {
      throw new LimitExceededError("MAX_CLIPS", total + 1, MAX_CLIPS);
    }
    const tId = validateU64("track_id", trackId);
    const cId = validateU64("clip_id", clipId);
    const sTick = validateU64("split_tick", splitTick);

    const track = this.#tracks.get(tId);
    if (!track) {
      throw new NotFoundError("track", tId);
    }
    const clipIdx = track.findClipIndex(cId);
    if (clipIdx < 0) {
      throw new NotFoundError("clip", cId);
    }

    const trackInternal = getTrackInternal(track);
    const clips = trackInternal.clipsView();
    const orig = clips[clipIdx];
    const src = this.#sources.get(orig.sourceId);
    if (!src) {
      throw new NotFoundError("source", orig.sourceId);
    }
    const srcLen = clipSourceLengthTicks(src.source);
    const [leftDuration, rawRightOffset] = splitClipBounds(
      orig.timelineStartTick,
      orig.timelineDurationTicks,
      orig.sourceOffsetTicks,
      sTick,
    );
    const rightDuration = orig.timelineDurationTicks - leftDuration;

    let rightOffset: bigint;
    if (
      orig.loopEnabled &&
      orig.loopLengthTicks > 0n &&
      rawRightOffset >= orig.loopStartTick
    ) {
      rightOffset =
        orig.loopStartTick +
        ((rawRightOffset - orig.loopStartTick) % orig.loopLengthTicks);
    } else {
      if (!orig.loopEnabled && rawRightOffset >= srcLen) {
        throw new InvalidParameterError(
          "split_tick",
          `non-looped split produces right sourceOffsetTicks ${rawRightOffset.toString()} >= source length ${srcLen.toString()}`,
        );
      }
      rightOffset = rawRightOffset;
    }

    const rightId = this.#nextClipId;
    const nextId = checkedAddU64(rightId, 1n, "Timeline::splitClip id");

    const leftClip = new ClipInstance({
      clipId: orig.clipId,
      sourceId: orig.sourceId,
      timelineStartTick: orig.timelineStartTick,
      timelineDurationTicks: leftDuration,
      sourceOffsetTicks: orig.sourceOffsetTicks,
      loopEnabled: orig.loopEnabled,
      loopStartTick: orig.loopStartTick,
      loopLengthTicks: orig.loopLengthTicks,
      gain: orig.gain,
      muted: orig.muted,
    });
    const rightClip = new ClipInstance({
      clipId: rightId,
      sourceId: orig.sourceId,
      timelineStartTick: sTick,
      timelineDurationTicks: rightDuration,
      sourceOffsetTicks: rightOffset,
      loopEnabled: orig.loopEnabled,
      loopStartTick: orig.loopStartTick,
      loopLengthTicks: orig.loopLengthTicks,
      gain: orig.gain,
      muted: orig.muted,
    });

    this.#nextClipId = nextId;
    trackInternal.replaceClip(clipIdx, leftClip);
    trackInternal.insertClipAfter(clipIdx, rightClip);
    return [cId, rightId];
  }

  /**
   * Non-destructively trim `clipId` to `[newStartTick, newStartTick + newDurationTicks)`.
   */
  trimClip(
    trackId: bigint,
    clipId: bigint,
    newStartTick: bigint,
    newDurationTicks: bigint,
  ): void {
    const tId = validateU64("track_id", trackId);
    const cId = validateU64("clip_id", clipId);
    const newStart = validateU64("new_start_tick", newStartTick);
    const newDur = validatePositiveU64("new_duration_ticks", newDurationTicks);
    const newEnd = checkedAddU64(newStart, newDur, "Timeline::trimClip endTick");

    const track = this.#tracks.get(tId);
    if (!track) {
      throw new NotFoundError("track", tId);
    }
    const clipIdx = track.findClipIndex(cId);
    if (clipIdx < 0) {
      throw new NotFoundError("clip", cId);
    }

    const trackInternal = getTrackInternal(track);
    const clips = trackInternal.clipsView();
    const orig = clips[clipIdx];
    const src = this.#sources.get(orig.sourceId);
    if (!src) {
      throw new NotFoundError("source", orig.sourceId);
    }
    const srcLen = clipSourceLengthTicks(src.source);

    let newSourceOffset: bigint;
    if (newStart >= orig.timelineStartTick) {
      const delta = newStart - orig.timelineStartTick;
      const raw = checkedAddU64(
        orig.sourceOffsetTicks,
        delta,
        "Timeline::trimClip sourceOffset",
      );
      if (
        orig.loopEnabled &&
        orig.loopLengthTicks > 0n &&
        raw >= orig.loopStartTick
      ) {
        newSourceOffset =
          orig.loopStartTick + ((raw - orig.loopStartTick) % orig.loopLengthTicks);
      } else if (raw < srcLen) {
        newSourceOffset = raw;
      } else {
        throw new InvalidParameterError(
          "new_start_tick",
          "trim start advances past source clip length",
        );
      }
    } else {
      const delta = orig.timelineStartTick - newStart;
      if (delta > orig.sourceOffsetTicks) {
        throw new InvalidParameterError(
          "new_start_tick",
          "cannot trim start earlier than source offset 0",
        );
      }
      newSourceOffset = orig.sourceOffsetTicks - delta;
    }

    if (track.policy === PlacementPolicy.NonOverlapping) {
      for (let i = 0; i < clips.length; i++) {
        if (i === clipIdx) {
          continue;
        }
        const existing = clips[i];
        const exEnd = existing.timelineEndTick();
        if (newStart < exEnd && existing.timelineStartTick < newEnd) {
          throw new OverlapError("trimClip on NonOverlapping track");
        }
      }
    }

    const updated = new ClipInstance({
      clipId: orig.clipId,
      sourceId: orig.sourceId,
      timelineStartTick: newStart,
      timelineDurationTicks: newDur,
      sourceOffsetTicks: newSourceOffset,
      loopEnabled: orig.loopEnabled,
      loopStartTick: orig.loopStartTick,
      loopLengthTicks: orig.loopLengthTicks,
      gain: orig.gain,
      muted: orig.muted,
    });
    trackInternal.replaceClip(clipIdx, updated);
  }

  /**
   * Non-destructively slip the content inside `clipId` by signed `deltaTicks`
   * without changing `timelineStartTick` or `timelineDurationTicks`.
   */
  slipClip(trackId: bigint, clipId: bigint, deltaTicks: bigint): void {
    const tId = validateU64("track_id", trackId);
    const cId = validateU64("clip_id", clipId);
    const delta = validateI64("delta_ticks", deltaTicks);

    const track = this.#tracks.get(tId);
    if (!track) {
      throw new NotFoundError("track", tId);
    }
    const clipIdx = track.findClipIndex(cId);
    if (clipIdx < 0) {
      throw new NotFoundError("clip", cId);
    }

    const trackInternal = getTrackInternal(track);
    const orig = trackInternal.clipsView()[clipIdx];
    const src = this.#sources.get(orig.sourceId);
    if (!src) {
      throw new NotFoundError("source", orig.sourceId);
    }
    const srcLen = clipSourceLengthTicks(src.source);

    const shifted = orig.sourceOffsetTicks + delta;
    if (shifted < 0n) {
      throw new InvalidParameterError(
        "delta_ticks",
        "slipClip would move sourceOffsetTicks below 0",
      );
    }
    if (shifted > U64_MAX) {
      throw new ArithmeticOverflowError("Timeline::slipClip newOffset");
    }
    if (shifted >= srcLen) {
      throw new InvalidParameterError(
        "delta_ticks",
        `slipClip new sourceOffsetTicks ${shifted.toString()} must be < source length ${srcLen.toString()}`,
      );
    }

    const updated = new ClipInstance({
      clipId: orig.clipId,
      sourceId: orig.sourceId,
      timelineStartTick: orig.timelineStartTick,
      timelineDurationTicks: orig.timelineDurationTicks,
      sourceOffsetTicks: shifted,
      loopEnabled: orig.loopEnabled,
      loopStartTick: orig.loopStartTick,
      loopLengthTicks: orig.loopLengthTicks,
      gain: orig.gain,
      muted: orig.muted,
    });
    trackInternal.replaceClip(clipIdx, updated);
  }

  /** Enable or configure non-destructive clip-level looping inside `clipId`'s source buffer. */
  setClipLoop(
    trackId: bigint,
    clipId: bigint,
    enabled: boolean,
    loopStartTick: bigint,
    loopLengthTicks: bigint,
  ): void {
    const tId = validateU64("track_id", trackId);
    const cId = validateU64("clip_id", clipId);
    const validEnabled = validateBoolean("enabled", enabled);
    const lStart = validateU64("loop_start_tick", loopStartTick);
    const lLen = validateU64("loop_length_ticks", loopLengthTicks);

    const track = this.#tracks.get(tId);
    if (!track) {
      throw new NotFoundError("track", tId);
    }
    const clipIdx = track.findClipIndex(cId);
    if (clipIdx < 0) {
      throw new NotFoundError("clip", cId);
    }

    const trackInternal = getTrackInternal(track);
    const orig = trackInternal.clipsView()[clipIdx];
    const src = this.#sources.get(orig.sourceId);
    if (!src) {
      throw new NotFoundError("source", orig.sourceId);
    }
    const srcLen = clipSourceLengthTicks(src.source);

    if (validEnabled) {
      if (lLen === 0n) {
        throw new InvalidParameterError(
          "loop_length_ticks",
          "clip loopLengthTicks must be >= 1",
        );
      }
      const loopEnd = checkedAddU64(lStart, lLen, "Timeline::setClipLoop loopEnd");
      if (loopEnd > srcLen) {
        throw new InvalidParameterError(
          "loop_length_ticks",
          `clip loop end ${loopEnd.toString()} exceeds source length ${srcLen.toString()}`,
        );
      }
    }

    const updated = new ClipInstance({
      clipId: orig.clipId,
      sourceId: orig.sourceId,
      timelineStartTick: orig.timelineStartTick,
      timelineDurationTicks: orig.timelineDurationTicks,
      sourceOffsetTicks: orig.sourceOffsetTicks,
      loopEnabled: validEnabled,
      loopStartTick: lStart,
      loopLengthTicks: lLen,
      gain: orig.gain,
      muted: orig.muted,
    });
    trackInternal.replaceClip(clipIdx, updated);
  }

  /**
   * Sample-accurate, transactional block scheduler.
   *
   * - When called as `scheduleBlock(blockFrames)`, returns a newly allocated
   *   `ScheduledEvent[]` capped at `MAX_SCHEDULED_EVENTS` (`65,536`).
   * - When called as `scheduleBlock(blockFrames, outEvents)`, writes events into
   *   the caller-supplied buffer `outEvents` (requiring `outEvents.length >= count`)
   *   and returns `count`, throwing `BufferTooSmallError` if capacity is exceeded.
   *
   * On any error, `this.transport` (and `outEvents` when supplied) remains
   * completely unmodified (transactional fail-closed atomicity).
   */
  scheduleBlock(blockFrames: number): ScheduledEvent[];
  scheduleBlock(blockFrames: number, outEvents: ScheduledEvent[]): number;
  scheduleBlock(
    blockFrames: number,
    outEvents?: ScheduledEvent[],
  ): ScheduledEvent[] | number {
    const frames = validateBlockFrames(blockFrames);
    let hasCallerBuffer = false;
    let capacity = MAX_SCHEDULED_EVENTS;
    if (outEvents !== undefined) {
      if (!Array.isArray(outEvents)) {
        throw new InvalidParameterError(
          "out_events",
          `outEvents must be an Array, got ${safeFormatValue(outEvents)}`,
        );
      }
      hasCallerBuffer = true;
      capacity = outEvents.length;
    }

    const transport = this.#transport;
    if (
      transport.state !== TransportState.Playing &&
      transport.state !== TransportState.Recording
    ) {
      return hasCallerBuffer ? 0 : [];
    }

    const sr = transport.sampleRateHz;
    const ppqn = transport.ppqn;
    const loopEnabled = transport.loopEnabled;
    const loopStart = transport.loopStartTick;
    const loopEnd = transport.loopEndTick;
    let loopLen = 0n;
    if (loopEnabled) {
      if (loopStart >= loopEnd) {
        throw new InvalidParameterError(
          "loop_end_tick",
          "loopStartTick must be < loopEndTick",
        );
      }
      loopLen = loopEnd - loopStart;
    }

    let curTick = transport.positionTicks;
    let curPhase = transport.subTickPhase;
    let curSamples = transport.positionSamples;
    const collected: ScheduledEvent[] = [];
    let epochStart = 0;

    let anySolo = false;
    for (const track of this.#tracks.values()) {
      if (track.solo) {
        anySolo = true;
        break;
      }
    }
    const loopEndOpt: bigint | null = loopEnabled ? loopEnd : null;
    const transportInternal = getTransportInternal(transport);
    const tempoMap = transportInternal.getTempoMap();

    // Per-clip cursor map keyed by clipId (CWE-1321 safe) with CLIP_EXHAUSTED
    // sentinel so finished/future clips are skipped in O(1) across frames.
    const clipCursors = new Map<bigint, ClipCursor>();

    for (let f = 0; f < frames; f++) {
      const sampleOffset = f;
      const remainingFrames = BigInt(frames - f);
      let skipAudioAtTick: bigint | null = null;

      if (f === 0 && !(loopEnabled && curTick >= loopEnd)) {
        emitAudioSlicesAtTick(
          transport,
          this.#tracks,
          this.#sources,
          sampleOffset,
          curTick,
          remainingFrames,
          loopEndOpt,
          anySolo,
          collected,
          hasCallerBuffer,
          capacity,
        );
        skipAudioAtTick = curTick;
      }

      // Handle exact boundary loop wrap before advancing frame `f`.
      if (loopEnabled && curTick >= loopEnd) {
        const overshoot = curTick - loopEnd;
        const wrapped = loopStart + (overshoot % loopLen);
        emitLoopWrapNoteOffs(
          this.#tracks,
          this.#sources,
          sampleOffset,
          loopEnd,
          anySolo,
          collected,
          hasCallerBuffer,
          capacity,
        );
        pushEvent(
          collected,
          hasCallerBuffer,
          capacity,
          {
            sampleOffset,
            trackId: 0n,
            clipId: 0n,
            tick: loopEnd,
            kind: {
              type: "LoopWrap",
              fromTick: loopEnd,
              toTick: wrapped,
            },
          },
        );
        sortEpoch(collected, epochStart);
        epochStart = collected.length;
        curTick = wrapped;
        clipCursors.clear();
        emitAudioSlicesAtTick(
          transport,
          this.#tracks,
          this.#sources,
          sampleOffset,
          curTick,
          remainingFrames,
          loopEndOpt,
          anySolo,
          collected,
          hasCallerBuffer,
          capacity,
        );
        skipAudioAtTick = curTick;
      }

      const bpm = tempoMap.tempoAtTick(curTick);
      const ticksPerFrame = (bpm / 60.0) * (ppqn / sr);
      const [stepTicks, nextPhase] = advanceFramePhase(
        curPhase,
        ticksPerFrame,
      );
      const loTick = cursorUnemitted(curTick, curPhase);

      if (loopEnabled) {
        const distToEnd = loopEnd - curTick;
        const crosses =
          stepTicks > distToEnd || (stepTicks === distToEnd && nextPhase > 0.0);

        if (!crosses) {
          const nextTick = checkedAddU64(
            curTick,
            stepTicks,
            "scheduleBlock nextTick",
          );
          const hiTick = cursorUnemitted(nextTick, nextPhase);
          if (loTick < hiTick) {
            emitTickRange(
              transport,
              this.#tracks,
              this.#sources,
              this.#emitTalaMarkers,
              sampleOffset,
              loTick,
              hiTick,
              remainingFrames,
              loopEndOpt,
              skipAudioAtTick,
              anySolo,
              clipCursors,
              collected,
              hasCallerBuffer,
              capacity,
            );
          }
          curTick = nextTick;
          curPhase = nextPhase;
        } else {
          if (loTick < loopEnd) {
            emitTickRange(
              transport,
              this.#tracks,
              this.#sources,
              this.#emitTalaMarkers,
              sampleOffset,
              loTick,
              loopEnd,
              remainingFrames,
              loopEndOpt,
              skipAudioAtTick,
              anySolo,
              clipCursors,
              collected,
              hasCallerBuffer,
              capacity,
            );
          }

          const overshootTicks = stepTicks - distToEnd;
          const fullWraps = overshootTicks / loopLen;
          const remInLoop = overshootTicks % loopLen;

          emitLoopWrapNoteOffs(
            this.#tracks,
            this.#sources,
            sampleOffset,
            loopEnd,
            anySolo,
            collected,
            hasCallerBuffer,
            capacity,
          );
          pushEvent(
            collected,
            hasCallerBuffer,
            capacity,
            {
              sampleOffset,
              trackId: 0n,
              clipId: 0n,
              tick: loopEnd,
              kind: {
                type: "LoopWrap",
                fromTick: loopEnd,
                toTick: loopStart,
              },
            },
          );
          sortEpoch(collected, epochStart);
          epochStart = collected.length;
          clipCursors.clear();

          for (let w = 0n; w < fullWraps; w++) {
            emitAudioSlicesAtTick(
              transport,
              this.#tracks,
              this.#sources,
              sampleOffset,
              loopStart,
              remainingFrames,
              loopEndOpt,
              anySolo,
              collected,
              hasCallerBuffer,
              capacity,
            );
            emitTickRange(
              transport,
              this.#tracks,
              this.#sources,
              this.#emitTalaMarkers,
              sampleOffset,
              loopStart,
              loopEnd,
              remainingFrames,
              loopEndOpt,
              loopStart,
              anySolo,
              clipCursors,
              collected,
              hasCallerBuffer,
              capacity,
            );
            emitLoopWrapNoteOffs(
              this.#tracks,
              this.#sources,
              sampleOffset,
              loopEnd,
              anySolo,
              collected,
              hasCallerBuffer,
              capacity,
            );
            pushEvent(
              collected,
              hasCallerBuffer,
              capacity,
              {
                sampleOffset,
                trackId: 0n,
                clipId: 0n,
                tick: loopEnd,
                kind: {
                  type: "LoopWrap",
                  fromTick: loopEnd,
                  toTick: loopStart,
                },
              },
            );
            sortEpoch(collected, epochStart);
            epochStart = collected.length;
            clipCursors.clear();
          }

          const tailTick = loopStart + remInLoop;
          const tailHi = cursorUnemitted(tailTick, nextPhase);
          emitAudioSlicesAtTick(
            transport,
            this.#tracks,
            this.#sources,
            sampleOffset,
            loopStart,
            remainingFrames,
            loopEndOpt,
            anySolo,
            collected,
            hasCallerBuffer,
            capacity,
          );
          if (loopStart < tailHi) {
            emitTickRange(
              transport,
              this.#tracks,
              this.#sources,
              this.#emitTalaMarkers,
              sampleOffset,
              loopStart,
              tailHi,
              remainingFrames,
              loopEndOpt,
              loopStart,
              anySolo,
              clipCursors,
              collected,
              hasCallerBuffer,
              capacity,
            );
          }
          curTick = tailTick;
          curPhase = nextPhase;
        }
      } else {
        const nextTick = checkedAddU64(
          curTick,
          stepTicks,
          "scheduleBlock nextTick",
        );
        const hiTick = cursorUnemitted(nextTick, nextPhase);
        if (loTick < hiTick) {
          emitTickRange(
            transport,
            this.#tracks,
            this.#sources,
            this.#emitTalaMarkers,
            sampleOffset,
            loTick,
            hiTick,
            remainingFrames,
            null,
            skipAudioAtTick,
            anySolo,
            clipCursors,
            collected,
            hasCallerBuffer,
            capacity,
          );
        }
        curTick = nextTick;
        curPhase = nextPhase;
      }

      curSamples = checkedAddU64(
        curSamples,
        1n,
        "Timeline::scheduleBlock samples",
      );
    }

    sortEpoch(collected, epochStart);

    // Commit caller buffer and transport state ONLY after all events fit and succeeded.
    if (hasCallerBuffer && outEvents !== undefined) {
      for (let i = 0; i < collected.length; i++) {
        outEvents[i] = collected[i];
      }
      transportInternal.commitCursor(curTick, curPhase, curSamples);
      return collected.length;
    }
    transportInternal.commitCursor(curTick, curPhase, curSamples);
    return collected;
  }

  /** Convenience alias for `scheduleBlock`. */
  advanceBlock(blockFrames: number): ScheduledEvent[];
  advanceBlock(blockFrames: number, outEvents: ScheduledEvent[]): number;
  advanceBlock(
    blockFrames: number,
    outEvents?: ScheduledEvent[],
  ): ScheduledEvent[] | number {
    if (outEvents !== undefined) {
      return this.scheduleBlock(blockFrames, outEvents);
    }
    return this.scheduleBlock(blockFrames);
  }

  /** Deep-copy this `Timeline` (used for transactional checks and PBT comparisons). */
  clone(): Timeline {
    const srcTransport = this.#transport;
    const firstBpm = getTransportInternal(srcTransport).getTempoMap().points()[0].bpm;
    const copy = new Timeline(
      srcTransport.ppqn,
      srcTransport.sampleRateHz,
      firstBpm,
    );
    getTransportInternal(copy.#transport).copyStateFrom(srcTransport);

    for (const [id, src] of this.#sources.entries()) {
      copy.#sources.set(
        id,
        Object.freeze({ id, source: cloneClipSourceKind(src.source) }),
      );
    }
    for (const [id, trk] of this.#tracks.entries()) {
      copy.#tracks.set(id, getTrackInternal(trk).cloneTrack());
    }
    copy.#nextTrackId = this.#nextTrackId;
    copy.#nextSourceId = this.#nextSourceId;
    copy.#nextClipId = this.#nextClipId;
    copy.#emitTalaMarkers = this.#emitTalaMarkers;
    return copy;
  }
}
