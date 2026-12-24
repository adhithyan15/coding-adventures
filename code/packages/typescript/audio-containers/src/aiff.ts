/**
 * AIFF / AIFC (`FORM`) container parser and encoder (`AUD06`).
 *
 * Supports:
 * - Standard big-endian `AIFF` PCM (`8`, `16`, `24`, `32`-bit)
 * - Extended `AIFC`: `NONE` (big-endian PCM), `sowt` (little-endian PCM),
 *   `fl32`/`FL32` (big-endian float32), `fl64`/`FL64` (big-endian float64)
 * - Chunks: `COMM`, `SSND` (`offset`, `block_size`), `MARK` markers
 *   (`<= MAX_LABELS`), `NAME`, and `AUTH`
 * - Overflow-proof 80-bit IEEE 754 extended-precision float sample-rate codecs
 *   (`decodeExtended80`, `encodeExtended80`) using `BigInt` integer bit fields
 *   so no 32-bit JS shift overflow can occur.
 */

import {
  fourccFromBytes,
  latin1FourccSafe,
  viewOf,
  writeFourcc,
} from "./_internal.js";
import {
  AudioSamples,
  ContainerError,
  MAX_FRAMES,
  MAX_LABELS,
  MAX_TEXT_BYTES,
  U32_MAX,
  WorkBudget,
  assertAudioSamples,
  assertPlainRecord,
  checkedAllocLen,
  copyDenseArray,
  getAudioSamplesInternal,
  isRealUint8Array,
  readOwnProp,
  resolveWorkBudget,
  safeFormatValue,
  utf8DecodeStrict,
  utf8EncodeClean,
  validateBytesInput,
  validateChannelCount,
  validateCleanText,
  validateFiniteF32,
  validateFiniteF64,
  validateSampleRate,
  validateSignedSafeInt,
} from "./error.js";
import {
  checkedRiffChunkEnd,
  validateAudioFrameBytes,
  validateChunkBudget,
  validateContainerBytes,
  validateLabelCount,
} from "./warrant_ops.js";

const FORM_MAGIC = "FORM";
const FORM_AIFF = "AIFF";
const FORM_AIFC = "AIFC";

/** AIFF container variant (`FORM` form type). */
export enum AiffVariant {
  AIFF = "AIFF",
  AIFC = "AIFC",
}

/** Supported `AIFC` / `AIFF` compression encodings. */
export enum AiffCompression {
  NONE = "NONE",
  SOWT = "sowt",
  FL32 = "fl32",
  FL64 = "fl64",
}

const AIFC_COMPRESSION_NAMES = new Map<AiffCompression, Uint8Array>([
  [AiffCompression.NONE, new TextEncoder().encode("not compressed")],
  [AiffCompression.SOWT, new TextEncoder().encode("little-endian")],
  [AiffCompression.FL32, new TextEncoder().encode("32-bit float")],
  [AiffCompression.FL64, new TextEncoder().encode("64-bit float")],
]);

function assertAiffVariant(variant: unknown): AiffVariant {
  if (variant !== AiffVariant.AIFF && variant !== AiffVariant.AIFC) {
    throw ContainerError.invalidParameter(
      "variant",
      `expected AiffVariant, got ${safeFormatValue(variant)}`,
    );
  }
  return variant;
}

function assertAiffCompression(compression: unknown): AiffCompression {
  if (
    compression !== AiffCompression.NONE &&
    compression !== AiffCompression.SOWT &&
    compression !== AiffCompression.FL32 &&
    compression !== AiffCompression.FL64
  ) {
    throw ContainerError.invalidParameter(
      "compression",
      `expected AiffCompression, got ${safeFormatValue(compression)}`,
    );
  }
  return compression;
}

const validAiffMarkers = new WeakSet<AiffMarker>();
const validAiffFiles = new WeakSet<AiffFile>();

/** Immutable AIFF `MARK` marker entry. */
export class AiffMarker {
  readonly id: number;
  readonly position: number;
  readonly name: string;

