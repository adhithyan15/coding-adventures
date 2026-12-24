/**
 * Western scale/mode snap and self-contained 22-Shruti / Raga microtonal
 * lock for `@coding-adventures/audio-midi-editing` (`AUD09`, `IND01`).
 *
 * Provides exact 22-Shruti just-intonation rational tables, 10 Hindustani
 * *Thaats*, 72 Carnatic *Melakartas*, and 17 canonical *Ragas* (*Aroha* /
 * *Avaroha*) with zero external dependencies, supporting both 12-TET MIDI
 * snapping and MPE microtonal Shruti mode. Snapping is strictly idempotent.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  DEFAULT_MPE_BEND_RANGE_SEMITONES,
  ELEMENT_BYTES_NOTE,
  MAX_MPE_BEND_RANGE_SEMITONES,
  MidiEditError,
  canonicalizeF64,
  copyDenseArray,
  rustRound,
  safeFormatValue,
  validateData7,
  validateSafeInt,
} from "./error.js";
import { PianoRollNote, validateNoteSlice } from "./note.js";

/** Number of microtonal intervals in the classical Indian 22-Shruti octave. */
export const SHRUTI_COUNT = 22;

/** Minimum valid reference tonic *Sa* frequency in Hz (`20.0`). */
export const MIN_SA_HZ = 20.0;

/** Maximum valid reference tonic *Sa* frequency in Hz (`2,000.0`). */
export const MAX_SA_HZ = 2_000.0;

/** Default middle-C reference tonic *Sa* frequency in Hz (`261.6255653...`). */
export const DEFAULT_SA_HZ = 261.625_565_300_598_6;

/** Canonical 22-Shruti just-intonation rational pitch ratios `[num, den]` relative to `Sa = 1/1`. */
export const SHRUTI_RATIOS: readonly (readonly [number, number])[] = Object.freeze([
  Object.freeze([1, 1] as const),     // 0: Sa
  Object.freeze([256, 243] as const), // 1: r1
  Object.freeze([16, 15] as const),   // 2: r2
  Object.freeze([10, 9] as const),    // 3: R1
  Object.freeze([9, 8] as const),     // 4: R2
  Object.freeze([32, 27] as const),   // 5: g1
  Object.freeze([6, 5] as const),     // 6: g2
  Object.freeze([5, 4] as const),     // 7: G1
  Object.freeze([81, 64] as const),   // 8: G2
  Object.freeze([4, 3] as const),     // 9: M1
  Object.freeze([27, 20] as const),   // 10: M2
  Object.freeze([45, 32] as const),   // 11: m1
  Object.freeze([729, 512] as const), // 12: m2
  Object.freeze([3, 2] as const),     // 13: Pa
  Object.freeze([128, 81] as const),  // 14: d1
  Object.freeze([8, 5] as const),     // 15: d2
  Object.freeze([5, 3] as const),     // 16: D1
  Object.freeze([27, 16] as const),   // 17: D2
  Object.freeze([16, 9] as const),    // 18: n1
  Object.freeze([9, 5] as const),     // 19: n2
  Object.freeze([15, 8] as const),    // 20: N1
  Object.freeze([243, 128] as const), // 21: N2
]);

/** Nearest 12-TET semitone pitch class (`0..=11`) for each of the 22 Shrutis. */
export const SHRUTI_TO_12TET: readonly number[] = Object.freeze([
  0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 8, 8, 9, 9, 10, 10, 11, 11,
]);

/** Return exact just-intonation cent offset for Shruti `index` in `0..22`. */
export function shrutiCents(index: number): number {
  const idx = validateSafeInt("shruti_index", index);
  if (idx < 0 || idx >= SHRUTI_COUNT) {
    throw MidiEditError.invalidParameter(
      "shruti_index",
      `shruti index ${idx} out of 0..${SHRUTI_COUNT}`,
    );
  }
  const [num, den] = SHRUTI_RATIOS[idx];
  return 1200.0 * Math.log2(num / den);
}

