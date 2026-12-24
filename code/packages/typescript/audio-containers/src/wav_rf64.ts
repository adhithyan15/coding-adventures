/**
 * WAV / RF64 / Broadcast Wave Format (BWF) parser and encoder (`AUD06`).
 *
 * Supports:
 * - Standard `RIFF` + `WAVE` and 64-bit `RF64` + `WAVE` (`ds64` size table)
 * - `fmt ` chunk: PCM `16`/`24`/`32`-bit, IEEE float `32`/`64`-bit, and
 *   `WAVE_FORMAT_EXTENSIBLE` (`0xFFFE`) with PCM / IEEE-float subformat GUIDs
 * - `bext` Broadcast Wave metadata (EBU Tech 3285)
 * - `cue ` cue points paired with `LIST/adtl/labl` (and `note`) labels
 * - `LIST/INFO` metadata tags stored exclusively in `Map<string, string>` (**CWE-1321**)
 * - `data` audio chunk with checked `U64` Warrant bounds and cumulative
 *   `MAX_CHUNKS` / `MAX_LABELS` enforcement across `LIST/adtl`.
 */

import {
  fourccFromBytes,
  latin1FourccSafe,
  validateFourcc,
  viewOf,
  writeFourcc,
} from "./_internal.js";
import {
  AudioSamples,
  ContainerError,
  MAX_CHUNKS,
  MAX_FRAMES,
  MAX_LABELS,
  MAX_TEXT_BYTES,
  U32_MAX,
  U64_MAX,
  WorkBudget,
  assertAudioSamples,
  assertPlainRecord,
  checkedAllocLen,
  copyDenseArray,
  decodeNulTrimmedText,
  getAudioSamplesInternal,
  isRealUint8Array,
  readOwnProp,
  resolveWorkBudget,
  safeFormatValue,
  utf8EncodeClean,
  validateBytesInput,
  validateChannelCount,
  validateCleanText,
  validateFiniteF32,
  validateFiniteF64,
  validateSampleRate,
  validateSignedSafeInt,
  validateU64,
} from "./error.js";
import {
  checkedRiffChunkEnd,
  validateAudioFrameBytes,
  validateChunkBudget,
  validateContainerBytes,
  validateLabelCount,
} from "./warrant_ops.js";

const RIFF_MAGIC = "RIFF";
const RF64_MAGIC = "RF64";
const WAVE_TYPE = "WAVE";
const FORMAT_PCM = 1;
const FORMAT_IEEE_FLOAT = 3;
const FORMAT_EXTENSIBLE = 0xfffe;

const KSDATAFORMAT_SUBTYPE_PCM = new Uint8Array([
  0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00,
  0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
]);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT = new Uint8Array([
  0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00,
  0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
]);

/** Container framing variant (`RIFF` or `RF64`). */
export enum RiffVariant {
  RIFF = "RIFF",
  RF64 = "RF64",
}

/** Wire sample encoding inside a WAV/RF64 `data` chunk. */
export enum WavSampleFormat {
  PCM16 = "pcm16",
  PCM24 = "pcm24",
  PCM32 = "pcm32",
  IEEE_FLOAT32 = "ieee_float32",
  IEEE_FLOAT64 = "ieee_float64",
}

/** Return bits per sample on disk for a `WavSampleFormat`. */
export function wavSampleFormatBits(fmt: WavSampleFormat): number {
  const validFmt = assertWavSampleFormat(fmt);
  switch (validFmt) {
    case WavSampleFormat.PCM16:
      return 16;
    case WavSampleFormat.PCM24:
      return 24;
    case WavSampleFormat.PCM32:
    case WavSampleFormat.IEEE_FLOAT32:
      return 32;
    case WavSampleFormat.IEEE_FLOAT64:
      return 64;
  }
}

/** Return bytes per sample on disk for a `WavSampleFormat`. */
export function wavSampleFormatBytes(fmt: WavSampleFormat): number {
  return wavSampleFormatBits(assertWavSampleFormat(fmt)) / 8;
}

/** Return standard `wFormatTag` (`1` for PCM, `3` for IEEE float). */
export function wavSampleFormatTag(fmt: WavSampleFormat): number {
  const validFmt = assertWavSampleFormat(fmt);
  return validFmt === WavSampleFormat.IEEE_FLOAT32 ||
    validFmt === WavSampleFormat.IEEE_FLOAT64
    ? FORMAT_IEEE_FLOAT
    : FORMAT_PCM;
}

function assertRiffVariant(v: unknown): RiffVariant {
  if (v !== RiffVariant.RIFF && v !== RiffVariant.RF64) {
    throw ContainerError.invalidParameter(
      "variant",
      `expected RiffVariant, got ${safeFormatValue(v)}`,
    );
  }
  return v;
}

function assertWavSampleFormat(fmt: unknown): WavSampleFormat {
  if (
    fmt !== WavSampleFormat.PCM16 &&
    fmt !== WavSampleFormat.PCM24 &&
    fmt !== WavSampleFormat.PCM32 &&
    fmt !== WavSampleFormat.IEEE_FLOAT32 &&
    fmt !== WavSampleFormat.IEEE_FLOAT64
  ) {
    throw ContainerError.invalidParameter(
      "sample_format",
      `expected WavSampleFormat, got ${safeFormatValue(fmt)}`,
    );
  }
  return fmt;
}

