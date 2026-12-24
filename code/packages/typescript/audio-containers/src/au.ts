/**
 * Sun/NeXT AU / `.snd` container parser and encoder (`AUD06`).
 *
 * Layout (all header integers big-endian):
 * - `0..4`: magic `".snd"` (`0x2E736E64`)
 * - `4..8`: `data_offset` (`>= 24`)
 * - `8..12`: `data_size` (`0xFFFF_FFFF` = unspecified, bounded by input len)
 * - `12..16`: `encoding` (`1`=mu-law, `2`=S8, `3`=S16, `4`=S24, `5`=S32, `6`=F32, `7`=F64, `27`=A-law)
 * - `16..20`: `sample_rate_hz` (`[8000, 384000]`)
 * - `20..24`: `channels` (`1..=16`)
 * - `24..data_offset`: optional NUL-padded UTF-8 annotation (`<= MAX_TEXT_BYTES`)
 */

import { fourccFromBytes, viewOf, writeFourcc } from "./_internal.js";
import {
  AudioSamples,
  ContainerError,
  MAX_CHANNELS,
  MAX_FRAMES,
  MAX_TEXT_BYTES,
  WorkBudget,
  assertAudioSamples,
  checkedAllocLen,
  decodeNulTrimmedText,
  getAudioSamplesInternal,
  resolveWorkBudget,
  safeFormatValue,
  utf8EncodeClean,
  validateBytesInput,
  validateChannelCount,
  validateFiniteF32,
  validateFiniteF64,
  validateSampleRate,
  validateSignedSafeInt,
} from "./error.js";
import {
  validateAuHeaderBounds,
  validateAudioFrameBytes,
  validateContainerBytes,
} from "./warrant_ops.js";

const AU_MAGIC = ".snd";
const AU_HEADER_SIZE = 24;

/** Supported Sun/NeXT AU encoding codes. */
export enum AuEncoding {
  MU_LAW = 1,
  PCM_S8 = 2,
  PCM_S16 = 3,
  PCM_S24 = 4,
  PCM_S32 = 5,
  IEEE_F32 = 6,
  IEEE_F64 = 7,
  A_LAW = 27,
}

const CODE_TO_ENCODING = new Map<number, AuEncoding>([
  [1, AuEncoding.MU_LAW],
  [2, AuEncoding.PCM_S8],
  [3, AuEncoding.PCM_S16],
  [4, AuEncoding.PCM_S24],
  [5, AuEncoding.PCM_S32],
  [6, AuEncoding.IEEE_F32],
  [7, AuEncoding.IEEE_F64],
  [27, AuEncoding.A_LAW],
]);

/** Decode the big-endian `u32` encoding field from an AU header. */
export function auEncodingFromCode(code: number): AuEncoding {
  const c = validateSignedSafeInt("encoding", code);
  const enc = CODE_TO_ENCODING.get(c);
  if (enc === undefined) {
    throw ContainerError.unsupportedFormat(`unsupported AU encoding code ${c}`);
  }
  return enc;
}

/** Validate that `encoding` is a genuine `AuEncoding` enum member. */
export function assertAuEncoding(encoding: unknown): AuEncoding {
  if (typeof encoding !== "number" || !CODE_TO_ENCODING.has(encoding)) {
    throw ContainerError.invalidParameter(
      "encoding",
      `expected AuEncoding, got ${safeFormatValue(encoding)}`,
    );
  }
  return encoding as AuEncoding;
}

/** Return bytes per encoded sample on disk for an `AuEncoding`. */
export function auEncodingBytesPerSample(encoding: AuEncoding): number {
  const enc = assertAuEncoding(encoding);
  switch (enc) {
    case AuEncoding.MU_LAW:
    case AuEncoding.PCM_S8:
    case AuEncoding.A_LAW:
      return 1;
    case AuEncoding.PCM_S16:
      return 2;
    case AuEncoding.PCM_S24:
      return 3;
    case AuEncoding.PCM_S32:
    case AuEncoding.IEEE_F32:
      return 4;
    case AuEncoding.IEEE_F64:
      return 8;
  }
}

const validAuFiles = new WeakSet<AuFile>();

/** Decoded or encodable immutable Sun/NeXT AU container. */
export class AuFile {
  readonly sampleRateHz: number;
  readonly encoding: AuEncoding;
  readonly annotation: string;
  readonly samples: AudioSamples;

