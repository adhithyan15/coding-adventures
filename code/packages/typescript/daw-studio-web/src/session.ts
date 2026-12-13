/**
 * Unified multi-track DAW studio session engine (`StudioSession`, `DAW07`).
 *
 * Signal flow per sub-block (`<= SUB_BLOCK_FRAMES = 4096`):
 *
 * ```text
 *   Timeline.scheduleBlock(subFrames) + BolScheduler
 *        │
 *        ▼ (sample-accurate NoteOn / NoteOff / Bol slices)
 *   Track[0..N-1] StudioInstrument.renderStereoSlice
 *        │
 *        ▼
 *   TrackFxChain (ParametricEq -> Compressor -> TapeDelay -> FdnReverb)
 *        │
 *        ▼
 *   daw-mixer ChannelStrip (gainDb, pan, mute, solo-in-place) -> Master AudioBlock
 *        │
 *        ▼
 *   daw-mixer SafetyLimiter (brickwall <= 1.0, FTZ 1e-30) -> (left, right)
 * ```
 */

import {
  AudioBlock,
  ChannelStrip,
  SafetyLimiter,
} from "@coding-adventures/daw-mixer";
import {
  MidiClip,
  NoteEvent,
  PlacementPolicy,
  Timeline,
  TrackKind,
  TransportState,
  midiSource,
  type ScheduledEvent,
} from "@coding-adventures/daw-timeline";
import { Bol, parseBols } from "@coding-adventures/indian-percussion";
import {
  PCMBuffer,
  PCMFormat,
  floatToPcm16,
  toWavBytes,
} from "@coding-adventures/pcm-audio";

import {
  MAX_CLIPS,
  MAX_GAIN_DB,
  MAX_PPQN,
  MAX_TEMPO_BPM,
  MAX_TRACKS,
  MIN_GAIN_DB,
  MIN_PPQN,
  MIN_TEMPO_BPM,
  SUB_BLOCK_FRAMES,
} from "./constants.js";
import {
  WebHostError,
  clampUnitOutput,
  safeFormatValue,
  validateBoolean,
  validateFiniteInRange,
  validateIdentifier,
  validateSafeIntInRange,
  validateSessionSampleRate,
  validateStereoRenderBuffers,
  validateWavBounceParams,
} from "./errors.js";
import { TrackFxChain } from "./fx.js";
import { StudioInstrument } from "./instruments.js";
import { projectFromJson, projectToJson } from "./json.js";
import {
  StudioProject,
  validateTrackFxConfig,
  validateTrackSpec,
  type StudioClip,
  type TrackFxConfig,
  type TrackSpec,
} from "./types.js";

interface ScheduledBolPoint {
  readonly tick: number;
  readonly bol: Bol;
  readonly velocity: number;
}

interface TrackRuntime {
  spec: TrackSpec;
  readonly timelineTrackId: bigint;
  readonly instrument: StudioInstrument;
  readonly fx: TrackFxChain;
  readonly strip: ChannelStrip;
  readonly bolEvents: ScheduledBolPoint[];
}

interface IndexedSubEvent {
  readonly sampleOffset: number;
  readonly track: TrackRuntime;
  readonly kind:
    | { readonly type: "NoteOn"; readonly channel: number; readonly note: number; readonly velocity: number; readonly pitchBendCents: number }
    | { readonly type: "NoteOff"; readonly channel: number; readonly note: number }
    | { readonly type: "Bol"; readonly bol: Bol; readonly velocity: number };
}