function bytesEqual(a: Uint8Array, b: Uint8Array): boolean {
  if (a.byteLength !== b.byteLength) return false;
  for (let i = 0; i < a.byteLength; i++) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

const validDs64Entries = new WeakSet<Ds64ChunkEntry>();
const validDs64Tables = new WeakSet<Ds64Table>();
const validBextMetadata = new WeakSet<BextMetadata>();
const validCuePoints = new WeakSet<CuePoint>();
const validInfoTags = new WeakSet<InfoTag>();
const validWavFiles = new WeakSet<WavFile>();

const hasOwn = Object.prototype.hasOwnProperty;
const mapEntries = Map.prototype.entries;
const mapSizeGetter = Object.getOwnPropertyDescriptor(Map.prototype, "size")?.get;

/** Extra 64-bit chunk size entry inside an RF64 `ds64` table. */
export class Ds64ChunkEntry {
  readonly chunkId: string;
  readonly chunkSize: bigint;

  constructor(chunkId: string, chunkSize: bigint) {
    this.chunkId = validateFourcc("chunk_id", chunkId);
    this.chunkSize = validateU64("chunk_size", chunkSize);
    validDs64Entries.add(this);
    Object.freeze(this);
  }
}

/** Construction options for `Ds64Table`. */
export interface Ds64TableOptions {
  readonly riffSize64: bigint;
  readonly dataSize64: bigint;
  readonly sampleCount64: bigint;
  readonly entries?: readonly Ds64ChunkEntry[];
}

/** Parsed RF64 `ds64` 64-bit size table. */
export class Ds64Table {
  readonly riffSize64: bigint;
  readonly dataSize64: bigint;
  readonly sampleCount64: bigint;
  readonly entries: readonly Ds64ChunkEntry[];

  constructor(options: Ds64TableOptions) {
    const rec = assertPlainRecord(options, "Ds64TableOptions");
    const riffSize64 = validateU64("riff_size_64", readOwnProp(rec, "riffSize64"));
    const dataSize64 = validateU64("data_size_64", readOwnProp(rec, "dataSize64"));
    const sampleCount64 = validateU64(
      "sample_count_64",
      readOwnProp(rec, "sampleCount64"),
    );
    const rawEntries = readOwnProp(rec, "entries");
    const entriesList: Ds64ChunkEntry[] = [];
    if (rawEntries !== undefined) {
      const dense = copyDenseArray(rawEntries, "entries", MAX_CHUNKS, "MAX_CHUNKS");
      for (let i = 0; i < dense.length; i++) {
        const e = dense[i];
        if (!(e instanceof Ds64ChunkEntry) || !validDs64Entries.has(e)) {
          throw ContainerError.invalidParameter(
            "entries",
            `expected Ds64ChunkEntry, got ${safeFormatValue(e)}`,
          );
        }
        entriesList.push(e);
      }
    }
    this.riffSize64 = riffSize64;
    this.dataSize64 = dataSize64;
    this.sampleCount64 = sampleCount64;
    this.entries = Object.freeze(entriesList);
    validDs64Tables.add(this);
    Object.freeze(this);
  }
}

/** Construction options for `BextMetadata` (EBU Tech 3285). */
export interface BextMetadataOptions {
  readonly description?: string;
  readonly originator?: string;
  readonly originatorRef?: string;
  readonly originationDate?: string;
  readonly originationTime?: string;
  readonly timeReference?: bigint;
  readonly version?: number;
  readonly umid?: Uint8Array;
  readonly loudnessValue?: number;
  readonly loudnessRange?: number;
  readonly maxTruePeakLevel?: number;
  readonly maxMomentaryLoudness?: number;
  readonly maxShortTermLoudness?: number;
  readonly codingHistory?: string;
}

const bextUmidInternal = new WeakMap<BextMetadata, Uint8Array>();

/** Broadcast Wave Format (`bext`) chunk metadata (EBU Tech 3285). */
export class BextMetadata {
  readonly description: string;
  readonly originator: string;
  readonly originatorRef: string;
  readonly originationDate: string;
  readonly originationTime: string;
  readonly timeReference: bigint;
  readonly version: number;
  readonly loudnessValue: number;
  readonly loudnessRange: number;
  readonly maxTruePeakLevel: number;
  readonly maxMomentaryLoudness: number;
  readonly maxShortTermLoudness: number;
  readonly codingHistory: string;

  constructor(options: BextMetadataOptions = {}) {
    const rec = assertPlainRecord(options, "BextMetadataOptions");
    const rawDesc = readOwnProp(rec, "description") ?? "";
    const rawOrig = readOwnProp(rec, "originator") ?? "";
    const rawOrigRef = readOwnProp(rec, "originatorRef") ?? "";
    const rawDate = readOwnProp(rec, "originationDate") ?? "";
    const rawTime = readOwnProp(rec, "originationTime") ?? "";
    const rawTimeRef = readOwnProp(rec, "timeReference") ?? 0n;
    const rawVersion = readOwnProp(rec, "version") ?? 1;
    const rawUmid = readOwnProp(rec, "umid");
    const rawLv = readOwnProp(rec, "loudnessValue") ?? 0;
    const rawLr = readOwnProp(rec, "loudnessRange") ?? 0;
    const rawMtp = readOwnProp(rec, "maxTruePeakLevel") ?? 0;
    const rawMml = readOwnProp(rec, "maxMomentaryLoudness") ?? 0;
    const rawMstl = readOwnProp(rec, "maxShortTermLoudness") ?? 0;
    const rawCoding = readOwnProp(rec, "codingHistory") ?? "";

    let umidCopy: Uint8Array;
    if (rawUmid === undefined) {
      umidCopy = new Uint8Array(64);
    } else {
      if (!isRealUint8Array(rawUmid) || rawUmid.byteLength !== 64) {
        throw ContainerError.invalidParameter(
          "umid",
          "bext umid must be exactly 64 bytes",
        );
      }
      const cleanUmid = new Uint8Array(
        rawUmid.buffer,
        rawUmid.byteOffset,
        rawUmid.byteLength,
      );
      umidCopy = cleanUmid.slice();
    }

    const checks: ReadonlyArray<readonly [string, unknown, number]> = [
      ["description", rawDesc, 256],
      ["originator", rawOrig, 32],
      ["originator_ref", rawOrigRef, 32],
      ["origination_date", rawDate, 10],
      ["origination_time", rawTime, 8],
      ["coding_history", rawCoding, MAX_TEXT_BYTES],
    ];
    for (let i = 0; i < checks.length; i++) {
      const [name, val, maxBytes] = checks[i];
      const bytes = utf8EncodeClean(name, val);
      if (bytes.byteLength > maxBytes) {
        throw ContainerError.limitExceeded(name, bytes.byteLength, maxBytes);
      }
    }

    const timeReference = validateU64("time_reference", rawTimeRef);
    const version = validateSignedSafeInt("version", rawVersion);
    if (version < 0 || version > 0xffff) {
      throw ContainerError.invalidParameter("version", "out of u16");
    }

    const loudnessValue = validateI16("loudness_value", rawLv);
    const loudnessRange = validateI16("loudness_range", rawLr);
    const maxTruePeakLevel = validateI16("max_true_peak_level", rawMtp);
    const maxMomentaryLoudness = validateI16("max_momentary_loudness", rawMml);
    const maxShortTermLoudness = validateI16("max_short_term_loudness", rawMstl);

    this.description = rawDesc as string;
    this.originator = rawOrig as string;
    this.originatorRef = rawOrigRef as string;
    this.originationDate = rawDate as string;
    this.originationTime = rawTime as string;
    this.timeReference = timeReference;
    this.version = version;
    this.loudnessValue = loudnessValue;
    this.loudnessRange = loudnessRange;
    this.maxTruePeakLevel = maxTruePeakLevel;
    this.maxMomentaryLoudness = maxMomentaryLoudness;
    this.maxShortTermLoudness = maxShortTermLoudness;
    this.codingHistory = rawCoding as string;

    bextUmidInternal.set(this, umidCopy);
    validBextMetadata.add(this);
    Object.freeze(this);
  }

  /** Return a defensive 64-byte copy of the BWF UMID field. */
  get umid(): Uint8Array {
    const internal = bextUmidInternal.get(this);
    return internal ? new Uint8Array(internal) : new Uint8Array(64);
  }
}

function validateI16(field: string, value: unknown): number {
  const v = validateSignedSafeInt(field, value);
  if (v < -32_768 || v > 32_767) {
    throw ContainerError.invalidParameter(field, "out of i16");
  }
  return v;
}

function validateU32Field(field: string, value: unknown): number {
  const v = validateSignedSafeInt(field, value);
  if (v < 0 || v > U32_MAX) {
    throw ContainerError.invalidParameter(field, "out of u32");
  }
  return v;
}

/** Construction options for `CuePoint`. */
export interface CuePointOptions {
  readonly id: number;
  readonly position: number;
  readonly dataChunkId?: string;
  readonly chunkStart?: number;
  readonly blockStart?: number;
  readonly sampleOffset?: number;
  readonly label?: string | null;
  readonly note?: string | null;
}

/** Cue point parsed from `cue ` paired with optional `LIST/adtl` text. */
export class CuePoint {
  readonly id: number;
  readonly position: number;
  readonly dataChunkId: string;
  readonly chunkStart: number;
  readonly blockStart: number;
  readonly sampleOffset: number;
  readonly label: string | null;
  readonly note: string | null;

  constructor(options: CuePointOptions) {
    const rec = assertPlainRecord(options, "CuePointOptions");
    const id = validateU32Field("id", readOwnProp(rec, "id"));
    const position = validateU32Field("position", readOwnProp(rec, "position"));
    const dataChunkId = validateFourcc(
      "data_chunk_id",
      readOwnProp(rec, "dataChunkId") ?? "data",
    );
    const chunkStart = validateU32Field(
      "chunk_start",
      readOwnProp(rec, "chunkStart") ?? 0,
    );
    const blockStart = validateU32Field(
      "block_start",
      readOwnProp(rec, "blockStart") ?? 0,
    );
    const sampleOffset = validateU32Field(
      "sample_offset",
      readOwnProp(rec, "sampleOffset") ?? 0,
    );
    const rawLabel = readOwnProp(rec, "label");
    const rawNote = readOwnProp(rec, "note");

    const label =
      rawLabel === undefined || rawLabel === null
        ? null
        : validateCleanText("label", rawLabel);
    const note =
      rawNote === undefined || rawNote === null
        ? null
        : validateCleanText("note", rawNote);

    this.id = id;
    this.position = position;
    this.dataChunkId = dataChunkId;
    this.chunkStart = chunkStart;
    this.blockStart = blockStart;
    this.sampleOffset = sampleOffset;
    this.label = label;
    this.note = note;
    validCuePoints.add(this);
    Object.freeze(this);
  }
}

/** Metadata tag entry inside `LIST/INFO`. */
export class InfoTag {
  readonly id: string;
  readonly value: string;

  constructor(id: string, value: string) {
    this.id = validateFourcc("id", id);
    this.value = validateCleanText("LIST/INFO tag", value);
    validInfoTags.add(this);
    Object.freeze(this);
  }
}

/** Construction options for `WavFile`. */
export interface WavFileOptions {
  readonly variant: RiffVariant;
  readonly sampleFormat: WavSampleFormat;
  readonly sampleRateHz: number;
  readonly samples: AudioSamples;
  readonly ds64?: Ds64Table | null;
  readonly bext?: BextMetadata | null;
  readonly cues?: readonly CuePoint[];
  readonly infoTags?: ReadonlyMap<string, string> | readonly InfoTag[];
}

const wavInfoTagsInternal = new WeakMap<WavFile, Map<string, string>>();

/** Decoded or encodable immutable WAV / RF64 / BWF container. */
export class WavFile {
  readonly variant: RiffVariant;
  readonly sampleFormat: WavSampleFormat;
  readonly sampleRateHz: number;
  readonly samples: AudioSamples;
  readonly ds64: Ds64Table | null;
  readonly bext: BextMetadata | null;
  readonly cues: readonly CuePoint[];

  constructor(options: WavFileOptions) {
    const rec = assertPlainRecord(options, "WavFileOptions");
    const variant = assertRiffVariant(readOwnProp(rec, "variant"));
    const sampleFormat = assertWavSampleFormat(readOwnProp(rec, "sampleFormat"));
    const sampleRateHz = validateSampleRate(readOwnProp(rec, "sampleRateHz"));
    const samples = assertAudioSamples(readOwnProp(rec, "samples"));
    const rawDs64 = readOwnProp(rec, "ds64");
    const rawBext = readOwnProp(rec, "bext");
    const rawCues = readOwnProp(rec, "cues");
    const rawInfoTags = readOwnProp(rec, "infoTags");

    let ds64: Ds64Table | null = null;
    if (rawDs64 !== undefined && rawDs64 !== null) {
      if (!(rawDs64 instanceof Ds64Table) || !validDs64Tables.has(rawDs64)) {
        throw ContainerError.invalidParameter(
          "ds64",
          `expected Ds64Table or null, got ${safeFormatValue(rawDs64)}`,
        );
      }
      ds64 = rawDs64;
    }

    let bext: BextMetadata | null = null;
    if (rawBext !== undefined && rawBext !== null) {
      if (!(rawBext instanceof BextMetadata) || !validBextMetadata.has(rawBext)) {
        throw ContainerError.invalidParameter(
          "bext",
          `expected BextMetadata or null, got ${safeFormatValue(rawBext)}`,
        );
      }
      bext = rawBext;
    }

    const cuesList: CuePoint[] = [];
    if (rawCues !== undefined) {
      const denseCues = copyDenseArray(rawCues, "cues", MAX_LABELS, "MAX_LABELS");
      for (let i = 0; i < denseCues.length; i++) {
        const c = denseCues[i];
        if (!(c instanceof CuePoint) || !validCuePoints.has(c)) {
          throw ContainerError.invalidParameter(
            "cues",
            `expected CuePoint, got ${safeFormatValue(c)}`,
          );
        }
        cuesList.push(c);
      }
    }

    const tagMap = new Map<string, string>();
    if (rawInfoTags !== undefined) {
      if (rawInfoTags instanceof Map) {
        if (
          Object.getPrototypeOf(rawInfoTags) !== Map.prototype ||
          hasOwn.call(rawInfoTags, "size") ||
          hasOwn.call(rawInfoTags, "entries")
        ) {
          throw ContainerError.invalidParameter(
            "info_tags",
            "infoTags Map must have Map.prototype without own size/entries overrides",
          );
        }
        let mapSize: number;
        try {
          mapSize = mapSizeGetter ? mapSizeGetter.call(rawInfoTags) : rawInfoTags.size;
        } catch {
          throw ContainerError.invalidParameter(
            "info_tags",
            `expected Map, got ${safeFormatValue(rawInfoTags)}`,
          );
        }
        if (mapSize > MAX_CHUNKS) {
          throw ContainerError.limitExceeded(
            "MAX_CHUNKS",
            mapSize,
            MAX_CHUNKS,
          );
        }
        let yielded = 0;
        for (const [k, v] of mapEntries.call(
          rawInfoTags,
        ) as IterableIterator<[string, string]>) {
          yielded++;
          if (yielded > MAX_CHUNKS) {
            throw ContainerError.limitExceeded(
              "MAX_CHUNKS",
              yielded,
              MAX_CHUNKS,
            );
          }
          const validKey = validateFourcc("LIST/INFO id", k);
          const validVal = validateCleanText("LIST/INFO tag", v);
          tagMap.set(validKey, validVal);
        }
      } else {
        const denseTags = copyDenseArray(
          rawInfoTags,
          "info_tags",
          MAX_CHUNKS,
          "MAX_CHUNKS",
        );
        for (let i = 0; i < denseTags.length; i++) {
          const t = denseTags[i];
          if (!(t instanceof InfoTag) || !validInfoTags.has(t)) {
            throw ContainerError.invalidParameter(
              "info_tags",
              `expected InfoTag, got ${safeFormatValue(t)}`,
            );
          }
          tagMap.set(t.id, t.value);
        }
      }
    }

    this.variant = variant;
    this.sampleFormat = sampleFormat;
    this.sampleRateHz = sampleRateHz;
    this.samples = samples;
    this.ds64 = ds64;
    this.bext = bext;
    this.cues = Object.freeze(cuesList);
    wavInfoTagsInternal.set(this, tagMap);
    validWavFiles.add(this);
    Object.freeze(this);
  }

  /** Return a defensive `Map<string, string>` copy of `LIST/INFO` metadata tags. */
  get infoTags(): Map<string, string> {
    const internal = wavInfoTagsInternal.get(this);
    return internal ? new Map(internal) : new Map<string, string>();
  }
}

interface FmtInfo {
  readonly sampleFormat: WavSampleFormat;
  readonly channels: number;
  readonly sampleRateHz: number;
  readonly blockAlign: number;
}

interface AdtlEntry {
  readonly cueId: number;
  readonly isNote: boolean;
  readonly text: string;
}

const WAV_FMT_MAP = new Map<string, WavSampleFormat>([
  [`${FORMAT_PCM}:16`, WavSampleFormat.PCM16],
  [`${FORMAT_PCM}:24`, WavSampleFormat.PCM24],
  [`${FORMAT_PCM}:32`, WavSampleFormat.PCM32],
  [`${FORMAT_IEEE_FLOAT}:32`, WavSampleFormat.IEEE_FLOAT32],
  [`${FORMAT_IEEE_FLOAT}:64`, WavSampleFormat.IEEE_FLOAT64],
]);

function parseDs64(payload: Uint8Array): Ds64Table {
  if (payload.byteLength < 28) {
    throw ContainerError.truncatedInput(
      "RF64 ds64 chunk",
      28,
      payload.byteLength,
    );
  }
  const view = viewOf(payload);
  const riffSize64 = view.getBigUint64(0, true);
  const dataSize64 = view.getBigUint64(8, true);
  const sampleCount64 = view.getBigUint64(16, true);
  const tableLen = view.getUint32(24, true);

  validateChunkBudget(0n, BigInt(tableLen));
  const expectedLen = 28 + tableLen * 12;
  if (payload.byteLength !== expectedLen) {
    throw ContainerError.malformedChunk(
      "ds64",
      `ds64 length ${payload.byteLength} does not match table_len ${tableLen}`,
    );
  }
  const entries: Ds64ChunkEntry[] = [];
  for (let i = 0; i < tableLen; i++) {
    const off = 28 + i * 12;
    const cid = fourccFromBytes(payload, off);
    const csz = view.getBigUint64(off + 4, true);
    entries.push(new Ds64ChunkEntry(cid, csz));
  }
  return new Ds64Table({
    riffSize64,
    dataSize64,
    sampleCount64,
    entries,
  });
}

function parseFmt(payload: Uint8Array): FmtInfo {
  if (payload.byteLength < 16) {
    throw ContainerError.truncatedInput(
      "WAV fmt chunk",
      16,
      payload.byteLength,
    );
  }
  const view = viewOf(payload);
  const formatTag = view.getUint16(0, true);
  const channelsU16 = view.getUint16(2, true);
  const rawSr = view.getUint32(4, true);
  const byteRate = view.getUint32(8, true);
  const blockAlign = view.getUint16(12, true);
  const bitsPerSample = view.getUint16(14, true);

  const channels = validateChannelCount(channelsU16);
  const sampleRateHz = validateSampleRate(rawSr);

  let effectiveTag = formatTag;
  if (formatTag === FORMAT_EXTENSIBLE) {
    if (payload.byteLength < 40) {
      throw ContainerError.truncatedInput(
        "WAV WAVE_FORMAT_EXTENSIBLE fmt chunk",
        40,
        payload.byteLength,
      );
    }
    const cbSize = view.getUint16(16, true);
    if (cbSize < 22) {
      throw ContainerError.malformedChunk(
        "fmt ",
        `WAVE_FORMAT_EXTENSIBLE cbSize ${cbSize} < 22`,
      );
    }
    const subformat = payload.subarray(24, 40);
    if (bytesEqual(subformat, KSDATAFORMAT_SUBTYPE_PCM)) {
      effectiveTag = FORMAT_PCM;
    } else if (bytesEqual(subformat, KSDATAFORMAT_SUBTYPE_IEEE_FLOAT)) {
      effectiveTag = FORMAT_IEEE_FLOAT;
    } else {
      throw ContainerError.unsupportedFormat(
        "unsupported WAVE_FORMAT_EXTENSIBLE subformat GUID",
      );
    }
  }

  const sampleFormat = WAV_FMT_MAP.get(`${effectiveTag}:${bitsPerSample}`);
  if (sampleFormat === undefined) {
    throw ContainerError.unsupportedFormat(
      `unsupported WAV format_tag=${effectiveTag} bits_per_sample=${bitsPerSample}`,
    );
  }

  const expectedBlockAlign = channelsU16 * wavSampleFormatBytes(sampleFormat);
  if (blockAlign !== expectedBlockAlign) {
    throw ContainerError.malformedChunk(
      "fmt ",
      `invalid block_align ${blockAlign}, expected ${expectedBlockAlign}`,
    );
  }
  const expectedByteRate = sampleRateHz * expectedBlockAlign;
  if (byteRate !== expectedByteRate) {
    throw ContainerError.malformedChunk(
      "fmt ",
      `invalid byte_rate ${byteRate}, expected ${expectedByteRate}`,
    );
  }
  return { sampleFormat, channels, sampleRateHz, blockAlign };
}

function parseBext(payload: Uint8Array): BextMetadata {
  if (payload.byteLength < 602) {
    throw ContainerError.truncatedInput(
      "BWF bext chunk",
      602,
      payload.byteLength,
    );
  }
  const codingSlice = payload.subarray(602);
  if (codingSlice.byteLength > MAX_TEXT_BYTES) {
    throw ContainerError.limitExceeded(
      "MAX_TEXT_BYTES",
      codingSlice.byteLength,
      MAX_TEXT_BYTES,
    );
  }
  const description = decodeNulTrimmedText(
    "bext.description",
    payload.subarray(0, 256),
  );
  const originator = decodeNulTrimmedText(
    "bext.originator",
    payload.subarray(256, 288),
  );
  const originatorRef = decodeNulTrimmedText(
    "bext.originator_ref",
    payload.subarray(288, 320),
  );
  const originationDate = decodeNulTrimmedText(
    "bext.origination_date",
    payload.subarray(320, 330),
  );
  const originationTime = decodeNulTrimmedText(
    "bext.origination_time",
    payload.subarray(330, 338),
  );
  const view = viewOf(payload);
  const timeRefLo = BigInt(view.getUint32(338, true));
  const timeRefHi = BigInt(view.getUint32(342, true));
  const timeReference = (timeRefHi << 32n) | timeRefLo;
  const version = view.getUint16(346, true);
  const umid = new Uint8Array(payload.subarray(348, 412));
  const loudnessValue = view.getInt16(412, true);
  const loudnessRange = view.getInt16(414, true);
  const maxTruePeakLevel = view.getInt16(416, true);
  const maxMomentaryLoudness = view.getInt16(418, true);
  const maxShortTermLoudness = view.getInt16(420, true);
  const codingHistory = decodeNulTrimmedText("bext.coding_history", codingSlice);

  return new BextMetadata({
    description,
    originator,
    originatorRef,
    originationDate,
    originationTime,
    timeReference,
    version,
    umid,
    loudnessValue,
    loudnessRange,
    maxTruePeakLevel,
    maxMomentaryLoudness,
    maxShortTermLoudness,
    codingHistory,
  });
}

function parseCue(payload: Uint8Array, work: WorkBudget): CuePoint[] {
  if (payload.byteLength < 4) {
    throw ContainerError.truncatedInput(
      "WAV cue chunk",
      4,
      payload.byteLength,
    );
  }
  const view = viewOf(payload);
  const count = view.getUint32(0, true);
  validateLabelCount(0n, BigInt(count));
  const expected = 4 + count * 24;
  if (payload.byteLength !== expected) {
    throw ContainerError.malformedChunk(
      "cue ",
      `cue chunk length ${payload.byteLength} != expected ${expected}`,
    );
  }
  const cues: CuePoint[] = [];
  for (let i = 0; i < count; i++) {
    work.charge(1);
    const off = 4 + i * 24;
    const id = view.getUint32(off, true);
    const position = view.getUint32(off + 4, true);
    const dataChunkId = fourccFromBytes(payload, off + 8);
    const chunkStart = view.getUint32(off + 12, true);
    const blockStart = view.getUint32(off + 16, true);
    const sampleOffset = view.getUint32(off + 20, true);
    cues.push(
      new CuePoint({
        id,
        position,
        dataChunkId,
        chunkStart,
        blockStart,
        sampleOffset,
      }),
    );
  }
  return cues;
}

function parseListChunk(
  payload: Uint8Array,
  chunkCount: number,
  adtlLablCount: number,
  adtlNoteCount: number,
  work: WorkBudget,
  infoTags: Map<string, string>,
  adtlEntries: AdtlEntry[],
): readonly [number, number, number] {
  if (payload.byteLength < 4) {
    throw ContainerError.truncatedInput(
      "WAV LIST chunk",
      4,
      payload.byteLength,
    );
  }
  const listType = fourccFromBytes(payload, 0);
  const listLen = payload.byteLength;
  const view = viewOf(payload);
  let pos = 4;
  let curChunks = chunkCount;
  let curLabls = adtlLablCount;
  let curNotes = adtlNoteCount;

  while (pos < listLen) {
    work.charge(1);
    if (pos + 8 > listLen) {
      throw ContainerError.truncatedInput(
        "WAV LIST subchunk header",
        pos + 8,
        listLen,
      );
    }
    const subId = fourccFromBytes(payload, pos);
    if (listType !== "adtl" || (subId !== "labl" && subId !== "note")) {
      curChunks = Number(validateChunkBudget(BigInt(curChunks), 1n).chunks);
    }
    const subSize = view.getUint32(pos + 4, true);
    const [subEndU64, nextPosU64] = checkedRiffChunkEnd(
      BigInt(pos),
      BigInt(subSize),
      BigInt(listLen),
    );
    const subEnd = Number(subEndU64);
    const nextPos = Number(nextPosU64);
    const subPayload = payload.subarray(pos + 8, subEnd);

    if (listType === "INFO") {
      const value = decodeNulTrimmedText("LIST/INFO tag", subPayload);
      infoTags.set(subId, value);
    } else if (listType === "adtl" && (subId === "labl" || subId === "note")) {
      if (subPayload.byteLength < 4) {
        throw ContainerError.truncatedInput(
          "LIST/adtl cue text",
          4,
          subPayload.byteLength,
        );
      }
      if (subId === "note") {
        curNotes = Number(validateLabelCount(BigInt(curNotes), 1n).count);
      } else {
        curLabls = Number(validateLabelCount(BigInt(curLabls), 1n).count);
      }
      const cueId = viewOf(subPayload).getUint32(0, true);
      const text = decodeNulTrimmedText("LIST/adtl text", subPayload.subarray(4));
      adtlEntries.push({
        cueId,
        isNote: subId === "note",
        text,
      });
    }

    if (nextPos <= pos) {
      throw ContainerError.malformedChunk(
        latin1FourccSafe(payload, pos),
        "zero-progress LIST subchunk",
      );
    }
    pos = nextPos;
  }

  return [curChunks, curLabls, curNotes];
}

/**
 * Parse a `RIFF`/`RF64` + `WAVE` byte buffer into a validated frozen `WavFile`.
 */
export function parseWavRf64(data: Uint8Array, budget?: WorkBudget): WavFile {
  const bytes = validateBytesInput(data, "WAV container");
  const work = resolveWorkBudget(budget);
  validateContainerBytes(BigInt(bytes.byteLength));
  if (bytes.byteLength < 12) {
    throw ContainerError.truncatedInput("WAV header", 12, bytes.byteLength);
  }

  const magic = fourccFromBytes(bytes, 0);
  let variant: RiffVariant;
  if (magic === RIFF_MAGIC) {
    variant = RiffVariant.RIFF;
  } else if (magic === RF64_MAGIC) {
    variant = RiffVariant.RF64;
  } else {
    throw ContainerError.invalidMagic("RIFF/RF64", bytes.subarray(0, 4));
  }

  const formType = fourccFromBytes(bytes, 8);
  if (formType !== WAVE_TYPE) {
    throw ContainerError.invalidMagic(WAVE_TYPE, bytes.subarray(8, 12));
  }

  const view = viewOf(bytes);
  const headerSize = view.getUint32(4, true);
  let containerLen: number;
  if (variant === RiffVariant.RIFF) {
    if (headerSize < 4) {
      throw ContainerError.malformedChunk(
        "RIFF",
        `RIFF size ${headerSize} < 4`,
      );
    }
    const total = headerSize + 8;
    if (total > bytes.byteLength) {
      throw ContainerError.truncatedInput(
        "RIFF container",
        total,
        bytes.byteLength,
      );
    }
    containerLen = total;
  } else {
    if (headerSize !== U32_MAX) {
      throw ContainerError.malformedChunk(
        "RF64",
        `RF64 header size must be 0xFFFF_FFFF, got 0x${headerSize.toString(16)}`,
      );
    }
    containerLen = bytes.byteLength;
  }

  let chunkCount = 0;
  let adtlLablCount = 0;
  let adtlNoteCount = 0;
  let offset = 12;
  let ds64: Ds64Table | null = null;
  const ds64SizeMap = new Map<string, bigint>();
  let fmt: FmtInfo | null = null;
  let bext: BextMetadata | null = null;
  let cues: CuePoint[] | null = null;
  const infoTags = new Map<string, string>();
  const adtlEntries: AdtlEntry[] = [];
  let dataStart = -1;
  let dataLen = 0;
  let firstChunk = true;

  while (offset < containerLen) {
    work.charge(1);
    chunkCount = Number(validateChunkBudget(BigInt(chunkCount), 1n).chunks);
    if (offset + 8 > bytes.byteLength) {
      throw ContainerError.truncatedInput(
        "WAV chunk header",
        offset + 8,
        bytes.byteLength,
      );
    }
    const cid = fourccFromBytes(bytes, offset);
    const rawSize = view.getUint32(offset + 4, true);

    if (variant === RiffVariant.RF64 && firstChunk && cid !== "ds64") {
      throw ContainerError.malformedChunk(
        latin1FourccSafe(bytes, offset),
        "RF64 requires ds64 as the first chunk after WAVE",
      );
    }
    firstChunk = false;

    let payloadSizeU64: bigint;
    if (rawSize === U32_MAX) {
      if (variant !== RiffVariant.RF64) {
        throw ContainerError.malformedChunk(
          latin1FourccSafe(bytes, offset),
          "0xFFFF_FFFF chunk size sentinel is only valid in RF64",
        );
      }
      if (ds64 === null) {
        throw ContainerError.malformedChunk(
          latin1FourccSafe(bytes, offset),
          "0xFFFF_FFFF chunk encountered before ds64",
        );
      }
      if (cid === "data") {
        payloadSizeU64 = ds64.dataSize64;
      } else {
        const mapped = ds64SizeMap.get(cid);
        if (mapped === undefined) {
          throw ContainerError.malformedChunk(
            latin1FourccSafe(bytes, offset),
            "chunk missing from ds64 size table",
          );
        }
        payloadSizeU64 = mapped;
      }
    } else {
      payloadSizeU64 = BigInt(rawSize);
    }

    const [payloadEndU64, nextOffU64] = checkedRiffChunkEnd(
      BigInt(offset),
      payloadSizeU64,
      BigInt(containerLen),
    );
    const payloadEnd = Number(payloadEndU64);
    const nextOff = Number(nextOffU64);
    const payloadStart = offset + 8;
    const payload = bytes.subarray(payloadStart, payloadEnd);

    if (cid === "ds64") {
      if (ds64 !== null) {
        throw ContainerError.duplicateChunk(cid);
      }
      const table = parseDs64(payload);
      for (let i = 0; i < table.entries.length; i++) {
        ds64SizeMap.set(table.entries[i].chunkId, table.entries[i].chunkSize);
      }
      if (variant === RiffVariant.RF64) {
        if (table.riffSize64 > U64_MAX - 8n) {
          throw ContainerError.arithmeticOverflow("ds64 riff_size_64");
        }
        const declared = table.riffSize64 + 8n;
        if (declared > BigInt(bytes.byteLength)) {
          const needed =
            declared > BigInt(Number.MAX_SAFE_INTEGER)
              ? Number.MAX_SAFE_INTEGER
              : Number(declared);
          throw ContainerError.truncatedInput(
            "RF64 ds64 declared container",
            needed,
            bytes.byteLength,
          );
        }
        if (declared < BigInt(payloadEnd)) {
          throw ContainerError.malformedChunk(
            "ds64",
            "ds64 riff_size_64 smaller than ds64 chunk itself",
          );
        }
        containerLen = Number(declared);
      }
      ds64 = table;
    } else if (cid === "fmt ") {
      if (fmt !== null) {
        throw ContainerError.duplicateChunk(cid);
      }
      fmt = parseFmt(payload);
    } else if (cid === "bext") {
      if (bext !== null) {
        throw ContainerError.duplicateChunk(cid);
      }
      bext = parseBext(payload);
    } else if (cid === "cue ") {
      if (cues !== null) {
        throw ContainerError.duplicateChunk(cid);
      }
      cues = parseCue(payload, work);
    } else if (cid === "LIST") {
      [chunkCount, adtlLablCount, adtlNoteCount] = parseListChunk(
        payload,
        chunkCount,
        adtlLablCount,
        adtlNoteCount,
        work,
        infoTags,
        adtlEntries,
      );
    } else if (cid === "data") {
      if (dataStart >= 0) {
        throw ContainerError.duplicateChunk(cid);
      }
      dataStart = payloadStart;
      dataLen = payload.byteLength;
    }

    if (nextOff <= offset) {
      throw ContainerError.malformedChunk(
        latin1FourccSafe(bytes, offset),
        "zero-progress WAV chunk",
      );
    }
    offset = nextOff;
  }

  if (variant === RiffVariant.RF64 && ds64 === null) {
    throw ContainerError.malformedChunk("RF64", "missing required ds64 chunk");
  }
  if (fmt === null) {
    throw ContainerError.malformedChunk("WAVE", "missing required fmt chunk");
  }
  if (dataStart < 0) {
    throw ContainerError.malformedChunk("WAVE", "missing required data chunk");
  }

  if (dataLen % fmt.blockAlign !== 0) {
    throw ContainerError.malformedChunk(
      "data",
      `data chunk size ${dataLen} is not a multiple of block_align ${fmt.blockAlign}`,
    );
  }
  const frameCount = dataLen / fmt.blockAlign;
  if (frameCount > MAX_FRAMES) {
    throw ContainerError.limitExceeded("MAX_FRAMES", frameCount, MAX_FRAMES);
  }
  validateAudioFrameBytes(
    BigInt(frameCount),
    BigInt(fmt.channels),
    BigInt(wavSampleFormatBytes(fmt.sampleFormat)),
  );

  if (ds64 !== null) {
    if (ds64.dataSize64 !== BigInt(dataLen)) {
      throw ContainerError.malformedChunk(
        "ds64",
        `ds64 data_size_64 (${ds64.dataSize64}) != data (${dataLen})`,
      );
    }
    if (ds64.sampleCount64 !== BigInt(frameCount)) {
      throw ContainerError.malformedChunk(
        "ds64",
        `ds64 sample_count_64 (${ds64.sampleCount64}) != ${frameCount}`,
      );
    }
  }

  work.charge(frameCount * fmt.channels + 1);
  const dataBytes = bytes.subarray(dataStart, dataStart + dataLen);
  const samples = decodeWavSamples(
    fmt.sampleFormat,
    fmt.channels,
    frameCount,
    dataBytes,
  );

  const finalCues = cues !== null ? cues.slice() : [];
  if (adtlEntries.length > 0 && finalCues.length > 0) {
    const cueIndex = new Map<number, number>();
    for (let i = 0; i < finalCues.length; i++) {
      if (!cueIndex.has(finalCues[i].id)) {
        cueIndex.set(finalCues[i].id, i);
      }
    }
    for (let i = 0; i < adtlEntries.length; i++) {
      const entry = adtlEntries[i];
      const idx = cueIndex.get(entry.cueId);
      if (idx !== undefined) {
        const c = finalCues[idx];
        finalCues[idx] = new CuePoint({
          id: c.id,
          position: c.position,
          dataChunkId: c.dataChunkId,
          chunkStart: c.chunkStart,
          blockStart: c.blockStart,
          sampleOffset: c.sampleOffset,
          label: entry.isNote ? c.label : entry.text,
          note: entry.isNote ? entry.text : c.note,
        });
      }
    }
  }

  return new WavFile({
    variant,
    sampleFormat: fmt.sampleFormat,
    sampleRateHz: fmt.sampleRateHz,
    samples,
    ds64,
    bext,
    cues: finalCues,
    infoTags,
  });
}

function decodeWavSamples(
  fmt: WavSampleFormat,
  channels: number,
  frameCount: number,
  dataBytes: Uint8Array,
): AudioSamples {
  const view = viewOf(dataBytes);
  if (
    fmt === WavSampleFormat.PCM16 ||
    fmt === WavSampleFormat.PCM24 ||
    fmt === WavSampleFormat.PCM32
  ) {
    const chs: Int32Array[] = [];
    for (let c = 0; c < channels; c++) chs.push(new Int32Array(frameCount));
    let pos = 0;
    if (fmt === WavSampleFormat.PCM16) {
      for (let f = 0; f < frameCount; f++) {
        for (let c = 0; c < channels; c++) {
          chs[c][f] = view.getInt16(pos, true);
          pos += 2;
        }
      }
    } else if (fmt === WavSampleFormat.PCM24) {
      for (let f = 0; f < frameCount; f++) {
        for (let c = 0; c < channels; c++) {
          const b0 = dataBytes[pos];
          const b1 = dataBytes[pos + 1];
          const b2 = dataBytes[pos + 2];
          chs[c][f] = ((b2 << 24) >> 8) | (b1 << 8) | b0;
          pos += 3;
        }
      }
    } else {
      for (let f = 0; f < frameCount; f++) {
        for (let c = 0; c < channels; c++) {
          chs[c][f] = view.getInt32(pos, true);
          pos += 4;
        }
      }
    }
    return AudioSamples.intPcm(wavSampleFormatBits(fmt), chs);
  }

  const fchs: Float64Array[] = [];
  for (let c = 0; c < channels; c++) fchs.push(new Float64Array(frameCount));
  let pos = 0;
  if (fmt === WavSampleFormat.IEEE_FLOAT32) {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        fchs[c][f] = validateFiniteF32(view.getFloat32(pos, true));
        pos += 4;
      }
    }
    return AudioSamples.float32(fchs);
  }
  for (let f = 0; f < frameCount; f++) {
    for (let c = 0; c < channels; c++) {
      fchs[c][f] = validateFiniteF64(view.getFloat64(pos, true));
      pos += 8;
    }
  }
  return AudioSamples.float64(fchs);
}

