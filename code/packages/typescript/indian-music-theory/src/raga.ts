/**
 * Hindustani 10 *Thaats*, Carnatic 72-*Melakarta* System & 17 Canonical *Ragas* (`IND01`).
 *
 * Covers both Hindustani and Carnatic modal frameworks with `Map`-only lookup tables
 * (`CWE-1321` immune), zero-regex case-insensitive raga lookup (`CWE-1333`),
 * and exact 22-Shruti frequency resolution.
 */

import {
  MELAKARTA_SHRUTIS_STORE,
  RAGA_AROHA_STORE,
  RAGA_AVAROHA_STORE,
  RAGA_PAKAD_STORE,
  THAAT_SHRUTIS_STORE,
  THAAT_SWARAS_STORE,
} from "./_internal.js";
import {
  InvalidInputError,
  readOwn,
  safeFormatValue,
  utf8ByteLength,
  validatePlainObject,
  validateSafeIntRange,
} from "./error.js";
import { RationalRatio, SHRUTI_COUNT, shrutiFrequencyHz, shrutiRatio } from "./shruti.js";

/** Total number of Hindustani *Thaats* in the Bhatkhande system. */
export const THAAT_COUNT = 10;

/** Total number of Carnatic *Melakarta* parent ragas. */
export const MELAKARTA_COUNT = 72;

/** Total number of Carnatic *Chakras*. */
export const CHAKRA_COUNT = 12;

/** Classical Indian music tradition. */
export const Tradition = Object.freeze({
  Hindustani: "Hindustani",
  Carnatic: "Carnatic",
} as const);

export type Tradition = (typeof Tradition)[keyof typeof Tradition];

/** Twelve Hindustani *Swara* pitch categories. */
export const Swara = Object.freeze({
  Sa: "Sa",
  KomalRe: "KomalRe",
  ShuddhaRe: "ShuddhaRe",
  KomalGa: "KomalGa",
  ShuddhaGa: "ShuddhaGa",
  ShuddhaMa: "ShuddhaMa",
  TivraMa: "TivraMa",
  Pa: "Pa",
  KomalDha: "KomalDha",
  ShuddhaDha: "ShuddhaDha",
  KomalNi: "KomalNi",
  ShuddhaNi: "ShuddhaNi",
} as const);

export type Swara = (typeof Swara)[keyof typeof Swara];

const SWARA_META_MAP = new Map<Swara, { readonly symbol: string; readonly defaultShruti: number }>([
  [Swara.Sa, { symbol: "S", defaultShruti: 0 }],
  [Swara.KomalRe, { symbol: "r", defaultShruti: 2 }],
  [Swara.ShuddhaRe, { symbol: "R", defaultShruti: 4 }],
  [Swara.KomalGa, { symbol: "g", defaultShruti: 6 }],
  [Swara.ShuddhaGa, { symbol: "G", defaultShruti: 7 }],
  [Swara.ShuddhaMa, { symbol: "M", defaultShruti: 9 }],
  [Swara.TivraMa, { symbol: "M'", defaultShruti: 11 }],
  [Swara.Pa, { symbol: "P", defaultShruti: 13 }],
  [Swara.KomalDha, { symbol: "d", defaultShruti: 15 }],
  [Swara.ShuddhaDha, { symbol: "D", defaultShruti: 16 }],
  [Swara.KomalNi, { symbol: "n", defaultShruti: 18 }],
  [Swara.ShuddhaNi, { symbol: "N", defaultShruti: 20 }],
]);

function assertValidSwara(swara: unknown): Swara {
  const meta = SWARA_META_MAP.get(swara as Swara);
  if (meta === undefined) {
    throw new InvalidInputError(`invalid Swara: ${safeFormatValue(swara)}`);
  }
  return swara as Swara;
}

/** Short canonical Sanskrit/Bhatkhande notation symbol for a `Swara`. */
export function swaraSymbol(swara: Swara): string {
  assertValidSwara(swara);
  return SWARA_META_MAP.get(swara)!.symbol;
}

/** Default 22-Shruti index (`0..21`) for a `Swara`. */
export function swaraDefaultShrutiIndex(swara: Swara): number {
  assertValidSwara(swara);
  return SWARA_META_MAP.get(swara)!.defaultShruti;
}

/** The 10 canonical Hindustani *Thaats*. */
export const Thaat = Object.freeze({
  Bilawal: "Bilawal",
  Kalyan: "Kalyan",
  Khamaj: "Khamaj",
  Bhairav: "Bhairav",
  Poorvi: "Poorvi",
  Marwa: "Marwa",
  Kafi: "Kafi",
  Asavari: "Asavari",
  Bhairavi: "Bhairavi",
  Todi: "Todi",
} as const);

export type Thaat = (typeof Thaat)[keyof typeof Thaat];

/** Immutable metadata and 7-swara scale definition for a Hindustani *Thaat*. */
export class ThaatInfo {
  readonly #thaat: Thaat;
  readonly #name: string;

  constructor(
    thaat: Thaat,
    name: string,
    swaras: readonly Swara[],
    shrutiIndices: readonly number[],
  ) {
    if (typeof thaat !== "string" || thaat.length === 0) {
      throw new InvalidInputError(`thaat must be a non-empty string; got ${safeFormatValue(thaat)}`);
    }
    if (typeof name !== "string" || name.length === 0) {
      throw new InvalidInputError(`thaat name must be a non-empty string; got ${safeFormatValue(name)}`);
    }
    if (!Array.isArray(swaras)) {
      throw new InvalidInputError(`swaras must be an array; got ${safeFormatValue(swaras)}`);
    }
    if (!Array.isArray(shrutiIndices)) {
      throw new InvalidInputError(`shrutiIndices must be an array; got ${safeFormatValue(shrutiIndices)}`);
    }
    const validSwaras: Swara[] = [];
    for (let i = 0; i < swaras.length; i++) {
      validSwaras.push(assertValidSwara(readOwn(swaras, String(i))));
    }
    const validShrutis: number[] = [];
    for (let i = 0; i < shrutiIndices.length; i++) {
      validShrutis.push(validateSafeIntRange(`shrutiIndices[${i}]`, readOwn(shrutiIndices, String(i)), 0, SHRUTI_COUNT - 1));
    }
    this.#thaat = thaat;
    this.#name = name;
    THAAT_SWARAS_STORE.set(this, Object.freeze(validSwaras));
    THAAT_SHRUTIS_STORE.set(this, Object.freeze(validShrutis));
    Object.freeze(this);
  }