  constructor(
    sampleRateHz: number,
    encoding: AuEncoding,
    annotation: string,
    samples: AudioSamples,
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const enc = assertAuEncoding(encoding);
    const annBytes = utf8EncodeClean("AU annotation", annotation);
    if (annBytes.byteLength > MAX_TEXT_BYTES) {
      throw ContainerError.limitExceeded(
        "MAX_TEXT_BYTES",
        annBytes.byteLength,
        MAX_TEXT_BYTES,
      );
    }
    const smp = assertAudioSamples(samples);
    this.sampleRateHz = sr;
    this.encoding = enc;
    this.annotation = annotation;
    this.samples = smp;
    validAuFiles.add(this);
    Object.freeze(this);
  }
}

/** Decode one ITU-T G.711 mu-law byte (`0..=255`) into signed 16-bit PCM. */
export function ulawToLinear(uVal: number): number {
  const uv = validateSignedSafeInt("u_val", uVal);
  if (uv < 0 || uv > 255) {
    throw ContainerError.invalidParameter("u_val", `byte ${uv} out of [0, 255]`);
  }
  const u = (~uv) & 0xff;
  const sign = u & 0x80;
  const exponent = (u >> 4) & 0x07;
  const mantissa = u & 0x0f;
  let sample = ((mantissa << 3) + 0x84) << exponent;
  sample -= 0x84;
  if (sample === 0) return 0;
  return sign !== 0 ? -sample : sample;
}

/** Encode signed 16-bit linear PCM (`-32768..=32767`) into G.711 mu-law. */
export function linearToUlaw(sample: number): number {
  const s = validateSignedSafeInt("sample", sample);
  if (s < -32_768 || s > 32_767) {
    throw ContainerError.invalidParameter(
      "sample",
      `mu-law input sample ${s} out of i16 range`,
    );
  }
  const bias = 0x84;
  const clip = 32_635;
  const sign = s < 0 ? 0x80 : 0x00;
  const absVal = s < 0 ? -s : s;
  const mag = (absVal < clip ? absVal : clip) + bias;
  let exponent = 7;
  let expMask = 0x4000;
  while (exponent > 0 && (mag & expMask) === 0) {
    exponent--;
    expMask >>= 1;
  }
  const mantissa = (mag >> (exponent + 3)) & 0x0f;
  return (~(sign | (exponent << 4) | mantissa)) & 0xff;
}

/** Decode one ITU-T G.711 A-law byte (`0..=255`) into signed 16-bit PCM. */
export function alawToLinear(aVal: number): number {
  const av = validateSignedSafeInt("a_val", aVal);
  if (av < 0 || av > 255) {
    throw ContainerError.invalidParameter("a_val", `byte ${av} out of [0, 255]`);
  }
  const a = av ^ 0x55;
  const sign = a & 0x80;
  const exponent = (a >> 4) & 0x07;
  const mantissa = a & 0x0f;
  const sample =
    exponent === 0
      ? (mantissa << 4) + 8
      : ((mantissa << 4) + 0x108) << (exponent - 1);
  if (sample === 0) return 0;
  return sign !== 0 ? sample : -sample;
}

/** Encode signed 16-bit linear PCM (`-32768..=32767`) into G.711 A-law. */
export function linearToAlaw(sample: number): number {
  const s = validateSignedSafeInt("sample", sample);
  if (s < -32_768 || s > 32_767) {
    throw ContainerError.invalidParameter(
      "sample",
      `A-law input sample ${s} out of i16 range`,
    );
  }
  const mask = s >= 0 ? 0xd5 : 0x55;
  let mag = s < 0 ? -s - 1 : s;
  if (mag > 32_767) {
    mag = 32_767;
  }
  let aval: number;
  if (mag < 256) {
    aval = mag >> 4;
  } else {
    let exponent = 7;
    let expMask = 0x4000;
    while (exponent > 1 && (mag & expMask) === 0) {
      exponent--;
      expMask >>= 1;
    }
    const mantissa = (mag >> (exponent + 3)) & 0x0f;
    aval = (exponent << 4) | mantissa;
  }
  return (aval ^ mask) & 0xff;
}