/** Validate tonic *Sa* reference frequency in `[20.0, 2000.0]` Hz. */
export function validateSaHz(saHz: number): number {
  const c = canonicalizeF64("sa_hz", saHz);
  if (c < MIN_SA_HZ || c > MAX_SA_HZ) {
    throw MidiEditError.invalidParameter(
      "sa_hz",
      `sa_hz ${c} out of [${MIN_SA_HZ}, ${MAX_SA_HZ}]`,
    );
  }
  return c;
}

/** Canonical Western 12-TET scales and modes. */
export enum WesternScale {
  Major = "Major",
  NaturalMinor = "NaturalMinor",
  HarmonicMinor = "HarmonicMinor",
  MelodicMinor = "MelodicMinor",
  Dorian = "Dorian",
  Phrygian = "Phrygian",
  Lydian = "Lydian",
  Mixolydian = "Mixolydian",
  Locrian = "Locrian",
  PentatonicMajor = "PentatonicMajor",
  PentatonicMinor = "PentatonicMinor",
  Blues = "Blues",
  WholeTone = "WholeTone",
  Chromatic = "Chromatic",
}

const WESTERN_SEMITONES = new Map<WesternScale, readonly number[]>([
  [WesternScale.Major, [0, 2, 4, 5, 7, 9, 11]],
  [WesternScale.NaturalMinor, [0, 2, 3, 5, 7, 8, 10]],
  [WesternScale.HarmonicMinor, [0, 2, 3, 5, 7, 8, 11]],
  [WesternScale.MelodicMinor, [0, 2, 3, 5, 7, 9, 11]],
  [WesternScale.Dorian, [0, 2, 3, 5, 7, 9, 10]],
  [WesternScale.Phrygian, [0, 1, 3, 5, 7, 8, 10]],
  [WesternScale.Lydian, [0, 2, 4, 6, 7, 9, 11]],
  [WesternScale.Mixolydian, [0, 2, 4, 5, 7, 9, 10]],
  [WesternScale.Locrian, [0, 1, 3, 5, 6, 8, 10]],
  [WesternScale.PentatonicMajor, [0, 2, 4, 7, 9]],
  [WesternScale.PentatonicMinor, [0, 3, 5, 7, 10]],
  [WesternScale.Blues, [0, 3, 5, 6, 7, 10]],
  [WesternScale.WholeTone, [0, 2, 4, 6, 8, 10]],
  [WesternScale.Chromatic, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]],
]);

/** Which Raga swara set to enforce when snapping to a Raga. */
export enum RagaDirection {
  Ascending = "Ascending",
  Descending = "Descending",
  Both = "Both",
}

/** The 10 canonical Hindustani *Thaats*. */
export enum Thaat {
  Bilawal = "Bilawal",
  Kalyan = "Kalyan",
  Khamaj = "Khamaj",
  Bhairav = "Bhairav",
  Poorvi = "Poorvi",
  Marwa = "Marwa",
  Kafi = "Kafi",
  Asavari = "Asavari",
  Bhairavi = "Bhairavi",
  Todi = "Todi",
}

const THAAT_SHRUTIS = new Map<Thaat, readonly number[]>([
  [Thaat.Bilawal, [0, 4, 7, 9, 13, 16, 20]],
  [Thaat.Kalyan, [0, 4, 7, 11, 13, 16, 20]],
  [Thaat.Khamaj, [0, 4, 7, 9, 13, 16, 18]],
  [Thaat.Bhairav, [0, 1, 7, 9, 13, 14, 20]],
  [Thaat.Poorvi, [0, 2, 7, 11, 13, 15, 20]],
  [Thaat.Marwa, [0, 2, 7, 11, 13, 16, 20]],
  [Thaat.Kafi, [0, 3, 6, 9, 13, 16, 18]],
  [Thaat.Asavari, [0, 4, 5, 9, 13, 14, 18]],
  [Thaat.Bhairavi, [0, 2, 5, 9, 13, 15, 18]],
  [Thaat.Todi, [0, 1, 5, 12, 13, 14, 20]],
]);

