/**
 * Deterministic zero-regex *Bol* notation parser and tempo-locked *Tala* renderer (`IND04`).
 *
 * - Zero regular expressions (**CWE-1333**)
 * - Zero recursion (**CWE-674**)
 * - Bounded input length (`MAX_BOL_BYTES = 16_384`), token count (`MAX_BOL_TOKENS = 2_048`),
 *   subdivision density (`MAX_SUBDIV = 16`), and bracket depth (`MAX_GROUP_DEPTH = 4`) (**CWE-400**)
 * - `Map`-only syllable & instrument stroke tables (zero `{}` object lookups, **CWE-1321**)
 */

import { isUint8Array, renderBlockAtomic, stringToUtf8BytesBounded } from "./_internal.js";
import {
  Dholak,
  DholakStroke,
  Ghatam,
  GhatamStroke,
  Kanjira,
  KanjiraStroke,
  Mridangam,
  MridangamStroke,
  Pakhawaj,
  PakhawajStroke,
  defaultDholakConfig,
  defaultGhatamConfig,
  defaultKanjiraConfig,
  defaultMridangamConfig,
  defaultPakhawajConfig,
} from "./drums.js";
import {
  BolSyntaxError,
  InvalidConfigurationError,
  InvalidInputError,
  LimitExceededError,
  MAX_BOL_BYTES,
  MAX_BOL_TOKENS,
  MAX_GROUP_DEPTH,
  MAX_SUBDIV,
  NonFiniteOutputError,
  OutOfRangeError,
  safeFormatValue,
  validateBoolean,
  validateFloat64Buffer,
  validateSafeNonNegInt,
  validateSampleRate,
  validateTempoBpm,
  validateUnit,
} from "./error.js";
import {
  BayanStroke,
  DayanStroke,
  Tabla,
  TablaStroke,
  defaultTablaConfig,
} from "./tabla.js";

/** Canonical *Bol* syllable tokens across Tabla, Pakhawaj, Mridangam, Ghatam, Kanjira, and Dholak. */
export const Bol = Object.freeze({
  Rest: "Rest",
  Dha: "Dha",
  Dhin: "Dhin",
  Tin: "Tin",
  Ta: "Ta",
  Na: "Na",
  Tun: "Tun",
  Te: "Te",
  Ti: "Ti",
  Re: "Re",
  Ge: "Ge",
  Ghe: "Ghe",
  Ke: "Ke",
  Ka: "Ka",
  Kat: "Kat",
  Tit: "Tit",
  Tirakit: "Tirakit",
  Tha: "Tha",
  Thom: "Thom",
  Nam: "Nam",
  Chapu: "Chapu",
  Gumki: "Gumki",
  Ki: "Ki",
  Ra: "Ra",
} as const);

export type Bol = (typeof Bol)[keyof typeof Bol];

const BOL_TOKEN_MAP: ReadonlyMap<string, Bol> = new Map<string, Bol>([
  ["-", Bol.Rest],
  [".", Bol.Rest],
  ["dha", Bol.Dha],
  ["dhin", Bol.Dhin],
  ["tin", Bol.Tin],
  ["ta", Bol.Ta],
  ["na", Bol.Na],
  ["tun", Bol.Tun],
  ["te", Bol.Te],
  ["ti", Bol.Ti],
  ["re", Bol.Re],
  ["ge", Bol.Ge],
  ["ghe", Bol.Ghe],
  ["ke", Bol.Ke],
  ["ka", Bol.Ka],
  ["kat", Bol.Kat],
  ["tit", Bol.Tit],
  ["tirakit", Bol.Tirakit],
  ["tha", Bol.Tha],
  ["thom", Bol.Thom],
  ["nam", Bol.Nam],
  ["chapu", Bol.Chapu],
  ["gumki", Bol.Gumki],
  ["ki", Bol.Ki],
  ["ra", Bol.Ra],
]);

function isAsciiWhitespace(b: number): boolean {
  return b === 0x20 || b === 0x09 || b === 0x0a || b === 0x0c || b === 0x0d;
}

function isAsciiControl(b: number): boolean {
  return b < 0x20 || b === 0x7f;
}

function isDelimiterByte(b: number): boolean {
  return (
    isAsciiWhitespace(b) ||
    b === 0x2c || // ','
    b === 0x7c || // '|'
    b === 0x5b || // '['
    b === 0x5d // ']'
  );
}

function asciiLowerStringFromBytes(bytes: Uint8Array, start: number, end: number): string {
  let out = "";
  for (let i = start; i < end; i++) {
    const b = bytes[i];
    const lower = b >= 0x41 && b <= 0x5a ? b + 32 : b;
    out += String.fromCharCode(lower);
  }
  return out;
}

function asciiRawStringFromBytes(bytes: Uint8Array, start: number, end: number): string {
  let out = "";
  for (let i = start; i < end; i++) {
    out += String.fromCharCode(bytes[i]);
  }
  return out;
}