function pushRiffChunk(out: number[], cid: string, payload: Uint8Array): void {
  if (payload.byteLength > U32_MAX) {
    throw ContainerError.arithmeticOverflow("WAV chunk size");
  }
  out.push(
    cid.charCodeAt(0),
    cid.charCodeAt(1),
    cid.charCodeAt(2),
    cid.charCodeAt(3),
    payload.byteLength & 0xff,
    (payload.byteLength >>> 8) & 0xff,
    (payload.byteLength >>> 16) & 0xff,
    (payload.byteLength >>> 24) & 0xff,
  );
  for (let i = 0; i < payload.byteLength; i++) {
    out.push(payload[i]);
  }
  if ((payload.byteLength & 1) === 1) {
    out.push(0);
  }
}

function writeFixedAscii(
  dst: Uint8Array,
  offset: number,
  text: string,
  width: number,
  fieldName: string,
): void {
  const raw = utf8EncodeClean(fieldName, text);
  if (raw.byteLength > width) {
    throw ContainerError.limitExceeded(fieldName, raw.byteLength, width);
  }
  dst.set(raw, offset);
}

function validateWavSampleMatch(
  fmt: WavSampleFormat,
  samples: AudioSamples,
): void {
  const ok =
    (fmt === WavSampleFormat.PCM16 &&
      samples.kind === "int" &&
      samples.bitsPerSample === 16) ||
    (fmt === WavSampleFormat.PCM24 &&
      samples.kind === "int" &&
      samples.bitsPerSample === 24) ||
    (fmt === WavSampleFormat.PCM32 &&
      samples.kind === "int" &&
      samples.bitsPerSample === 32) ||
    (fmt === WavSampleFormat.IEEE_FLOAT32 && samples.kind === "float32") ||
    (fmt === WavSampleFormat.IEEE_FLOAT64 && samples.kind === "float64");
  if (!ok) {
    throw ContainerError.invalidParameter(
      "samples",
      "AudioSamples variant does not match WavSampleFormat",
    );
  }
}