  get thaat(): Thaat {
    return this.#thaat;
  }

  get name(): string {
    return this.#name;
  }

  /** Return a fresh defensive copy of the 7 *Swara* steps. */
  get swaras(): Swara[] {
    const stored = THAAT_SWARAS_STORE.get(this) as readonly Swara[] | undefined;
    return stored ? [...stored] : [];
  }

  /** Return a fresh defensive copy of the 7 Shruti indices. */
  get shrutiIndices(): number[] {
    const stored = THAAT_SHRUTIS_STORE.get(this) as readonly number[] | undefined;
    return stored ? [...stored] : [];
  }
}

const RAW_THAAT_ENTRIES: readonly ThaatInfo[] = [
  new ThaatInfo(
    Thaat.Bilawal,
    "Bilawal",
    [Swara.Sa, Swara.ShuddhaRe, Swara.ShuddhaGa, Swara.ShuddhaMa, Swara.Pa, Swara.ShuddhaDha, Swara.ShuddhaNi],
    [0, 4, 7, 9, 13, 16, 20],
  ),
  new ThaatInfo(
    Thaat.Kalyan,
    "Kalyan",
    [Swara.Sa, Swara.ShuddhaRe, Swara.ShuddhaGa, Swara.TivraMa, Swara.Pa, Swara.ShuddhaDha, Swara.ShuddhaNi],
    [0, 4, 7, 11, 13, 16, 20],
  ),
  new ThaatInfo(
    Thaat.Khamaj,
    "Khamaj",
    [Swara.Sa, Swara.ShuddhaRe, Swara.ShuddhaGa, Swara.ShuddhaMa, Swara.Pa, Swara.ShuddhaDha, Swara.KomalNi],
    [0, 4, 7, 9, 13, 16, 18],
  ),
  new ThaatInfo(
    Thaat.Bhairav,
    "Bhairav",
    [Swara.Sa, Swara.KomalRe, Swara.ShuddhaGa, Swara.ShuddhaMa, Swara.Pa, Swara.KomalDha, Swara.ShuddhaNi],
    [0, 1, 7, 9, 13, 14, 20],
  ),
  new ThaatInfo(
    Thaat.Poorvi,
    "Poorvi",
    [Swara.Sa, Swara.KomalRe, Swara.ShuddhaGa, Swara.TivraMa, Swara.Pa, Swara.KomalDha, Swara.ShuddhaNi],
    [0, 2, 7, 11, 13, 15, 20],
  ),
  new ThaatInfo(
    Thaat.Marwa,
    "Marwa",
    [Swara.Sa, Swara.KomalRe, Swara.ShuddhaGa, Swara.TivraMa, Swara.Pa, Swara.ShuddhaDha, Swara.ShuddhaNi],
    [0, 2, 7, 11, 13, 16, 20],
  ),
  new ThaatInfo(
    Thaat.Kafi,
    "Kafi",
    [Swara.Sa, Swara.ShuddhaRe, Swara.KomalGa, Swara.ShuddhaMa, Swara.Pa, Swara.ShuddhaDha, Swara.KomalNi],
    [0, 3, 6, 9, 13, 16, 18],
  ),
  new ThaatInfo(
    Thaat.Asavari,
    "Asavari",
    [Swara.Sa, Swara.ShuddhaRe, Swara.KomalGa, Swara.ShuddhaMa, Swara.Pa, Swara.KomalDha, Swara.KomalNi],
    [0, 4, 5, 9, 13, 14, 18],
  ),
  new ThaatInfo(
    Thaat.Bhairavi,
    "Bhairavi",
    [Swara.Sa, Swara.KomalRe, Swara.KomalGa, Swara.ShuddhaMa, Swara.Pa, Swara.KomalDha, Swara.KomalNi],
    [0, 2, 5, 9, 13, 15, 18],
  ),
  new ThaatInfo(
    Thaat.Todi,
    "Todi",
    [Swara.Sa, Swara.KomalRe, Swara.KomalGa, Swara.TivraMa, Swara.Pa, Swara.KomalDha, Swara.ShuddhaNi],
    [0, 1, 5, 12, 13, 14, 20],
  ),
];

const THAAT_BY_KEY = new Map<Thaat, ThaatInfo>(
  RAW_THAAT_ENTRIES.map((info) => [info.thaat, info]),
);

/** All 10 canonical Hindustani *Thaats* with 7-swara scales and 22-Shruti indices. */
export const THAAT_TABLE: readonly ThaatInfo[] = Object.freeze([...RAW_THAAT_ENTRIES]);

/** Look up a Hindustani *Thaat* definition. */
export function thaatInfo(thaat: Thaat): ThaatInfo {
  const info = THAAT_BY_KEY.get(thaat);
  if (info === undefined) {
    throw new InvalidInputError(`unknown Thaat: ${safeFormatValue(thaat)}`);
  }
  return info;
}

const RAW_CHAKRA_NAMES: readonly string[] = [
  "Indu", "Netra", "Agni", "Veda", "Bana", "Rutu",
  "Rishi", "Vasu", "Brahma", "Disi", "Rudra", "Aditya",
];

/** 12 Carnatic Melakarta *Chakra* names (6 Melakartas per Chakra). */
export const CHAKRA_NAMES: readonly string[] = Object.freeze([...RAW_CHAKRA_NAMES]);

const CHAKRA_NAME_MAP = new Map<number, string>(
  RAW_CHAKRA_NAMES.map((name, idx) => [idx, name]),
);