/**
 * Parse a single ASCII *bol* syllable case-insensitively without regexes.
 */
export function parseBolToken(token: string, bytePos: number = 0): Bol {
  const pos = validateSafeNonNegInt("byte_pos", bytePos);
  if (typeof token !== "string") {
    throw new InvalidInputError(`bol token must be a string; got ${safeFormatValue(token)}`);
  }
  if (token.length === 0) {
    throw new BolSyntaxError(pos, "empty bol token");
  }
  let lower = "";
  for (let i = 0; i < token.length; i++) {
    const code = token.charCodeAt(i);
    if (code > 0x7f) {
      throw new BolSyntaxError(pos, "non-ASCII character in bol token");
    }
    const c = code >= 0x41 && code <= 0x5a ? code + 32 : code;
    lower += String.fromCharCode(c);
  }
  const found = BOL_TOKEN_MAP.get(lower);
  if (found === undefined) {
    throw new BolSyntaxError(pos, `unknown bol token '${safeFormatValue(token)}'`);
  }
  return found;
}

/** Flattened *Bol* event with deterministic beat offset and velocity. */
export interface BolEvent {
  readonly bol: Bol;
  readonly beatOffset: number;
  readonly beatDuration: number;
  readonly velocity: number;
  readonly vibhagStart: boolean;
}

/** Parsed *Bol* sequence with total length in beats. */
export interface BolSequence {
  readonly events: readonly BolEvent[];
  readonly totalBeats: number;
}

type GroupItem =
  | { readonly kind: "leaf"; readonly bol: Bol; readonly vibhagStart: boolean }
  | { readonly kind: "group"; readonly items: readonly GroupItem[] };

/**
 * Parse *Bol* notation iteratively from `string` or `Uint8Array` with zero regexes and zero recursion.
 *
 * Supports ASCII spaces, newlines, commas `,`, vibhag bars `|`, rests `-`/`.`, and
 * `[...]` rhythmic subdivisions (up to `MAX_GROUP_DEPTH = 4` levels and
 * `MAX_SUBDIV = 16` items per group).
 */
export function parseBols(input: string | Uint8Array): BolSequence {
  let bytes: Uint8Array;
  if (typeof input === "string") {
    const encoded = stringToUtf8BytesBounded(input, MAX_BOL_BYTES);
    if (!encoded.ok) {
      throw new LimitExceededError("MAX_BOL_BYTES", encoded.actualBytes, MAX_BOL_BYTES);
    }
    bytes = encoded.bytes;
  } else if (isUint8Array(input)) {
    if (input.byteLength > MAX_BOL_BYTES) {
      throw new LimitExceededError("MAX_BOL_BYTES", input.byteLength, MAX_BOL_BYTES);
    }
    bytes = input;
  } else {
    throw new InvalidInputError(
      `bol input must be a string or Uint8Array; got ${safeFormatValue(input)}`,
    );
  }

  const stack: GroupItem[][] = [[]];
  let tokenCount = 0;
  let nextVibhag = false;
  let i = 0;

  while (i < bytes.byteLength) {
    const b = bytes[i];
    if (isAsciiWhitespace(b) || b === 0x2c) {
      i += 1;
      continue;
    }
    if (b === 0x7c) {
      nextVibhag = true;
      i += 1;
      continue;
    }
    if (b === 0x5b) {
      if (stack.length > MAX_GROUP_DEPTH) {
        throw new LimitExceededError("MAX_GROUP_DEPTH", stack.length, MAX_GROUP_DEPTH);
      }
      stack.push([]);
      i += 1;
      continue;
    }
    if (b === 0x5d) {
      if (stack.length <= 1) {
        throw new BolSyntaxError(i, "unexpected closing ']'");
      }
      const group = stack.pop();
      if (group === undefined) {
        throw new BolSyntaxError(i, "internal stack underflow");
      }
      if (group.length === 0) {
        throw new BolSyntaxError(i, "empty rhythmic subdivision '[]'");
      }
      if (group.length > MAX_SUBDIV) {
        throw new LimitExceededError("MAX_SUBDIV", group.length, MAX_SUBDIV);
      }
      stack[stack.length - 1].push({ kind: "group", items: group });
      i += 1;
      continue;
    }

    const start = i;
    while (i < bytes.byteLength) {
      const c = bytes[i];
      if (isDelimiterByte(c)) {
        break;
      }
      if (c > 0x7f || isAsciiControl(c)) {
        throw new BolSyntaxError(i, "invalid non-ASCII or control byte in bol sequence");
      }
      i += 1;
    }

    tokenCount += 1;
    if (tokenCount > MAX_BOL_TOKENS) {
      throw new LimitExceededError("MAX_BOL_TOKENS", tokenCount, MAX_BOL_TOKENS);
    }

    const lowerWord = asciiLowerStringFromBytes(bytes, start, i);
    const bol = BOL_TOKEN_MAP.get(lowerWord);
    if (bol === undefined) {
      const rawWord = asciiRawStringFromBytes(bytes, start, i);
      throw new BolSyntaxError(start, `unknown bol token '${rawWord}'`);
    }

    stack[stack.length - 1].push({
      kind: "leaf",
      bol,
      vibhagStart: nextVibhag,
    });
    nextVibhag = false;
  }

  if (stack.length !== 1) {
    throw new BolSyntaxError(bytes.byteLength, "unclosed '[' group");
  }

  const top = stack[0];
  const totalBeats = top.length;
  const events: BolEvent[] = [];

  // Iterative DFS flattening using explicit work stack in reverse push order.
  const work: Array<{
    readonly item: GroupItem;
    readonly beatOffset: number;
    readonly beatDuration: number;
  }> = [];

  for (let idx = top.length - 1; idx >= 0; idx--) {
    work.push({ item: top[idx], beatOffset: idx, beatDuration: 1.0 });
  }

  while (work.length > 0) {
    const frame = work.pop()!;
    const item = frame.item;
    if (item.kind === "leaf") {
      const velocity =
        item.bol === Bol.Rest ? 0.0 : item.vibhagStart || frame.beatOffset === 0.0 ? 0.94 : 0.8;
      events.push(
        Object.freeze({
          bol: item.bol,
          beatOffset: frame.beatOffset,
          beatDuration: frame.beatDuration,
          velocity,
          vibhagStart: item.vibhagStart,
        }),
      );
    } else {
      const children = item.items;
      const subDur = frame.beatDuration / children.length;
      for (let subIdx = children.length - 1; subIdx >= 0; subIdx--) {
        work.push({
          item: children[subIdx],
          beatOffset: frame.beatOffset + subIdx * subDur,
          beatDuration: subDur,
        });
      }
    }
  }

  return Object.freeze({
    events: Object.freeze(events),
    totalBeats,
  });
}