function buildBolSchedule(clips: readonly StudioClip[], ppqn: number): ScheduledBolPoint[] {
  const out: ScheduledBolPoint[] = [];
  for (let i = 0; i < clips.length; i += 1) {
    const clip = clips[i];
    if (clip.bols === undefined || clip.bols.length === 0) {
      continue;
    }
    const seq = parseBols(clip.bols);
    const clipEnd = clip.startTick + clip.durationTicks;
    for (let e = 0; e < seq.events.length; e += 1) {
      const ev = seq.events[e];
      if (ev.bol === Bol.Rest || ev.velocity <= 0.0) {
        continue;
      }
      const tick = clip.startTick + Math.round(ev.beatOffset * ppqn);
      if (tick >= clip.startTick && tick < clipEnd) {
        out.push({ tick, bol: ev.bol, velocity: ev.velocity });
      }
    }
  }
  out.sort((a, b) => a.tick - b.tick);
  return out;
}

function buildTrackRuntime(
  timeline: Timeline,
  spec: TrackSpec,
  sampleRateHz: number,
  ppqn: number,
): TrackRuntime {
  const tlTrackId = timeline.addTrack(
    spec.name,
    TrackKind.Instrument,
    PlacementPolicy.Layered,
  );
  timeline.setTrackMute(tlTrackId, spec.mute);
  timeline.setTrackSolo(tlTrackId, spec.solo);

  for (let c = 0; c < spec.clips.length; c += 1) {
    const clip = spec.clips[c];
    const noteEvents: NoteEvent[] = [];
    for (let n = 0; n < clip.notes.length; n += 1) {
      const nt = clip.notes[n];
      if (nt.startTick >= clip.durationTicks) {
        continue;
      }
      const effDuration = Math.min(nt.durationTicks, clip.durationTicks - nt.startTick);
      if (effDuration <= 0) {
        continue;
      }
      noteEvents.push(
        new NoteEvent(
          BigInt(nt.startTick),
          BigInt(effDuration),
          spec.midiChannel,
          nt.note,
          nt.velocity,
          nt.pitchBendCents,
          0.0,
          0.0,
        ),
      );
    }
    const midiClip = new MidiClip(BigInt(clip.durationTicks), noteEvents);
    const sourceId = timeline.registerSource(midiSource(midiClip));
    timeline.placeClip(
      tlTrackId,
      sourceId,
      BigInt(clip.startTick),
      BigInt(clip.durationTicks),
      0n,
      1.0,
    );
  }

  const strip = new ChannelStrip(0);
  strip.setGainDb(spec.gainDb);
  strip.setPan(spec.pan);
  strip.setMute(spec.mute);
  strip.setSolo(spec.solo);

  return {
    spec,
    timelineTrackId: tlTrackId,
    instrument: new StudioInstrument(spec.instrument, sampleRateHz),
    fx: new TrackFxChain(sampleRateHz, spec.fx),
    strip,
    bolEvents: buildBolSchedule(spec.clips, ppqn),
  };
}

/**
 * Multi-track DAW07 studio session engine over `Float64Array` audio buffers.
 */
export class StudioSession {
  #id: string;
  #name: string;
  #sampleRateHz: number;
  #tempoBpm: number;
  #ppqn: number;
  #timeSigNum: number;
  #timeSigDen: number;
  #timeline: Timeline;
  #tracksById: Map<string, TrackRuntime>;
  #tracksByTimelineId: Map<bigint, TrackRuntime>;
  #clipsById: Map<string, StudioClip>;
  #limiter: SafetyLimiter;