  constructor(id: number, position: number, name: string) {
    const mid = validateSignedSafeInt("id", id);
    if (mid < 0 || mid > 0xffff) {
      throw ContainerError.invalidParameter("id", "marker id out of u16");
    }
    const pos = validateSignedSafeInt("position", position);
    if (pos < 0 || pos > U32_MAX) {
      throw ContainerError.invalidParameter("position", "marker position out of u32");
    }
    const nameBytes = utf8EncodeClean("AIFF MARK marker name", name);
    if (nameBytes.byteLength > 255) {
      throw ContainerError.limitExceeded(
        "AIFF_PASCAL_STRING",
        nameBytes.byteLength,
        255,
      );
    }
    this.id = mid;
    this.position = pos;
    this.name = name;
    validAiffMarkers.add(this);
    Object.freeze(this);
  }
}

/** Construction options for `AiffFile`. */
export interface AiffFileOptions {
  readonly variant: AiffVariant;
  readonly compression: AiffCompression;
  readonly sampleRateHz: number;
  readonly samples: AudioSamples;
  readonly name?: string | null;
  readonly author?: string | null;
  readonly markers?: readonly AiffMarker[];
}

/** Decoded or encodable immutable AIFF / AIFC container. */
export class AiffFile {
  readonly variant: AiffVariant;
  readonly compression: AiffCompression;
  readonly sampleRateHz: number;
  readonly samples: AudioSamples;
  readonly name: string | null;
  readonly author: string | null;
  readonly markers: readonly AiffMarker[];

  constructor(options: AiffFileOptions) {
    const rec = assertPlainRecord(options, "AiffFileOptions");
    const rawVariant = readOwnProp(rec, "variant");
    const rawCompression = readOwnProp(rec, "compression");
    const rawSr = readOwnProp(rec, "sampleRateHz");
    const rawSamples = readOwnProp(rec, "samples");
    const rawName = readOwnProp(rec, "name");
    const rawAuthor = readOwnProp(rec, "author");
    const rawMarkers = readOwnProp(rec, "markers");

    const variant = assertAiffVariant(rawVariant);
    const compression = assertAiffCompression(rawCompression);
    const sampleRateHz = validateSampleRate(rawSr);
    const samples = assertAudioSamples(rawSamples);

    let name: string | null = null;
    if (rawName !== undefined && rawName !== null) {
      const cleaned = validateCleanText("AIFF name", rawName);
      const nb = utf8EncodeClean("AIFF name", cleaned);
      if (nb.byteLength > MAX_TEXT_BYTES) {
        throw ContainerError.limitExceeded(
          "MAX_TEXT_BYTES",
          nb.byteLength,
          MAX_TEXT_BYTES,
        );
      }
      name = cleaned;
    }

    let author: string | null = null;
    if (rawAuthor !== undefined && rawAuthor !== null) {
      const cleaned = validateCleanText("AIFF author", rawAuthor);
      const ab = utf8EncodeClean("AIFF author", cleaned);
      if (ab.byteLength > MAX_TEXT_BYTES) {
        throw ContainerError.limitExceeded(
          "MAX_TEXT_BYTES",
          ab.byteLength,
          MAX_TEXT_BYTES,
        );
      }
      author = cleaned;
    }

    const markersList: AiffMarker[] = [];
    if (rawMarkers !== undefined) {
      const dense = copyDenseArray(rawMarkers, "markers", MAX_LABELS, "MAX_LABELS");
      for (let i = 0; i < dense.length; i++) {
        const m = dense[i];
        if (!(m instanceof AiffMarker) || !validAiffMarkers.has(m)) {
          throw ContainerError.invalidParameter(
            "markers",
            `expected AiffMarker, got ${safeFormatValue(m)}`,
          );
        }
        markersList.push(m);
      }
    }

    this.variant = variant;
    this.compression = compression;
    this.sampleRateHz = sampleRateHz;
    this.samples = samples;
    this.name = name;
    this.author = author;
    this.markers = Object.freeze(markersList);
    validAiffFiles.add(this);
    Object.freeze(this);
  }
}

/**
 * Safely decode an 80-bit IEEE 754 big-endian extended float sample rate using
 * `BigInt` 64-bit integer bit-field operations (zero JS 32-bit shift overflow).
 *
 * Rejects negative sign, `NaN`, `±Inf`, zero, subnormals, unnormalized
 * mantissas (integer bit 63 == 0), fractional rates, and out-of-range rates.
 */