/** Parse an AU / `.snd` byte buffer into a validated frozen `AuFile`. */
export function parseAu(data: Uint8Array, budget?: WorkBudget): AuFile {
  const bytes = validateBytesInput(data, "AU container");
  const work = resolveWorkBudget(budget);
  validateContainerBytes(BigInt(bytes.byteLength));
  if (bytes.byteLength < AU_HEADER_SIZE) {
    throw ContainerError.truncatedInput(
      "AU header",
      AU_HEADER_SIZE,
      bytes.byteLength,
    );
  }
  const magic = fourccFromBytes(bytes, 0);
  if (magic !== AU_MAGIC) {
    throw ContainerError.invalidMagic(AU_MAGIC, bytes.subarray(0, 4));
  }

  const view = viewOf(bytes);
  const dataOffset = view.getUint32(4, false);
  const rawDataSize = view.getUint32(8, false);
  const encCode = view.getUint32(12, false);
  const rawSr = view.getUint32(16, false);
  const channelsU32 = view.getUint32(20, false);

  const encoding = auEncodingFromCode(encCode);
  const sampleRateHz = validateSampleRate(rawSr);
  if (channelsU32 > MAX_CHANNELS) {
    throw ContainerError.limitExceeded("MAX_CHANNELS", channelsU32, MAX_CHANNELS);
  }
  const channels = validateChannelCount(channelsU32);

  const [offU64, dataLenU64] = validateAuHeaderBounds(
    BigInt(dataOffset),
    BigInt(rawDataSize),
    BigInt(bytes.byteLength),
  );
  const off = checkedAllocLen(Number(offU64), "AU data_offset");
  const dataLen = checkedAllocLen(Number(dataLenU64), "AU data_size");

  const annLen = off - AU_HEADER_SIZE;
  if (annLen > MAX_TEXT_BYTES) {
    throw ContainerError.limitExceeded("MAX_TEXT_BYTES", annLen, MAX_TEXT_BYTES);
  }
  const annotation = decodeNulTrimmedText(
    "AU annotation",
    bytes.subarray(AU_HEADER_SIZE, off),
  );

  const bps = auEncodingBytesPerSample(encoding);
  const frameBytes = channels * bps;
  if (dataLen % frameBytes !== 0) {
    throw ContainerError.malformedChunk(
      ".snd",
      `data_size ${dataLen} is not a multiple of frame stride ${frameBytes}`,
    );
  }
  const frameCount = dataLen / frameBytes;
  if (frameCount > MAX_FRAMES) {
    throw ContainerError.limitExceeded("MAX_FRAMES", frameCount, MAX_FRAMES);
  }

  work.charge(frameCount * channels + 1);
  const dataEnd = off + dataLen;
  if (dataEnd > bytes.byteLength) {
    throw ContainerError.truncatedInput("AU audio data", dataEnd, bytes.byteLength);
  }
  const payload = bytes.subarray(off, dataEnd);
  const pView = viewOf(payload);

  let samples: AudioSamples;
  if (encoding === AuEncoding.IEEE_F32) {
    const fchs: Float64Array[] = [];
    for (let c = 0; c < channels; c++) fchs.push(new Float64Array(frameCount));
    let pos = 0;
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        fchs[c][f] = validateFiniteF32(pView.getFloat32(pos, false));
        pos += 4;
      }
    }
    samples = AudioSamples.float32(fchs);
  } else if (encoding === AuEncoding.IEEE_F64) {
    const fchs: Float64Array[] = [];
    for (let c = 0; c < channels; c++) fchs.push(new Float64Array(frameCount));
    let pos = 0;
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        fchs[c][f] = validateFiniteF64(pView.getFloat64(pos, false));
        pos += 8;
      }
    }
    samples = AudioSamples.float64(fchs);
  } else {
    const chs: Int32Array[] = [];
    for (let c = 0; c < channels; c++) chs.push(new Int32Array(frameCount));
    let pos = 0;
    let bits: number;
    if (encoding === AuEncoding.MU_LAW) {
      bits = 16;
      for (let f = 0; f < frameCount; f++) {
        for (let c = 0; c < channels; c++) {
          chs[c][f] = ulawToLinear(payload[pos++]);
        }
      }
    } else if (encoding === AuEncoding.A_LAW) {
      bits = 16;
      for (let f = 0; f < frameCount; f++) {
        for (let c = 0; c < channels; c++) {
          chs[c][f] = alawToLinear(payload[pos++]);
        }
      }
    } else if (encoding === AuEncoding.PCM_S8) {
      bits = 8;
      for (let f = 0; f < frameCount; f++) {
        for (let c = 0; c < channels; c++) {
          chs[c][f] = pView.getInt8(pos++);
        }
      }
    } else if (encoding === AuEncoding.PCM_S16) {
      bits = 16;
      for (let f = 0; f < frameCount; f++) {
        for (let c = 0; c < channels; c++) {
          chs[c][f] = pView.getInt16(pos, false);
          pos += 2;
        }
      }
    } else if (encoding === AuEncoding.PCM_S24) {
      bits = 24;
      for (let f = 0; f < frameCount; f++) {
        for (let c = 0; c < channels; c++) {
          const b0 = payload[pos];
          const b1 = payload[pos + 1];
          const b2 = payload[pos + 2];
          chs[c][f] = ((b0 << 24) >> 8) | (b1 << 8) | b2;
          pos += 3;
        }
      }
    } else {
      bits = 32;
      for (let f = 0; f < frameCount; f++) {
        for (let c = 0; c < channels; c++) {
          chs[c][f] = pView.getInt32(pos, false);
          pos += 4;
        }
      }
    }
    samples = AudioSamples.intPcm(bits, chs);
  }

  return new AuFile(sampleRateHz, encoding, annotation, samples);
}