// ============================================================================
// Instrument Translation Maps (Map-only, zero {} tables)
// ============================================================================

const TABLA_BOL_MAP: ReadonlyMap<Bol, TablaStroke> = new Map<Bol, TablaStroke>([
  [Bol.Dha, TablaStroke.Dha],
  [Bol.Dhin, TablaStroke.Dhin],
  [Bol.Tin, TablaStroke.dayan(DayanStroke.Tin)],
  [Bol.Ta, TablaStroke.dayan(DayanStroke.Ta)],
  [Bol.Na, TablaStroke.dayan(DayanStroke.Na)],
  [Bol.Nam, TablaStroke.dayan(DayanStroke.Na)],
  [Bol.Chapu, TablaStroke.dayan(DayanStroke.Na)],
  [Bol.Tun, TablaStroke.dayan(DayanStroke.Tun)],
  [Bol.Te, TablaStroke.dayan(DayanStroke.Te)],
  [Bol.Ti, TablaStroke.dayan(DayanStroke.Ti)],
  [Bol.Re, TablaStroke.dayan(DayanStroke.Re)],
  [Bol.Ra, TablaStroke.dayan(DayanStroke.Re)],
  [Bol.Ge, TablaStroke.bayan(BayanStroke.Ge)],
  [Bol.Gumki, TablaStroke.bayan(BayanStroke.Ge)],
  [Bol.Ghe, TablaStroke.bayan(BayanStroke.Ghe)],
  [Bol.Thom, TablaStroke.bayan(BayanStroke.Ghe)],
  [Bol.Ke, TablaStroke.bayan(BayanStroke.Ke)],
  [Bol.Ki, TablaStroke.bayan(BayanStroke.Ke)],
  [Bol.Tha, TablaStroke.bayan(BayanStroke.Ke)],
  [Bol.Ka, TablaStroke.bayan(BayanStroke.Ka)],
  [Bol.Kat, TablaStroke.bayan(BayanStroke.Kat)],
  [Bol.Tit, TablaStroke.Tit],
  [Bol.Tirakit, TablaStroke.Tirakit],
  [Bol.Rest, TablaStroke.dayan(DayanStroke.Re)],
]);

const MRIDANGAM_BOL_MAP: ReadonlyMap<Bol, MridangamStroke> = new Map<Bol, MridangamStroke>([
  [Bol.Tha, MridangamStroke.Tha],
  [Bol.Ke, MridangamStroke.Tha],
  [Bol.Ka, MridangamStroke.Tha],
  [Bol.Kat, MridangamStroke.Tha],
  [Bol.Thom, MridangamStroke.Thom],
  [Bol.Ge, MridangamStroke.Thom],
  [Bol.Ghe, MridangamStroke.Thom],
  [Bol.Nam, MridangamStroke.Nam],
  [Bol.Na, MridangamStroke.Nam],
  [Bol.Tun, MridangamStroke.Nam],
  [Bol.Dhin, MridangamStroke.Dhin],
  [Bol.Dha, MridangamStroke.Dhin],
  [Bol.Chapu, MridangamStroke.Chapu],
  [Bol.Tin, MridangamStroke.Chapu],
  [Bol.Gumki, MridangamStroke.Gumki],
  [Bol.Ki, MridangamStroke.Ki],
  [Bol.Ti, MridangamStroke.Ki],
  [Bol.Te, MridangamStroke.Ki],
  [Bol.Ta, MridangamStroke.Ta],
  [Bol.Re, MridangamStroke.Ta],
  [Bol.Ra, MridangamStroke.Ta],
  [Bol.Tit, MridangamStroke.Ta],
  [Bol.Tirakit, MridangamStroke.Ta],
  [Bol.Rest, MridangamStroke.Ta],
]);