const RAW_MELAKARTA_NAMES: readonly string[] = [
  // Suddha Madhyama (1..=36)
  "Kanakangi", "Ratnangi", "Ganamurti", "Vanaspati", "Manavati", "Tanarupi",
  "Senavati", "Hanumatodi", "Dhenuka", "Natakapriya", "Kokilapriya", "Rupavati",
  "Gayakapriya", "Vakulabharanam", "Mayamalavagowla", "Chakravakam", "Suryakantam", "Hatakambari",
  "Jhankaradhwani", "Natabhairavi", "Keeravani", "Kharaharapriya", "Gourimanohari", "Varunapriya",
  "Mararanjani", "Charukesi", "Sarasangi", "Harikambhoji", "Dheerasankarabharanam", "Naganandini",
  "Yagapriya", "Ragavardhani", "Gangeyabhushani", "Vagadheeswari", "Shulini", "Chalanata",
  // Prati Madhyama (37..=72)
  "Salagam", "Jalarnavam", "Jhalavarali", "Navaneetam", "Pavani", "Raghupriya",
  "Gavambhodi", "Bhavapriya", "Shubhapantuvarali", "Shadvidamargini", "Suvarnangi", "Divyamani",
  "Dhavalambari", "Namanarayani", "Kamavardhani", "Ramapriya", "Gamanashrama", "Vishwambari",
  "Shamalangi", "Shanmukhapriya", "Simhendramadhyamam", "Hemavati", "Dharmavati", "Neetimati",
  "Kantamani", "Rishabhapriya", "Latangi", "Vachaspati", "Mechakalyani", "Chitrambari",
  "Sucharitra", "Jyotiswarupini", "Dhatuvardhani", "Nasikabhushani", "Kosalam", "Rasikapriya",
];

/** Canonical 72 Carnatic *Melakarta* names (`number - 1` indexed). */
export const MELAKARTA_NAMES: readonly string[] = Object.freeze([...RAW_MELAKARTA_NAMES]);

const MELAKARTA_NAME_MAP = new Map<number, string>(
  RAW_MELAKARTA_NAMES.map((name, idx) => [idx, name]),
);

/**
 * Swara variant indices `(r, g, m, d, n)` of a Carnatic *Melakarta* (Warrant-bound).
 */
export class MelakartaSwaras {
  readonly #r: number;
  readonly #g: number;
  readonly #m: number;
  readonly #d: number;
  readonly #n: number;

  constructor(r: number, g: number, m: number, d: number, n: number) {
    const rv = validateSafeIntRange("r", r, 1, 3);
    const gv = validateSafeIntRange("g", g, 1, 3);
    const mv = validateSafeIntRange("m", m, 1, 2);
    const dv = validateSafeIntRange("d", d, 1, 3);
    const nv = validateSafeIntRange("n", n, 1, 3);
    if (rv > gv) {
      throw new InvalidInputError(`melakarta invariant violated: r (${rv}) > g (${gv})`);
    }
    if (dv > nv) {
      throw new InvalidInputError(`melakarta invariant violated: d (${dv}) > n (${nv})`);
    }
    this.#r = rv;
    this.#g = gv;
    this.#m = mv;
    this.#d = dv;
    this.#n = nv;
    Object.freeze(this);
  }

  get r(): number {
    return this.#r;
  }

  get g(): number {
    return this.#g;
  }

  get m(): number {
    return this.#m;
  }

  get d(): number {
    return this.#d;
  }

  get n(): number {
    return this.#n;
  }

  /** Map the Carnatic swara variants `(S, R, G, M, P, D, N)` to 22-Shruti indices. */
  toShrutiIndices(): number[] {
    const rIdx = this.#r === 1 ? 2 : this.#r === 2 ? 4 : 6;
    const gIdx = this.#g === 1 ? 4 : this.#g === 2 ? 6 : 7;
    const mIdx = this.#m === 1 ? 9 : 11;
    const dIdx = this.#d === 1 ? 15 : this.#d === 2 ? 16 : 18;
    const nIdx = this.#n === 1 ? 16 : this.#n === 2 ? 18 : 20;
    return [0, rIdx, gIdx, mIdx, 13, dIdx, nIdx];
  }

  equals(other: unknown): boolean {
    if (typeof other !== "object" || other === null || !(other instanceof MelakartaSwaras)) {
      return false;
    }
    return (
      this.#r === other.#r &&
      this.#g === other.#g &&
      this.#m === other.#m &&
      this.#d === other.#d &&
      this.#n === other.#n
    );
  }
}

/** Full immutable metadata for one of the 72 Carnatic *Melakarta* ragas. */
export class MelakartaInfo {
  readonly #number: number;
  readonly #name: string;
  readonly #chakraIndex: number;
  readonly #chakraName: string;
  readonly #swaras: MelakartaSwaras;

  constructor(
    number: number,
    name: string,
    chakraIndex: number,
    chakraName: string,
    swaras: MelakartaSwaras,
    shrutiIndices: readonly number[],
  ) {
    const validNumber = validateSafeIntRange("melakarta_number", number, 1, MELAKARTA_COUNT);
    if (typeof name !== "string" || name.length === 0) {
      throw new InvalidInputError(`melakarta name must be a non-empty string; got ${safeFormatValue(name)}`);
    }
    const validChakraIndex = validateSafeIntRange("chakraIndex", chakraIndex, 1, CHAKRA_COUNT);
    if (typeof chakraName !== "string" || chakraName.length === 0) {
      throw new InvalidInputError(`chakraName must be a non-empty string; got ${safeFormatValue(chakraName)}`);
    }
    if (!(swaras instanceof MelakartaSwaras)) {
      throw new InvalidInputError(`swaras must be a MelakartaSwaras; got ${safeFormatValue(swaras)}`);
    }
    if (!Array.isArray(shrutiIndices)) {
      throw new InvalidInputError(`shrutiIndices must be an array; got ${safeFormatValue(shrutiIndices)}`);
    }
    const validShrutis: number[] = [];
    for (let i = 0; i < shrutiIndices.length; i++) {
      validShrutis.push(validateSafeIntRange(`shrutiIndices[${i}]`, readOwn(shrutiIndices, String(i)), 0, SHRUTI_COUNT - 1));
    }
    this.#number = validNumber;
    this.#name = name;
    this.#chakraIndex = validChakraIndex;
    this.#chakraName = chakraName;
    this.#swaras = swaras;
    MELAKARTA_SHRUTIS_STORE.set(this, Object.freeze(validShrutis));
    Object.freeze(this);
  }

