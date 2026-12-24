/**
 * Zero-regex linear-time CMX 3600 EDL and Audacity Label Track (`.txt`)
 * interchange parsers and formatters (`AUD10`).
 *
 * - **CMX 3600 EDL**: Validates SMPTE `HH:MM:SS:FF` (or `;FF` for 29.97
 *   drop-frame) timecodes at `24 / 25 / 29.97 / 30 / 48 / 50 / 60` fps,
 *   strictly increasing event numbers, edit types (`C`, `D`, `Wnnn`, `K`),
 *   `srcOut >= srcIn`, `recOut >= recIn`, strict **CWE-116** injection
 *   resistance (rejects control characters, newlines, and BIDI spoofing in
 *   titles/reels/notes), and bounded line/event/byte counts via incremental
 *   `indexOf("\n", pos)` scanning.
 * - **Audacity Label Track (`.txt`)**: Parses strict
 *   `start_sec\tend_sec\tlabel` lines incrementally with finite non-negative
 *   non-decreasing timestamps, `endSec >= startSec`, subnormal FTZ
 *   canonicalization (`1e-30` and `-0.0 -> +0.0`), control/BIDI-free label
 *   text, and bounded entry/byte counts.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  BundleError,
  MAX_EDL_BYTES,
  MAX_EDL_EVENTS,
  MAX_EDL_LINE_BYTES,
  MAX_LABELS,
  MAX_LABEL_BYTES,
  MAX_LABEL_TEXT_BYTES,
  MAX_LABEL_TIME_SEC,
  assertPlainRecord,
  assertValidUnicodeScalars,
  copyDenseArray,
  hasForbiddenTextScalar,
  isForbiddenCodePoint,
  readOwnProp,
  safeFormatValue,
  validateArrayHeader,
  validateFiniteF64,
  validateSignedSafeInt,
  validateStrUtf8Bounded,
} from "./error.js";

const utf8Encoder = new TextEncoder();

/** Supported CMX 3600 EDL frame rates. */
export enum EdlFrameRate {
  FPS_24 = "24",
  FPS_25 = "25",
  FPS_29_97 = "29.97",
  FPS_30 = "30",
  FPS_48 = "48",
  FPS_50 = "50",
  FPS_60 = "60",
}

const STR_TO_FRAME_RATE = new Map<string, EdlFrameRate>([
  ["24", EdlFrameRate.FPS_24],
  ["25", EdlFrameRate.FPS_25],
  ["29.97", EdlFrameRate.FPS_29_97],
  ["30", EdlFrameRate.FPS_30],
  ["48", EdlFrameRate.FPS_48],
  ["50", EdlFrameRate.FPS_50],
  ["60", EdlFrameRate.FPS_60],
]);

/** Parse a canonical frame rate label (`24`, `25`, `29.97`, `30`, `48`, `50`, `60`). */
export function parseEdlFrameRate(s: unknown): EdlFrameRate {
  if (typeof s !== "string") {
    throw BundleError.invalidInput(
      "frame_rate",
      `expected string, got ${safeFormatValue(s)}`,
    );
  }
  const fr = STR_TO_FRAME_RATE.get(s);
  if (fr === undefined) {
    throw BundleError.invalidInput(
      "frame_rate",
      `unsupported frame rate '${s}'`,
    );
  }
  return fr;
}

/** Return nominal integer frames per second (`29.97` -> `30`). */
export function edlFrameRateNominalFps(fps: EdlFrameRate): number {
  parseEdlFrameRate(fps);
  if (fps === EdlFrameRate.FPS_24) return 24;
  if (fps === EdlFrameRate.FPS_25) return 25;
  if (fps === EdlFrameRate.FPS_29_97 || fps === EdlFrameRate.FPS_30) return 30;
  if (fps === EdlFrameRate.FPS_48) return 48;
  if (fps === EdlFrameRate.FPS_50) return 50;
  return 60;
}

/** Return `true` iff SMPTE drop-frame timecode is valid for `fps`. */
export function edlFrameRateSupportsDropFrame(fps: EdlFrameRate): boolean {
  parseEdlFrameRate(fps);
  return fps === EdlFrameRate.FPS_29_97;
}

function parseTwoDigits(hi: number, lo: number, line: number): number {
  if (hi < 0x30 || hi > 0x39 || lo < 0x30 || lo > 0x39) {
    throw BundleError.malformedExchange(
      line,
      "non-digit character in timecode",
    );
  }
  return (hi - 0x30) * 10 + (lo - 0x30);
}

function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

function pad3(n: number): string {
  return String(n).padStart(3, "0");
}

const validTimecodes = new WeakSet<Timecode>();

/** Validated SMPTE timecode `HH:MM:SS:FF` (or `;FF` for 29.97 drop-frame). */
export class Timecode {
  readonly hours: number;
  readonly minutes: number;
  readonly seconds: number;
  readonly frames: number;

  constructor(
    hours: number,
    minutes: number,
    seconds: number,
    frames: number,
  ) {
    const hh = validateSignedSafeInt("hours", hours);
    const mm = validateSignedSafeInt("minutes", minutes);
    const ss = validateSignedSafeInt("seconds", seconds);
    const ff = validateSignedSafeInt("frames", frames);
    if (
      hh < 0 ||
      hh > 23 ||
      mm < 0 ||
      mm > 59 ||
      ss < 0 ||
      ss > 59 ||
      ff < 0 ||
      ff >= 60
    ) {
      throw BundleError.invalidInput(
        "timecode",
        `${pad2(hh)}:${pad2(mm)}:${pad2(ss)}:${pad2(ff)} out of SMPTE bounds`,
      );
    }
    this.hours = hh;
    this.minutes = mm;
    this.seconds = ss;
    this.frames = ff;
    validTimecodes.add(this);
    Object.freeze(this);
  }

