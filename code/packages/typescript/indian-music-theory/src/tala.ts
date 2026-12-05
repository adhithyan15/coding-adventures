/**
 * Tala Engine & Deterministic Tihai Solver (`IND01`).
 *
 * Models Hindustani and Carnatic rhythmic cycles (*Tala*):
 * - 12 Canonical *Talas* (8 Hindustani, 4 Carnatic) with *Vibhag* / *Anga*,
 *   *Sam*, *Tali*, and *Khali* beat markers.
 * - *Laya* tempo tiers and *Layakari* exact rational speed multipliers.
 * - Deterministic *Tihai* solver (`tihaiSolve`) and bounded candidate search.
 */

import { TALA_DIVISIONS_STORE } from "./_internal.js";
import {
  InvalidInputError,
  OverflowError,
  readOwn,
  safeFormatValue,
  validateBoolean,
  validateRange,
  validateSafeIntRange,
  validateU64,
} from "./error.js";
import { RationalRatio } from "./shruti.js";

/** Maximum allowed Tala cycle beat count (`CWE-400`). */
export const MAX_TALA_BEATS = 1_000_000;

/** Maximum allowed Tihai phrase or gap beat count (`CWE-400`). */
export const MAX_TIHAI_BEATS = 1_000_000;

/** Maximum Tihai candidate results returned by `findTihaiCandidates` (`CWE-400`). */
export const MAX_TIHAI_RESULTS = 4096;

/** Discriminator for `BeatMarker` variants. */
export const BeatMarkerKind = Object.freeze({
  Sam: "Sam",
  Tali: "Tali",
  Khali: "Khali",
  Beat: "Beat",
} as const);

export type BeatMarkerKind = (typeof BeatMarkerKind)[keyof typeof BeatMarkerKind];

const INTERNAL_BEAT_MARKER = Symbol("BeatMarker.internal");
const INTERNAL_ANGA_KIND = Symbol("AngaKind.internal");

/** Beat marker within a *Tala* cycle (*Avartan*). */
export class BeatMarker {
  readonly #kind: BeatMarkerKind;
  readonly #clap: number | undefined;

  constructor(token: symbol, kind: BeatMarkerKind, clap?: number) {
    if (token !== INTERNAL_BEAT_MARKER) {
      throw new InvalidInputError("use BeatMarker static members to construct BeatMarker");
    }
    this.#kind = kind;
    this.#clap = clap;
    Object.freeze(this);
  }

  static readonly Sam = new BeatMarker(INTERNAL_BEAT_MARKER, BeatMarkerKind.Sam);
  static readonly Khali = new BeatMarker(INTERNAL_BEAT_MARKER, BeatMarkerKind.Khali);
  static readonly Beat = new BeatMarker(INTERNAL_BEAT_MARKER, BeatMarkerKind.Beat);

  /** Construct a clapped *Tali* marker with its clap number (`0..=255`). */
  static tali(clap: number): BeatMarker {
    const c = validateSafeIntRange("clap", clap, 0, 255);
    return new BeatMarker(INTERNAL_BEAT_MARKER, BeatMarkerKind.Tali, c);
  }

  get kind(): BeatMarkerKind {
    return this.#kind;
  }

  get clap(): number | undefined {
    return this.#clap;
  }

  equals(other: unknown): boolean {
    if (typeof other !== "object" || other === null || !(other instanceof BeatMarker)) {
      return false;
    }
    return this.#kind === other.#kind && this.#clap === other.#clap;
  }
}

/** Discriminator for `AngaKind` variants. */
export const AngaKindType = Object.freeze({
  Vibhag: "Vibhag",
  Laghu: "Laghu",
  Drutam: "Drutam",
  Anudrutam: "Anudrutam",
  Chapu: "Chapu",
} as const);

export type AngaKindType = (typeof AngaKindType)[keyof typeof AngaKindType];

/** Structural division type (*Vibhag* for Hindustani, *Anga* for Carnatic). */
export class AngaKind {
  readonly #kind: AngaKindType;
  readonly #jatiBeats: number | undefined;

  constructor(token: symbol, kind: AngaKindType, jatiBeats?: number) {
    if (token !== INTERNAL_ANGA_KIND) {
      throw new InvalidInputError("use AngaKind static members to construct AngaKind");
    }
    this.#kind = kind;
    this.#jatiBeats = jatiBeats;
    Object.freeze(this);
  }