  get number(): number {
    return this.#number;
  }

  get name(): string {
    return this.#name;
  }

  get chakraIndex(): number {
    return this.#chakraIndex;
  }

  get chakraName(): string {
    return this.#chakraName;
  }

  get swaras(): MelakartaSwaras {
    return this.#swaras;
  }

  /** Return a fresh defensive copy of the 7 Shruti indices. */
  get shrutiIndices(): number[] {
    const stored = MELAKARTA_SHRUTIS_STORE.get(this) as readonly number[] | undefined;
    return stored ? [...stored] : [];
  }
}

const PURVANGA_MAP = new Map<number, readonly [number, number]>([
  [0, [1, 1]],
  [1, [1, 2]],
  [2, [1, 3]],
  [3, [2, 2]],
  [4, [2, 3]],
  [5, [3, 3]],
]);

const UTTARANGA_MAP = new Map<number, readonly [number, number]>([
  [0, [1, 1]],
  [1, [1, 2]],
  [2, [1, 3]],
  [3, [2, 2]],
  [4, [2, 3]],
  [5, [3, 3]],
]);

/**
 * Algorithmically compute and validate the swaras of Carnatic *Melakarta* `number` in `1..=72` (Warrant-bound).
 */
export function melakartaSwaras(number: number): MelakartaSwaras {
  const num = validateSafeIntRange("melakarta_number", number, 1, MELAKARTA_COUNT);
  const z = num - 1;
  const m = num <= 36 ? 1 : 2;
  const p = Math.floor((z % 36) / 6);
  const u = z % 6;

  const rg = PURVANGA_MAP.get(p)!;
  const dn = UTTARANGA_MAP.get(u)!;
  return new MelakartaSwaras(rg[0], rg[1], m, dn[0], dn[1]);
}

/**
 * Look up full metadata for Carnatic *Melakarta* `number` in `1..=72`.
 */
export function melakartaInfo(number: number): MelakartaInfo {
  const swaras = melakartaSwaras(number);
  const idx = number - 1;
  const chakraZero = Math.floor(idx / 6);
  return new MelakartaInfo(
    number,
    MELAKARTA_NAME_MAP.get(idx)!,
    chakraZero + 1,
    CHAKRA_NAME_MAP.get(chakraZero)!,
    swaras,
    swaras.toShrutiIndices(),
  );
}

/** One step in a raga's *Aroha*, *Avaroha*, or *Pakad* with exact Shruti assignment. */
export class SwaraStep {
  readonly #swara: Swara;
  readonly #shrutiIndex: number;
  readonly #octaveOffset: number;

  constructor(swara: Swara, shrutiIndex: number, octaveOffset: number) {
    this.#swara = assertValidSwara(swara);
    this.#shrutiIndex = validateSafeIntRange("shruti_index", shrutiIndex, 0, SHRUTI_COUNT - 1);
    this.#octaveOffset = validateSafeIntRange("octave_offset", octaveOffset, -8, 8);
    Object.freeze(this);
  }

  get swara(): Swara {
    return this.#swara;
  }

  get shrutiIndex(): number {
    return this.#shrutiIndex;
  }

  get octaveOffset(): number {
    return this.#octaveOffset;
  }