export function decodeExtended80(raw: Uint8Array): number {
  if (!isRealUint8Array(raw)) {
    throw ContainerError.invalidParameter(
      "sample_rate",
      `expected 10-byte Uint8Array, got ${safeFormatValue(raw)}`,
    );
  }
  if (raw.byteLength !== 10) {
    throw ContainerError.invalidParameter(
      "sample_rate",
      `expected 10 bytes, got ${raw.byteLength}`,
    );
  }
  const clean = new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength);
  const sign = (clean[0] >> 7) & 1;
  if (sign !== 0) {
    throw ContainerError.invalidParameter(
      "sample_rate",
      "80-bit extended sample rate cannot be negative",
    );
  }
  const exp = ((clean[0] & 0x7f) << 8) | clean[1];
  const view = viewOf(clean);
  const mant = view.getBigUint64(2, false);

  if (exp === 0x7fff) {
    throw ContainerError.invalidParameter(
      "sample_rate",
      "80-bit extended sample rate is NaN or Inf",
    );
  }
  if (exp === 0) {
    throw ContainerError.invalidParameter(
      "sample_rate",
      "80-bit extended sample rate is zero or subnormal",
    );
  }
  if ((mant >> 63n) === 0n) {
    throw ContainerError.invalidParameter(
      "sample_rate",
      "80-bit extended sample rate has unnormalized mantissa",
    );
  }

  const unbiasedExp = exp - 16_383;
  if (unbiasedExp < 12 || unbiasedExp > 18) {
    throw ContainerError.invalidParameter(
      "sample_rate",
      `80-bit extended exponent ${unbiasedExp} out of [12, 18]`,
    );
  }
  const shift = BigInt(63 - unbiasedExp); // strictly in 45n..=51n
  const intPart = Number(mant >> shift);
  const fracMask = (1n << shift) - 1n;
  if ((mant & fracMask) !== 0n) {
    throw ContainerError.invalidParameter(
      "sample_rate",
      "80-bit extended sample rate must be an exact integer Hz value",
    );
  }
  return validateSampleRate(intPart);
}

/**
 * Encode validated sample rate `[8000, 384000]` to 10-byte 80-bit IEEE 754
 * big-endian extended float using `BigInt` bit shifts (zero shift overflow).
 */
export function encodeExtended80(sampleRateHz: number): Uint8Array {
  const rate = validateSampleRate(sampleRateHz);
  let tmp = rate;
  let bitLength = 0;
  while (tmp > 0) {
    bitLength++;
    tmp >>>= 1;
  }
  const unbiasedExp = bitLength - 1;
  const lz = BigInt(63 - unbiasedExp);
  const exp = 16_383 + unbiasedExp;
  const mant = BigInt(rate) << lz;

  const out = new Uint8Array(10);
  const view = viewOf(out);
  view.setUint16(0, exp & 0x7fff, false);
  view.setBigUint64(2, mant, false);
  return out;
}

interface CommInfo {
  readonly channels: number;
  readonly numFrames: number;
  readonly sampleSize: number;
  readonly sampleRateHz: number;
  readonly compression: AiffCompression;
}