  static readonly Vibhag = new AngaKind(INTERNAL_ANGA_KIND, AngaKindType.Vibhag);
  static readonly Drutam = new AngaKind(INTERNAL_ANGA_KIND, AngaKindType.Drutam);
  static readonly Anudrutam = new AngaKind(INTERNAL_ANGA_KIND, AngaKindType.Anudrutam);
  static readonly Chapu = new AngaKind(INTERNAL_ANGA_KIND, AngaKindType.Chapu);

  /** Construct a Carnatic *Laghu* division with `beats` aksharas (`1..=255`). */
  static laghu(beats: number): AngaKind {
    const b = validateSafeIntRange("laghu_beats", beats, 1, 255);
    return new AngaKind(INTERNAL_ANGA_KIND, AngaKindType.Laghu, b);
  }

  get kind(): AngaKindType {
    return this.#kind;
  }

  get jatiBeats(): number | undefined {
    return this.#jatiBeats;
  }

  equals(other: unknown): boolean {
    if (typeof other !== "object" || other === null || !(other instanceof AngaKind)) {
      return false;
    }
    return this.#kind === other.#kind && this.#jatiBeats === other.#jatiBeats;
  }
}

/** One structural division (*Vibhag* or *Anga*) inside a *Tala*. */
export class TalaDivision {
  readonly #beats: number;
  readonly #startMarker: BeatMarker;
  readonly #anga: AngaKind;

  constructor(beats: number, startMarker: BeatMarker, anga: AngaKind) {
    this.#beats = validateSafeIntRange("beats", beats, 1, 255);
    if (!(startMarker instanceof BeatMarker)) {
      throw new InvalidInputError(`startMarker must be a BeatMarker; got ${safeFormatValue(startMarker)}`);
    }
    if (!(anga instanceof AngaKind)) {
      throw new InvalidInputError(`anga must be an AngaKind; got ${safeFormatValue(anga)}`);
    }
    this.#startMarker = startMarker;
    this.#anga = anga;
    Object.freeze(this);
  }

  get beats(): number {
    return this.#beats;
  }

  get startMarker(): BeatMarker {
    return this.#startMarker;
  }

  get anga(): AngaKind {
    return this.#anga;
  }
}

/** Classical tempo tier (*Laya*). */
export const Laya = Object.freeze({
  Vilambit: "Vilambit",
  Madhya: "Madhya",
  Drut: "Drut",
} as const);

export type Laya = (typeof Laya)[keyof typeof Laya];

const LAYA_DEFAULT_BPM_MAP = new Map<Laya, number>([
  [Laya.Vilambit, 45.0],
  [Laya.Madhya, 100.0],
  [Laya.Drut, 200.0],
]);

/** Return the canonical representative tempo in BPM for a `Laya`. */
export function layaDefaultBpm(laya: Laya): number {
  const bpm = LAYA_DEFAULT_BPM_MAP.get(laya);
  if (bpm === undefined) {
    throw new InvalidInputError(`invalid Laya: ${safeFormatValue(laya)}`);
  }
  return bpm;
}

/** Rhythmic density multiplier (*Layakari*) expressed as an exact rational ratio. */
export const Layakari = Object.freeze({
  Barabar: "Barabar",
  Dugun: "Dugun",
  Tigun: "Tigun",
  Chaugun: "Chaugun",
  Aadi: "Aadi",
  Kuadi: "Kuadi",
  Biadi: "Biadi",
} as const);

export type Layakari = (typeof Layakari)[keyof typeof Layakari];

const LAYAKARI_RATIO_MAP = new Map<Layakari, RationalRatio>([
  [Layakari.Barabar, new RationalRatio(1n, 1n)],
  [Layakari.Dugun, new RationalRatio(2n, 1n)],
  [Layakari.Tigun, new RationalRatio(3n, 1n)],
  [Layakari.Chaugun, new RationalRatio(4n, 1n)],
  [Layakari.Aadi, new RationalRatio(3n, 2n)],
  [Layakari.Kuadi, new RationalRatio(5n, 4n)],
  [Layakari.Biadi, new RationalRatio(7n, 4n)],
]);

/** Return the exact rational speed multiplier for a `Layakari`. */
export function layakariRatio(layakari: Layakari): RationalRatio {
  const ratio = LAYAKARI_RATIO_MAP.get(layakari);
  if (ratio === undefined) {
    throw new InvalidInputError(`invalid Layakari: ${safeFormatValue(layakari)}`);
  }
  return ratio;
}