  /** Resolve the exact rational ratio (in `[1/1, 2/1)`) for this step's Shruti. */
  ratio(): RationalRatio {
    return shrutiRatio(this.#shrutiIndex);
  }

  /** Resolve the frequency in Hertz relative to `saHz` and optional `baseOctave` (default `0`). */
  frequencyHz(saHz: number, baseOctave = 0): number {
    const base = validateSafeIntRange("base_octave", baseOctave, -8, 8);
    const totalOctave = base + this.#octaveOffset;
    return shrutiFrequencyHz(this.#shrutiIndex, saHz, totalOctave);
  }
}

/** Identifiers for the 17 canonical Hindustani and Carnatic ragas. */
export const RagaId = Object.freeze({
  Yaman: "Yaman",
  Bhairav: "Bhairav",
  Bhairavi: "Bhairavi",
  Bhimpalasi: "Bhimpalasi",
  DarbariKanada: "DarbariKanada",
  Malkauns: "Malkauns",
  Bageshri: "Bageshri",
  Khamaj: "Khamaj",
  Todi: "Todi",
  Kalyani: "Kalyani",
  Shankarabharanam: "Shankarabharanam",
  Kharaharapriya: "Kharaharapriya",
  Mayamalavagowla: "Mayamalavagowla",
  Mohanam: "Mohanam",
  Hamsadhwani: "Hamsadhwani",
  Desh: "Desh",
  Bhoopali: "Bhoopali",
} as const);

export type RagaId = (typeof RagaId)[keyof typeof RagaId];

/** Canonical Raga definition including *Aroha*, *Avaroha*, *Vadi*, *Samvadi*, and *Pakad*. */
export class Raga {
  readonly #id: RagaId;
  readonly #name: string;
  readonly #tradition: Tradition;
  readonly #thaat: Thaat | null;
  readonly #melakarta: number | null;
  readonly #vadi: Swara;
  readonly #samvadi: Swara;
  readonly #praahara: string;

  constructor(params: {
    id: RagaId;
    name: string;
    tradition: Tradition;
    thaat: Thaat | null;
    melakarta: number | null;
    aroha: readonly SwaraStep[];
    avaroha: readonly SwaraStep[];
    vadi: Swara;
    samvadi: Swara;
    pakad: readonly SwaraStep[];
    praahara: string;
  }) {
    const p = validatePlainObject("RagaParams", params);
    const id = readOwn(p, "id") as RagaId;
    if (typeof id !== "string" || id.length === 0) {
      throw new InvalidInputError(`raga id must be a non-empty string; got ${safeFormatValue(id)}`);
    }
    const name = readOwn(p, "name");
    const tradition = readOwn(p, "tradition") as Tradition;
    const thaat = readOwn(p, "thaat") as Thaat | null;
    const melakarta = readOwn(p, "melakarta") as number | null;
    const aroha = readOwn(p, "aroha");
    const avaroha = readOwn(p, "avaroha");
    const vadi = assertValidSwara(readOwn(p, "vadi"));
    const samvadi = assertValidSwara(readOwn(p, "samvadi"));
    const pakad = readOwn(p, "pakad");
    const praahara = readOwn(p, "praahara");

    if (typeof name !== "string" || name.length === 0) {
      throw new InvalidInputError(`raga name must be a non-empty string; got ${safeFormatValue(name)}`);
    }
    if (tradition !== Tradition.Hindustani && tradition !== Tradition.Carnatic) {
      throw new InvalidInputError(`invalid tradition: ${safeFormatValue(tradition)}`);
    }
    if (thaat !== null && !THAAT_BY_KEY.has(thaat)) {
      throw new InvalidInputError(`invalid thaat: ${safeFormatValue(thaat)}`);
    }
    if (melakarta !== null) {
      validateSafeIntRange("melakarta", melakarta, 1, MELAKARTA_COUNT);
    }
    if (typeof praahara !== "string") {
      throw new InvalidInputError(`praahara must be a string; got ${safeFormatValue(praahara)}`);
    }
    const validateSteps = (field: string, arr: unknown): readonly SwaraStep[] => {
      if (!Array.isArray(arr)) {
        throw new InvalidInputError(`${field} must be an array; got ${safeFormatValue(arr)}`);
      }
      const copy: SwaraStep[] = [];
      for (let i = 0; i < arr.length; i++) {
        const el = readOwn(arr, String(i));
        if (!(el instanceof SwaraStep)) {
          throw new InvalidInputError(`${field}[${i}] must be a SwaraStep`);
        }
        copy.push(el);
      }
      return Object.freeze(copy);
    };

    this.#id = id;
    this.#name = name;
    this.#tradition = tradition;
    this.#thaat = thaat;
    this.#melakarta = melakarta;
    this.#vadi = vadi;
    this.#samvadi = samvadi;
    this.#praahara = praahara;
    RAGA_AROHA_STORE.set(this, validateSteps("aroha", aroha));
    RAGA_AVAROHA_STORE.set(this, validateSteps("avaroha", avaroha));
    RAGA_PAKAD_STORE.set(this, validateSteps("pakad", pakad));
    Object.freeze(this);
  }

  get id(): RagaId {
    return this.#id;
  }

  get name(): string {
    return this.#name;
  }

  get tradition(): Tradition {
    return this.#tradition;
  }

  get thaat(): Thaat | null {
    return this.#thaat;
  }

  get melakarta(): number | null {
    return this.#melakarta;
  }

  get vadi(): Swara {
    return this.#vadi;
  }

  get samvadi(): Swara {
    return this.#samvadi;
  }

  get praahara(): string {
    return this.#praahara;
  }

  /** Return a fresh defensive copy of the ascending *Aroha* sequence. */
  get aroha(): SwaraStep[] {
    const stored = RAGA_AROHA_STORE.get(this) as readonly SwaraStep[] | undefined;
    return stored ? [...stored] : [];
  }

  /** Return a fresh defensive copy of the descending *Avaroha* sequence. */
  get avaroha(): SwaraStep[] {
    const stored = RAGA_AVAROHA_STORE.get(this) as readonly SwaraStep[] | undefined;
    return stored ? [...stored] : [];
  }

  /** Return a fresh defensive copy of the characteristic *Pakad* phrase. */
  get pakad(): SwaraStep[] {
    const stored = RAGA_PAKAD_STORE.get(this) as readonly SwaraStep[] | undefined;
    return stored ? [...stored] : [];
  }

  /** Compute frequencies in Hertz for every step of the *Aroha* relative to `saHz`. */
  arohaFrequenciesHz(saHz: number): number[] {
    const steps = RAGA_AROHA_STORE.get(this) as readonly SwaraStep[] | undefined;
    const out: number[] = [];
    if (!steps) return out;
    for (const step of steps) {
      out.push(step.frequencyHz(saHz, 0));
    }
    return out;
  }

  /** Compute frequencies in Hertz for every step of the *Avaroha* relative to `saHz`. */
  avarohaFrequenciesHz(saHz: number): number[] {
    const steps = RAGA_AVAROHA_STORE.get(this) as readonly SwaraStep[] | undefined;
    const out: number[] = [];
    if (!steps) return out;
    for (const step of steps) {
      out.push(step.frequencyHz(saHz, 0));
    }
    return out;
  }
}

function step(swara: Swara, shrutiIndex: number, octaveOffset: number): SwaraStep {
  return new SwaraStep(swara, shrutiIndex, octaveOffset);
}

const YAMAN_AROHA: readonly SwaraStep[] = [
  step(Swara.ShuddhaNi, 20, -1),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.TivraMa, 11, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.Sa, 0, 1),
];
const YAMAN_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.TivraMa, 11, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.Sa, 0, 0),
];
const YAMAN_PAKAD: readonly SwaraStep[] = [
  step(Swara.ShuddhaNi, 20, -1),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.Sa, 0, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.TivraMa, 11, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.Sa, 0, 0),
];