function parseComm(variant: AiffVariant, payload: Uint8Array): CommInfo {
  const minLen = variant === AiffVariant.AIFF ? 18 : 22;
  if (payload.byteLength < minLen) {
    throw ContainerError.truncatedInput(
      "AIFF COMM chunk",
      minLen,
      payload.byteLength,
    );
  }
  if (variant === AiffVariant.AIFF && payload.byteLength !== 18) {
    throw ContainerError.malformedChunk(
      "COMM",
      `AIFF COMM chunk must be 18 bytes, got ${payload.byteLength}`,
    );
  }

  const view = viewOf(payload);
  const rawCh = view.getInt16(0, false);
  const numFrames = view.getUint32(2, false);
  const rawBits = view.getInt16(6, false);

  if (rawCh <= 0) {
    throw ContainerError.invalidParameter(
      "channels",
      `AIFF COMM channels must be >= 1, got ${rawCh}`,
    );
  }
  const channels = validateChannelCount(rawCh);
  if (numFrames > MAX_FRAMES) {
    throw ContainerError.limitExceeded("MAX_FRAMES", numFrames, MAX_FRAMES);
  }
  if (rawBits <= 0) {
    throw ContainerError.invalidParameter(
      "sample_size",
      `AIFF COMM sample_size must be > 0, got ${rawBits}`,
    );
  }
  const sampleSize = rawBits;
  const sampleRateHz = decodeExtended80(payload.subarray(8, 18));

  let compression: AiffCompression;
  if (variant === AiffVariant.AIFF) {
    if (
      sampleSize !== 8 &&
      sampleSize !== 16 &&
      sampleSize !== 24 &&
      sampleSize !== 32
    ) {
      throw ContainerError.unsupportedFormat(
        `unsupported AIFF PCM sample_size ${sampleSize}`,
      );
    }
    compression = AiffCompression.NONE;
  } else {
    const compTag = fourccFromBytes(payload, 18);
    if (compTag === "NONE") {
      if (
        sampleSize !== 8 &&
        sampleSize !== 16 &&
        sampleSize !== 24 &&
        sampleSize !== 32
      ) {
        throw ContainerError.unsupportedFormat(
          `unsupported AIFC NONE sample_size ${sampleSize}`,
        );
      }
      compression = AiffCompression.NONE;
    } else if (compTag === "sowt") {
      if (
        sampleSize !== 8 &&
        sampleSize !== 16 &&
        sampleSize !== 24 &&
        sampleSize !== 32
      ) {
        throw ContainerError.unsupportedFormat(
          `unsupported AIFC sowt sample_size ${sampleSize}`,
        );
      }
      compression = AiffCompression.SOWT;
    } else if (compTag === "fl32" || compTag === "FL32") {
      if (sampleSize !== 32) {
        throw ContainerError.malformedChunk(
          "COMM",
          `AIFC fl32 requires sample_size 32, got ${sampleSize}`,
        );
      }
      compression = AiffCompression.FL32;
    } else if (compTag === "fl64" || compTag === "FL64") {
      if (sampleSize !== 64) {
        throw ContainerError.malformedChunk(
          "COMM",
          `AIFC fl64 requires sample_size 64, got ${sampleSize}`,
        );
      }
      compression = AiffCompression.FL64;
    } else {
      throw ContainerError.unsupportedFormat(
        `unsupported AIFC compression '${latin1FourccSafe(payload, 18)}'`,
      );
    }
    if (payload.byteLength > 22) {
      const pLen = payload[22];
      const needed = 23 + pLen;
      if (needed > payload.byteLength) {
        throw ContainerError.truncatedInput(
          "AIFC compression name",
          needed,
          payload.byteLength,
        );
      }
    }
  }

  return { channels, numFrames, sampleSize, sampleRateHz, compression };
}

function parseMark(payload: Uint8Array, work: WorkBudget): AiffMarker[] {
  if (payload.byteLength < 2) {
    throw ContainerError.truncatedInput(
      "AIFF MARK chunk",
      2,
      payload.byteLength,
    );
  }
  const view = viewOf(payload);
  const count = view.getUint16(0, false);
  validateLabelCount(0n, BigInt(count));
  const markers: AiffMarker[] = [];
  let pos = 2;
  for (let i = 0; i < count; i++) {
    work.charge(1);
    if (pos + 7 > payload.byteLength) {
      throw ContainerError.truncatedInput(
        "AIFF MARK entry",
        pos + 7,
        payload.byteLength,
      );
    }
    const mid = view.getUint16(pos, false);
    const position = view.getUint32(pos + 2, false);
    const pLen = payload[pos + 6];
    const strStart = pos + 7;
    const strEnd = strStart + pLen;
    if (strEnd > payload.byteLength) {
      throw ContainerError.truncatedInput(
        "AIFF MARK marker name",
        strEnd,
        payload.byteLength,
      );
    }
    const nameStr = utf8DecodeStrict(
      "AIFF MARK marker name",
      payload.subarray(strStart, strEnd),
    );
    validateCleanText("AIFF MARK marker name", nameStr);
    markers.push(new AiffMarker(mid, position, nameStr));
    const pad = (1 + pLen) & 1;
    pos = strEnd + pad;
    if (pos > payload.byteLength) {
      throw ContainerError.truncatedInput(
        "AIFF MARK marker padding",
        pos,
        payload.byteLength,
      );
    }
  }
  return markers;
}

function parseAiffText(context: string, payload: Uint8Array): string {
  if (payload.byteLength > MAX_TEXT_BYTES) {
    throw ContainerError.limitExceeded(
      "MAX_TEXT_BYTES",
      payload.byteLength,
      MAX_TEXT_BYTES,
    );
  }
  const text = utf8DecodeStrict(context, payload);
  return validateCleanText(context, text);
}

