/**
 * Hand-written iterative, zero-regex, zero-recursion JSON tokenizer, parser,
 * and deterministic serializer for `StudioProject` (`DAW07`).
 *
 * Security invariants:
 * - **CWE-674**: Strictly iterative state machine using an explicit bounded
 *   stack (`depth <= MAX_JSON_DEPTH = 32`); zero JS call-stack recursion.
 * - **CWE-1333**: Zero regular expressions anywhere in scanning or escaping.
 * - **CWE-400 / CWE-835**: Enforces UTF-8 byte budget (`<= 4 MiB`), strict
 *   lexical token budget (`<= 262,144`), and monotonic cursor progress.
 * - **CWE-1321**: Uses ES `Map<string, JsonValue>` exclusively for parsed JSON
 *   objects and immediately rejects `__proto__`, `constructor`, `prototype`,
 *   and duplicate object keys.
 * - **CWE-20**: Rejects non-UTF-8 bytes, trailing tokens, trailing commas,
 *   leading-zero numbers, non-finite / overflowing numbers, unescaped control
 *   characters, and invalid escape sequences.
 */

import {
  BANNED_KEYS,
  MAX_JSON_TOKENS,
  MAX_PROJECT_BYTES,
} from "./constants.js";
import {
  WebHostError,
  flushDenormal,
  hasLoneSurrogate,
  isControlCodeUnit,
  safeFormatValue,
  utf8ByteLength,
  validateJsonDepth,
  validateProjectBytes,
} from "./errors.js";
import {
  StudioProject,
  defaultTrackFxConfig,
  type StudioClip,
  type StudioNote,
  type TrackFxConfig,
  type TrackSpec,
} from "./types.js";

/** JSON AST value represented exclusively with prototype-safe `Map` objects. */
export type JsonValue =
  | null
  | boolean
  | number
  | string
  | JsonValue[]
  | Map<string, JsonValue>;

interface ObjectFrame {
  readonly kind: "object";
  readonly map: Map<string, JsonValue>;
  expect: "key_or_end" | "key" | "colon" | "value" | "comma_or_end";
  pendingKey: string;
}

interface ArrayFrame {
  readonly kind: "array";
  readonly items: JsonValue[];
  expect: "value_or_end" | "value" | "comma_or_end";
}

type ParserFrame = ObjectFrame | ArrayFrame;

const UTF8_DECODER = new TextDecoder("utf-8", { fatal: true });

function isJsonWhitespace(code: number): boolean {
  return code === 0x20 || code === 0x09 || code === 0x0a || code === 0x0d;
}

function isDigit(code: number): boolean {
  return code >= 0x30 && code <= 0x39;
}

function parseHex4(src: string, start: number): number {
  if (start + 4 > src.length) {
    throw new WebHostError("JSON_SYNTAX", "truncated \\uXXXX escape");
  }
  let value = 0;
  for (let i = 0; i < 4; i += 1) {
    const c = src.charCodeAt(start + i);
    let digit: number;
    if (c >= 0x30 && c <= 0x39) {
      digit = c - 0x30;
    } else if (c >= 0x41 && c <= 0x46) {
      digit = 10 + (c - 0x41);
    } else if (c >= 0x61 && c <= 0x66) {
      digit = 10 + (c - 0x61);
    } else {
      throw new WebHostError("JSON_SYNTAX", "invalid hex digit in \\uXXXX escape");
    }
    value = (value << 4) | digit;
  }
  return value;
}