/** Identifiers for the 12 canonical Hindustani and Carnatic *Talas*. */
export const TalaId = Object.freeze({
  Teental: "Teental",
  Ektaal: "Ektaal",
  Jhaptaal: "Jhaptaal",
  Rupak: "Rupak",
  Dadra: "Dadra",
  Keherwa: "Keherwa",
  AdaChautaal: "AdaChautaal",
  Dhamar: "Dhamar",
  AdiTala: "AdiTala",
  RupakaCarnatic: "RupakaCarnatic",
  MisraChapu: "MisraChapu",
  KhandaChapu: "KhandaChapu",
} as const);

export type TalaId = (typeof TalaId)[keyof typeof TalaId];

/** Immutable definition of a canonical *Tala*. */
export class Tala {
  readonly #id: TalaId;
  readonly #name: string;
  readonly #totalBeats: number;

  constructor(
    id: TalaId,
    name: string,
    totalBeats: number,
    divisions: readonly TalaDivision[],
  ) {
    if (typeof id !== "string" || id.length === 0) {
      throw new InvalidInputError(`tala id must be a non-empty string; got ${safeFormatValue(id)}`);
    }
    if (typeof name !== "string" || name.length === 0) {
      throw new InvalidInputError(`tala name must be a non-empty string; got ${safeFormatValue(name)}`);
    }
    this.#id = id;
    this.#name = name;
    this.#totalBeats = validateSafeIntRange("total_beats", totalBeats, 1, 255);
    if (!Array.isArray(divisions)) {
      throw new InvalidInputError(`divisions must be an array; got ${safeFormatValue(divisions)}`);
    }
    const copy: TalaDivision[] = [];
    for (let i = 0; i < divisions.length; i++) {
      const div = readOwn(divisions, String(i));
      if (!(div instanceof TalaDivision)) {
        throw new InvalidInputError(`divisions[${i}] must be a TalaDivision`);
      }
      copy.push(div);
    }
    TALA_DIVISIONS_STORE.set(this, Object.freeze(copy));
    Object.freeze(this);
  }

  get id(): TalaId {
    return this.#id;
  }

  get name(): string {
    return this.#name;
  }

  get totalBeats(): number {
    return this.#totalBeats;
  }

  /** Return a fresh defensive copy of the Tala's divisions. */
  get divisions(): TalaDivision[] {
    const stored = TALA_DIVISIONS_STORE.get(this) as readonly TalaDivision[] | undefined;
    return stored ? [...stored] : [];
  }

  /** Expand the full per-beat marker sequence of length `totalBeats`. */
  beatMarkers(): BeatMarker[] {
    const stored = TALA_DIVISIONS_STORE.get(this) as readonly TalaDivision[] | undefined;
    const markers: BeatMarker[] = [];
    if (!stored) {
      return markers;
    }
    for (const div of stored) {
      for (let beatInDiv = 0; beatInDiv < div.beats; beatInDiv++) {
        markers.push(beatInDiv === 0 ? div.startMarker : BeatMarker.Beat);
      }
    }
    return markers;
  }