const BHAIRAV_AROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 0),
  step(Swara.KomalRe, 1, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.KomalDha, 14, 0),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.Sa, 0, 1),
];
const BHAIRAV_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.KomalDha, 14, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.KomalRe, 1, 0),
  step(Swara.Sa, 0, 0),
];
const BHAIRAV_PAKAD: readonly SwaraStep[] = [
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalDha, 14, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.KomalRe, 1, 0),
  step(Swara.Sa, 0, 0),
];

const BHAIRAVI_AROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 0),
  step(Swara.KomalRe, 2, 0),
  step(Swara.KomalGa, 5, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.KomalDha, 15, 0),
  step(Swara.KomalNi, 18, 0),
  step(Swara.Sa, 0, 1),
];
const BHAIRAVI_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.KomalNi, 18, 0),
  step(Swara.KomalDha, 15, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalGa, 5, 0),
  step(Swara.KomalRe, 2, 0),
  step(Swara.Sa, 0, 0),
];
const BHAIRAVI_PAKAD: readonly SwaraStep[] = [
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalGa, 5, 0),
  step(Swara.KomalRe, 2, 0),
  step(Swara.Sa, 0, 0),
  step(Swara.KomalDha, 15, -1),
  step(Swara.KomalNi, 18, -1),
  step(Swara.Sa, 0, 0),
];

const BHIMPALASI_AROHA: readonly SwaraStep[] = [
  step(Swara.KomalNi, 18, -1),
  step(Swara.Sa, 0, 0),
  step(Swara.KomalGa, 6, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.KomalNi, 18, 0),
  step(Swara.Sa, 0, 1),
];
const BHIMPALASI_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.KomalNi, 18, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalGa, 6, 0),
  step(Swara.ShuddhaRe, 3, 0),
  step(Swara.Sa, 0, 0),
];
const BHIMPALASI_PAKAD: readonly SwaraStep[] = [
  step(Swara.KomalNi, 18, -1),
  step(Swara.Sa, 0, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalGa, 6, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalGa, 6, 0),
  step(Swara.ShuddhaRe, 3, 0),
  step(Swara.Sa, 0, 0),
];

const DARBARI_AROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.KomalGa, 5, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.KomalDha, 14, 0),
  step(Swara.KomalNi, 18, 0),
  step(Swara.Sa, 0, 1),
];
const DARBARI_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.KomalDha, 14, 0),
  step(Swara.KomalNi, 18, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.KomalGa, 5, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.Sa, 0, 0),
];
const DARBARI_PAKAD: readonly SwaraStep[] = [
  step(Swara.KomalGa, 5, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.Sa, 0, 0),
  step(Swara.KomalDha, 14, -1),
  step(Swara.KomalNi, 18, -1),
  step(Swara.Sa, 0, 0),
];

const MALKAUNS_AROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 0),
  step(Swara.KomalGa, 5, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalDha, 15, 0),
  step(Swara.KomalNi, 18, 0),
  step(Swara.Sa, 0, 1),
];
const MALKAUNS_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.KomalNi, 18, 0),
  step(Swara.KomalDha, 15, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalGa, 5, 0),
  step(Swara.Sa, 0, 0),
];
const MALKAUNS_PAKAD: readonly SwaraStep[] = [
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalGa, 5, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalDha, 15, 0),
  step(Swara.KomalNi, 18, 0),
  step(Swara.KomalDha, 15, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalGa, 5, 0),
  step(Swara.Sa, 0, 0),
];

const BAGESHRI_AROHA: readonly SwaraStep[] = [
  step(Swara.KomalNi, 18, -1),
  step(Swara.Sa, 0, 0),
  step(Swara.KomalGa, 6, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.KomalNi, 18, 0),
  step(Swara.Sa, 0, 1),
];
const BAGESHRI_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.KomalNi, 18, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalGa, 6, 0),
  step(Swara.ShuddhaRe, 3, 0),
  step(Swara.Sa, 0, 0),
];
const BAGESHRI_PAKAD: readonly SwaraStep[] = [
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.KomalNi, 18, 0),
  step(Swara.Sa, 0, 1),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalGa, 6, 0),
  step(Swara.ShuddhaRe, 3, 0),
  step(Swara.Sa, 0, 0),
];

const KHAMAJ_AROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.Sa, 0, 1),
];
const KHAMAJ_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.KomalNi, 18, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.Sa, 0, 0),
];
const KHAMAJ_PAKAD: readonly SwaraStep[] = [
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.KomalNi, 18, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.ShuddhaGa, 7, 0),
];

const TODI_AROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 0),
  step(Swara.KomalRe, 1, 0),
  step(Swara.KomalGa, 5, 0),
  step(Swara.TivraMa, 12, 0),
  step(Swara.KomalDha, 14, 0),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.Sa, 0, 1),
];
const TODI_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.KomalDha, 14, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.TivraMa, 12, 0),
  step(Swara.KomalGa, 5, 0),
  step(Swara.KomalRe, 1, 0),
  step(Swara.Sa, 0, 0),
];
const TODI_PAKAD: readonly SwaraStep[] = [
  step(Swara.KomalDha, 14, -1),
  step(Swara.ShuddhaNi, 20, -1),
  step(Swara.Sa, 0, 0),
  step(Swara.KomalRe, 1, 0),
  step(Swara.KomalGa, 5, 0),
  step(Swara.KomalRe, 1, 0),
  step(Swara.Sa, 0, 0),
];

const KALYANI_AROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.TivraMa, 11, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.Sa, 0, 1),
];
const KALYANI_AVAROHA: readonly SwaraStep[] = YAMAN_AVAROHA;
const KALYANI_PAKAD: readonly SwaraStep[] = [
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.TivraMa, 11, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.Sa, 0, 1),
];

const SHANKARABHARANAM_AROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.Sa, 0, 1),
];
const SHANKARABHARANAM_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.Sa, 0, 0),
];

const KHARAHARAPRIYA_AROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.KomalGa, 6, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.KomalNi, 18, 0),
  step(Swara.Sa, 0, 1),
];
const KHARAHARAPRIYA_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.KomalNi, 18, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.KomalGa, 6, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.Sa, 0, 0),
];