const PAKHAWAJ_BOL_MAP: ReadonlyMap<Bol, PakhawajStroke> = new Map<Bol, PakhawajStroke>([
  [Bol.Ta, PakhawajStroke.Ta],
  [Bol.Tin, PakhawajStroke.Ta],
  [Bol.Tun, PakhawajStroke.Ta],
  [Bol.Na, PakhawajStroke.Na],
  [Bol.Nam, PakhawajStroke.Na],
  [Bol.Chapu, PakhawajStroke.Na],
  [Bol.Dhin, PakhawajStroke.Dhin],
  [Bol.Dha, PakhawajStroke.Dha],
  [Bol.Kat, PakhawajStroke.Kat],
  [Bol.Ke, PakhawajStroke.Kat],
  [Bol.Ka, PakhawajStroke.Kat],
  [Bol.Tha, PakhawajStroke.Kat],
  [Bol.Thom, PakhawajStroke.Thom],
  [Bol.Gumki, PakhawajStroke.Thom],
  [Bol.Ge, PakhawajStroke.Ge],
  [Bol.Ghe, PakhawajStroke.Ge],
  [Bol.Ti, PakhawajStroke.Ti],
  [Bol.Te, PakhawajStroke.Ti],
  [Bol.Tit, PakhawajStroke.Ti],
  [Bol.Tirakit, PakhawajStroke.Ti],
  [Bol.Ra, PakhawajStroke.Ra],
  [Bol.Re, PakhawajStroke.Ra],
  [Bol.Ki, PakhawajStroke.Ki],
  [Bol.Rest, PakhawajStroke.Ki],
]);

const GHATAM_BOL_MAP: ReadonlyMap<Bol, GhatamStroke> = new Map<Bol, GhatamStroke>([
  [Bol.Tha, GhatamStroke.Tha],
  [Bol.Ge, GhatamStroke.Tha],
  [Bol.Ghe, GhatamStroke.Tha],
  [Bol.Thom, GhatamStroke.Tha],
  [Bol.Dha, GhatamStroke.Tha],
  [Bol.Ki, GhatamStroke.Ki],
  [Bol.Ke, GhatamStroke.Ki],
  [Bol.Ka, GhatamStroke.Ki],
  [Bol.Ti, GhatamStroke.Ki],
  [Bol.Te, GhatamStroke.Ki],
  [Bol.Re, GhatamStroke.Ki],
  [Bol.Ra, GhatamStroke.Ki],
  [Bol.Kat, GhatamStroke.Ki],
  [Bol.Ta, GhatamStroke.Ta],
  [Bol.Na, GhatamStroke.Ta],
  [Bol.Tit, GhatamStroke.Ta],
  [Bol.Tirakit, GhatamStroke.Ta],
  [Bol.Nam, GhatamStroke.Nam],
  [Bol.Tin, GhatamStroke.Nam],
  [Bol.Tun, GhatamStroke.Nam],
  [Bol.Chapu, GhatamStroke.Nam],
  [Bol.Gumki, GhatamStroke.Gumki],
  [Bol.Dhin, GhatamStroke.Gumki],
  [Bol.Rest, GhatamStroke.Gumki],
]);

const KANJIRA_BOL_MAP: ReadonlyMap<Bol, KanjiraStroke> = new Map<Bol, KanjiraStroke>([
  [Bol.Ta, KanjiraStroke.Ta],
  [Bol.Na, KanjiraStroke.Ta],
  [Bol.Tit, KanjiraStroke.Ta],
  [Bol.Tirakit, KanjiraStroke.Ta],
  [Bol.Tha, KanjiraStroke.Tha],
  [Bol.Ge, KanjiraStroke.Tha],
  [Bol.Ghe, KanjiraStroke.Tha],
  [Bol.Thom, KanjiraStroke.Tha],
  [Bol.Dha, KanjiraStroke.Tha],
  [Bol.Dhin, KanjiraStroke.Tha],
  [Bol.Ki, KanjiraStroke.Ki],
  [Bol.Ke, KanjiraStroke.Ki],
  [Bol.Ka, KanjiraStroke.Ki],
  [Bol.Ti, KanjiraStroke.Ki],
  [Bol.Te, KanjiraStroke.Ki],
  [Bol.Re, KanjiraStroke.Ki],
  [Bol.Ra, KanjiraStroke.Ki],
  [Bol.Kat, KanjiraStroke.Ki],
  [Bol.Nam, KanjiraStroke.Nam],
  [Bol.Tin, KanjiraStroke.Nam],
  [Bol.Tun, KanjiraStroke.Nam],
  [Bol.Chapu, KanjiraStroke.Nam],
  [Bol.Gumki, KanjiraStroke.Gumki],
  [Bol.Rest, KanjiraStroke.Gumki],
]);