function scanJsonString(src: string, start: number): [string, number] {
  let pos = start + 1; // skip opening '"'
  const len = src.length;
  let out = "";
  let chunkStart = pos;

  while (pos < len) {
    const code = src.charCodeAt(pos);
    if (code === 0x22) {
      if (pos > chunkStart) {
        out += src.slice(chunkStart, pos);
      }
      return [out, pos + 1];
    }
    if (isControlCodeUnit(code)) {
      throw new WebHostError("JSON_SYNTAX", `unescaped control character 0x${code.toString(16)} at byte ${pos}`);
    }
    if (code >= 0xd800 && code <= 0xdbff) {
      if (pos + 1 >= len) {
        throw new WebHostError("JSON_SYNTAX", "unpaired high UTF-16 surrogate in JSON string");
      }
      const next = src.charCodeAt(pos + 1);
      if (next < 0xdc00 || next > 0xdfff) {
        throw new WebHostError("JSON_SYNTAX", "unpaired high UTF-16 surrogate in JSON string");
      }
      pos += 2;
      continue;
    }
    if (code >= 0xdc00 && code <= 0xdfff) {
      throw new WebHostError("JSON_SYNTAX", "unpaired low UTF-16 surrogate in JSON string");
    }
    if (code === 0x5c) {
      if (pos > chunkStart) {
        out += src.slice(chunkStart, pos);
      }
      pos += 1;
      if (pos >= len) {
        throw new WebHostError("JSON_SYNTAX", "unterminated escape sequence");
      }
      const esc = src.charCodeAt(pos);
      switch (esc) {
        case 0x22:
          out += '"';
          pos += 1;
          break;
        case 0x5c:
          out += "\\";
          pos += 1;
          break;
        case 0x2f:
          out += "/";
          pos += 1;
          break;
        case 0x62:
        case 0x66:
        case 0x6e:
        case 0x72:
        case 0x74:
          throw new WebHostError("JSON_SYNTAX", "control escape sequences are forbidden in studio strings");
        case 0x75: {
          const hi = parseHex4(src, pos + 1);
          pos += 5;
          if (hi >= 0xd800 && hi <= 0xdbff) {
            if (pos + 1 >= len || src.charCodeAt(pos) !== 0x5c || src.charCodeAt(pos + 1) !== 0x75) {
              throw new WebHostError("JSON_SYNTAX", "lone high UTF-16 surrogate in JSON string");
            }
            const lo = parseHex4(src, pos + 2);
            if (lo < 0xdc00 || lo > 0xdfff) {
              throw new WebHostError("JSON_SYNTAX", "invalid low UTF-16 surrogate in JSON string");
            }
            const codePoint = 0x10000 + (((hi - 0xd800) << 10) | (lo - 0xdc00));
            out += String.fromCodePoint(codePoint);
            pos += 6;
          } else if (hi >= 0xdc00 && hi <= 0xdfff) {
            throw new WebHostError("JSON_SYNTAX", "lone low UTF-16 surrogate in JSON string");
          } else {
            if (isControlCodeUnit(hi)) {
              throw new WebHostError("JSON_SYNTAX", "decoded control character is forbidden in studio strings");
            }
            out += String.fromCharCode(hi);
          }
          break;
        }
        default:
          throw new WebHostError("JSON_SYNTAX", `invalid JSON escape '\\${src[pos]}' at ${pos}`);
      }
      chunkStart = pos;
      continue;
    }
    pos += 1;
  }
  throw new WebHostError("JSON_SYNTAX", "unterminated JSON string literal");
}

function scanJsonNumber(src: string, start: number): [number, number] {
  let pos = start;
  const len = src.length;

  if (src.charCodeAt(pos) === 0x2d) {
    pos += 1;
    if (pos >= len) {
      throw new WebHostError("JSON_SYNTAX", "dangling '-' in number");
    }
  }

  const firstDigit = src.charCodeAt(pos);
  if (!isDigit(firstDigit)) {
    throw new WebHostError("JSON_SYNTAX", `invalid number starting at ${start}`);
  }
  if (firstDigit === 0x30) {
    pos += 1;
    if (pos < len && isDigit(src.charCodeAt(pos))) {
      throw new WebHostError("JSON_SYNTAX", "leading zero in JSON number");
    }
  } else {
    while (pos < len && isDigit(src.charCodeAt(pos))) {
      pos += 1;
    }
  }

  if (pos < len && src.charCodeAt(pos) === 0x2e) {
    pos += 1;
    if (pos >= len || !isDigit(src.charCodeAt(pos))) {
      throw new WebHostError("JSON_SYNTAX", "missing digits after decimal point");
    }
    while (pos < len && isDigit(src.charCodeAt(pos))) {
      pos += 1;
    }
  }

  if (pos < len) {
    const exp = src.charCodeAt(pos);
    if (exp === 0x65 || exp === 0x45) {
      pos += 1;
      if (pos < len && (src.charCodeAt(pos) === 0x2b || src.charCodeAt(pos) === 0x2d)) {
        pos += 1;
      }
      if (pos >= len || !isDigit(src.charCodeAt(pos))) {
        throw new WebHostError("JSON_SYNTAX", "missing digits in number exponent");
      }
      while (pos < len && isDigit(src.charCodeAt(pos))) {
        pos += 1;
      }
    }
  }

  const raw = src.slice(start, pos);
  const parsed = Number(raw);
  if (!Number.isFinite(parsed)) {
    throw new WebHostError("JSON_SYNTAX", `non-finite or overflowing JSON number '${raw}'`);
  }
  return [parsed === 0 ? 0 : parsed, pos];
}