/** Canonical Hindustani and Carnatic ragas. */
export enum RagaId {
  Yaman = "Yaman",
  Bhairav = "Bhairav",
  Bhairavi = "Bhairavi",
  Bhimpalasi = "Bhimpalasi",
  DarbariKanada = "DarbariKanada",
  Malkauns = "Malkauns",
  Bageshri = "Bageshri",
  Khamaj = "Khamaj",
  Todi = "Todi",
  Kalyani = "Kalyani",
  Shankarabharanam = "Shankarabharanam",
  Kharaharapriya = "Kharaharapriya",
  Mayamalavagowla = "Mayamalavagowla",
  Mohanam = "Mohanam",
  Hamsadhwani = "Hamsadhwani",
  Desh = "Desh",
  Bhoopali = "Bhoopali",
}

const RAGA_SHRUTIS = new Map<
  RagaId,
  readonly [readonly number[], readonly number[]]
>([
  [RagaId.Yaman, [[20, 4, 7, 11, 16, 20, 0], [0, 20, 16, 13, 11, 7, 4, 0]]],
  [RagaId.Bhairav, [[0, 1, 7, 9, 13, 14, 20, 0], [0, 20, 14, 13, 9, 7, 1, 0]]],
  [RagaId.Bhairavi, [[0, 2, 5, 9, 13, 15, 18, 0], [0, 18, 15, 13, 9, 5, 2, 0]]],
  [RagaId.Bhimpalasi, [[18, 0, 6, 9, 13, 18, 0], [0, 18, 16, 13, 9, 6, 3, 0]]],
  [
    RagaId.DarbariKanada,
    [[0, 4, 5, 9, 13, 14, 18, 0], [0, 14, 18, 13, 9, 13, 5, 9, 4, 0]],
  ],
  [RagaId.Malkauns, [[0, 5, 9, 15, 18, 0], [0, 18, 15, 9, 5, 0]]],
  [
    RagaId.Bageshri,
    [[18, 0, 6, 9, 16, 18, 0], [0, 18, 16, 9, 13, 16, 9, 6, 3, 0]],
  ],
  [RagaId.Khamaj, [[0, 7, 9, 13, 16, 20, 0], [0, 18, 16, 13, 9, 7, 4, 0]]],
  [RagaId.Todi, [[0, 1, 5, 12, 14, 20, 0], [0, 20, 14, 13, 12, 5, 1, 0]]],
  [RagaId.Kalyani, [[0, 4, 7, 11, 13, 16, 20, 0], [0, 20, 16, 13, 11, 7, 4, 0]]],
  [
    RagaId.Shankarabharanam,
    [[0, 4, 7, 9, 13, 16, 20, 0], [0, 20, 16, 13, 9, 7, 4, 0]],
  ],
  [
    RagaId.Kharaharapriya,
    [[0, 4, 6, 9, 13, 16, 18, 0], [0, 18, 16, 13, 9, 6, 4, 0]],
  ],
  [
    RagaId.Mayamalavagowla,
    [[0, 2, 7, 9, 13, 15, 20, 0], [0, 20, 15, 13, 9, 7, 2, 0]],
  ],
  [RagaId.Mohanam, [[0, 4, 7, 13, 16, 0], [0, 16, 13, 7, 4, 0]]],
  [RagaId.Hamsadhwani, [[0, 4, 7, 13, 20, 0], [0, 20, 13, 7, 4, 0]]],
  [RagaId.Desh, [[0, 4, 9, 13, 20, 0], [0, 18, 16, 13, 9, 7, 4, 0]]],
  [RagaId.Bhoopali, [[0, 4, 7, 13, 16, 0], [0, 16, 13, 7, 4, 0]]],
]);