const DHOLAK_BOL_MAP: ReadonlyMap<Bol, DholakStroke> = new Map<Bol, DholakStroke>([
  [Bol.Na, DholakStroke.Na],
  [Bol.Nam, DholakStroke.Na],
  [Bol.Chapu, DholakStroke.Na],
  [Bol.Ta, DholakStroke.Ta],
  [Bol.Te, DholakStroke.Ta],
  [Bol.Ti, DholakStroke.Ta],
  [Bol.Re, DholakStroke.Ta],
  [Bol.Ra, DholakStroke.Ta],
  [Bol.Tit, DholakStroke.Ta],
  [Bol.Tirakit, DholakStroke.Ta],
  [Bol.Tin, DholakStroke.Tin],
  [Bol.Tun, DholakStroke.Tin],
  [Bol.Ge, DholakStroke.Ge],
  [Bol.Ghe, DholakStroke.Ge],
  [Bol.Thom, DholakStroke.Ge],
  [Bol.Gumki, DholakStroke.Ge],
  [Bol.Dha, DholakStroke.Dha],
  [Bol.Dhin, DholakStroke.Dhin],
  [Bol.Ke, DholakStroke.Ke],
  [Bol.Ka, DholakStroke.Ke],
  [Bol.Kat, DholakStroke.Ke],
  [Bol.Tha, DholakStroke.Ke],
  [Bol.Ki, DholakStroke.Ke],
  [Bol.Rest, DholakStroke.Ke],
]);

/** Instrument families supported by `PercussionInstrument` and `TalaRenderer`. */
export const InstrumentKind = Object.freeze({
  Tabla: "Tabla",
  Mridangam: "Mridangam",
  Pakhawaj: "Pakhawaj",
  Ghatam: "Ghatam",
  Kanjira: "Kanjira",
  Dholak: "Dholak",
} as const);

export type InstrumentKind = (typeof InstrumentKind)[keyof typeof InstrumentKind];

type InnerInstrument =
  | { readonly kind: "Tabla"; readonly inst: Tabla }
  | { readonly kind: "Mridangam"; readonly inst: Mridangam }
  | { readonly kind: "Pakhawaj"; readonly inst: Pakhawaj }
  | { readonly kind: "Ghatam"; readonly inst: Ghatam }
  | { readonly kind: "Kanjira"; readonly inst: Kanjira }
  | { readonly kind: "Dholak"; readonly inst: Dholak };

const INSTRUMENT_TOKEN = Symbol("PercussionInstrument.internal");

/**
 * Polymorphic instrument wrapper for `TalaRenderer`.
 */
export class PercussionInstrument {
  #inner: InnerInstrument;

  constructor(token: symbol, inner: InnerInstrument) {
    if (token !== INSTRUMENT_TOKEN) {
      throw new InvalidInputError(
        "use PercussionInstrument static constructors to create an instrument",
      );
    }
    this.#inner = inner;
  }

  /** Construct a default `Tabla` instrument at `sampleRateHz`. */
  static tablaDefault(sampleRateHz: number): PercussionInstrument {
    return new PercussionInstrument(INSTRUMENT_TOKEN, {
      kind: InstrumentKind.Tabla,
      inst: new Tabla(sampleRateHz, defaultTablaConfig()),
    });
  }

  /** Construct a default `Mridangam` instrument at `sampleRateHz`. */
  static mridangamDefault(sampleRateHz: number): PercussionInstrument {
    return new PercussionInstrument(INSTRUMENT_TOKEN, {
      kind: InstrumentKind.Mridangam,
      inst: new Mridangam(sampleRateHz, defaultMridangamConfig()),
    });
  }

  /** Construct a default `Pakhawaj` instrument at `sampleRateHz`. */
  static pakhawajDefault(sampleRateHz: number): PercussionInstrument {
    return new PercussionInstrument(INSTRUMENT_TOKEN, {
      kind: InstrumentKind.Pakhawaj,
      inst: new Pakhawaj(sampleRateHz, defaultPakhawajConfig()),
    });
  }

  /** Construct a default `Ghatam` instrument at `sampleRateHz`. */
  static ghatamDefault(sampleRateHz: number): PercussionInstrument {
    return new PercussionInstrument(INSTRUMENT_TOKEN, {
      kind: InstrumentKind.Ghatam,
      inst: new Ghatam(sampleRateHz, defaultGhatamConfig()),
    });
  }