const MAYAMALAVAGOWLA_AROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 0),
  step(Swara.KomalRe, 2, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.KomalDha, 15, 0),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.Sa, 0, 1),
];
const MAYAMALAVAGOWLA_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.KomalDha, 15, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.KomalRe, 2, 0),
  step(Swara.Sa, 0, 0),
];

const MOHANAM_AROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.Sa, 0, 1),
];
const MOHANAM_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.Sa, 0, 0),
];

const HAMSADHWANI_AROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.Sa, 0, 1),
];
const HAMSADHWANI_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.Sa, 0, 0),
];

const DESH_AROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaNi, 20, 0),
  step(Swara.Sa, 0, 1),
];
const DESH_AVAROHA: readonly SwaraStep[] = [
  step(Swara.Sa, 0, 1),
  step(Swara.KomalNi, 18, 0),
  step(Swara.ShuddhaDha, 16, 0),
  step(Swara.Pa, 13, 0),
  step(Swara.ShuddhaMa, 9, 0),
  step(Swara.ShuddhaGa, 7, 0),
  step(Swara.ShuddhaRe, 4, 0),
  step(Swara.Sa, 0, 0),
];

const RAW_CANONICAL_RAGAS: readonly Raga[] = [
  new Raga({
    id: RagaId.Yaman,
    name: "Yaman",
    tradition: Tradition.Hindustani,
    thaat: Thaat.Kalyan,
    melakarta: 65,
    aroha: YAMAN_AROHA,
    avaroha: YAMAN_AVAROHA,
    vadi: Swara.ShuddhaGa,
    samvadi: Swara.ShuddhaNi,
    pakad: YAMAN_PAKAD,
    praahara: "First Prahar of Night (6 PM - 9 PM)",
  }),
  new Raga({
    id: RagaId.Bhairav,
    name: "Bhairav",
    tradition: Tradition.Hindustani,
    thaat: Thaat.Bhairav,
    melakarta: 15,
    aroha: BHAIRAV_AROHA,
    avaroha: BHAIRAV_AVAROHA,
    vadi: Swara.KomalDha,
    samvadi: Swara.KomalRe,
    pakad: BHAIRAV_PAKAD,
    praahara: "Early Morning (6 AM - 9 AM)",
  }),
  new Raga({
    id: RagaId.Bhairavi,
    name: "Bhairavi",
    tradition: Tradition.Hindustani,
    thaat: Thaat.Bhairavi,
    melakarta: 8,
    aroha: BHAIRAVI_AROHA,
    avaroha: BHAIRAVI_AVAROHA,
    vadi: Swara.ShuddhaMa,
    samvadi: Swara.Sa,
    pakad: BHAIRAVI_PAKAD,
    praahara: "Morning / Concluding Raga",
  }),
  new Raga({
    id: RagaId.Bhimpalasi,
    name: "Bhimpalasi",
    tradition: Tradition.Hindustani,
    thaat: Thaat.Kafi,
    melakarta: 22,
    aroha: BHIMPALASI_AROHA,
    avaroha: BHIMPALASI_AVAROHA,
    vadi: Swara.ShuddhaMa,
    samvadi: Swara.Sa,
    pakad: BHIMPALASI_PAKAD,
    praahara: "Afternoon (12 PM - 3 PM)",
  }),
  new Raga({
    id: RagaId.DarbariKanada,
    name: "Darbari Kanada",
    tradition: Tradition.Hindustani,
    thaat: Thaat.Asavari,
    melakarta: 20,
    aroha: DARBARI_AROHA,
    avaroha: DARBARI_AVAROHA,
    vadi: Swara.ShuddhaRe,
    samvadi: Swara.Pa,
    pakad: DARBARI_PAKAD,
    praahara: "Midnight (12 AM - 3 AM)",
  }),
  new Raga({
    id: RagaId.Malkauns,
    name: "Malkauns",
    tradition: Tradition.Hindustani,
    thaat: Thaat.Bhairavi,
    melakarta: null,
    aroha: MALKAUNS_AROHA,
    avaroha: MALKAUNS_AVAROHA,
    vadi: Swara.ShuddhaMa,
    samvadi: Swara.Sa,
    pakad: MALKAUNS_PAKAD,
    praahara: "Late Night (12 AM - 3 AM)",
  }),
  new Raga({
    id: RagaId.Bageshri,
    name: "Bageshri",
    tradition: Tradition.Hindustani,
    thaat: Thaat.Kafi,
    melakarta: 22,
    aroha: BAGESHRI_AROHA,
    avaroha: BAGESHRI_AVAROHA,
    vadi: Swara.ShuddhaMa,
    samvadi: Swara.Sa,
    pakad: BAGESHRI_PAKAD,
    praahara: "Second Prahar of Night (9 PM - 12 AM)",
  }),
  new Raga({
    id: RagaId.Khamaj,
    name: "Khamaj",
    tradition: Tradition.Hindustani,
    thaat: Thaat.Khamaj,
    melakarta: 28,
    aroha: KHAMAJ_AROHA,
    avaroha: KHAMAJ_AVAROHA,
    vadi: Swara.ShuddhaGa,
    samvadi: Swara.ShuddhaNi,
    pakad: KHAMAJ_PAKAD,
    praahara: "Second Prahar of Night (9 PM - 12 AM)",
  }),
  new Raga({
    id: RagaId.Todi,
    name: "Todi",
    tradition: Tradition.Hindustani,
    thaat: Thaat.Todi,
    melakarta: 45,
    aroha: TODI_AROHA,
    avaroha: TODI_AVAROHA,
    vadi: Swara.KomalDha,
    samvadi: Swara.KomalGa,
    pakad: TODI_PAKAD,
    praahara: "Late Morning (9 AM - 12 PM)",
  }),
  new Raga({
    id: RagaId.Kalyani,
    name: "Kalyani",
    tradition: Tradition.Carnatic,
    thaat: Thaat.Kalyan,
    melakarta: 65,
    aroha: KALYANI_AROHA,
    avaroha: KALYANI_AVAROHA,
    vadi: Swara.ShuddhaGa,
    samvadi: Swara.ShuddhaNi,
    pakad: KALYANI_PAKAD,
    praahara: "Evening",
  }),
  new Raga({
    id: RagaId.Shankarabharanam,
    name: "Shankarabharanam",
    tradition: Tradition.Carnatic,
    thaat: Thaat.Bilawal,
    melakarta: 29,
    aroha: SHANKARABHARANAM_AROHA,
    avaroha: SHANKARABHARANAM_AVAROHA,
    vadi: Swara.ShuddhaGa,
    samvadi: Swara.ShuddhaNi,
    pakad: SHANKARABHARANAM_AROHA,
    praahara: "Anytime",
  }),
  new Raga({
    id: RagaId.Kharaharapriya,
    name: "Kharaharapriya",
    tradition: Tradition.Carnatic,
    thaat: Thaat.Kafi,
    melakarta: 22,
    aroha: KHARAHARAPRIYA_AROHA,
    avaroha: KHARAHARAPRIYA_AVAROHA,
    vadi: Swara.ShuddhaRe,
    samvadi: Swara.Pa,
    pakad: KHARAHARAPRIYA_AROHA,
    praahara: "Anytime",
  }),
  new Raga({
    id: RagaId.Mayamalavagowla,
    name: "Mayamalavagowla",
    tradition: Tradition.Carnatic,
    thaat: Thaat.Bhairav,
    melakarta: 15,
    aroha: MAYAMALAVAGOWLA_AROHA,
    avaroha: MAYAMALAVAGOWLA_AVAROHA,
    vadi: Swara.KomalRe,
    samvadi: Swara.KomalDha,
    pakad: MAYAMALAVAGOWLA_AROHA,
    praahara: "Dawn / Pedagogical",
  }),
  new Raga({
    id: RagaId.Mohanam,
    name: "Mohanam",
    tradition: Tradition.Carnatic,
    thaat: Thaat.Bilawal,
    melakarta: 28,
    aroha: MOHANAM_AROHA,
    avaroha: MOHANAM_AVAROHA,
    vadi: Swara.ShuddhaGa,
    samvadi: Swara.ShuddhaDha,
    pakad: MOHANAM_AROHA,
    praahara: "Evening",
  }),
  new Raga({
    id: RagaId.Hamsadhwani,
    name: "Hamsadhwani",
    tradition: Tradition.Carnatic,
    thaat: Thaat.Bilawal,
    melakarta: 29,
    aroha: HAMSADHWANI_AROHA,
    avaroha: HAMSADHWANI_AVAROHA,
    vadi: Swara.ShuddhaGa,
    samvadi: Swara.ShuddhaNi,
    pakad: HAMSADHWANI_AROHA,
    praahara: "Evening / Invocation",
  }),
  new Raga({
    id: RagaId.Desh,
    name: "Desh",
    tradition: Tradition.Hindustani,
    thaat: Thaat.Khamaj,
    melakarta: 28,
    aroha: DESH_AROHA,
    avaroha: DESH_AVAROHA,
    vadi: Swara.ShuddhaRe,
    samvadi: Swara.Pa,
    pakad: DESH_AVAROHA,
    praahara: "Second Prahar of Night (9 PM - 12 AM)",
  }),
  new Raga({
    id: RagaId.Bhoopali,
    name: "Bhoopali",
    tradition: Tradition.Hindustani,
    thaat: Thaat.Kalyan,
    melakarta: 65,
    aroha: MOHANAM_AROHA,
    avaroha: MOHANAM_AVAROHA,
    vadi: Swara.ShuddhaGa,
    samvadi: Swara.ShuddhaDha,
    pakad: MOHANAM_AVAROHA,
    praahara: "First Prahar of Night (6 PM - 9 PM)",
  }),
];