/** Parse an `AIFF` or `AIFC` byte buffer into a validated frozen `AiffFile`. */
export function parseAiff(data: Uint8Array, budget?: WorkBudget): AiffFile {
  const bytes = validateBytesInput(data, "AIFF container");
  const work = resolveWorkBudget(budget);
  validateContainerBytes(BigInt(bytes.byteLength));
  if (bytes.byteLength < 12) {
    throw ContainerError.truncatedInput("AIFF FORM header", 12, bytes.byteLength);
  }
  const magic = fourccFromBytes(bytes, 0);
  if (magic !== FORM_MAGIC) {
    throw ContainerError.invalidMagic(FORM_MAGIC, bytes.subarray(0, 4));
  }
  const view = viewOf(bytes);
  const formSize = view.getUint32(4, false);
  if (formSize < 4) {
    throw ContainerError.malformedChunk("FORM", `FORM size ${formSize} < 4`);
  }
  const declaredTotal = formSize + 8;
  if (declaredTotal > bytes.byteLength) {
    throw ContainerError.truncatedInput(
      "FORM container",
      declaredTotal,
      bytes.byteLength,
    );
  }
  const containerLen = declaredTotal;
  const formType = fourccFromBytes(bytes, 8);
  let variant: AiffVariant;
  if (formType === FORM_AIFF) {
    variant = AiffVariant.AIFF;
  } else if (formType === FORM_AIFC) {
    variant = AiffVariant.AIFC;
  } else {
    throw ContainerError.invalidMagic("AIFF/AIFC", bytes.subarray(8, 12));
  }

  let comm: CommInfo | null = null;
  let ssndStart = -1;
  let ssndLen = 0;
  let markers: AiffMarker[] | null = null;
  let name: string | null = null;
  let author: string | null = null;
  let chunkCount = 0;
  let offset = 12;

  while (offset < containerLen) {
    work.charge(1);
    chunkCount = Number(validateChunkBudget(BigInt(chunkCount), 1n).chunks);
    if (offset + 8 > bytes.byteLength) {
      throw ContainerError.truncatedInput(
        "AIFF chunk header",
        offset + 8,
        bytes.byteLength,
      );
    }
    const cid = fourccFromBytes(bytes, offset);
    const payloadSize = view.getUint32(offset + 4, false);
    const [payloadEndU64, nextOffU64] = checkedRiffChunkEnd(
      BigInt(offset),
      BigInt(payloadSize),
      BigInt(containerLen),
    );
    const payloadEnd = Number(payloadEndU64);
    const nextOff = Number(nextOffU64);
    const payloadStart = offset + 8;
    const payload = bytes.subarray(payloadStart, payloadEnd);

    if (cid === "COMM") {
      if (comm !== null) {
        throw ContainerError.duplicateChunk(cid);
      }
      comm = parseComm(variant, payload);
    } else if (cid === "SSND") {
      if (ssndStart >= 0) {
        throw ContainerError.duplicateChunk(cid);
      }
      if (payload.byteLength < 8) {
        throw ContainerError.truncatedInput(
          "AIFF SSND chunk",
          8,
          payload.byteLength,
        );
      }
      const ssndOff = viewOf(payload).getUint32(0, false);
      const audioStartRel = 8 + ssndOff;
      if (audioStartRel > payload.byteLength) {
        throw ContainerError.outOfBounds("SSND offset exceeds SSND chunk");
      }
      ssndStart = payloadStart + audioStartRel;
      ssndLen = payload.byteLength - audioStartRel;
    } else if (cid === "MARK") {
      if (markers !== null) {
        throw ContainerError.duplicateChunk(cid);
      }
      markers = parseMark(payload, work);
    } else if (cid === "NAME") {
      if (name !== null) {
        throw ContainerError.duplicateChunk(cid);
      }
      name = parseAiffText("AIFF NAME", payload);
    } else if (cid === "AUTH") {
      if (author !== null) {
        throw ContainerError.duplicateChunk(cid);
      }
      author = parseAiffText("AIFF AUTH", payload);
    }

    if (nextOff <= offset) {
      throw ContainerError.malformedChunk(
        latin1FourccSafe(bytes, offset),
        "zero-progress AIFF chunk",
      );
    }
    offset = nextOff;
  }

  if (comm === null) {
    throw ContainerError.malformedChunk("FORM", "missing required COMM chunk");
  }

  const bps = comm.sampleSize / 8;
  const expectedAudioBytesU64 = validateAudioFrameBytes(
    BigInt(comm.numFrames),
    BigInt(comm.channels),
    BigInt(bps),
  ).bytes;
  const frameCount = comm.numFrames;

  let audioBytes: Uint8Array;
  if (frameCount === 0) {
    audioBytes = bytes.subarray(0, 0);
  } else {
    if (ssndStart < 0) {
      throw ContainerError.malformedChunk("FORM", "missing required SSND chunk");
    }
    const needed = checkedAllocLen(
      Number(expectedAudioBytesU64),
      "AIFF audio payload",
    );
    if (ssndLen < needed) {
      throw ContainerError.truncatedInput(
        "AIFF SSND audio data",
        needed,
        ssndLen,
      );
    }
    audioBytes = bytes.subarray(ssndStart, ssndStart + needed);
  }

  work.charge(frameCount * comm.channels + 1);
  const samples = decodeAiffSamples(comm, audioBytes);

  return new AiffFile({
    variant,
    compression: comm.compression,
    sampleRateHz: comm.sampleRateHz,
    samples,
    name,
    author,
    markers: markers ?? [],
  });
}

