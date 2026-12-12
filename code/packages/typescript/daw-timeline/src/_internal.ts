/**
 * Package-internal WeakMap bridge and own-property helpers (`DAW04`).
 *
 * This module is NOT re-exported by `src/index.ts` and is unreachable via
 * `package.json` `"exports"` (`"."` only). External callers can never obtain
 * mutable internal arrays, cursors, or bypass validation.
 */

import type {
  AutomationClip,
  ClipInstance,
  MidiClip,
  NoteEvent,
} from "./clip.js";
import type { TalaGrid, TempoMap, Transport } from "./transport.js";
import type { Track } from "./timeline.js";

const hasOwn = Object.prototype.hasOwnProperty;

/** Return true if `value` is a non-null, non-array, non-typed-array object. */
export function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return (
    value !== null &&
    value !== undefined &&
    typeof value === "object" &&
    !Array.isArray(value) &&
    !ArrayBuffer.isView(value)
  );
}

/** Read an own property from `obj`, ignoring `Object.prototype` (CWE-1321). */
export function readOwnProp(obj: object, key: string): unknown {
  return hasOwn.call(obj, key) ? (obj as Record<string, unknown>)[key] : undefined;
}

/** Read an own indexed element from an array, ignoring `Object.prototype` (CWE-1321). */
export function readOwnIndex<T>(arr: readonly T[], index: number): unknown {
  return hasOwn.call(arr, index) ? arr[index] : undefined;
}

export interface AutomationClipInternal {
  tickAt(index: number): bigint;
  valueAt(index: number): number;
  lowerBound(targetTick: bigint): number;
  findIndexAtTick(tick: bigint): number;
}

export interface TransportInternal {
  getTempoMap(): TempoMap;
  getTala(): TalaGrid;
  commitCursor(
    positionTicks: bigint,
    subTickPhase: number,
    positionSamples: bigint,
  ): void;
  copyStateFrom(src: Transport): void;
}

export interface TrackInternal {
  setMuted(muted: boolean): void;
  setSolo(solo: boolean): void;
  clipsView(): readonly ClipInstance[];
  pushClip(clip: ClipInstance): void;
  replaceClip(index: number, clip: ClipInstance): void;
  insertClipAfter(index: number, clip: ClipInstance): void;
  cloneTrack(): Track;
}

const midiClipEventsMap = new WeakMap<MidiClip, readonly NoteEvent[]>();
const autoClipInternalMap = new WeakMap<AutomationClip, AutomationClipInternal>();
const transportInternalMap = new WeakMap<Transport, TransportInternal>();
const trackInternalMap = new WeakMap<Track, TrackInternal>();

export function registerMidiClipEvents(
  clip: MidiClip,
  events: readonly NoteEvent[],
): void {
  midiClipEventsMap.set(clip, events);
}

export function getMidiClipEvents(clip: MidiClip): readonly NoteEvent[] {
  const events = midiClipEventsMap.get(clip);
  if (!events) {
    throw new Error("internal MidiClip registration missing");
  }
  return events;
}

export function registerAutomationClipInternal(
  clip: AutomationClip,
  view: AutomationClipInternal,
): void {
  autoClipInternalMap.set(clip, view);
}

export function getAutomationClipInternal(
  clip: AutomationClip,
): AutomationClipInternal {
  const view = autoClipInternalMap.get(clip);
  if (!view) {
    throw new Error("internal AutomationClip registration missing");
  }
  return view;
}

export function registerTransportInternal(
  transport: Transport,
  view: TransportInternal,
): void {
  transportInternalMap.set(transport, view);
}

export function getTransportInternal(transport: Transport): TransportInternal {
  const view = transportInternalMap.get(transport);
  if (!view) {
    throw new Error("internal Transport registration missing");
  }
  return view;
}

export function registerTrackInternal(track: Track, view: TrackInternal): void {
  trackInternalMap.set(track, view);
}

export function getTrackInternal(track: Track): TrackInternal {
  const view = trackInternalMap.get(track);
  if (!view) {
    throw new Error("internal Track registration missing");
  }
  return view;
}