  /** Return the duration of one *Avartan* (cycle) in seconds at `bpm` and `layakari`. */
  cycleDurationSeconds(bpm: number, layakari: Layakari): number {
    const validatedBpm = validateRange("bpm", bpm, 10.0, 1000.0);
    const mult = layakariRatio(layakari).toF64();
    const secs = (this.#totalBeats * 60.0) / (validatedBpm * mult);
    if (!Number.isFinite(secs) || secs <= 0.0) {
      throw new OverflowError("invalid cycle duration");
    }
    return secs;
  }
}

const RAW_CANONICAL_TALAS: readonly Tala[] = [
  new Tala(TalaId.Teental, "Teental", 16, [
    new TalaDivision(4, BeatMarker.Sam, AngaKind.Vibhag),
    new TalaDivision(4, BeatMarker.tali(2), AngaKind.Vibhag),
    new TalaDivision(4, BeatMarker.Khali, AngaKind.Vibhag),
    new TalaDivision(4, BeatMarker.tali(3), AngaKind.Vibhag),
  ]),
  new Tala(TalaId.Ektaal, "Ektaal", 12, [
    new TalaDivision(2, BeatMarker.Sam, AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.Khali, AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.tali(2), AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.Khali, AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.tali(3), AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.tali(4), AngaKind.Vibhag),
  ]),
  new Tala(TalaId.Jhaptaal, "Jhaptaal", 10, [
    new TalaDivision(2, BeatMarker.Sam, AngaKind.Vibhag),
    new TalaDivision(3, BeatMarker.tali(2), AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.Khali, AngaKind.Vibhag),
    new TalaDivision(3, BeatMarker.tali(3), AngaKind.Vibhag),
  ]),
  new Tala(TalaId.Rupak, "Rupak", 7, [
    new TalaDivision(3, BeatMarker.Khali, AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.tali(2), AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.tali(3), AngaKind.Vibhag),
  ]),
  new Tala(TalaId.Dadra, "Dadra", 6, [
    new TalaDivision(3, BeatMarker.Sam, AngaKind.Vibhag),
    new TalaDivision(3, BeatMarker.Khali, AngaKind.Vibhag),
  ]),
  new Tala(TalaId.Keherwa, "Keherwa", 8, [
    new TalaDivision(4, BeatMarker.Sam, AngaKind.Vibhag),
    new TalaDivision(4, BeatMarker.Khali, AngaKind.Vibhag),
  ]),
  new Tala(TalaId.AdaChautaal, "Ada Chautaal", 14, [
    new TalaDivision(2, BeatMarker.Sam, AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.tali(2), AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.Khali, AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.tali(3), AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.Khali, AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.tali(4), AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.Khali, AngaKind.Vibhag),
  ]),
  new Tala(TalaId.Dhamar, "Dhamar", 14, [
    new TalaDivision(5, BeatMarker.Sam, AngaKind.Vibhag),
    new TalaDivision(2, BeatMarker.tali(2), AngaKind.Vibhag),
    new TalaDivision(3, BeatMarker.Khali, AngaKind.Vibhag),
    new TalaDivision(4, BeatMarker.tali(3), AngaKind.Vibhag),
  ]),
  new Tala(TalaId.AdiTala, "Adi Tala", 8, [
    new TalaDivision(4, BeatMarker.Sam, AngaKind.laghu(4)),
    new TalaDivision(2, BeatMarker.tali(2), AngaKind.Drutam),
    new TalaDivision(2, BeatMarker.tali(3), AngaKind.Drutam),
  ]),
  new Tala(TalaId.RupakaCarnatic, "Rupaka", 3, [
    new TalaDivision(1, BeatMarker.Sam, AngaKind.Drutam),
    new TalaDivision(2, BeatMarker.tali(2), AngaKind.laghu(4)),
  ]),
  new Tala(TalaId.MisraChapu, "Misra Chapu", 7, [
    new TalaDivision(3, BeatMarker.Sam, AngaKind.Chapu),
    new TalaDivision(2, BeatMarker.tali(2), AngaKind.Chapu),
    new TalaDivision(2, BeatMarker.tali(3), AngaKind.Chapu),
  ]),
  new Tala(TalaId.KhandaChapu, "Khanda Chapu", 5, [
    new TalaDivision(2, BeatMarker.Sam, AngaKind.Chapu),
    new TalaDivision(1, BeatMarker.tali(2), AngaKind.Chapu),
    new TalaDivision(2, BeatMarker.tali(3), AngaKind.Chapu),
  ]),
];

const TALA_BY_ID = new Map<TalaId, Tala>(
  RAW_CANONICAL_TALAS.map((tala) => [tala.id, tala]),
);

/** All 12 canonical Hindustani & Carnatic *Talas*. */
export const CANONICAL_TALAS: readonly Tala[] = Object.freeze([...RAW_CANONICAL_TALAS]);

/** Look up a canonical *Tala* by `TalaId`. */
export function getTala(id: TalaId): Tala {
  const tala = TALA_BY_ID.get(id);
  if (tala === undefined) {
    throw new InvalidInputError(`unknown TalaId: ${safeFormatValue(id)}`);
  }
  return tala;
}

/** Solution emitted by `tihaiSolve` for a 3-repetition *Tihai* (`3 * palla + 2 * dam`). */
export class TihaiPlan {
  readonly #totalSpan: number;
  readonly #cyclesSpanned: number;
  readonly #startBeat: number;

  constructor(totalSpan: number, cyclesSpanned: number, startBeat: number) {
    this.#totalSpan = validateSafeIntRange("total_span", totalSpan, 1, 5 * MAX_TIHAI_BEATS);
    this.#cyclesSpanned = validateSafeIntRange("cycles_spanned", cyclesSpanned, 1, 5 * MAX_TIHAI_BEATS);
    this.#startBeat = validateSafeIntRange("start_beat", startBeat, 0, MAX_TALA_BEATS - 1);
    Object.freeze(this);
  }