function decodeAiffSamples(comm: CommInfo, audioBytes: Uint8Array): AudioSamples {
  const frames = comm.numFrames;
  const channels = comm.channels;
  const view = viewOf(audioBytes);

  if (
    comm.compression === AiffCompression.NONE ||
    comm.compression === AiffCompression.SOWT
  ) {
    const le = comm.compression === AiffCompression.SOWT;
    const chs: Int32Array[] = [];
    for (let c = 0; c < channels; c++) chs.push(new Int32Array(frames));
    let pos = 0;

    if (comm.sampleSize === 8) {
      for (let f = 0; f < frames; f++) {
        for (let c = 0; c < channels; c++) {
          chs[c][f] = view.getInt8(pos++);
        }
      }
    } else if (comm.sampleSize === 16) {
      for (let f = 0; f < frames; f++) {
        for (let c = 0; c < channels; c++) {
          chs[c][f] = view.getInt16(pos, le);
          pos += 2;
        }
      }
    } else if (comm.sampleSize === 24) {
      for (let f = 0; f < frames; f++) {
        for (let c = 0; c < channels; c++) {
          const b0 = le ? audioBytes[pos + 2] : audioBytes[pos];
          const b1 = audioBytes[pos + 1];
          const b2 = le ? audioBytes[pos] : audioBytes[pos + 2];
          chs[c][f] = ((b0 << 24) >> 8) | (b1 << 8) | b2;
          pos += 3;
        }
      }
    } else {
      for (let f = 0; f < frames; f++) {
        for (let c = 0; c < channels; c++) {
          chs[c][f] = view.getInt32(pos, le);
          pos += 4;
        }
      }
    }
    return AudioSamples.intPcm(comm.sampleSize, chs);
  }

  if (comm.compression === AiffCompression.FL32) {
    const fchs: Float64Array[] = [];
    for (let c = 0; c < channels; c++) fchs.push(new Float64Array(frames));
    let pos = 0;
    for (let f = 0; f < frames; f++) {
      for (let c = 0; c < channels; c++) {
        fchs[c][f] = validateFiniteF32(view.getFloat32(pos, false));
        pos += 4;
      }
    }
    return AudioSamples.float32(fchs);
  }

  const fchs: Float64Array[] = [];
  for (let c = 0; c < channels; c++) fchs.push(new Float64Array(frames));
  let pos = 0;
  for (let f = 0; f < frames; f++) {
    for (let c = 0; c < channels; c++) {
      fchs[c][f] = validateFiniteF64(view.getFloat64(pos, false));
      pos += 8;
    }
  }
  return AudioSamples.float64(fchs);
}

function resolveAiffSampleSize(
  compression: AiffCompression,
  samples: AudioSamples,
): number {
  if (
    compression === AiffCompression.NONE ||
    compression === AiffCompression.SOWT
  ) {
    if (
      samples.kind !== "int" ||
      (samples.bitsPerSample !== 8 &&
        samples.bitsPerSample !== 16 &&
        samples.bitsPerSample !== 24 &&
        samples.bitsPerSample !== 32)
    ) {
      if (samples.kind === "int") {
        throw ContainerError.unsupportedFormat(
          `unsupported AIFF bit depth ${samples.bitsPerSample}`,
        );
      }
      throw ContainerError.invalidParameter(
        "samples",
        "AudioSamples variant does not match AiffCompression",
      );
    }
    return samples.bitsPerSample;
  }
  if (compression === AiffCompression.FL32 && samples.kind === "float32") {
    return 32;
  }
  if (compression === AiffCompression.FL64 && samples.kind === "float64") {
    return 64;
  }
  throw ContainerError.invalidParameter(
    "samples",
    "AudioSamples variant does not match AiffCompression",
  );
}