  /** Construct a default `Kanjira` instrument at `sampleRateHz`. */
  static kanjiraDefault(sampleRateHz: number): PercussionInstrument {
    return new PercussionInstrument(INSTRUMENT_TOKEN, {
      kind: InstrumentKind.Kanjira,
      inst: new Kanjira(sampleRateHz, defaultKanjiraConfig()),
    });
  }

  /** Construct a default `Dholak` instrument at `sampleRateHz`. */
  static dholakDefault(sampleRateHz: number): PercussionInstrument {
    return new PercussionInstrument(INSTRUMENT_TOKEN, {
      kind: InstrumentKind.Dholak,
      inst: new Dholak(sampleRateHz, defaultDholakConfig()),
    });
  }

  /** Wrap an existing `Tabla` instance (cloning to prevent external aliasing). */
  static fromTabla(tabla: Tabla): PercussionInstrument {
    if (!(tabla instanceof Tabla)) {
      throw new InvalidInputError(`expected Tabla instance; got ${safeFormatValue(tabla)}`);
    }
    return new PercussionInstrument(INSTRUMENT_TOKEN, {
      kind: InstrumentKind.Tabla,
      inst: tabla.clone(),
    });
  }

  /** Wrap an existing `Mridangam` instance (cloning to prevent external aliasing). */
  static fromMridangam(mridangam: Mridangam): PercussionInstrument {
    if (!(mridangam instanceof Mridangam)) {
      throw new InvalidInputError(
        `expected Mridangam instance; got ${safeFormatValue(mridangam)}`,
      );
    }
    return new PercussionInstrument(INSTRUMENT_TOKEN, {
      kind: InstrumentKind.Mridangam,
      inst: mridangam.clone(),
    });
  }

  /** Wrap an existing `Pakhawaj` instance (cloning to prevent external aliasing). */
  static fromPakhawaj(pakhawaj: Pakhawaj): PercussionInstrument {
    if (!(pakhawaj instanceof Pakhawaj)) {
      throw new InvalidInputError(
        `expected Pakhawaj instance; got ${safeFormatValue(pakhawaj)}`,
      );
    }
    return new PercussionInstrument(INSTRUMENT_TOKEN, {
      kind: InstrumentKind.Pakhawaj,
      inst: pakhawaj.clone(),
    });
  }

  /** Wrap an existing `Ghatam` instance (cloning to prevent external aliasing). */
  static fromGhatam(ghatam: Ghatam): PercussionInstrument {
    if (!(ghatam instanceof Ghatam)) {
      throw new InvalidInputError(`expected Ghatam instance; got ${safeFormatValue(ghatam)}`);
    }
    return new PercussionInstrument(INSTRUMENT_TOKEN, {
      kind: InstrumentKind.Ghatam,
      inst: ghatam.clone(),
    });
  }

  /** Wrap an existing `Kanjira` instance (cloning to prevent external aliasing). */
  static fromKanjira(kanjira: Kanjira): PercussionInstrument {
    if (!(kanjira instanceof Kanjira)) {
      throw new InvalidInputError(`expected Kanjira instance; got ${safeFormatValue(kanjira)}`);
    }
    return new PercussionInstrument(INSTRUMENT_TOKEN, {
      kind: InstrumentKind.Kanjira,
      inst: kanjira.clone(),
    });
  }

  /** Wrap an existing `Dholak` instance (cloning to prevent external aliasing). */
  static fromDholak(dholak: Dholak): PercussionInstrument {
    if (!(dholak instanceof Dholak)) {
      throw new InvalidInputError(`expected Dholak instance; got ${safeFormatValue(dholak)}`);
    }
    return new PercussionInstrument(INSTRUMENT_TOKEN, {
      kind: InstrumentKind.Dholak,
      inst: dholak.clone(),
    });
  }

  /** Instrument family kind. */
  get kind(): InstrumentKind {
    return this.#inner.kind;
  }

  /** Configured sample rate in Hertz of the underlying instrument. */
  get sampleRateHz(): number {
    return this.#inner.inst.sampleRateHz;
  }

  /** Trigger a parsed `Bol` on the underlying instrument. */
  triggerBol(bol: Bol, velocity: number): void {
    const validBol = typeof bol === "string" && Object.values(Bol).includes(bol as Bol);
    if (!validBol) {
      throw new InvalidInputError(`invalid Bol: ${safeFormatValue(bol)}`);
    }
    const vel = validateUnit("velocity", velocity);
    if (bol === Bol.Rest) {
      return;
    }
    const inner = this.#inner;
    switch (inner.kind) {
      case InstrumentKind.Tabla:
        inner.inst.trigger(TABLA_BOL_MAP.get(bol)!, vel);
        break;
      case InstrumentKind.Mridangam:
        inner.inst.trigger(MRIDANGAM_BOL_MAP.get(bol)!, vel);
        break;
      case InstrumentKind.Pakhawaj:
        inner.inst.trigger(PAKHAWAJ_BOL_MAP.get(bol)!, vel);
        break;
      case InstrumentKind.Ghatam:
        inner.inst.trigger(GHATAM_BOL_MAP.get(bol)!, vel);
        break;
      case InstrumentKind.Kanjira:
        inner.inst.trigger(KANJIRA_BOL_MAP.get(bol)!, vel);
        break;
      case InstrumentKind.Dholak:
        inner.inst.trigger(DHOLAK_BOL_MAP.get(bol)!, vel);
        break;
    }
  }