  /** Construct and validate a `Timecode` at `fps` / `dropFrame`. */
  static create(
    hours: number,
    minutes: number,
    seconds: number,
    frames: number,
    fps: EdlFrameRate,
    dropFrame = false,
  ): Timecode {
    parseEdlFrameRate(fps);
    if (typeof dropFrame !== "boolean") {
      throw BundleError.invalidInput(
        "drop_frame",
        `expected boolean, got ${safeFormatValue(dropFrame)}`,
      );
    }
    const hh = validateSignedSafeInt("hours", hours);
    const mm = validateSignedSafeInt("minutes", minutes);
    const ss = validateSignedSafeInt("seconds", seconds);
    const ff = validateSignedSafeInt("frames", frames);
    if (dropFrame && !edlFrameRateSupportsDropFrame(fps)) {
      throw BundleError.invalidInput(
        "drop_frame",
        "drop-frame timecode is only valid at 29.97 fps",
      );
    }
    const nominal = edlFrameRateNominalFps(fps);
    if (
      hh < 0 ||
      hh > 23 ||
      mm < 0 ||
      mm > 59 ||
      ss < 0 ||
      ss > 59 ||
      ff < 0 ||
      ff >= nominal
    ) {
      throw BundleError.invalidInput(
        "timecode",
        `${pad2(hh)}:${pad2(mm)}:${pad2(ss)}:${pad2(ff)} out of bounds for ${fps} fps`,
      );
    }
    if (dropFrame && ss === 0 && mm % 10 !== 0 && ff < 2) {
      throw BundleError.invalidInput(
        "timecode",
        "invalid dropped frame 00/01 at non-tenth minute in 29.97 DF",
      );
    }
    return new Timecode(hh, mm, ss, ff);
  }

  /** Parse `HH:MM:SS:FF` (or `HH:MM:SS;FF`) without regex. */
  static parse(
    s: string,
    fps: EdlFrameRate,
    dropFrame: boolean,
    line: number,
  ): Timecode {
    if (typeof s !== "string" || s.length !== 11) {
      throw BundleError.malformedExchange(
        line,
        "timecode must be exactly 11 chars (HH:MM:SS:FF)",
      );
    }
    for (let i = 0; i < 11; i++) {
      if (s.charCodeAt(i) > 0x7f) {
        throw BundleError.malformedExchange(
          line,
          "non-ASCII character in timecode",
        );
      }
    }
    const sepFf = dropFrame ? 0x3b : 0x3a;
    if (
      s.charCodeAt(2) !== 0x3a ||
      s.charCodeAt(5) !== 0x3a ||
      (s.charCodeAt(8) !== 0x3a && s.charCodeAt(8) !== sepFf)
    ) {
      throw BundleError.malformedExchange(line, "invalid timecode separator");
    }
    if (!dropFrame && s.charCodeAt(8) === 0x3b) {
      throw BundleError.malformedExchange(
        line,
        "semicolon drop-frame timecode used in non-drop EDL",
      );
    }
    const hh = parseTwoDigits(s.charCodeAt(0), s.charCodeAt(1), line);
    const mm = parseTwoDigits(s.charCodeAt(3), s.charCodeAt(4), line);
    const ss = parseTwoDigits(s.charCodeAt(6), s.charCodeAt(7), line);
    const ff = parseTwoDigits(s.charCodeAt(9), s.charCodeAt(10), line);
    try {
      return Timecode.create(hh, mm, ss, ff, fps, dropFrame);
    } catch {
      throw BundleError.malformedExchange(
        line,
        "timecode field out of valid SMPTE bounds",
      );
    }
  }

  /** Convert to exact monotonic frame index from `00:00:00:00`. */
  toFrameCount(fps: EdlFrameRate, dropFrame: boolean): number {
    if (typeof dropFrame !== "boolean") {
      throw BundleError.invalidInput(
        "drop_frame",
        `expected boolean, got ${safeFormatValue(dropFrame)}`,
      );
    }
    Timecode.create(
      this.hours,
      this.minutes,
      this.seconds,
      this.frames,
      fps,
      dropFrame,
    );
    const nominal = edlFrameRateNominalFps(fps);
    const totalMinutes = this.hours * 60 + this.minutes;
    const raw = (totalMinutes * 60 + this.seconds) * nominal + this.frames;
    if (dropFrame && edlFrameRateSupportsDropFrame(fps)) {
      const dropped = 2 * (totalMinutes - Math.floor(totalMinutes / 10));
      return Math.max(0, raw - dropped);
    }
    return raw;
  }

  /** Format as canonical `HH:MM:SS:FF` (or `HH:MM:SS;FF` for drop-frame). */
  formatCanonical(dropFrame: boolean): string {
    if (typeof dropFrame !== "boolean") {
      throw BundleError.invalidInput(
        "drop_frame",
        `expected boolean, got ${safeFormatValue(dropFrame)}`,
      );
    }
    const sep = dropFrame ? ";" : ":";
    return `${pad2(this.hours)}:${pad2(this.minutes)}:${pad2(this.seconds)}${sep}${pad2(this.frames)}`;
  }
}