const RG_PAIRS: readonly (readonly [number, number])[] = [
  [1, 1],
  [1, 2],
  [1, 3],
  [2, 2],
  [2, 3],
  [3, 3],
];
const R_SHRUTI = new Map<number, number>([
  [1, 2],
  [2, 4],
  [3, 6],
]);
const G_SHRUTI = new Map<number, number>([
  [1, 4],
  [2, 6],
  [3, 7],
]);
const D_SHRUTI = new Map<number, number>([
  [1, 15],
  [2, 16],
  [3, 18],
]);
const N_SHRUTI = new Map<number, number>([
  [1, 16],
  [2, 18],
  [3, 20],
]);

/** Compute the 7 canonical 22-Shruti indices for Carnatic *Melakarta* `1..=72`. */
export function melakartaShrutiIndices(number: number): readonly number[] {
  const num = validateSafeInt("melakarta_number", number);
  if (num < 1 || num > 72) {
    throw MidiEditError.invalidParameter(
      "melakarta_number",
      `melakarta_number ${num} out of 1..=72`,
    );
  }
  const z = num - 1;
  const m = num <= 36 ? 1 : 2;
  const p = Math.floor((z % 36) / 6);
  const u = z % 6;

  const [r, g] = RG_PAIRS[p];
  const [d, n] = RG_PAIRS[u];

  const rIdx = R_SHRUTI.get(r)!;
  const gIdx = G_SHRUTI.get(g)!;
  const mIdx = m === 1 ? 9 : 11;
  const dIdx = D_SHRUTI.get(d)!;
  const nIdx = N_SHRUTI.get(n)!;
  return Object.freeze([0, rIdx, gIdx, mIdx, 13, dIdx, nIdx]);
}

const validScaleSnapModes = new WeakSet<ScaleSnapMode>();
const validTuningOutputModes = new WeakSet<TuningOutputMode>();

/** Target scale or raga constraint for `snapNotesToScale`. */
export class ScaleSnapMode {
  readonly kind: "Western" | "Thaat" | "Melakarta" | "Raga" | "CustomShrutis";
  readonly rootPitchClass: number;
  readonly westernScale: WesternScale;
  readonly tonicSaMidi: number;
  readonly thaatValue: Thaat;
  readonly melakartaNumber: number;
  readonly ragaId: RagaId;
  readonly direction: RagaDirection;
  readonly shrutiIndices: readonly number[];

  private constructor(
    kind: "Western" | "Thaat" | "Melakarta" | "Raga" | "CustomShrutis",
    rootPitchClass: number,
    westernScale: WesternScale,
    tonicSaMidi: number,
    thaatValue: Thaat,
    melakartaNumber: number,
    ragaId: RagaId,
    direction: RagaDirection,
    shrutiIndices: readonly number[],
  ) {
    this.kind = kind;
    this.rootPitchClass = rootPitchClass;
    this.westernScale = westernScale;
    this.tonicSaMidi = tonicSaMidi;
    this.thaatValue = thaatValue;
    this.melakartaNumber = melakartaNumber;
    this.ragaId = ragaId;
    this.direction = direction;
    this.shrutiIndices = Object.freeze(shrutiIndices.slice());
    validScaleSnapModes.add(this);
    Object.freeze(this);
  }

  static western(rootPitchClass: number, scale: WesternScale): ScaleSnapMode {
    const rpc = validateSafeInt("root_pitch_class", rootPitchClass);
    if (rpc < 0 || rpc > 11) {
      throw MidiEditError.invalidParameter(
        "root_pitch_class",
        `root_pitch_class ${rpc} out of 0..=11`,
      );
    }
    if (!WESTERN_SEMITONES.has(scale)) {
      throw MidiEditError.invalidParameter(
        "scale",
        `expected WesternScale, got ${safeFormatValue(scale)}`,
      );
    }
    return new ScaleSnapMode(
      "Western",
      rpc,
      scale,
      60,
      Thaat.Bilawal,
      1,
      RagaId.Yaman,
      RagaDirection.Both,
      [],
    );
  }