function pushByteChunk(out: number[], cid: string, payload: Uint8Array): void {
  if (payload.byteLength > U32_MAX) {
    throw ContainerError.arithmeticOverflow("AIFF chunk size");
  }
  out.push(
    cid.charCodeAt(0),
    cid.charCodeAt(1),
    cid.charCodeAt(2),
    cid.charCodeAt(3),
    (payload.byteLength >>> 24) & 0xff,
    (payload.byteLength >>> 16) & 0xff,
    (payload.byteLength >>> 8) & 0xff,
    payload.byteLength & 0xff,
  );
  for (let i = 0; i < payload.byteLength; i++) {
    out.push(payload[i]);
  }
  if ((payload.byteLength & 1) === 1) {
    out.push(0);
  }
}

/** Encode an `AiffFile` into canonical `AIFF` or `AIFC` bytes. */
export function encodeAiff(file: AiffFile, budget?: WorkBudget): Uint8Array {
  if (!(file instanceof AiffFile) || !validAiffFiles.has(file)) {
    throw ContainerError.invalidParameter(
      "file",
      `expected AiffFile, got ${safeFormatValue(file)}`,
    );
  }
  const work = resolveWorkBudget(budget);
  const variant = assertAiffVariant(file.variant);
  const compression = assertAiffCompression(file.compression);
  const srBytes = encodeExtended80(file.sampleRateHz);
  const samples = assertAudioSamples(file.samples);
  const [channels, frameCount] = samples.dimensions();

  if (variant === AiffVariant.AIFF && compression !== AiffCompression.NONE) {
    throw ContainerError.invalidParameter(
      "compression",
      "plain AIFF requires AiffCompression.NONE",
    );
  }

  const sampleSize = resolveAiffSampleSize(compression, samples);
  const bps = sampleSize / 8;
  const audioBytesU64 = validateAudioFrameBytes(
    BigInt(frameCount),
    BigInt(channels),
    BigInt(bps),
  ).bytes;
  const audioLen = checkedAllocLen(Number(audioBytesU64), "AIFF SSND audio");
  work.charge(frameCount * channels + 1);

  const body: number[] = [];
  const formTag = variant === AiffVariant.AIFF ? FORM_AIFF : FORM_AIFC;
  for (let i = 0; i < 4; i++) body.push(formTag.charCodeAt(i));

  // COMM chunk
  const commExtra = variant === AiffVariant.AIFC ? 4 + 1 + (AIFC_COMPRESSION_NAMES.get(compression)?.byteLength ?? 0) : 0;
  const commPaddedExtra = variant === AiffVariant.AIFC ? (commExtra + (((commExtra - 4) & 1) === 1 ? 1 : 0)) : 0;
  const commPayload = new Uint8Array(18 + commPaddedExtra);
  const commView = viewOf(commPayload);
  commView.setInt16(0, channels, false);
  commView.setUint32(2, frameCount, false);
  commView.setInt16(6, sampleSize, false);
  commPayload.set(srBytes, 8);
  if (variant === AiffVariant.AIFC) {
    writeFourcc(commPayload, 18, compression);
    const cname = AIFC_COMPRESSION_NAMES.get(compression);
    if (cname !== undefined) {
      commPayload[22] = cname.byteLength;
      commPayload.set(cname, 23);
    }
  }
  pushByteChunk(body, "COMM", commPayload);

  if (file.name !== null) {
    const nb = utf8EncodeClean("AIFF NAME", file.name);
    pushByteChunk(body, "NAME", nb);
  }
  if (file.author !== null) {
    const ab = utf8EncodeClean("AIFF AUTH", file.author);
    pushByteChunk(body, "AUTH", ab);
  }

  const markersList = file.markers;
  if (markersList.length > 0) {
    validateLabelCount(0n, BigInt(markersList.length));
    const markBuf: number[] = [
      (markersList.length >>> 8) & 0xff,
      markersList.length & 0xff,
    ];
    for (let i = 0; i < markersList.length; i++) {
      const m = markersList[i];
      if (!(m instanceof AiffMarker) || !validAiffMarkers.has(m)) {
        throw ContainerError.invalidParameter("markers", "expected AiffMarker");
      }
      const nb = utf8EncodeClean("AIFF MARK marker name", m.name);
      if (nb.byteLength > 255) {
        throw ContainerError.limitExceeded(
          "AIFF_PASCAL_STRING",
          nb.byteLength,
          255,
        );
      }
      markBuf.push(
        (m.id >>> 8) & 0xff,
        m.id & 0xff,
        (m.position >>> 24) & 0xff,
        (m.position >>> 16) & 0xff,
        (m.position >>> 8) & 0xff,
        m.position & 0xff,
        nb.byteLength,
      );
      for (let j = 0; j < nb.byteLength; j++) {
        markBuf.push(nb[j]);
      }
      if (((1 + nb.byteLength) & 1) === 1) {
        markBuf.push(0);
      }
    }
    pushByteChunk(body, "MARK", new Uint8Array(markBuf));
  }

  const ssndPayloadLen = 8 + audioLen;
  if (ssndPayloadLen > U32_MAX) {
    throw ContainerError.arithmeticOverflow("AIFF SSND size u32");
  }
  const ssndPad = (ssndPayloadLen & 1) === 1 ? 1 : 0;
  const totalBytes = 8 + body.length + 16 + audioLen + ssndPad;
  validateContainerBytes(BigInt(totalBytes));
  const formPayloadLen = totalBytes - 8;
  if (formPayloadLen > U32_MAX) {
    throw ContainerError.arithmeticOverflow("AIFF FORM size");
  }

  const out = new Uint8Array(totalBytes);
  writeFourcc(out, 0, FORM_MAGIC);
  const outView = viewOf(out);
  outView.setUint32(4, formPayloadLen, false);
  out.set(body, 8);

  const ssndOff = 8 + body.length;
  writeFourcc(out, ssndOff, "SSND");
  outView.setUint32(ssndOff + 4, ssndPayloadLen, false);
  outView.setUint32(ssndOff + 8, 0, false);
  outView.setUint32(ssndOff + 12, 0, false);

  encodeAiffSamples(
    out,
    ssndOff + 16,
    compression,
    sampleSize,
    samples,
    channels,
    frameCount,
  );
  return out;
}