/** Validate `value` is a genuine `Timecode` via `WeakSet` brand. */
export function assertTimecode(value: unknown): Timecode {
  if (!(value instanceof Timecode) || !validTimecodes.has(value)) {
    throw BundleError.invalidInput(
      "timecode",
      `expected Timecode, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Supported CMX 3600 edit type kinds. */
export type EdlEditTypeKind = "Cut" | "Dissolve" | "Wipe" | "Key";

const validEditTypes = new WeakSet<EdlEditType>();

/** Supported CMX 3600 edit types (`Cut`, `Dissolve`, `Wipe`, `Key`). */
export class EdlEditType {
  readonly kind: EdlEditTypeKind;
  readonly wipeCode: number | null;

  constructor(kind: EdlEditTypeKind, wipeCode: number | null = null) {
    if (
      kind !== "Cut" &&
      kind !== "Dissolve" &&
      kind !== "Wipe" &&
      kind !== "Key"
    ) {
      throw BundleError.invalidInput(
        "edit_type",
        `unsupported edit type kind ${safeFormatValue(kind)}`,
      );
    }
    if (kind === "Wipe") {
      const code = validateSignedSafeInt("wipe_code", wipeCode);
      if (code < 0 || code > 999) {
        throw BundleError.malformedExchange(
          1,
          "wipe code must be in [0, 999]",
        );
      }
      this.wipeCode = code;
    } else {
      if (wipeCode !== null) {
        throw BundleError.invalidInput(
          "wipe_code",
          "wipe_code is only valid for Wipe edit type",
        );
      }
      this.wipeCode = null;
    }
    this.kind = kind;
    validEditTypes.add(this);
    Object.freeze(this);
  }

  /** Cut (`C`). */
  static cut(): EdlEditType {
    return new EdlEditType("Cut", null);
  }

  /** Dissolve (`D`). */
  static dissolve(): EdlEditType {
    return new EdlEditType("Dissolve", null);
  }

  /** SMPTE wipe code (`W000`..`W999`). */
  static wipe(code: number): EdlEditType {
    return new EdlEditType("Wipe", code);
  }

  /** Key edit (`K`). */
  static key(): EdlEditType {
    return new EdlEditType("Key", null);
  }
}

/** Validate `value` is a genuine `EdlEditType` via `WeakSet` brand. */
export function assertEdlEditType(value: unknown): EdlEditType {
  if (!(value instanceof EdlEditType) || !validEditTypes.has(value)) {
    throw BundleError.invalidInput(
      "edit_type",
      `expected EdlEditType, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

function validateEdlTextField(
  s: unknown,
  maxLen: number,
  line: number,
  reason: string,
): string {
  if (typeof s !== "string" || s.length === 0 || s.length > maxLen) {
    throw BundleError.malformedExchange(line, reason);
  }
  try {
    assertValidUnicodeScalars("edl_text", s);
  } catch {
    throw BundleError.malformedExchange(line, reason);
  }
  const encoded = utf8Encoder.encode(s);
  if (encoded.byteLength > maxLen || hasForbiddenTextScalar(s)) {
    throw BundleError.malformedExchange(line, reason);
  }
  return s;
}

function validateReelAndTrack(
  reel: unknown,
  track: unknown,
  lineNo: number,
): void {
  if (typeof reel !== "string" || reel.length === 0 || reel.length > 32) {
    throw BundleError.malformedExchange(lineNo, "invalid EDL reel identifier");
  }
  for (let i = 0; i < reel.length; i++) {
    const code = reel.charCodeAt(i);
    if (code < 0x21 || code > 0x7e) {
      throw BundleError.malformedExchange(
        lineNo,
        "invalid EDL reel identifier",
      );
    }
  }
  if (typeof track !== "string" || track.length === 0 || track.length > 8) {
    throw BundleError.malformedExchange(lineNo, "invalid EDL track code");
  }
  for (let i = 0; i < track.length; i++) {
    const code = track.charCodeAt(i);
    const isOk =
      (code >= 0x30 && code <= 0x39) ||
      (code >= 0x41 && code <= 0x5a) ||
      (code >= 0x61 && code <= 0x7a) ||
      code === 0x2f ||
      code === 0x5f;
    if (!isOk) {
      throw BundleError.malformedExchange(lineNo, "invalid EDL track code");
    }
  }
}

/** Options to construct a validated `EdlEvent`. */
export interface EdlEventInit {
  readonly eventNum: number;
  readonly reel: string;
  readonly track: string;
  readonly editType: EdlEditType;
  readonly transitionFrames: number;
  readonly srcIn: Timecode;
  readonly srcOut: Timecode;
  readonly recIn: Timecode;
  readonly recOut: Timecode;
  readonly clipName?: string | null;
  readonly comment?: string | null;
}

const validEdlEvents = new WeakSet<EdlEvent>();

/** One validated CMX 3600 edit decision event. */
export class EdlEvent {
  readonly eventNum: number;
  readonly reel: string;
  readonly track: string;
  readonly editType: EdlEditType;
  readonly transitionFrames: number;
  readonly srcIn: Timecode;
  readonly srcOut: Timecode;
  readonly recIn: Timecode;
  readonly recOut: Timecode;
  readonly clipName: string | null;
  readonly comment: string | null;

  constructor(init: EdlEventInit) {
    const rec = assertPlainRecord(init, "init");
    const rawEventNum = readOwnProp(rec, "eventNum");
    const rawReel = readOwnProp(rec, "reel");
    const rawTrack = readOwnProp(rec, "track");
    const rawEditType = readOwnProp(rec, "editType");
    const rawTransitionFrames = readOwnProp(rec, "transitionFrames");
    const rawSrcIn = readOwnProp(rec, "srcIn");
    const rawSrcOut = readOwnProp(rec, "srcOut");
    const rawRecIn = readOwnProp(rec, "recIn");
    const rawRecOut = readOwnProp(rec, "recOut");
    const rawClipName = readOwnProp(rec, "clipName");
    const rawComment = readOwnProp(rec, "comment");

    const evNum = validateSignedSafeInt("event_num", rawEventNum);
    if (evNum < 1 || evNum > 999_999) {
      throw BundleError.malformedExchange(
        1,
        "EDL event numbers must be in 1..=999999",
      );
    }
    validateReelAndTrack(rawReel, rawTrack, 1);
    const reel = rawReel as string;
    const track = rawTrack as string;
    const et = assertEdlEditType(rawEditType);
    const tf = validateSignedSafeInt(
      "transition_frames",
      rawTransitionFrames,
    );
    if (et.kind === "Cut") {
      if (tf !== 0) {
        throw BundleError.malformedExchange(
          1,
          "cut event must have 0 transition frames",
        );
      }
    } else if (et.kind === "Dissolve" || et.kind === "Wipe") {
      if (tf < 1 || tf > 9_999) {
        throw BundleError.malformedExchange(
          1,
          "transition frames must be in 1..=9999",
        );
      }
    } else {
      if (tf < 0 || tf > 9_999) {
        throw BundleError.malformedExchange(
          1,
          "key transition frames must be in 0..=9999",
        );
      }
    }
    const srcIn = assertTimecode(rawSrcIn);
    const srcOut = assertTimecode(rawSrcOut);
    const recIn = assertTimecode(rawRecIn);
    const recOut = assertTimecode(rawRecOut);
    const clipName = rawClipName ?? null;
    const comment = rawComment ?? null;
    if (clipName !== null) {
      validateEdlTextField(clipName, 256, 1, "invalid clip_name");
    }
    if (comment !== null) {
      validateEdlTextField(comment, 256, 1, "invalid comment");
    }

    this.eventNum = evNum;
    this.reel = reel;
    this.track = track;
    this.editType = et;
    this.transitionFrames = tf;
    this.srcIn = srcIn;
    this.srcOut = srcOut;
    this.recIn = recIn;
    this.recOut = recOut;
    this.clipName = clipName as string | null;
    this.comment = comment as string | null;
    validEdlEvents.add(this);
    Object.freeze(this);
  }
}

/** Validate `value` is a genuine `EdlEvent` via `WeakSet` brand. */
export function assertEdlEvent(value: unknown): EdlEvent {
  if (!(value instanceof EdlEvent) || !validEdlEvents.has(value)) {
    throw BundleError.invalidInput(
      "edl_event",
      `expected EdlEvent, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

function validateEdlEventForDoc(
  ev: unknown,
  prevNum: number,
  fps: EdlFrameRate,
  dropFrame: boolean,
  lineNo: number,
): EdlEvent {
  const validEv = assertEdlEvent(ev);
  if (validEv.eventNum <= prevNum || validEv.eventNum > 999_999) {
    throw BundleError.malformedExchange(
      lineNo,
      "EDL event numbers must be in 1..=999999 and strictly increasing",
    );
  }
  for (const tc of [
    validEv.srcIn,
    validEv.srcOut,
    validEv.recIn,
    validEv.recOut,
  ]) {
    try {
      Timecode.create(
        tc.hours,
        tc.minutes,
        tc.seconds,
        tc.frames,
        fps,
        dropFrame,
      );
    } catch {
      throw BundleError.malformedExchange(
        lineNo,
        "timecode field out of valid SMPTE bounds",
      );
    }
  }
  if (
    validEv.srcOut.toFrameCount(fps, dropFrame) <
      validEv.srcIn.toFrameCount(fps, dropFrame) ||
    validEv.recOut.toFrameCount(fps, dropFrame) <
      validEv.recIn.toFrameCount(fps, dropFrame)
  ) {
    throw BundleError.malformedExchange(
      lineNo,
      "out-point timecode precedes in-point timecode",
    );
  }
  return validEv;
}

/** Options to construct a validated `EdlDocument`. */
export interface EdlDocumentInit {
  readonly title: string;
  readonly frameRate: EdlFrameRate;
  readonly dropFrame: boolean;
  readonly events: readonly EdlEvent[];
}

const validEdlDocuments = new WeakSet<EdlDocument>();

/** Validated CMX 3600 EDL document. */
export class EdlDocument {
  readonly title: string;
  readonly frameRate: EdlFrameRate;
  readonly dropFrame: boolean;
  readonly events: readonly EdlEvent[];

  constructor(init: EdlDocumentInit) {
    const rec = assertPlainRecord(init, "init");
    const rawTitle = readOwnProp(rec, "title");
    const rawFrameRate = readOwnProp(rec, "frameRate");
    const rawDropFrame = readOwnProp(rec, "dropFrame");
    const rawEvents = readOwnProp(rec, "events");

    const title = validateEdlTextField(
      rawTitle,
      256,
      1,
      "invalid EDL title",
    );
    const frameRate = parseEdlFrameRate(rawFrameRate);
    if (typeof rawDropFrame !== "boolean") {
      throw BundleError.invalidInput(
        "drop_frame",
        `expected boolean, got ${safeFormatValue(rawDropFrame)}`,
      );
    }
    const dropFrame = rawDropFrame;
    if (dropFrame && !edlFrameRateSupportsDropFrame(frameRate)) {
      throw BundleError.invalidInput(
        "drop_frame",
        "drop-frame EDL requires 29.97 fps",
      );
    }
    const eventsArr = copyDenseArray(
      rawEvents,
      "MAX_EDL_EVENTS",
      MAX_EDL_EVENTS,
      "MAX_EDL_EVENTS",
    );
    const normEvents: EdlEvent[] = [];
    let prevNum = 0;
    for (let idx = 0; idx < eventsArr.length; idx++) {
      const ev = validateEdlEventForDoc(
        eventsArr[idx],
        prevNum,
        frameRate,
        dropFrame,
        idx + 1,
      );
      prevNum = ev.eventNum;
      normEvents.push(ev);
    }
    this.title = title;
    this.frameRate = frameRate;
    this.dropFrame = dropFrame;
    this.events = Object.freeze(normEvents);
    validEdlDocuments.add(this);
    Object.freeze(this);
  }
}

/** Validate `value` is a genuine `EdlDocument` via `WeakSet` brand. */
export function assertEdlDocument(value: unknown): EdlDocument {
  if (!(value instanceof EdlDocument) || !validEdlDocuments.has(value)) {
    throw BundleError.invalidInput(
      "edl",
      `expected EdlDocument, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

function isOtherWhitespace(code: number): boolean {
  return (
    (code >= 0x09 && code <= 0x0d) ||
    code === 0x0085 ||
    code === 0x00a0 ||
    code === 0x1680 ||
    (code >= 0x2000 && code <= 0x200a) ||
    code === 0x2028 ||
    code === 0x2029 ||
    code === 0x202f ||
    code === 0x205f ||
    code === 0x3000
  );
}

function trimAsciiSpaceTab(s: string): string {
  let start = 0;
  let end = s.length;
  while (start < end && (s[start] === " " || s[start] === "\t")) {
    start++;
  }
  while (end > start && (s[end - 1] === " " || s[end - 1] === "\t")) {
    end--;
  }
  return s.slice(start, end);
}

function splitAsciiWs(s: string, lineNo: number): string[] {
  const tokens: string[] = [];
  const n = s.length;
  let pos = 0;
  while (pos < n) {
    while (pos < n && (s[pos] === " " || s[pos] === "\t")) {
      pos++;
    }
    if (pos >= n) {
      break;
    }
    const start = pos;
    while (pos < n && s[pos] !== " " && s[pos] !== "\t") {
      if (isOtherWhitespace(s.charCodeAt(pos))) {
        throw BundleError.malformedExchange(
          lineNo,
          "non-ASCII whitespace in EDL line",
        );
      }
      pos++;
    }
    tokens.push(s.slice(start, pos));
    if (tokens.length > 9) {
      throw BundleError.malformedExchange(
        lineNo,
        "expected 8 or 9 tokens in EDL event line",
      );
    }
  }
  return tokens;
}

function parseAsciiUint(
  tok: string,
  maxLen: number,
  lineNo: number,
  reason: string,
): number {
  if (tok.length === 0 || tok.length > maxLen) {
    throw BundleError.malformedExchange(lineNo, reason);
  }
  let val = 0;
  for (let i = 0; i < tok.length; i++) {
    const code = tok.charCodeAt(i);
    if (code < 0x30 || code > 0x39) {
      throw BundleError.malformedExchange(lineNo, reason);
    }
    val = val * 10 + (code - 0x30);
  }
  return val;
}

function parseTransitionDur(tok: string, line: number): number {
  const dur = parseAsciiUint(
    tok,
    4,
    line,
    "invalid transition frame duration",
  );
  if (dur === 0) {
    throw BundleError.malformedExchange(
      line,
      "transition duration must be >= 1",
    );
  }
  return dur;
}

function hasForbiddenEdlLineChar(line: string): boolean {
  for (let i = 0; i < line.length; i++) {
    const code = line.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      if (i + 1 >= line.length) return true;
      const lo = line.charCodeAt(i + 1);
      if (lo < 0xdc00 || lo > 0xdfff) return true;
      i++;
      continue;
    }
    if (code === 0x09) continue;
    if (isForbiddenCodePoint(code)) {
      return true;
    }
  }
  return false;
}

/**
 * Parse CMX 3600 EDL text in linear time via incremental line scanning (`CWE-1333`).
 */
export function parseCmx3600Edl(
  text: string,
  frameRate: EdlFrameRate,
  budget?: WorkBudget,
): EdlDocument {
  const b = resolveWorkBudget(budget);
  b.charge(1);
  const fps = parseEdlFrameRate(frameRate);
  const encoded = validateStrUtf8Bounded(
    "edl",
    text,
    MAX_EDL_BYTES,
    "MAX_EDL_BYTES",
  );
  const scanWork = Math.max(1, Math.ceil(encoded.byteLength / 16));
  b.charge(scanWork);

  let title = "UNTITLED";
  let dropFrame = false;
  let sawEvent = false;
  let prevEventNum = 0;
  const events: EdlEvent[] = [];

  let pos = 0;
  const n = text.length;
  let lineNo = 0;
  while (pos <= n) {
    b.charge(1);
    const nl = text.indexOf("\n", pos);
    const lineEnd = nl < 0 ? n : nl;
    lineNo++;
    const rawLine = text.slice(pos, lineEnd);
    const line = rawLine.endsWith("\r") ? rawLine.slice(0, -1) : rawLine;
    if (line.length > MAX_EDL_LINE_BYTES) {
      throw BundleError.limitExceeded(
        "MAX_EDL_LINE_BYTES",
        line.length,
        MAX_EDL_LINE_BYTES,
      );
    }
    const lineBytes = utf8Encoder.encode(line).byteLength;
    if (lineBytes > MAX_EDL_LINE_BYTES) {
      throw BundleError.limitExceeded(
        "MAX_EDL_LINE_BYTES",
        lineBytes,
        MAX_EDL_LINE_BYTES,
      );
    }
    if (hasForbiddenEdlLineChar(line)) {
      throw BundleError.malformedExchange(
        lineNo,
        "control or BIDI character in EDL line",
      );
    }
    const trimmed = trimAsciiSpaceTab(line);
    if (trimmed.length > 0) {
      if (trimmed.startsWith("TITLE:")) {
        const t = trimAsciiSpaceTab(trimmed.slice(6));
        title = validateEdlTextField(t, 256, lineNo, "invalid TITLE header");
      } else if (trimmed.startsWith("FCM:")) {
        if (sawEvent) {
          throw BundleError.malformedExchange(
            lineNo,
            "FCM header must precede EDL events",
          );
        }
        const fcmVal = trimAsciiSpaceTab(trimmed.slice(4));
        if (fcmVal === "DROP FRAME") {
          if (!edlFrameRateSupportsDropFrame(fps)) {
            throw BundleError.malformedExchange(
              lineNo,
              "DROP FRAME requires 29.97 fps",
            );
          }
          dropFrame = true;
        } else if (fcmVal === "NON-DROP FRAME") {
          dropFrame = false;
        } else {
          throw BundleError.malformedExchange(lineNo, "invalid FCM value");
        }
      } else if (trimmed.startsWith("*")) {
        if (events.length === 0) {
          throw BundleError.malformedExchange(
            lineNo,
            "comment line precedes first EDL event",
          );
        }
        const commentBody = trimAsciiSpaceTab(trimmed.slice(1));
        const last = events[events.length - 1];
        if (commentBody.startsWith("FROM CLIP NAME:")) {
          const c = validateEdlTextField(
            trimAsciiSpaceTab(commentBody.slice(15)),
            256,
            lineNo,
            "invalid FROM CLIP NAME",
          );
          events[events.length - 1] = new EdlEvent({
            eventNum: last.eventNum,
            reel: last.reel,
            track: last.track,
            editType: last.editType,
            transitionFrames: last.transitionFrames,
            srcIn: last.srcIn,
            srcOut: last.srcOut,
            recIn: last.recIn,
            recOut: last.recOut,
            clipName: c,
            comment: last.comment,
          });
        } else if (commentBody.startsWith("COMMENT:")) {
          const c = validateEdlTextField(
            trimAsciiSpaceTab(commentBody.slice(8)),
            256,
            lineNo,
            "invalid COMMENT",
          );
          events[events.length - 1] = new EdlEvent({
            eventNum: last.eventNum,
            reel: last.reel,
            track: last.track,
            editType: last.editType,
            transitionFrames: last.transitionFrames,
            srcIn: last.srcIn,
            srcOut: last.srcOut,
            recIn: last.recIn,
            recOut: last.recOut,
            clipName: last.clipName,
            comment: c,
          });
        }
      } else {
        if (events.length >= MAX_EDL_EVENTS) {
          throw BundleError.limitExceeded(
            "MAX_EDL_EVENTS",
            events.length + 1,
            MAX_EDL_EVENTS,
          );
        }
        const tokens = splitAsciiWs(trimmed, lineNo);
        if (tokens.length !== 8 && tokens.length !== 9) {
          throw BundleError.malformedExchange(
            lineNo,
            "expected 8 or 9 tokens in EDL event line",
          );
        }
        const eventNum = parseAsciiUint(
          tokens[0],
          6,
          lineNo,
          "invalid EDL event number",
        );
        if (eventNum === 0 || eventNum <= prevEventNum) {
          throw BundleError.malformedExchange(
            lineNo,
            "EDL event numbers must be positive and strictly increasing",
          );
        }
        prevEventNum = eventNum;
        const reel = tokens[1];
        const track = tokens[2];
        validateReelAndTrack(reel, track, lineNo);

        const opTok = tokens[3];
        let editType: EdlEditType;
        let transFrames: number;
        let tcStart: number;
        if (opTok === "C") {
          if (tokens.length !== 8) {
            throw BundleError.malformedExchange(
              lineNo,
              "cut event must have exactly 8 tokens",
            );
          }
          editType = EdlEditType.cut();
          transFrames = 0;
          tcStart = 4;
        } else if (opTok === "D") {
          if (tokens.length !== 9) {
            throw BundleError.malformedExchange(
              lineNo,
              "dissolve event requires transition frame count",
            );
          }
          editType = EdlEditType.dissolve();
          transFrames = parseTransitionDur(tokens[4], lineNo);
          tcStart = 5;
        } else if (opTok === "K") {
          editType = EdlEditType.key();
          if (tokens.length === 9) {
            transFrames = parseTransitionDur(tokens[4], lineNo);
            tcStart = 5;
          } else {
            transFrames = 0;
            tcStart = 4;
          }
        } else if (opTok.startsWith("W") && opTok.length === 4) {
          if (tokens.length !== 9) {
            throw BundleError.malformedExchange(
              lineNo,
              "wipe event requires transition frame count",
            );
          }
          const wipeCode = parseAsciiUint(
            opTok.slice(1),
            3,
            lineNo,
            "invalid wipe code",
          );
          editType = EdlEditType.wipe(wipeCode);
          transFrames = parseTransitionDur(tokens[4], lineNo);
          tcStart = 5;
        } else {
          throw BundleError.malformedExchange(
            lineNo,
            "unsupported CMX 3600 edit type",
          );
        }

        const srcIn = Timecode.parse(tokens[tcStart], fps, dropFrame, lineNo);
        const srcOut = Timecode.parse(
          tokens[tcStart + 1],
          fps,
          dropFrame,
          lineNo,
        );
        const recIn = Timecode.parse(
          tokens[tcStart + 2],
          fps,
          dropFrame,
          lineNo,
        );
        const recOut = Timecode.parse(
          tokens[tcStart + 3],
          fps,
          dropFrame,
          lineNo,
        );
        if (
          srcOut.toFrameCount(fps, dropFrame) <
            srcIn.toFrameCount(fps, dropFrame) ||
          recOut.toFrameCount(fps, dropFrame) <
            recIn.toFrameCount(fps, dropFrame)
        ) {
          throw BundleError.malformedExchange(
            lineNo,
            "out-point timecode precedes in-point timecode",
          );
        }
        b.chargeAlloc(128);
        sawEvent = true;
        events.push(
          new EdlEvent({
            eventNum,
            reel,
            track,
            editType,
            transitionFrames: transFrames,
            srcIn,
            srcOut,
            recIn,
            recOut,
          }),
        );
      }
    }

    if (nl < 0) {
      break;
    }
    pos = nl + 1;
  }

  return new EdlDocument({
    title,
    frameRate: fps,
    dropFrame,
    events,
  });
}

function appendCheckedLine(
  parts: string[],
  totalBytes: number,
  line: string,
  maxBytes: number,
  limitName: string,
  budget: WorkBudget,
): number {
  const lineBytes = utf8Encoder.encode(line).byteLength;
  const nextLen = totalBytes + lineBytes;
  if (nextLen > maxBytes) {
    throw BundleError.limitExceeded(limitName, nextLen, maxBytes);
  }
  budget.chargeAlloc(lineBytes);
  parts.push(line);
  return nextLen;
}

/**
 * Format a validated `EdlDocument` into canonical CMX 3600 EDL text (**CWE-116** safe).
 */
export function formatCmx3600Edl(
  doc: EdlDocument,
  budget?: WorkBudget,
): string {
  const b = resolveWorkBudget(budget);
  b.charge(1);
  const validDoc = assertEdlDocument(doc);
  if (
    validDoc.dropFrame &&
    !edlFrameRateSupportsDropFrame(validDoc.frameRate)
  ) {
    throw BundleError.invalidInput(
      "drop_frame",
      "drop-frame EDL requires 29.97 fps",
    );
  }
  if (validDoc.events.length > MAX_EDL_EVENTS) {
    throw BundleError.limitExceeded(
      "MAX_EDL_EVENTS",
      validDoc.events.length,
      MAX_EDL_EVENTS,
    );
  }
  b.checkAvailable(validDoc.events.length);
  validateEdlTextField(validDoc.title, 256, 1, "invalid EDL title");

  const parts: string[] = [];
  let totalBytes = 0;
  totalBytes = appendCheckedLine(
    parts,
    totalBytes,
    `TITLE: ${validDoc.title}\n`,
    MAX_EDL_BYTES,
    "MAX_EDL_BYTES",
    b,
  );
  const fcm = validDoc.dropFrame ? "DROP FRAME" : "NON-DROP FRAME";
  totalBytes = appendCheckedLine(
    parts,
    totalBytes,
    `FCM: ${fcm}\n`,
    MAX_EDL_BYTES,
    "MAX_EDL_BYTES",
    b,
  );

  let prevNum = 0;
  for (let idx = 0; idx < validDoc.events.length; idx++) {
    b.charge(1);
    const lineNo = idx + 1;
    const ev = validateEdlEventForDoc(
      validDoc.events[idx],
      prevNum,
      validDoc.frameRate,
      validDoc.dropFrame,
      lineNo,
    );
    prevNum = ev.eventNum;
    let editStr: string;
    if (ev.editType.kind === "Cut") {
      editStr = "C";
    } else if (ev.editType.kind === "Dissolve") {
      editStr = `D    ${pad3(ev.transitionFrames)}`;
    } else if (ev.editType.kind === "Wipe") {
      editStr = `W${pad3(ev.editType.wipeCode!)} ${pad3(ev.transitionFrames)}`;
    } else {
      editStr =
        ev.transitionFrames > 0
          ? `K    ${pad3(ev.transitionFrames)}`
          : "K";
    }
    const lineBody =
      `${pad3(ev.eventNum)}  ${ev.reel.padEnd(8, " ")} ${ev.track.padEnd(4, " ")} ${editStr} ` +
      `${ev.srcIn.formatCanonical(validDoc.dropFrame)} ` +
      `${ev.srcOut.formatCanonical(validDoc.dropFrame)} ` +
      `${ev.recIn.formatCanonical(validDoc.dropFrame)} ` +
      `${ev.recOut.formatCanonical(validDoc.dropFrame)}`;
    const bodyBytes = utf8Encoder.encode(lineBody).byteLength;
    if (bodyBytes > MAX_EDL_LINE_BYTES) {
      throw BundleError.limitExceeded(
        "MAX_EDL_LINE_BYTES",
        bodyBytes,
        MAX_EDL_LINE_BYTES,
      );
    }
    totalBytes = appendCheckedLine(
      parts,
      totalBytes,
      `${lineBody}\n`,
      MAX_EDL_BYTES,
      "MAX_EDL_BYTES",
      b,
    );
    if (ev.clipName !== null) {
      validateEdlTextField(ev.clipName, 256, lineNo, "invalid clip_name");
      totalBytes = appendCheckedLine(
        parts,
        totalBytes,
        `* FROM CLIP NAME: ${ev.clipName}\n`,
        MAX_EDL_BYTES,
        "MAX_EDL_BYTES",
        b,
      );
    }
    if (ev.comment !== null) {
      validateEdlTextField(ev.comment, 256, lineNo, "invalid comment");
      totalBytes = appendCheckedLine(
        parts,
        totalBytes,
        `* COMMENT: ${ev.comment}\n`,
        MAX_EDL_BYTES,
        "MAX_EDL_BYTES",
        b,
      );
    }
  }

  return parts.join("");
}

function validateLabelFields(
  startSec: unknown,
  endSec: unknown,
  text: unknown,
  line: number,
): readonly [number, number, string] {
  if (
    typeof startSec !== "number" ||
    typeof endSec !== "number" ||
    !Number.isFinite(startSec) ||
    !Number.isFinite(endSec) ||
    startSec < 0.0 ||
    endSec < startSec ||
    endSec > MAX_LABEL_TIME_SEC
  ) {
    throw BundleError.malformedExchange(
      line,
      "label timestamps must be finite, non-negative, <= MAX_LABEL_TIME_SEC, and end >= start",
    );
  }
  const s = validateFiniteF64(startSec, "start_sec");
  const e = validateFiniteF64(endSec, "end_sec");
  if (typeof text !== "string") {
    throw BundleError.malformedExchange(
      line,
      `label text must be string, got ${safeFormatValue(text)}`,
    );
  }
  if (text.length > MAX_LABEL_TEXT_BYTES) {
    throw BundleError.limitExceeded(
      "MAX_LABEL_TEXT_BYTES",
      text.length,
      MAX_LABEL_TEXT_BYTES,
    );
  }
  try {
    assertValidUnicodeScalars("label_text", text);
  } catch {
    throw BundleError.malformedExchange(line, "invalid UTF-8 in label text");
  }
  const encoded = utf8Encoder.encode(text);
  if (encoded.byteLength > MAX_LABEL_TEXT_BYTES) {
    throw BundleError.limitExceeded(
      "MAX_LABEL_TEXT_BYTES",
      encoded.byteLength,
      MAX_LABEL_TEXT_BYTES,
    );
  }
  if (hasForbiddenTextScalar(text)) {
    throw BundleError.malformedExchange(
      line,
      "label text must not contain tabs, control, or Unicode BIDI/format characters",
    );
  }
  return [s, e, text];
}

const validAudacityLabels = new WeakSet<AudacityLabel>();

/** One validated Audacity Label Track entry (`start_sec\tend_sec\tlabel`). */
export class AudacityLabel {
  readonly startSec: number;
  readonly endSec: number;
  readonly text: string;

  constructor(startSec: number, endSec: number, text: string) {
    const [s, e, txt] = validateLabelFields(startSec, endSec, text, 1);
    this.startSec = s;
    this.endSec = e;
    this.text = txt;
    validAudacityLabels.add(this);
    Object.freeze(this);
  }

  /** Validate and construct an `AudacityLabel`. */
  static create(startSec: number, endSec: number, text: string): AudacityLabel {
    return new AudacityLabel(startSec, endSec, text);
  }
}

/** Validate `value` is a genuine `AudacityLabel` via `WeakSet` brand. */
export function assertAudacityLabel(value: unknown): AudacityLabel {
  if (!(value instanceof AudacityLabel) || !validAudacityLabels.has(value)) {
    throw BundleError.invalidInput(
      "label",
      `expected AudacityLabel, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

function parseLabelTime(s: string, line: number): number {
  const len = s.length;
  if (len === 0 || len > 340) {
    throw BundleError.malformedExchange(line, "invalid label timestamp token");
  }
  let idx = 0;
  let intDigits = 0;
  while (idx < len) {
    const c = s.charCodeAt(idx);
    if (c >= 0x30 && c <= 0x39) {
      intDigits++;
      idx++;
    } else {
      break;
    }
  }
  let fracDigits = 0;
  if (idx < len && s.charCodeAt(idx) === 0x2e) {
    idx++;
    while (idx < len) {
      const c = s.charCodeAt(idx);
      if (c >= 0x30 && c <= 0x39) {
        fracDigits++;
        idx++;
      } else {
        break;
      }
    }
  }
  if (intDigits === 0 && fracDigits === 0) {
    throw BundleError.malformedExchange(line, "invalid label timestamp token");
  }
  if (idx < len) {
    const expCh = s.charCodeAt(idx);
    if (expCh !== 0x65 && expCh !== 0x45) {
      throw BundleError.malformedExchange(line, "invalid label timestamp token");
    }
    idx++;
    if (
      idx < len &&
      (s.charCodeAt(idx) === 0x2b || s.charCodeAt(idx) === 0x2d)
    ) {
      idx++;
    }
    let expDigits = 0;
    while (idx < len) {
      const c = s.charCodeAt(idx);
      if (c >= 0x30 && c <= 0x39) {
        expDigits++;
        idx++;
      } else {
        break;
      }
    }
    if (expDigits === 0 || idx !== len) {
      throw BundleError.malformedExchange(line, "invalid label timestamp token");
    }
  }
  const val = Number(s);
  if (!Number.isFinite(val) || val < 0.0 || val > MAX_LABEL_TIME_SEC) {
    throw BundleError.malformedExchange(
      line,
      "label timestamp non-finite or out of range",
    );
  }
  return validateFiniteF64(val, "timestamp");
}

/**
 * Parse an Audacity Label Track (`.txt`) via incremental `indexOf("\n")` scanning.
 */
export function parseAudacityLabels(
  text: string,
  budget?: WorkBudget,
): readonly AudacityLabel[] {
  const b = resolveWorkBudget(budget);
  b.charge(1);
  const encoded = validateStrUtf8Bounded(
    "labels",
    text,
    MAX_LABEL_BYTES,
    "MAX_LABEL_BYTES",
  );
  const scanWork = Math.max(1, Math.ceil(encoded.byteLength / 16));
  b.charge(scanWork);

  if (text.length === 0) {
    return Object.freeze([]);
  }

  const labels: AudacityLabel[] = [];
  let prevStart = 0.0;
  let pos = 0;
  const n = text.length;
  let lineNo = 0;
  while (pos < n) {
    b.charge(1);
    const nl = text.indexOf("\n", pos);
    const lineEnd = nl < 0 ? n : nl;
    lineNo++;
    const rawLine = text.slice(pos, lineEnd);
    const line = rawLine.endsWith("\r") ? rawLine.slice(0, -1) : rawLine;
    if (line.length === 0) {
      throw BundleError.malformedExchange(
        lineNo,
        "blank line in Audacity label track",
      );
    }
    if (labels.length >= MAX_LABELS) {
      throw BundleError.limitExceeded("MAX_LABELS", labels.length + 1, MAX_LABELS);
    }
    const t1 = line.indexOf("\t");
    if (t1 < 0) {
      throw BundleError.malformedExchange(lineNo, "missing end timestamp");
    }
    const t2 = line.indexOf("\t", t1 + 1);
    if (t2 < 0) {
      throw BundleError.malformedExchange(lineNo, "missing label text");
    }
    if (line.indexOf("\t", t2 + 1) >= 0) {
      throw BundleError.malformedExchange(
        lineNo,
        "unexpected extra tab-separated field in label line",
      );
    }

    const startSec = parseLabelTime(line.slice(0, t1), lineNo);
    const endSec = parseLabelTime(line.slice(t1 + 1, t2), lineNo);
    const [sClean, eClean, txtClean] = validateLabelFields(
      startSec,
      endSec,
      line.slice(t2 + 1),
      lineNo,
    );
    if (sClean < prevStart) {
      throw BundleError.malformedExchange(
        lineNo,
        "label start_sec must be non-decreasing",
      );
    }
    prevStart = sClean;
    b.chargeAlloc(32 + utf8Encoder.encode(txtClean).byteLength);
    labels.push(new AudacityLabel(sClean, eClean, txtClean));

    if (nl < 0) {
      break;
    }
    pos = nl + 1;
  }

  return Object.freeze(labels);
}

function formatFloatTimestamp(v: number): string {
  return Number.isInteger(v) ? `${v}.0` : String(v);
}

/**
 * Format Audacity labels into canonical `start_sec\tend_sec\tlabel\n` text.
 */
export function formatAudacityLabels(
  labels: readonly AudacityLabel[],
  budget?: WorkBudget,
): string {
  const b = resolveWorkBudget(budget);
  b.charge(1);
  const labelCount = validateArrayHeader(
    labels,
    "MAX_LABELS",
    MAX_LABELS,
    "MAX_LABELS",
  );
  b.checkAvailable(labelCount, labelCount * 6);
  const seq = copyDenseArray(labels, "MAX_LABELS", MAX_LABELS, "MAX_LABELS");
  const parts: string[] = [];
  let totalBytes = 0;
  let prevStart = 0.0;
  for (let idx = 0; idx < seq.length; idx++) {
    b.charge(1);
    const lineNo = idx + 1;
    const lbl = assertAudacityLabel(seq[idx]);
    const [sClean, eClean, txtClean] = validateLabelFields(
      lbl.startSec,
      lbl.endSec,
      lbl.text,
      lineNo,
    );
    if (sClean < prevStart) {
      throw BundleError.malformedExchange(
        lineNo,
        "label start_sec must be non-decreasing",
      );
    }
    prevStart = sClean;
    const line = `${formatFloatTimestamp(sClean)}\t${formatFloatTimestamp(eClean)}\t${txtClean}\n`;
    totalBytes = appendCheckedLine(
      parts,
      totalBytes,
      line,
      MAX_LABEL_BYTES,
      "MAX_LABEL_BYTES",
      b,
    );
  }
  return parts.join("");
}