  get totalSpan(): number {
    return this.#totalSpan;
  }

  get cyclesSpanned(): number {
    return this.#cyclesSpanned;
  }

  get startBeat(): number {
    return this.#startBeat;
  }

  equals(other: unknown): boolean {
    if (typeof other !== "object" || other === null || !(other instanceof TihaiPlan)) {
      return false;
    }
    return (
      this.#totalSpan === other.#totalSpan &&
      this.#cyclesSpanned === other.#cyclesSpanned &&
      this.#startBeat === other.#startBeat
    );
  }
}

/** Candidate entry returned by `findTihaiCandidates`. */
export interface TihaiCandidate {
  readonly phraseBeats: number;
  readonly gapBeats: number;
  readonly plan: TihaiPlan;
}

/**
 * Deterministically solve a *Tihai* landing cleanly on *Sam* (`0`) with checked arithmetic (Warrant-bound).
 */
export function tihaiSolve(
  totalBeats: number | bigint,
  phraseBeats: number | bigint,
  gapBeats: number | bigint,
): TihaiPlan {
  const t = validateU64("total_beats", totalBeats);
  const p = validateU64("phrase_beats", phraseBeats);
  const g = validateU64("gap_beats", gapBeats);

  const maxTala = BigInt(MAX_TALA_BEATS);
  const maxTihai = BigInt(MAX_TIHAI_BEATS);

  if (t === 0n || t > maxTala) {
    throw new InvalidInputError(`total_beats must be in 1..=${MAX_TALA_BEATS}, got ${t}`);
  }
  if (p === 0n || p > maxTihai) {
    throw new InvalidInputError(`phrase_beats must be in 1..=${MAX_TIHAI_BEATS}, got ${p}`);
  }
  if (g > maxTihai) {
    throw new InvalidInputError(`gap_beats must be <= ${MAX_TIHAI_BEATS}, got ${g}`);
  }

  const totalSpan = 3n * p + 2n * g;
  const cyclesSpanned = (totalSpan + t - 1n) / t;
  const cycleTotal = cyclesSpanned * t;
  const startBeat = (cycleTotal - totalSpan) % t;

  return new TihaiPlan(Number(totalSpan), Number(cyclesSpanned), Number(startBeat));
}

/**
 * Enumerate valid `TihaiCandidate` solutions for a cycle length (bounded to `MAX_TIHAI_RESULTS`).
 */
export function findTihaiCandidates(
  totalBeats: number | bigint,
  maxCycles: number | bigint,
  maxGap: number | bigint,
  exactSamStartOnly: boolean,
): TihaiCandidate[] {
  const t = validateU64("total_beats", totalBeats);
  if (t === 0n || t > BigInt(MAX_TALA_BEATS)) {
    throw new InvalidInputError(`total_beats must be in 1..=${MAX_TALA_BEATS}`);
  }
  const cycles = validateU64("max_cycles", maxCycles);
  if (cycles === 0n || cycles > 64n) {
    throw new InvalidInputError("max_cycles must be in 1..=64");
  }
  const gapMax = validateU64("max_gap", maxGap);
  if (gapMax > 128n) {
    throw new InvalidInputError("max_gap must be <= 128");
  }
  const samOnly = validateBoolean("exact_sam_start_only", exactSamStartOnly);

  const tNum = Number(t);
  const cNum = Number(cycles);
  const gMaxNum = Number(gapMax);
  const maxSpan = Math.min(tNum * cNum, MAX_TIHAI_BEATS);
  const maxPhrase = Math.floor(maxSpan / 3);
  const results: TihaiCandidate[] = [];

  for (let phrase = 1; phrase <= maxPhrase; phrase++) {
    for (let gap = 0; gap <= gMaxNum; gap++) {
      const span = 3 * phrase + 2 * gap;
      if (span > maxSpan) {
        break;
      }
      const plan = tihaiSolve(tNum, phrase, gap);
      if (samOnly && plan.startBeat !== 0) {
        continue;
      }
      if (results.length >= MAX_TIHAI_RESULTS) {
        return results;
      }
      results.push(Object.freeze({ phraseBeats: phrase, gapBeats: gap, plan }));
    }
  }

  return results;
}