  /** Advance the underlying instrument by one sample. */
  processSample(): number {
    return this.#inner.inst.processSample();
  }

  /** Reset resonator state to silence. */
  reset(): void {
    this.#inner.inst.reset();
  }

  /** Deep-clone this `PercussionInstrument`. */
  clone(): PercussionInstrument {
    const inner = this.#inner;
    switch (inner.kind) {
      case InstrumentKind.Tabla:
        return new PercussionInstrument(INSTRUMENT_TOKEN, {
          kind: InstrumentKind.Tabla,
          inst: inner.inst.clone(),
        });
      case InstrumentKind.Mridangam:
        return new PercussionInstrument(INSTRUMENT_TOKEN, {
          kind: InstrumentKind.Mridangam,
          inst: inner.inst.clone(),
        });
      case InstrumentKind.Pakhawaj:
        return new PercussionInstrument(INSTRUMENT_TOKEN, {
          kind: InstrumentKind.Pakhawaj,
          inst: inner.inst.clone(),
        });
      case InstrumentKind.Ghatam:
        return new PercussionInstrument(INSTRUMENT_TOKEN, {
          kind: InstrumentKind.Ghatam,
          inst: inner.inst.clone(),
        });
      case InstrumentKind.Kanjira:
        return new PercussionInstrument(INSTRUMENT_TOKEN, {
          kind: InstrumentKind.Kanjira,
          inst: inner.inst.clone(),
        });
      case InstrumentKind.Dholak:
        return new PercussionInstrument(INSTRUMENT_TOKEN, {
          kind: InstrumentKind.Dholak,
          inst: inner.inst.clone(),
        });
    }
  }

  /** Maximum modal pole radius across the instrument (`< 1.0`). */
  maxPoleRadius(): number {
    return this.#inner.inst.maxPoleRadius();
  }

  /** Fill `output` (`Float64Array`, length `<= MAX_BLOCK_SAMPLES`) atomically. */
  renderBlock(output: Float64Array): void {
    renderBlockAtomic(
      () => this.clone(),
      (staged) => {
        this.#inner = staged.#inner;
      },
      output,
      validateFloat64Buffer,
    );
  }
}

interface ScheduledStroke {
  readonly sampleOffset: number;
  readonly bol: Bol;
  readonly velocity: number;
}

function compileSchedule(
  sr: number,
  bpm: number,
  sequence: BolSequence,
): { readonly schedule: readonly ScheduledStroke[]; readonly cycleSamples: number } {
  const samplesPerBeat = (sr * 60.0) / bpm;
  if (!Number.isFinite(samplesPerBeat) || samplesPerBeat <= 0.0) {
    throw new NonFiniteOutputError();
  }
  const cycleF = Math.round(sequence.totalBeats * samplesPerBeat);
  if (!Number.isFinite(cycleF) || cycleF < 0.0 || !Number.isSafeInteger(cycleF)) {
    throw new OutOfRangeError(
      "tala_cycle_samples",
      "computed tala cycle length exceeds safe integer range",
    );
  }
  const cycleSamples = cycleF;
  const schedule: ScheduledStroke[] = [];
  for (let i = 0; i < sequence.events.length; i++) {
    const ev = sequence.events[i];
    if (ev.bol === Bol.Rest) {
      continue;
    }
    const offsetF = Math.round(ev.beatOffset * samplesPerBeat);
    if (!Number.isFinite(offsetF) || offsetF < 0.0 || !Number.isSafeInteger(offsetF)) {
      throw new NonFiniteOutputError();
    }
    let sampleOffset = offsetF;
    if (cycleSamples > 0 && ev.beatOffset < sequence.totalBeats) {
      sampleOffset = Math.min(sampleOffset, cycleSamples - 1);
    }
    schedule.push(
      Object.freeze({
        sampleOffset,
        bol: ev.bol,
        velocity: ev.velocity,
      }),
    );
  }
  return {
    schedule: Object.freeze(schedule),
    cycleSamples,
  };
}

/**
 * Tempo-locked *Tala* sequence renderer producing clean, phase-coherent, finite audio.
 */
export class TalaRenderer {
  readonly #sampleRateHz: number;
  #tempoBpm: number;
  readonly #looping: boolean;
  #sequence: BolSequence;
  #schedule: readonly ScheduledStroke[];
  #cycleSamples: number;
  #samplePos: number;
  #eventCursor: number;
  #instrument: PercussionInstrument;