  constructor(sampleRateHz = 44100.0, tempoBpm = 120.0, ppqn = 480) {
    const sr = validateSessionSampleRate(sampleRateHz);
    const bpm = validateFiniteInRange("tempoBpm", tempoBpm, MIN_TEMPO_BPM, MAX_TEMPO_BPM);
    const validPpqn = validateSafeIntInRange("ppqn", ppqn, MIN_PPQN, MAX_PPQN);

    this.#id = "studio-project";
    this.#name = "Untitled Session";
    this.#sampleRateHz = sr;
    this.#tempoBpm = bpm;
    this.#ppqn = validPpqn;
    this.#timeSigNum = 4;
    this.#timeSigDen = 4;
    this.#timeline = new Timeline(validPpqn, sr, bpm);
    this.#tracksById = new Map<string, TrackRuntime>();
    this.#tracksByTimelineId = new Map<bigint, TrackRuntime>();
    this.#clipsById = new Map<string, StudioClip>();
    this.#limiter = new SafetyLimiter(2, sr, {
      ceilingLinear: 1.0,
      lookaheadSeconds: 0.0,
      releaseSeconds: 0.05,
    });
  }

  /** Construct a `StudioSession` directly from a validated `StudioProject`. */
  static fromProject(project: StudioProject): StudioSession {
    if (!(project instanceof StudioProject)) {
      throw new WebHostError(
        "INVALID_PARAMETER",
        `project must be a StudioProject, got ${safeFormatValue(project)}`,
      );
    }
    const session = new StudioSession(project.sampleRateHz, project.tempoBpm, project.ppqn);
    session.loadProject(project);
    return session;
  }

  /** Construct a `StudioSession` from a JSON project string or UTF-8 bytes. */
  static fromJson(input: string | Uint8Array): StudioSession {
    const project = projectFromJson(input);
    return StudioSession.fromProject(project);
  }

  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  get tempoBpm(): number {
    return this.#tempoBpm;
  }

  get ppqn(): number {
    return this.#ppqn;
  }

  get trackCount(): number {
    return this.#tracksById.size;
  }

  get clipCount(): number {
    return this.#clipsById.size;
  }

  get transportState(): TransportState {
    return this.#timeline.transport.state;
  }

  get positionTicks(): number {
    return Number(this.#timeline.transport.positionTicks);
  }

  /**
   * Transactionally replace the session's project state from a `StudioProject` or JSON payload.
   * On any error, the previous session state remains completely untouched.
   */
  loadProject(projectOrJson: StudioProject | string | Uint8Array): void {
    const project =
      projectOrJson instanceof StudioProject
        ? projectOrJson.clone()
        : projectFromJson(projectOrJson);

    const nextTimeline = new Timeline(project.ppqn, project.sampleRateHz, project.tempoBpm);
    const nextTracksById = new Map<string, TrackRuntime>();
    const nextTracksByTimelineId = new Map<bigint, TrackRuntime>();
    const nextClipsById = new Map<string, StudioClip>();

    for (let t = 0; t < project.tracks.length; t += 1) {
      const spec = project.tracks[t];
      const runtime = buildTrackRuntime(nextTimeline, spec, project.sampleRateHz, project.ppqn);
      nextTracksById.set(spec.id, runtime);
      nextTracksByTimelineId.set(runtime.timelineTrackId, runtime);
      for (let c = 0; c < spec.clips.length; c += 1) {
        nextClipsById.set(spec.clips[c].id, spec.clips[c]);
      }
    }

    const nextLimiter = new SafetyLimiter(2, project.sampleRateHz, {
      ceilingLinear: 1.0,
      lookaheadSeconds: 0.0,
      releaseSeconds: 0.05,
    });

    this.#id = project.id;
    this.#name = project.name;
    this.#sampleRateHz = project.sampleRateHz;
    this.#tempoBpm = project.tempoBpm;
    this.#ppqn = project.ppqn;
    this.#timeSigNum = project.timeSigNum;
    this.#timeSigDen = project.timeSigDen;
    this.#timeline = nextTimeline;
    this.#tracksById = nextTracksById;
    this.#tracksByTimelineId = nextTracksByTimelineId;
    this.#clipsById = nextClipsById;
    this.#limiter = nextLimiter;
  }

  /** Export the current session configuration and tracks as an immutable `StudioProject`. */
  toProject(): StudioProject {
    const tracks: TrackSpec[] = [];
    for (const rt of this.#tracksById.values()) {
      tracks.push(rt.spec);
    }
    return new StudioProject({
      id: this.#id,
      name: this.#name,
      sampleRateHz: this.#sampleRateHz,
      tempoBpm: this.#tempoBpm,
      ppqn: this.#ppqn,
      timeSigNum: this.#timeSigNum,
      timeSigDen: this.#timeSigDen,
      tracks,
    });
  }

  /** Serialize the current session as deterministic JSON (`projectToJson`). */
  saveJson(): string {
    return projectToJson(this.toProject());
  }

  /** Add a single validated `TrackSpec` to the session. */
  addTrack(rawSpec: TrackSpec): void {
    const spec = validateTrackSpec(rawSpec);
    if (this.#tracksById.size >= MAX_TRACKS) {
      throw new WebHostError(
        "LIMIT_EXCEEDED",
        `track count exceeds MAX_TRACKS=${MAX_TRACKS}`,
      );
    }
    if (this.#tracksById.has(spec.id)) {
      throw new WebHostError("INVALID_PARAMETER", `duplicate track id '${spec.id}'`);
    }
    if (this.#clipsById.size + spec.clips.length > MAX_CLIPS) {
      throw new WebHostError(
        "LIMIT_EXCEEDED",
        `total clip count exceeds MAX_CLIPS=${MAX_CLIPS}`,
      );
    }
    for (let c = 0; c < spec.clips.length; c += 1) {
      const clipId = spec.clips[c].id;
      if (this.#clipsById.has(clipId)) {
        throw new WebHostError("INVALID_PARAMETER", `duplicate clip id '${clipId}'`);
      }
    }

    const runtime = buildTrackRuntime(this.#timeline, spec, this.#sampleRateHz, this.#ppqn);
    this.#tracksById.set(spec.id, runtime);
    this.#tracksByTimelineId.set(runtime.timelineTrackId, runtime);
    for (let c = 0; c < spec.clips.length; c += 1) {
      this.#clipsById.set(spec.clips[c].id, spec.clips[c]);
    }
  }

  /** Look up a track specification by ID via CWE-1321-safe `Map`. */
  getTrack(trackId: string): TrackSpec | undefined {
    const id = validateIdentifier("trackId", trackId);
    return this.#tracksById.get(id)?.spec;
  }

  /** Look up a clip specification by ID via CWE-1321-safe `Map`. */
  getClip(clipId: string): StudioClip | undefined {
    const id = validateIdentifier("clipId", clipId);
    return this.#clipsById.get(id);
  }

  play(): void {
    this.#timeline.transport.setState(TransportState.Playing);
  }

  pause(): void {
    this.#timeline.transport.setState(TransportState.Paused);
  }

  stop(): void {
    this.#timeline.transport.setState(TransportState.Stopped);
    for (const rt of this.#tracksById.values()) {
      rt.instrument.reset();
      rt.fx.reset();
    }
    this.#limiter.reset();
  }

  seekTick(tick: number): void {
    const validTick = validateSafeIntInRange("tick", tick, 0, Number.MAX_SAFE_INTEGER);
    this.#timeline.transport.locateTick(BigInt(validTick));
  }

  setLoopRegion(startTick: number, endTick: number): void {
    const start = validateSafeIntInRange("startTick", startTick, 0, Number.MAX_SAFE_INTEGER);
    const end = validateSafeIntInRange("endTick", endTick, 1, Number.MAX_SAFE_INTEGER);
    if (start >= end) {
      throw new WebHostError("INVALID_PARAMETER", "loop startTick must be < endTick");
    }
    this.#timeline.transport.setLoopRegion(BigInt(start), BigInt(end));
  }

  setLoopEnabled(enabled: boolean): void {
    this.#timeline.transport.setLoopEnabled(validateBoolean("enabled", enabled));
  }

  setTrackGainDb(trackId: string, gainDb: number): void {
    const rt = this.#requireTrack(trackId);
    const db = validateFiniteInRange("gainDb", gainDb, MIN_GAIN_DB, MAX_GAIN_DB);
    rt.strip.setGainDb(db);
    rt.spec = Object.freeze({ ...rt.spec, gainDb: db });
  }

  setTrackPan(trackId: string, pan: number): void {
    const rt = this.#requireTrack(trackId);
    const p = validateFiniteInRange("pan", pan, -1.0, 1.0);
    rt.strip.setPan(p);
    rt.spec = Object.freeze({ ...rt.spec, pan: p });
  }

  setTrackMute(trackId: string, mute: boolean): void {
    const rt = this.#requireTrack(trackId);
    const m = validateBoolean("mute", mute);
    rt.strip.setMute(m);
    this.#timeline.setTrackMute(rt.timelineTrackId, m);
    rt.spec = Object.freeze({ ...rt.spec, mute: m });
  }

  setTrackSolo(trackId: string, solo: boolean): void {
    const rt = this.#requireTrack(trackId);
    const s = validateBoolean("solo", solo);
    rt.strip.setSolo(s);
    this.#timeline.setTrackSolo(rt.timelineTrackId, s);
    rt.spec = Object.freeze({ ...rt.spec, solo: s });
  }

  setTrackFx(trackId: string, fxConfig: TrackFxConfig): void {
    const rt = this.#requireTrack(trackId);
    const validFx = validateTrackFxConfig(fxConfig);
    rt.fx.updateConfig(validFx);
    rt.spec = Object.freeze({ ...rt.spec, fx: validFx });
  }

  /** Trigger a live MIDI note-on on `trackId`. */
  triggerNoteOn(trackId: string, note: number, velocity: number, pitchBendCents = 0.0): void {
    const rt = this.#requireTrack(trackId);
    const n = validateSafeIntInRange("note", note, 0, 127);
    const vel = validateFiniteInRange("velocity", velocity, 0.0, 1.0);
    const bend = validateFiniteInRange("pitchBendCents", pitchBendCents, -9600.0, 9600.0);
    rt.instrument.noteOn(rt.spec.midiChannel, n, vel, bend);
  }

  /** Trigger a live MIDI note-off on `trackId`. */
  triggerNoteOff(trackId: string, note: number): void {
    const rt = this.#requireTrack(trackId);
    const n = validateSafeIntInRange("note", note, 0, 127);
    rt.instrument.noteOff(rt.spec.midiChannel, n);
  }

  /** Trigger a live percussion *Bol* stroke on `trackId`. */
  triggerBol(trackId: string, bol: Bol, velocity: number): void {
    const rt = this.#requireTrack(trackId);
    const vel = validateFiniteInRange("velocity", velocity, 0.0, 1.0);
    rt.instrument.triggerBol(bol, vel);
  }

  /**
   * Render `left.length` (`1..=65536`) stereo frames into `left` and `right`.
   * Internally chunks to `<= SUB_BLOCK_FRAMES` (`4096`), applies per-track FX
   * and `ChannelStrip` mixing + `SafetyLimiter`, clamps to `[-1.0, 1.0]`, and
   * canonicalizes subnormals / `-0.0` via FTZ (`1e-30`).
   */
  renderBlock(left: Float64Array, right: Float64Array): void {
    const frames = validateStereoRenderBuffers(left, right);
    const stagedL = new Float64Array(frames);
    const stagedR = new Float64Array(frames);

    let offset = 0;
    while (offset < frames) {
      const subFrames = Math.min(SUB_BLOCK_FRAMES, frames - offset);
      this.#renderSubBlock(stagedL, stagedR, offset, subFrames);
      offset += subFrames;
    }

    left.set(stagedL);
    right.set(stagedR);
  }

  /**
   * Perform a deterministic offline stereo-to-mono bounce into 16-bit RIFF/WAVE
   * bytes via `@coding-adventures/pcm-audio`.
   */
  bounceWavBytes(durationSeconds: number): Uint8Array {
    const totalFrames = validateWavBounceParams(this.#sampleRateHz, durationSeconds);
    const staged = StudioSession.fromProject(this.toProject());
    staged.play();

    const monoPcm = new Int16Array(totalFrames);
    const chunkL = new Float64Array(SUB_BLOCK_FRAMES);
    const chunkR = new Float64Array(SUB_BLOCK_FRAMES);
    let clippedCount: number = 0;
    let offset: number = 0;

    while (offset < totalFrames) {
      const subFrames: number = Math.min(SUB_BLOCK_FRAMES, totalFrames - offset);
      const subL = chunkL.subarray(0, subFrames);
      const subR = chunkR.subarray(0, subFrames);
      staged.renderBlock(subL, subR);
      for (let i: number = 0; i < subFrames; i += 1) {
        const mono: number = 0.5 * (subL[i] + subR[i]);
        const [sample16, clipped] = floatToPcm16(mono);
        const dstIdx: number = Number(offset + i);
        monoPcm[dstIdx] = sample16;
        if (clipped) {
          clippedCount += 1;
        }
      }
      offset = Number(offset + subFrames);
    }

    const fmt = new PCMFormat(this.#sampleRateHz, 1, 16);
    const pcmBuffer = new PCMBuffer(monoPcm, fmt, 0.0, clippedCount);
    return toWavBytes(pcmBuffer);
  }

  #requireTrack(trackId: string): TrackRuntime {
    const id = validateIdentifier("trackId", trackId);
    const rt = this.#tracksById.get(id);
    if (rt === undefined) {
      throw new WebHostError("INVALID_PARAMETER", `unknown trackId '${id}'`);
    }
    return rt;
  }

  #collectBolEventsForSubBlock(
    prevTick: number,
    nextTick: number,
    subFrames: number,
    events: ScheduledEvent[],
    out: IndexedSubEvent[],
  ): void {
    let wrapTick: number | null = null;
    for (let i = 0; i < events.length; i += 1) {
      if (events[i].kind.type === "LoopWrap") {
        const lw = events[i].kind as { readonly type: "LoopWrap"; readonly fromTick: bigint };
        wrapTick = Number(lw.fromTick);
        break;
      }
    }

    const ranges: Array<readonly [number, number]> = [];
    if (wrapTick !== null && nextTick < prevTick) {
      ranges.push([prevTick, wrapTick]);
      ranges.push([Number(this.#timeline.transport.loopStartTick), nextTick]);
    } else if (nextTick > prevTick) {
      ranges.push([prevTick, nextTick]);
    }
    if (ranges.length === 0) {
      return;
    }

    let totalTicks = 0;
    for (let r = 0; r < ranges.length; r += 1) {
      totalTicks += Math.max(0, ranges[r][1] - ranges[r][0]);
    }
    if (totalTicks <= 0) {
      return;
    }

    for (const rt of this.#tracksById.values()) {
      if (rt.bolEvents.length === 0) {
        continue;
      }
      let rangeTickOffset = 0;
      for (let r = 0; r < ranges.length; r += 1) {
        const [lo, hi] = ranges[r];
        for (let b = 0; b < rt.bolEvents.length; b += 1) {
          const bev = rt.bolEvents[b];
          if (bev.tick >= lo && bev.tick < hi) {
            const relTick = rangeTickOffset + (bev.tick - lo);
            const sampleOffset = Math.min(
              subFrames - 1,
              Math.max(0, Math.floor((relTick / totalTicks) * subFrames)),
            );
            out.push({
              sampleOffset,
              track: rt,
              kind: { type: "Bol", bol: bev.bol, velocity: bev.velocity },
            });
          }
        }
        rangeTickOffset += Math.max(0, hi - lo);
      }
    }
  }

  #renderSubBlock(
    outL: Float64Array,
    outR: Float64Array,
    outOffset: number,
    subFrames: number,
  ): void {
    const prevTick = Number(this.#timeline.transport.positionTicks);
    const tlEvents = this.#timeline.scheduleBlock(subFrames);
    const nextTick = Number(this.#timeline.transport.positionTicks);

    const subEvents: IndexedSubEvent[] = [];
    for (let i = 0; i < tlEvents.length; i += 1) {
      const ev = tlEvents[i];
      if (ev.trackId === 0n) {
        continue;
      }
      const rt = this.#tracksByTimelineId.get(ev.trackId);
      if (rt === undefined) {
        continue;
      }
      if (ev.kind.type === "NoteOn") {
        subEvents.push({
          sampleOffset: ev.sampleOffset,
          track: rt,
          kind: {
            type: "NoteOn",
            channel: ev.kind.channel,
            note: ev.kind.note,
            velocity: ev.kind.velocity / 127.0,
            pitchBendCents: ev.kind.pitchBendCents,
          },
        });
      } else if (ev.kind.type === "NoteOff") {
        subEvents.push({
          sampleOffset: ev.sampleOffset,
          track: rt,
          kind: {
            type: "NoteOff",
            channel: ev.kind.channel,
            note: ev.kind.note,
          },
        });
      }
    }

    if (
      this.#timeline.transport.state === TransportState.Playing ||
      this.#timeline.transport.state === TransportState.Recording
    ) {
      this.#collectBolEventsForSubBlock(prevTick, nextTick, subFrames, tlEvents, subEvents);
    }

    subEvents.sort((a, b) => {
      if (a.sampleOffset !== b.sampleOffset) {
        return a.sampleOffset - b.sampleOffset;
      }
      const prio = (k: IndexedSubEvent["kind"]): number =>
        k.type === "NoteOff" ? 0 : k.type === "NoteOn" ? 1 : 2;
      return prio(a.kind) - prio(b.kind);
    });

    let anySolo = false;
    for (const rt of this.#tracksById.values()) {
      if (rt.strip.isSoloed) {
        anySolo = true;
        break;
      }
    }

    const masterBlock = new AudioBlock(2, subFrames, this.#sampleRateHz);
    const stripInBlock = new AudioBlock(2, subFrames, this.#sampleRateHz);
    const stripOutBlock = new AudioBlock(2, subFrames, this.#sampleRateHz);

    for (const rt of this.#tracksById.values()) {
      const trackL = stripInBlock.channelMut(0);
      const trackR = stripInBlock.channelMut(1);
      trackL.fill(0.0);
      trackR.fill(0.0);

      let cursor = 0;
      for (let e = 0; e < subEvents.length; e += 1) {
        const sev = subEvents[e];
        if (sev.track !== rt) {
          continue;
        }
        if (sev.sampleOffset > cursor) {
          rt.instrument.renderStereoSlice(trackL, trackR, cursor, sev.sampleOffset - cursor);
          cursor = sev.sampleOffset;
        }
        if (sev.kind.type === "NoteOn") {
          rt.instrument.noteOn(
            sev.kind.channel,
            sev.kind.note,
            sev.kind.velocity,
            sev.kind.pitchBendCents,
          );
        } else if (sev.kind.type === "NoteOff") {
          rt.instrument.noteOff(sev.kind.channel, sev.kind.note);
        } else {
          rt.instrument.triggerBol(sev.kind.bol, sev.kind.velocity);
        }
      }

      if (cursor < subFrames) {
        rt.instrument.renderStereoSlice(trackL, trackR, cursor, subFrames - cursor);
      }

      rt.fx.processStereo([trackL, trackR]);
      rt.strip.processInto(stripInBlock, anySolo, stripOutBlock);
      masterBlock.accumulateFrom(stripOutBlock, 1.0);
    }

    this.#limiter.processBlock(masterBlock);
    const mL = masterBlock.channelMut(0);
    const mR = masterBlock.channelMut(1);
    for (let i = 0; i < subFrames; i += 1) {
      outL[outOffset + i] = clampUnitOutput(mL[i]);
      outR[outOffset + i] = clampUnitOutput(mR[i]);
    }
  }
}