function decodeInputToJsonText(input: string | Uint8Array): string {
  if (typeof input === "string") {
    if (hasLoneSurrogate(input)) {
      throw new WebHostError("JSON_SYNTAX", "unpaired UTF-16 surrogate in JSON string");
    }
    const byteLen = utf8ByteLength(input);
    validateProjectBytes(byteLen);
    return input;
  }
  if (input instanceof Uint8Array) {
    validateProjectBytes(input.byteLength);
    try {
      return UTF8_DECODER.decode(input);
    } catch {
      throw new WebHostError("JSON_SYNTAX", "invalid UTF-8 byte sequence in JSON payload");
    }
  }
  throw new WebHostError(
    "INVALID_PARAMETER",
    `JSON input must be a string or Uint8Array, got ${safeFormatValue(input)}`,
  );
}

/**
 * Parse a JSON document iteratively with zero recursion, zero regexes,
 * explicit stack depth cap (`<= 32`), token cap (`<= 262144`), duplicate-key
 * rejection, and prototype-pollution key rejection (`Map` objects only).
 */
export function parseJsonValue(input: string | Uint8Array): JsonValue {
  const src = decodeInputToJsonText(input);
  const len = src.length;
  const stack: ParserFrame[] = [];
  let tokenCount = 0;
  let pos = 0;
  let hasRoot = false;
  let root: JsonValue = null;

  function countToken(): void {
    tokenCount += 1;
    if (tokenCount > MAX_JSON_TOKENS) {
      throw new WebHostError(
        "LIMIT_EXCEEDED",
        `JSON token count exceeds MAX_JSON_TOKENS=${MAX_JSON_TOKENS}`,
      );
    }
  }

  function attachValue(val: JsonValue): void {
    if (stack.length === 0) {
      root = val;
      hasRoot = true;
      return;
    }
    const top = stack[stack.length - 1];
    if (top.kind === "object") {
      top.map.set(top.pendingKey, val);
      top.pendingKey = "";
      top.expect = "comma_or_end";
    } else {
      top.items.push(val);
      top.expect = "comma_or_end";
    }
  }

  while (pos < len) {
    while (pos < len && isJsonWhitespace(src.charCodeAt(pos))) {
      pos += 1;
    }
    if (pos >= len) {
      break;
    }
    if (hasRoot && stack.length === 0) {
      throw new WebHostError("JSON_SYNTAX", `trailing token at position ${pos}`);
    }

    const ch = src.charCodeAt(pos);
    const top = stack.length > 0 ? stack[stack.length - 1] : undefined;

    if (top !== undefined) {
      if (top.kind === "object") {
        if (top.expect === "key_or_end" && ch === 0x7d) {
          countToken();
          pos += 1;
          stack.pop();
          attachValue(top.map);
          continue;
        }
        if (top.expect === "key_or_end" || top.expect === "key") {
          if (ch !== 0x22) {
            throw new WebHostError("JSON_SYNTAX", `expected object key string at ${pos}`);
          }
          countToken();
          const [key, nextPos] = scanJsonString(src, pos);
          pos = nextPos;
          if (BANNED_KEYS.has(key)) {
            throw new WebHostError(
              "PROTOTYPE_KEY",
              `forbidden prototype-pollution key '${key}'`,
            );
          }
          if (top.map.has(key)) {
            throw new WebHostError("JSON_SYNTAX", `duplicate JSON object key '${key}'`);
          }
          top.pendingKey = key;
          top.expect = "colon";
          continue;
        }
        if (top.expect === "colon") {
          if (ch !== 0x3a) {
            throw new WebHostError("JSON_SYNTAX", `expected ':' after object key at ${pos}`);
          }
          countToken();
          pos += 1;
          top.expect = "value";
          continue;
        }
        if (top.expect === "comma_or_end") {
          if (ch === 0x2c) {
            countToken();
            pos += 1;
            top.expect = "key";
            continue;
          }
          if (ch === 0x7d) {
            countToken();
            pos += 1;
            stack.pop();
            attachValue(top.map);
            continue;
          }
          throw new WebHostError("JSON_SYNTAX", `expected ',' or '}' in object at ${pos}`);
        }
      } else {
        if (top.expect === "value_or_end" && ch === 0x5d) {
          countToken();
          pos += 1;
          stack.pop();
          attachValue(top.items);
          continue;
        }
        if (top.expect === "comma_or_end") {
          if (ch === 0x2c) {
            countToken();
            pos += 1;
            top.expect = "value";
            continue;
          }
          if (ch === 0x5d) {
            countToken();
            pos += 1;
            stack.pop();
            attachValue(top.items);
            continue;
          }
          throw new WebHostError("JSON_SYNTAX", `expected ',' or ']' in array at ${pos}`);
        }
      }
    }

    // Expecting a value (at root, after ':', or inside array)
    if (ch === 0x7b) {
      countToken();
      validateJsonDepth(stack.length + 1);
      pos += 1;
      stack.push({
        kind: "object",
        map: new Map<string, JsonValue>(),
        expect: "key_or_end",
        pendingKey: "",
      });
      continue;
    }
    if (ch === 0x5b) {
      countToken();
      validateJsonDepth(stack.length + 1);
      pos += 1;
      stack.push({
        kind: "array",
        items: [],
        expect: "value_or_end",
      });
      continue;
    }
    if (ch === 0x22) {
      countToken();
      const [strVal, nextPos] = scanJsonString(src, pos);
      pos = nextPos;
      attachValue(strVal);
      continue;
    }
    if (ch === 0x2d || isDigit(ch)) {
      countToken();
      const [numVal, nextPos] = scanJsonNumber(src, pos);
      pos = nextPos;
      attachValue(numVal);
      continue;
    }
    if (src.startsWith("true", pos)) {
      countToken();
      pos += 4;
      attachValue(true);
      continue;
    }
    if (src.startsWith("false", pos)) {
      countToken();
      pos += 5;
      attachValue(false);
      continue;
    }
    if (src.startsWith("null", pos)) {
      countToken();
      pos += 4;
      attachValue(null);
      continue;
    }

    throw new WebHostError("JSON_SYNTAX", `unexpected character '${src[pos]}' at ${pos}`);
  }

  if (!hasRoot || stack.length !== 0) {
    throw new WebHostError("JSON_SYNTAX", "unexpected end of JSON input");
  }
  return root;
}