  constructor(
    sampleRateHz: number,
    tempoBpm: number,
    bolNotation: string | Uint8Array,
    looping: boolean,
    instrument: PercussionInstrument,
  ) {
    const sr = validateSampleRate(sampleRateHz);
    if (!(instrument instanceof PercussionInstrument)) {
      throw new InvalidInputError(
        `instrument must be a PercussionInstrument; got ${safeFormatValue(instrument)}`,
      );
    }
    if (Math.abs(sr - instrument.sampleRateHz) > 1.0e-6) {
      throw new InvalidConfigurationError(
        `TalaRenderer sampleRateHz (${sr}) does not match instrument sampleRateHz (${instrument.sampleRateHz})`,
      );
    }
    const bpm = validateTempoBpm(tempoBpm);
    const isLooping = validateBoolean("looping", looping);
    const sequence = parseBols(bolNotation);
    const { schedule, cycleSamples } = compileSchedule(sr, bpm, sequence);

    this.#sampleRateHz = sr;
    this.#tempoBpm = bpm;
    this.#looping = isLooping;
    this.#sequence = sequence;
    this.#schedule = schedule;
    this.#cycleSamples = cycleSamples;
    this.#samplePos = 0;
    this.#eventCursor = 0;
    this.#instrument = instrument.clone();
  }

  /** Configured sample rate in Hertz. */
  get sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Current validated tempo in BPM. */
  get tempoBpm(): number {
    return this.#tempoBpm;
  }

  /** Whether playback loops across cycles. */
  get looping(): boolean {
    return this.#looping;
  }

  /** Total duration of one *Tala* cycle in samples. */
  get cycleSamples(): number {
    return this.#cycleSamples;
  }

  /** Read-only frozen view of the parsed *Bol* sequence. */
  get sequence(): BolSequence {
    return this.#sequence;
  }

  /** Replace the *Bol* pattern atomically (resetting playback cursor to sample 0). */
  loadBols(bolNotation: string | Uint8Array): void {
    const sequence = parseBols(bolNotation);
    const { schedule, cycleSamples } = compileSchedule(
      this.#sampleRateHz,
      this.#tempoBpm,
      sequence,
    );
    this.#sequence = sequence;
    this.#schedule = schedule;
    this.#cycleSamples = cycleSamples;
    this.#samplePos = 0;
    this.#eventCursor = 0;
    this.#instrument.reset();
  }

  /** Update *Tala* tempo in BPM (`[20.0, 400.0]`) atomically. */
  setTempoBpm(tempoBpm: number): void {
    const bpm = validateTempoBpm(tempoBpm);
    const { schedule, cycleSamples } = compileSchedule(this.#sampleRateHz, bpm, this.#sequence);
    this.#tempoBpm = bpm;
    this.#schedule = schedule;
    this.#cycleSamples = cycleSamples;
    this.#samplePos = 0;
    this.#eventCursor = 0;
  }

  /** Maximum modal pole radius of the underlying instrument (`< 1.0`). */
  maxPoleRadius(): number {
    return this.#instrument.maxPoleRadius();
  }

  /** Reset playback position and instrument resonators. */
  reset(): void {
    this.#samplePos = 0;
    this.#eventCursor = 0;
    this.#instrument.reset();
  }

  /** Deep-clone this `TalaRenderer` preserving schedule, cursor, and instrument state. */
  clone(): TalaRenderer {
    const copy = new TalaRenderer(
      this.#sampleRateHz,
      this.#tempoBpm,
      "",
      this.#looping,
      this.#instrument,
    );
    copy.#sequence = this.#sequence;
    copy.#schedule = this.#schedule;
    copy.#cycleSamples = this.#cycleSamples;
    copy.#samplePos = this.#samplePos;
    copy.#eventCursor = this.#eventCursor;
    return copy;
  }

  /** Advance the *Tala* renderer by one sample. */
  processSample(): number {
    while (this.#eventCursor < this.#schedule.length) {
      const ev = this.#schedule[this.#eventCursor];
      if (ev.sampleOffset <= this.#samplePos) {
        if (ev.sampleOffset === this.#samplePos) {
          this.#instrument.triggerBol(ev.bol, ev.velocity);
        }
        this.#eventCursor += 1;
      } else {
        break;
      }
    }

    const sample = this.#instrument.processSample();
    if (this.#samplePos < Number.MAX_SAFE_INTEGER) {
      this.#samplePos += 1;
    }
    if (this.#looping && this.#cycleSamples > 0 && this.#samplePos >= this.#cycleSamples) {
      this.#samplePos = 0;
      this.#eventCursor = 0;
    }
    return sample;
  }

  /** Render a block of audio (`Float64Array`, length `<= MAX_BLOCK_SAMPLES`) atomically. */
  renderBlock(output: Float64Array): void {
    renderBlockAtomic(
      () => this.clone(),
      (staged) => {
        this.#samplePos = staged.#samplePos;
        this.#eventCursor = staged.#eventCursor;
        this.#instrument = staged.#instrument;
      },
      output,
      validateFloat64Buffer,
    );
  }
}