  static thaat(tonicSaMidi: number, thaat: Thaat): ScaleSnapMode {
    const sa = validateData7("tonic_sa_midi", tonicSaMidi);
    if (!THAAT_SHRUTIS.has(thaat)) {
      throw MidiEditError.invalidParameter(
        "thaat",
        `expected Thaat, got ${safeFormatValue(thaat)}`,
      );
    }
    return new ScaleSnapMode(
      "Thaat",
      0,
      WesternScale.Major,
      sa,
      thaat,
      1,
      RagaId.Yaman,
      RagaDirection.Both,
      [],
    );
  }

  static melakarta(tonicSaMidi: number, melakartaNumber: number): ScaleSnapMode {
    const sa = validateData7("tonic_sa_midi", tonicSaMidi);
    melakartaShrutiIndices(melakartaNumber);
    return new ScaleSnapMode(
      "Melakarta",
      0,
      WesternScale.Major,
      sa,
      Thaat.Bilawal,
      melakartaNumber,
      RagaId.Yaman,
      RagaDirection.Both,
      [],
    );
  }

  static raga(
    tonicSaMidi: number,
    ragaId: RagaId,
    direction: RagaDirection = RagaDirection.Both,
  ): ScaleSnapMode {
    const sa = validateData7("tonic_sa_midi", tonicSaMidi);
    if (!RAGA_SHRUTIS.has(ragaId)) {
      throw MidiEditError.invalidParameter(
        "raga_id",
        `expected RagaId, got ${safeFormatValue(ragaId)}`,
      );
    }
    if (
      direction !== RagaDirection.Ascending &&
      direction !== RagaDirection.Descending &&
      direction !== RagaDirection.Both
    ) {
      throw MidiEditError.invalidParameter(
        "direction",
        `expected RagaDirection, got ${safeFormatValue(direction)}`,
      );
    }
    return new ScaleSnapMode(
      "Raga",
      0,
      WesternScale.Major,
      sa,
      Thaat.Bilawal,
      1,
      ragaId,
      direction,
      [],
    );
  }

  static customShrutis(
    tonicSaMidi: number,
    shrutiIndices: readonly number[],
  ): ScaleSnapMode {
    const sa = validateData7("tonic_sa_midi", tonicSaMidi);
    const raw = copyDenseArray(
      shrutiIndices,
      "shruti_indices",
      SHRUTI_COUNT,
      "SHRUTI_COUNT",
    );
    if (raw.length === 0) {
      throw MidiEditError.invalidParameter(
        "shruti_indices",
        `shruti_indices length 0 must be in 1..=${SHRUTI_COUNT}`,
      );
    }
    const validated: number[] = new Array(raw.length);
    for (let i = 0; i < raw.length; i++) {
      const val = validateSafeInt(`shruti_indices[${i}]`, raw[i]);
      if (val < 0 || val >= SHRUTI_COUNT) {
        throw MidiEditError.invalidParameter(
          "shruti_index",
          `shruti index ${val} out of 0..${SHRUTI_COUNT}`,
        );
      }
      validated[i] = val;
    }
    return new ScaleSnapMode(
      "CustomShrutis",
      0,
      WesternScale.Major,
      sa,
      Thaat.Bilawal,
      1,
      RagaId.Yaman,
      RagaDirection.Both,
      validated,
    );
  }
}