function encodeAiffSamples(
  out: Uint8Array,
  startPos: number,
  compression: AiffCompression,
  sampleSize: number,
  samples: AudioSamples,
  channels: number,
  frameCount: number,
): void {
  const chs = getAudioSamplesInternal(samples);
  const view = viewOf(out);
  let pos = startPos;

  if (
    compression === AiffCompression.NONE ||
    compression === AiffCompression.SOWT
  ) {
    const le = compression === AiffCompression.SOWT;
    if (sampleSize === 8) {
      for (let f = 0; f < frameCount; f++) {
        for (let c = 0; c < channels; c++) {
          view.setInt8(pos++, chs[c][f]);
        }
      }
    } else if (sampleSize === 16) {
      for (let f = 0; f < frameCount; f++) {
        for (let c = 0; c < channels; c++) {
          view.setInt16(pos, chs[c][f], le);
          pos += 2;
        }
      }
    } else if (sampleSize === 24) {
      for (let f = 0; f < frameCount; f++) {
        for (let c = 0; c < channels; c++) {
          const v = chs[c][f];
          if (le) {
            out[pos] = v & 0xff;
            out[pos + 1] = (v >> 8) & 0xff;
            out[pos + 2] = (v >> 16) & 0xff;
          } else {
            out[pos] = (v >> 16) & 0xff;
            out[pos + 1] = (v >> 8) & 0xff;
            out[pos + 2] = v & 0xff;
          }
          pos += 3;
        }
      }
    } else {
      for (let f = 0; f < frameCount; f++) {
        for (let c = 0; c < channels; c++) {
          view.setInt32(pos, chs[c][f], le);
          pos += 4;
        }
      }
    }
  } else if (compression === AiffCompression.FL32) {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        view.setFloat32(pos, validateFiniteF32(chs[c][f]), false);
        pos += 4;
      }
    }
  } else {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        view.setFloat64(pos, validateFiniteF64(chs[c][f]), false);
        pos += 8;
      }
    }
  }
}