/** Encode a `WavFile` into canonical `RIFF/WAVE` or `RF64/WAVE` bytes. */
export function encodeWavRf64(file: WavFile, budget?: WorkBudget): Uint8Array {
  if (!(file instanceof WavFile) || !validWavFiles.has(file)) {
    throw ContainerError.invalidParameter(
      "file",
      `expected WavFile, got ${safeFormatValue(file)}`,
    );
  }
  const work = resolveWorkBudget(budget);
  const variant = assertRiffVariant(file.variant);
  const sampleFormat = assertWavSampleFormat(file.sampleFormat);
  const sr = validateSampleRate(file.sampleRateHz);
  const samples = assertAudioSamples(file.samples);
  const [channels, frameCount] = samples.dimensions();
  const bps = wavSampleFormatBytes(sampleFormat);

  validateWavSampleMatch(sampleFormat, samples);
  const dataBytesU64 = validateAudioFrameBytes(
    BigInt(frameCount),
    BigInt(channels),
    BigInt(bps),
  ).bytes;
  const dataLen = checkedAllocLen(Number(dataBytesU64), "WAV data payload");
  work.charge(frameCount * channels + 1);

  const body: number[] = [
    WAVE_TYPE.charCodeAt(0),
    WAVE_TYPE.charCodeAt(1),
    WAVE_TYPE.charCodeAt(2),
    WAVE_TYPE.charCodeAt(3),
  ];
  let chunkCount = 0;
  let ds64PayloadOffset = -1;

  if (variant === RiffVariant.RF64) {
    chunkCount = Number(validateChunkBudget(BigInt(chunkCount), 1n).chunks);
    body.push(
      0x64, 0x73, 0x36, 0x34, // ds64
      28, 0, 0, 0,
    );
    ds64PayloadOffset = body.length;
    for (let i = 0; i < 28; i++) body.push(0);
  }

  chunkCount = Number(validateChunkBudget(BigInt(chunkCount), 1n).chunks);
  const blockAlign = channels * bps;
  const byteRate = sr * blockAlign;
  const fmtPayload = new Uint8Array(16);
  const fmtView = viewOf(fmtPayload);
  fmtView.setUint16(0, wavSampleFormatTag(sampleFormat), true);
  fmtView.setUint16(2, channels, true);
  fmtView.setUint32(4, sr, true);
  fmtView.setUint32(8, byteRate, true);
  fmtView.setUint16(12, blockAlign, true);
  fmtView.setUint16(14, wavSampleFormatBits(sampleFormat), true);
  pushRiffChunk(body, "fmt ", fmtPayload);

  if (file.bext !== null) {
    const b = file.bext;
    chunkCount = Number(validateChunkBudget(BigInt(chunkCount), 1n).chunks);
    const codingBytes = utf8EncodeClean("bext.coding_history", b.codingHistory);
    const hasCoding = codingBytes.byteLength > 0;
    const bextPayload = new Uint8Array(602 + (hasCoding ? codingBytes.byteLength + 1 : 0));
    writeFixedAscii(bextPayload, 0, b.description, 256, "bext.description");
    writeFixedAscii(bextPayload, 256, b.originator, 32, "bext.originator");
    writeFixedAscii(bextPayload, 288, b.originatorRef, 32, "bext.originator_ref");
    writeFixedAscii(bextPayload, 320, b.originationDate, 10, "bext.origination_date");
    writeFixedAscii(bextPayload, 330, b.originationTime, 8, "bext.origination_time");
    const bv = viewOf(bextPayload);
    bv.setUint32(338, Number(b.timeReference & 0xffff_ffffn), true);
    bv.setUint32(342, Number((b.timeReference >> 32n) & 0xffff_ffffn), true);
    bv.setUint16(346, b.version, true);
    bextPayload.set(b.umid, 348);
    bv.setInt16(412, b.loudnessValue, true);
    bv.setInt16(414, b.loudnessRange, true);
    bv.setInt16(416, b.maxTruePeakLevel, true);
    bv.setInt16(418, b.maxMomentaryLoudness, true);
    bv.setInt16(420, b.maxShortTermLoudness, true);
    if (hasCoding) {
      bextPayload.set(codingBytes, 602);
    }
    pushRiffChunk(body, "bext", bextPayload);
  }

  const tagsMap = file.infoTags;
  if (tagsMap.size > 0) {
    chunkCount = Number(validateChunkBudget(BigInt(chunkCount), 1n).chunks);
    chunkCount = Number(
      validateChunkBudget(BigInt(chunkCount), BigInt(tagsMap.size)).chunks,
    );
    const listBuf: number[] = [0x49, 0x4e, 0x46, 0x4f]; // INFO
    for (const [k, v] of tagsMap.entries()) {
      const id = validateFourcc("LIST/INFO id", k);
      const valBytes = utf8EncodeClean("LIST/INFO tag", v);
      const subPayload = new Uint8Array(valBytes.byteLength + 1);
      subPayload.set(valBytes, 0);
      pushRiffChunk(listBuf, id, subPayload);
    }
    pushRiffChunk(body, "LIST", new Uint8Array(listBuf));
  }

  const cuesList = file.cues;
  if (cuesList.length > 0) {
    chunkCount = Number(validateChunkBudget(BigInt(chunkCount), 1n).chunks);
    validateLabelCount(0n, BigInt(cuesList.length));
    const cuePayload = new Uint8Array(4 + cuesList.length * 24);
    const cueView = viewOf(cuePayload);
    cueView.setUint32(0, cuesList.length, true);
    const adtlBuf: number[] = [0x61, 0x64, 0x74, 0x6c]; // adtl
    let hasAdtl = false;
    let adtlLabls = 0;
    let adtlNotes = 0;

    for (let i = 0; i < cuesList.length; i++) {
      const c = cuesList[i];
      const off = 4 + i * 24;
      cueView.setUint32(off, c.id, true);
      cueView.setUint32(off + 4, c.position, true);
      writeFourcc(cuePayload, off + 8, c.dataChunkId);
      cueView.setUint32(off + 12, c.chunkStart, true);
      cueView.setUint32(off + 16, c.blockStart, true);
      cueView.setUint32(off + 20, c.sampleOffset, true);

      if (c.label !== null) {
        adtlLabls = Number(validateLabelCount(BigInt(adtlLabls), 1n).count);
        const lb = utf8EncodeClean("LIST/adtl/labl", c.label);
        const p = new Uint8Array(4 + lb.byteLength + 1);
        viewOf(p).setUint32(0, c.id, true);
        p.set(lb, 4);
        pushRiffChunk(adtlBuf, "labl", p);
        hasAdtl = true;
      }
      if (c.note !== null) {
        adtlNotes = Number(validateLabelCount(BigInt(adtlNotes), 1n).count);
        const nb = utf8EncodeClean("LIST/adtl/note", c.note);
        const p = new Uint8Array(4 + nb.byteLength + 1);
        viewOf(p).setUint32(0, c.id, true);
        p.set(nb, 4);
        pushRiffChunk(adtlBuf, "note", p);
        hasAdtl = true;
      }
    }
    pushRiffChunk(body, "cue ", cuePayload);
    if (hasAdtl) {
      chunkCount = Number(validateChunkBudget(BigInt(chunkCount), 1n).chunks);
      pushRiffChunk(body, "LIST", new Uint8Array(adtlBuf));
    }
  }

  validateChunkBudget(BigInt(chunkCount), 1n);
  const dataPad = (dataLen & 1) === 1 ? 1 : 0;
  const totalBytes = 8 + body.length + 8 + dataLen + dataPad;
  validateContainerBytes(BigInt(totalBytes));

  const out = new Uint8Array(totalBytes);
  const outView = viewOf(out);
  const bodyTotalLen = totalBytes - 8;

  if (variant === RiffVariant.RIFF) {
    writeFourcc(out, 0, RIFF_MAGIC);
    outView.setUint32(4, bodyTotalLen, true);
  } else {
    writeFourcc(out, 0, RF64_MAGIC);
    outView.setUint32(4, U32_MAX, true);
  }
  out.set(body, 8);

  if (ds64PayloadOffset >= 0) {
    const absOff = 8 + ds64PayloadOffset;
    outView.setBigUint64(absOff, BigInt(bodyTotalLen), true);
    outView.setBigUint64(absOff + 8, dataBytesU64, true);
    outView.setBigUint64(absOff + 16, BigInt(frameCount), true);
    outView.setUint32(absOff + 24, 0, true);
  }

  const dataHeaderOff = 8 + body.length;
  writeFourcc(out, dataHeaderOff, "data");
  outView.setUint32(
    dataHeaderOff + 4,
    variant === RiffVariant.RF64 ? U32_MAX : dataLen,
    true,
  );

  encodeWavSamples(
    out,
    dataHeaderOff + 8,
    sampleFormat,
    samples,
    channels,
    frameCount,
  );
  return out;
}

function encodeWavSamples(
  out: Uint8Array,
  startPos: number,
  fmt: WavSampleFormat,
  samples: AudioSamples,
  channels: number,
  frameCount: number,
): void {
  const chs = getAudioSamplesInternal(samples);
  const view = viewOf(out);
  let pos = startPos;

  if (fmt === WavSampleFormat.PCM16) {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        view.setInt16(pos, chs[c][f], true);
        pos += 2;
      }
    }
  } else if (fmt === WavSampleFormat.PCM24) {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        const v = chs[c][f];
        out[pos] = v & 0xff;
        out[pos + 1] = (v >> 8) & 0xff;
        out[pos + 2] = (v >> 16) & 0xff;
        pos += 3;
      }
    }
  } else if (fmt === WavSampleFormat.PCM32) {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        view.setInt32(pos, chs[c][f], true);
        pos += 4;
      }
    }
  } else if (fmt === WavSampleFormat.IEEE_FLOAT32) {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        view.setFloat32(pos, validateFiniteF32(chs[c][f]), true);
        pos += 4;
      }
    }
  } else {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        view.setFloat64(pos, validateFiniteF64(chs[c][f]), true);
        pos += 8;
      }
    }
  }
}