function readMapField(
  map: Map<string, JsonValue>,
  camelKey: string,
  snakeKey: string | null,
  allowedKeys: Set<string>,
): JsonValue | undefined {
  allowedKeys.add(camelKey);
  const hasCamel = map.has(camelKey);
  if (snakeKey !== null) {
    allowedKeys.add(snakeKey);
    const hasSnake = map.has(snakeKey);
    if (hasCamel && hasSnake) {
      throw new WebHostError(
        "JSON_SYNTAX",
        `conflicting keys '${camelKey}' and '${snakeKey}'`,
      );
    }
    if (hasSnake) {
      return map.get(snakeKey);
    }
  }
  return hasCamel ? map.get(camelKey) : undefined;
}

function rejectUnknownKeys(map: Map<string, JsonValue>, allowedKeys: ReadonlySet<string>, ctx: string): void {
  for (const key of map.keys()) {
    if (!allowedKeys.has(key)) {
      throw new WebHostError("JSON_SYNTAX", `unknown key '${key}' in ${ctx}`);
    }
  }
}

function expectJsonMap(val: JsonValue, ctx: string): Map<string, JsonValue> {
  if (!(val instanceof Map)) {
    throw new WebHostError("INVALID_PARAMETER", `${ctx} must be a JSON object`);
  }
  return val;
}