export function assertScaleSnapMode(value: unknown): ScaleSnapMode {
  if (!(value instanceof ScaleSnapMode) || !validScaleSnapModes.has(value)) {
    throw MidiEditError.invalidParameter(
      "mode",
      `expected ScaleSnapMode, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Output tuning mode for `snapNotesToScale`. */
export class TuningOutputMode {
  readonly kind: "TwelveTetMidi" | "MpeShrutiMicrotonal";
  readonly saHz: number;
  readonly bendRangeSemitones: number;

  private constructor(
    kind: "TwelveTetMidi" | "MpeShrutiMicrotonal",
    saHz: number,
    bendRangeSemitones: number,
  ) {
    this.kind = kind;
    this.saHz = saHz;
    this.bendRangeSemitones = bendRangeSemitones;
    validTuningOutputModes.add(this);
    Object.freeze(this);
  }

  static readonly TwelveTetMidi = new TuningOutputMode(
    "TwelveTetMidi",
    DEFAULT_SA_HZ,
    DEFAULT_MPE_BEND_RANGE_SEMITONES,
  );

  static mpeShrutiMicrotonal(
    saHz = DEFAULT_SA_HZ,
    bendRangeSemitones = DEFAULT_MPE_BEND_RANGE_SEMITONES,
  ): TuningOutputMode {
    const sa = validateSaHz(saHz);
    const br = validateSafeInt("bend_range_semitones", bendRangeSemitones);
    if (br < 1 || br > MAX_MPE_BEND_RANGE_SEMITONES) {
      throw MidiEditError.invalidParameter(
        "bend_range_semitones",
        `bend_range_semitones ${br} out of 1..=${MAX_MPE_BEND_RANGE_SEMITONES}`,
      );
    }
    return new TuningOutputMode("MpeShrutiMicrotonal", sa, br);
  }
}

export function assertTuningOutputMode(value: unknown): TuningOutputMode {
  if (
    !(value instanceof TuningOutputMode) ||
    !validTuningOutputModes.has(value)
  ) {
    throw MidiEditError.invalidParameter(
      "tuning",
      `expected TuningOutputMode, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

interface ResolvedScale {
  readonly tonicMidi: number;
  readonly octaveCents: readonly number[];
  readonly tet12Semitones: readonly number[];
}

function buildShrutiScale(
  tonicSaMidi: number,
  indices: readonly number[],
): ResolvedScale {
  const present = new Uint8Array(SHRUTI_COUNT);
  for (let i = 0; i < indices.length; i++) {
    present[indices[i]] = 1;
  }
  const octaveCents: number[] = [];
  const tetPresent = new Uint8Array(12);
  for (let idx = 0; idx < SHRUTI_COUNT; idx++) {
    if (present[idx] === 1) {
      octaveCents.push(shrutiCents(idx));
      tetPresent[SHRUTI_TO_12TET[idx]] = 1;
    }
  }
  const tet12: number[] = [];
  for (let semi = 0; semi < 12; semi++) {
    if (tetPresent[semi] === 1) {
      tet12.push(semi);
    }
  }
  return {
    tonicMidi: tonicSaMidi,
    octaveCents,
    tet12Semitones: tet12,
  };
}

function resolveScale(mode: ScaleSnapMode): ResolvedScale {
  if (mode.kind === "Western") {
    const semis = WESTERN_SEMITONES.get(mode.westernScale)!;
    const cents = semis.map((s) => s * 100.0);
    return {
      tonicMidi: mode.rootPitchClass,
      octaveCents: cents,
      tet12Semitones: semis,
    };
  }
  if (mode.kind === "Thaat") {
    return buildShrutiScale(mode.tonicSaMidi, THAAT_SHRUTIS.get(mode.thaatValue)!);
  }
  if (mode.kind === "Melakarta") {
    return buildShrutiScale(
      mode.tonicSaMidi,
      melakartaShrutiIndices(mode.melakartaNumber),
    );
  }
  if (mode.kind === "Raga") {
    const [aroha, avaroha] = RAGA_SHRUTIS.get(mode.ragaId)!;
    const indices =
      mode.direction === RagaDirection.Ascending
        ? aroha
        : mode.direction === RagaDirection.Descending
          ? avaroha
          : aroha.concat(avaroha);
    return buildShrutiScale(mode.tonicSaMidi, indices);
  }
  return buildShrutiScale(mode.tonicSaMidi, mode.shrutiIndices);
}

/**
 * Snap `notes` to a Western scale or 22-Shruti/Raga lock (strictly idempotent
 * under repeated snapping in both `TwelveTetMidi` and `MpeShrutiMicrotonal`).
 */
export function snapNotesToScale(
  notes: readonly PianoRollNote[],
  mode: ScaleSnapMode,
  tuning: TuningOutputMode,
  budget?: WorkBudget,
): PianoRollNote[] {
  const validMode = assertScaleSnapMode(mode);
  const validTuning = assertTuningOutputMode(tuning);
  const { tonicMidi, octaveCents, tet12Semitones } = resolveScale(validMode);
  const b = resolveWorkBudget(budget);
  const validNotes = validateNoteSlice(notes, b);

  b.reserveOutput(validNotes.length, ELEMENT_BYTES_NOTE, validNotes.length);
  const out: PianoRollNote[] = new Array(validNotes.length);

  for (let i = 0; i < validNotes.length; i++) {
    const n = validNotes[i];
    let snappedNote: number;
    let snappedBend: number;

    if (validTuning.kind === "TwelveTetMidi") {
      let bestMidi: number | undefined;
      let bestDist = 1 << 30;
      const orig = n.note;
      const approxOct = Math.floor((orig - tonicMidi) / 12);
      for (let octIdx = approxOct - 1; octIdx <= approxOct + 1; octIdx++) {
        for (let s = 0; s < tet12Semitones.length; s++) {
          const cand = tonicMidi + octIdx * 12 + tet12Semitones[s];
          if (cand >= 0 && cand <= 127) {
            const d = Math.abs(cand - orig);
            if (
              d < bestDist ||
              (d === bestDist && (bestMidi === undefined || cand < bestMidi))
            ) {
              bestDist = d;
              bestMidi = cand;
            }
          }
        }
      }
      if (bestMidi === undefined) {
        throw MidiEditError.outOfBounds(
          "no valid MIDI note in 0..=127 for scale",
        );
      }
      snappedNote = bestMidi;
      snappedBend = 0.0;
    } else {
      const inCents = (n.note - tonicMidi) * 100.0 + n.pitchBendCents;
      const minOct = Math.floor(-tonicMidi / 12) - 1;
      const maxOct = Math.floor((127 - tonicMidi) / 12) + 1;

      let bestDistF = Number.POSITIVE_INFINITY;
      let bestMidiF: number | undefined;
      let bestBendF = 0.0;

      for (let octIdx = minOct; octIdx <= maxOct; octIdx++) {
        for (let cIdx = 0; cIdx < octaveCents.length; cIdx++) {
          const targetCents = octIdx * 1200.0 + octaveCents[cIdx];
          const semitoneOffset = rustRound(targetCents / 100.0);
          const candMidi = tonicMidi + semitoneOffset;
          if (candMidi < 0 || candMidi > 127) {
            continue;
          }
          const dist = Math.abs(targetCents - inCents);
          const residual = canonicalizeF64(
            "pitch_bend_cents",
            targetCents - semitoneOffset * 100.0,
          );
          if (
            dist + 1.0e-9 < bestDistF ||
            (Math.abs(dist - bestDistF) <= 1.0e-9 &&
              (bestMidiF === undefined || candMidi < bestMidiF))
          ) {
            bestDistF = dist;
            bestMidiF = candMidi;
            bestBendF = residual;
          }
        }
      }

      if (bestMidiF === undefined) {
        throw MidiEditError.outOfBounds(
          "no valid MPE MIDI note in 0..=127 for scale",
        );
      }
      snappedNote = bestMidiF;
      snappedBend = bestBendF;
    }

    out[i] = PianoRollNote.withMpe(
      n.startTick,
      n.durationTicks,
      n.channel,
      snappedNote,
      n.velocity,
      snappedBend,
      n.timbreCc74,
      n.pressure,
    );
  }

  return out;
}

/** Alias for `snapNotesToScale`. */
export const scaleSnap = snapNotesToScale;