const RAGA_BY_ID = new Map<RagaId, Raga>(
  RAW_CANONICAL_RAGAS.map((r) => [r.id, r]),
);

const RAGA_BY_LOWER_NAME = new Map<string, Raga>(
  RAW_CANONICAL_RAGAS.map((r) => [r.name.toLowerCase(), r]),
);

/** Canonical catalog of Hindustani and Carnatic Ragas. */
export const CANONICAL_RAGAS: readonly Raga[] = Object.freeze([...RAW_CANONICAL_RAGAS]);

/** Retrieve a canonical raga by `RagaId`. */
export function getRaga(id: RagaId): Raga {
  const raga = RAGA_BY_ID.get(id);
  if (raga === undefined) {
    throw new InvalidInputError(`unknown RagaId: ${safeFormatValue(id)}`);
  }
  return raga;
}

/** Maximum raw UTF-16 length accepted by `findRagaByName` before trimming (`CWE-400`). */
const MAX_RAGA_NAME_RAW_LENGTH = 256;

/** Find a canonical raga by ASCII case-insensitive name (bounded, zero regex, `CWE-1333`). */
export function findRagaByName(name: string): Raga {
  if (typeof name !== "string") {
    throw new InvalidInputError(`raga name must be a string; got ${safeFormatValue(name)}`);
  }
  if (name.length === 0 || name.length > MAX_RAGA_NAME_RAW_LENGTH) {
    throw new InvalidInputError(
      `raga name must be 1..=${MAX_RAGA_NAME_RAW_LENGTH} characters (1..=128 trimmed UTF-8 bytes)`,
    );
  }
  const trimmed = name.trim();
  const byteLen = utf8ByteLength(trimmed);
  if (byteLen === 0 || byteLen > 128) {
    throw new InvalidInputError("raga name must be 1..=128 bytes");
  }
  const raga = RAGA_BY_LOWER_NAME.get(trimmed.toLowerCase());
  if (raga === undefined) {
    throw new InvalidInputError(`unknown canonical raga '${trimmed}'`);
  }
  return raga;
}