function expectJsonArray(val: JsonValue | undefined, ctx: string): JsonValue[] {
  if (!Array.isArray(val)) {
    throw new WebHostError("INVALID_PARAMETER", `${ctx} must be a JSON array`);
  }
  return val;
}

function parseFxFromMap(val: JsonValue | undefined): TrackFxConfig | undefined {
  if (val === undefined) {
    return undefined;
  }
  const m = expectJsonMap(val, "track.fx");
  const allowed = new Set<string>();
  const defaults = defaultTrackFxConfig();
  const numOrDefault = (camel: string, snake: string, fallback: number): unknown => {
    const v = readMapField(m, camel, snake, allowed);
    return v === undefined ? fallback : v;
  };
  const fx = {
    eqLowGainDb: numOrDefault("eqLowGainDb", "eq_low_gain_db", defaults.eqLowGainDb),
    eqMidGainDb: numOrDefault("eqMidGainDb", "eq_mid_gain_db", defaults.eqMidGainDb),
    eqHighGainDb: numOrDefault("eqHighGainDb", "eq_high_gain_db", defaults.eqHighGainDb),
    compThresholdDb: numOrDefault("compThresholdDb", "comp_threshold_db", defaults.compThresholdDb),
    compRatio: numOrDefault("compRatio", "comp_ratio", defaults.compRatio),
    delayMix: numOrDefault("delayMix", "delay_mix", defaults.delayMix),
    delaySeconds: numOrDefault("delaySeconds", "delay_seconds", defaults.delaySeconds),
    delayFeedback: numOrDefault("delayFeedback", "delay_feedback", defaults.delayFeedback),
    reverbMix: numOrDefault("reverbMix", "reverb_mix", defaults.reverbMix),
    reverbRt60: numOrDefault("reverbRt60", "reverb_rt60", defaults.reverbRt60),
  };
  rejectUnknownKeys(m, allowed, "fx");
  return fx as unknown as TrackFxConfig;
}

function parseNoteFromMap(val: JsonValue): StudioNote {
  const m = expectJsonMap(val, "note");
  const allowed = new Set<string>();
  const noteObj = {
    startTick: readMapField(m, "startTick", "start_tick", allowed),
    durationTicks: readMapField(m, "durationTicks", "duration_ticks", allowed),
    note: readMapField(m, "note", null, allowed),
    velocity: readMapField(m, "velocity", null, allowed),
    pitchBendCents: readMapField(m, "pitchBendCents", "pitch_bend_cents", allowed),
  };
  rejectUnknownKeys(m, allowed, "note");
  return noteObj as unknown as StudioNote;
}

function parseClipFromMap(val: JsonValue): StudioClip {
  const m = expectJsonMap(val, "clip");
  const allowed = new Set<string>();
  const id = readMapField(m, "id", null, allowed);
  const startTick = readMapField(m, "startTick", "start_tick", allowed);
  const durationTicks = readMapField(m, "durationTicks", "duration_ticks", allowed);
  const rawNotes = expectJsonArray(readMapField(m, "notes", null, allowed), "clip.notes");
  const bolsVal = readMapField(m, "bols", null, allowed);
  rejectUnknownKeys(m, allowed, "clip");

  const notes: StudioNote[] = [];
  for (let i = 0; i < rawNotes.length; i += 1) {
    notes.push(parseNoteFromMap(rawNotes[i]));
  }
  const clipObj: Record<string, unknown> = {
    id,
    startTick,
    durationTicks,
    notes,
  };
  if (bolsVal !== undefined && bolsVal !== null) {
    clipObj.bols = bolsVal;
  }
  return clipObj as unknown as StudioClip;
}