function validateAuSampleMatch(encoding: AuEncoding, samples: AudioSamples): void {
  let ok = false;
  switch (encoding) {
    case AuEncoding.MU_LAW:
    case AuEncoding.A_LAW:
    case AuEncoding.PCM_S16:
      ok = samples.kind === "int" && samples.bitsPerSample === 16;
      break;
    case AuEncoding.PCM_S8:
      ok = samples.kind === "int" && samples.bitsPerSample === 8;
      break;
    case AuEncoding.PCM_S24:
      ok = samples.kind === "int" && samples.bitsPerSample === 24;
      break;
    case AuEncoding.PCM_S32:
      ok = samples.kind === "int" && samples.bitsPerSample === 32;
      break;
    case AuEncoding.IEEE_F32:
      ok = samples.kind === "float32";
      break;
    case AuEncoding.IEEE_F64:
      ok = samples.kind === "float64";
      break;
  }
  if (!ok) {
    throw ContainerError.invalidParameter(
      "samples",
      "AudioSamples variant does not match AuEncoding",
    );
  }
}

/** Encode an `AuFile` into canonical big-endian `.snd` bytes. */
export function encodeAu(file: AuFile, budget?: WorkBudget): Uint8Array {
  if (!(file instanceof AuFile) || !validAuFiles.has(file)) {
    throw ContainerError.invalidParameter(
      "file",
      `expected AuFile, got ${safeFormatValue(file)}`,
    );
  }
  const work = resolveWorkBudget(budget);
  const sampleRateHz = validateSampleRate(file.sampleRateHz);
  const encoding = assertAuEncoding(file.encoding);
  const samples = assertAudioSamples(file.samples);
  const [channels, frameCount] = samples.dimensions();
  const annBytes = utf8EncodeClean("AU annotation", file.annotation);

  let paddedAnnLen = 0;
  if (annBytes.byteLength > 0) {
    const rawLen = annBytes.byteLength + 1;
    paddedAnnLen = (rawLen + 3) & ~3;
    if (paddedAnnLen > MAX_TEXT_BYTES) {
      throw ContainerError.limitExceeded(
        "MAX_TEXT_BYTES",
        paddedAnnLen,
        MAX_TEXT_BYTES,
      );
    }
  }

  validateAuSampleMatch(encoding, samples);
  const dataOffset = AU_HEADER_SIZE + paddedAnnLen;
  const bps = auEncodingBytesPerSample(encoding);
  const dataBytesU64 = validateAudioFrameBytes(
    BigInt(frameCount),
    BigInt(channels),
    BigInt(bps),
  ).bytes;
  const dataBytes = Number(dataBytesU64);
  const totalLen = checkedAllocLen(dataOffset + dataBytes, "AU total length");
  work.charge(frameCount * channels + 1);

  const out = new Uint8Array(totalLen);
  writeFourcc(out, 0, AU_MAGIC);
  const view = viewOf(out);
  view.setUint32(4, dataOffset, false);
  view.setUint32(8, dataBytes, false);
  view.setUint32(12, encoding, false);
  view.setUint32(16, sampleRateHz, false);
  view.setUint32(20, channels, false);
  if (annBytes.byteLength > 0) {
    out.set(annBytes, AU_HEADER_SIZE);
  }

  const chs = getAudioSamplesInternal(samples);
  let pos = dataOffset;
  if (encoding === AuEncoding.MU_LAW) {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        out[pos++] = linearToUlaw(chs[c][f]);
      }
    }
  } else if (encoding === AuEncoding.A_LAW) {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        out[pos++] = linearToAlaw(chs[c][f]);
      }
    }
  } else if (encoding === AuEncoding.PCM_S8) {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        view.setInt8(pos++, chs[c][f]);
      }
    }
  } else if (encoding === AuEncoding.PCM_S16) {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        view.setInt16(pos, chs[c][f], false);
        pos += 2;
      }
    }
  } else if (encoding === AuEncoding.PCM_S24) {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        const v = chs[c][f];
        out[pos] = (v >> 16) & 0xff;
        out[pos + 1] = (v >> 8) & 0xff;
        out[pos + 2] = v & 0xff;
        pos += 3;
      }
    }
  } else if (encoding === AuEncoding.PCM_S32) {
    for (let f = 0; f < frameCount; f++) {
      for (let c = 0; c < channels; c++) {
        view.setInt32(pos, chs[c][f], false);
        pos += 4;
      }
    }
  } else if (encoding === AuEncoding.IEEE_F32) {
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

  return out;
}