function parseTrackFromMap(val: JsonValue): TrackSpec {
  const m = expectJsonMap(val, "track");
  const allowed = new Set<string>();
  const id = readMapField(m, "id", null, allowed);
  const name = readMapField(m, "name", null, allowed);
  const instrument = readMapField(m, "instrument", null, allowed);
  const midiChannel = readMapField(m, "midiChannel", "midi_channel", allowed);
  const gainDb = readMapField(m, "gainDb", "gain_db", allowed);
  const pan = readMapField(m, "pan", null, allowed);
  const mute = readMapField(m, "mute", null, allowed);
  const solo = readMapField(m, "solo", null, allowed);
  const fxVal = readMapField(m, "fx", null, allowed);
  const rawClips = expectJsonArray(readMapField(m, "clips", null, allowed), "track.clips");
  rejectUnknownKeys(m, allowed, "track");

  const clips: StudioClip[] = [];
  for (let i = 0; i < rawClips.length; i += 1) {
    clips.push(parseClipFromMap(rawClips[i]));
  }
  return {
    id,
    name,
    instrument,
    midiChannel,
    gainDb,
    pan,
    mute,
    solo,
    fx: parseFxFromMap(fxVal),
    clips,
  } as unknown as TrackSpec;
}

/**
 * Parse and validate a `StudioProject` from JSON text or UTF-8 bytes
 * using the iterative zero-regex parser (`CWE-20 / CWE-400 / CWE-674 / CWE-1321 / CWE-1333`).
 */
export function projectFromJson(input: string | Uint8Array): StudioProject {
  const root = parseJsonValue(input);
  const m = expectJsonMap(root, "project");
  const allowed = new Set<string>();

  const id = readMapField(m, "id", null, allowed);
  const name = readMapField(m, "name", null, allowed);
  const sampleRateHz = readMapField(m, "sampleRateHz", "sample_rate_hz", allowed);
  const tempoBpm = readMapField(m, "tempoBpm", "tempo_bpm", allowed);
  const ppqn = readMapField(m, "ppqn", null, allowed);
  const timeSigNum = readMapField(m, "timeSigNum", "time_sig_num", allowed);
  const timeSigDen = readMapField(m, "timeSigDen", "time_sig_den", allowed);
  const rawTracks = expectJsonArray(readMapField(m, "tracks", null, allowed), "tracks");
  rejectUnknownKeys(m, allowed, "project");

  const tracks: TrackSpec[] = [];
  for (let i = 0; i < rawTracks.length; i += 1) {
    tracks.push(parseTrackFromMap(rawTracks[i]));
  }

  return new StudioProject({
    ...(id !== undefined ? { id: id as string } : {}),
    ...(name !== undefined ? { name: name as string } : {}),
    sampleRateHz: sampleRateHz as number,
    tempoBpm: tempoBpm as number,
    ppqn: ppqn as number,
    ...(timeSigNum !== undefined ? { timeSigNum: timeSigNum as number } : {}),
    ...(timeSigDen !== undefined ? { timeSigDen: timeSigDen as number } : {}),
    tracks,
  });
}

function escapeJsonString(text: string): string {
  if (hasLoneSurrogate(text)) {
    throw new WebHostError("INVALID_PARAMETER", "unpaired UTF-16 surrogate cannot be serialized");
  }
  let out = '"';
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code === 0x22) {
      out += '\\"';
    } else if (code === 0x5c) {
      out += "\\\\";
    } else if (isControlCodeUnit(code)) {
      throw new WebHostError("INVALID_PARAMETER", "control character cannot be serialized");
    } else if (code >= 0xd800 && code <= 0xdbff) {
      out += text[i] + text[i + 1];
      i += 1;
    } else {
      out += text[i];
    }
  }
  out += '"';
  return out;
}

function serializeFiniteNumber(value: number): string {
  const clean = flushDenormal(value);
  return String(clean);
}

/**
 * Deterministically serialize a validated `StudioProject` to canonical `snake_case`
 * JSON matching `DAW07` / `daw-studio-engine` without regular expressions or recursion
 * (`MAX_PROJECT_BYTES` enforced).
 */
export function projectToJson(project: StudioProject): string {
  if (!(project instanceof StudioProject)) {
    throw new WebHostError(
      "INVALID_PARAMETER",
      `project must be a StudioProject, got ${safeFormatValue(project)}`,
    );
  }
  const validated = project.clone();
  const parts: string[] = [];
  parts.push(
    `{"id":${escapeJsonString(validated.id)},"name":${escapeJsonString(validated.name)},"sample_rate_hz":${serializeFiniteNumber(validated.sampleRateHz)},"tempo_bpm":${serializeFiniteNumber(validated.tempoBpm)},"ppqn":${String(validated.ppqn)},"time_sig_num":${String(validated.timeSigNum)},"time_sig_den":${String(validated.timeSigDen)},"tracks":[`,
  );

  for (let t = 0; t < validated.tracks.length; t += 1) {
    if (t > 0) {
      parts.push(",");
    }
    const tr = validated.tracks[t];
    const fx = tr.fx;
    parts.push(
      `{"id":${escapeJsonString(tr.id)},"name":${escapeJsonString(tr.name)},"instrument":${escapeJsonString(tr.instrument)},"midi_channel":${String(tr.midiChannel)},"gain_db":${serializeFiniteNumber(tr.gainDb)},"pan":${serializeFiniteNumber(tr.pan)},"mute":${tr.mute ? "true" : "false"},"solo":${tr.solo ? "true" : "false"},"fx":{"eq_low_gain_db":${serializeFiniteNumber(fx.eqLowGainDb)},"eq_mid_gain_db":${serializeFiniteNumber(fx.eqMidGainDb)},"eq_high_gain_db":${serializeFiniteNumber(fx.eqHighGainDb)},"comp_threshold_db":${serializeFiniteNumber(fx.compThresholdDb)},"comp_ratio":${serializeFiniteNumber(fx.compRatio)},"delay_mix":${serializeFiniteNumber(fx.delayMix)},"delay_seconds":${serializeFiniteNumber(fx.delaySeconds)},"delay_feedback":${serializeFiniteNumber(fx.delayFeedback)},"reverb_mix":${serializeFiniteNumber(fx.reverbMix)},"reverb_rt60":${serializeFiniteNumber(fx.reverbRt60)}},"clips":[`,
    );

    for (let c = 0; c < tr.clips.length; c += 1) {
      if (c > 0) {
        parts.push(",");
      }
      const cl = tr.clips[c];
      parts.push(
        `{"id":${escapeJsonString(cl.id)},"start_tick":${String(cl.startTick)},"duration_ticks":${String(cl.durationTicks)},"notes":[`,
      );
      for (let n = 0; n < cl.notes.length; n += 1) {
        if (n > 0) {
          parts.push(",");
        }
        const nt = cl.notes[n];
        parts.push(
          `{"start_tick":${String(nt.startTick)},"duration_ticks":${String(nt.durationTicks)},"note":${String(nt.note)},"velocity":${String(nt.velocity)},"pitch_bend_cents":${serializeFiniteNumber(nt.pitchBendCents)}}`,
        );
      }
      parts.push("]");
      if (cl.bols !== undefined) {
        parts.push(`,"bols":${escapeJsonString(cl.bols)}`);
      }
      parts.push("}");
    }
    parts.push("]}");
  }

  parts.push("]}");
  const json = parts.join("");
  const byteLen = utf8ByteLength(json);
  if (byteLen > MAX_PROJECT_BYTES) {
    throw new WebHostError(
      "LIMIT_EXCEEDED",
      `serialized project length ${byteLen} exceeds MAX_PROJECT_BYTES=${MAX_PROJECT_BYTES}`,
    );
  }
  return json;
}
