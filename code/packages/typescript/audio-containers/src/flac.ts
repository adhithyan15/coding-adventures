/**
 * Lossless FLAC subset parser and encoder (`AUD06`).
 *
 * Pure TypeScript implementation with zero runtime dependencies (`Uint8Array` /
 * `DataView`), zero regular expressions (**CWE-1333**), zero recursion
 * (**CWE-674**), bounded work/loop counters (**CWE-400 / CWE-835**), checked
 * 64-bit `BigInt` predictor arithmetic (**CWE-190**), CRC-8 frame header
 * verification (`0x07`), CRC-16 frame footer verification (`0x8005`), and
 * pure-TS `STREAMINFO` MD5 verification/emission.
 */

import { fourccFromBytes, viewOf, writeFourcc } from "./_internal.js";
import {
  AudioSamples,
  ContainerError,
  MAX_CHUNKS,
  MAX_FLAC_BLOCK_SIZE,
  MAX_FRAMES,
  WorkBudget,
  assertAudioSamples,
  assertPlainRecord,
  getAudioSamplesInternal,
  isRealUint8Array,
  readOwnProp,
  resolveWorkBudget,
  safeFormatValue,
  validateBytesInput,
  validateChannelCount,
  validateNonNegSafeInt,
  validateSampleRate,
  validateSignedSafeInt,
} from "./error.js";
import {
  validateChunkBudget,
  validateContainerBytes,
  validateFlacBlockBounds,
  validateFlacRicePartition,
} from "./warrant_ops.js";

const FLAC_MAGIC = "fLaC";
const MAX_FLAC_CHANNELS = 8;
const MAX_RICE_QUOTIENT = 1 << 20;
const I64_MIN = -(1n << 63n);
const I64_MAX = (1n << 63n) - 1n;
const SUPPORTED_FLAC_BPS = new Set([8, 12, 16, 20, 24]);

function buildCrc8Table(): Uint8Array {
  const table = new Uint8Array(256);
  for (let i = 0; i < 256; i++) {
    let crc = i;
    for (let b = 0; b < 8; b++) {
      crc = (crc & 0x80) !== 0 ? ((crc << 1) ^ 0x07) & 0xff : (crc << 1) & 0xff;
    }
    table[i] = crc;
  }
  return table;
}

function buildCrc16Table(): Uint16Array {
  const table = new Uint16Array(256);
  for (let i = 0; i < 256; i++) {
    let crc = (i << 8) & 0xffff;
    for (let b = 0; b < 8; b++) {
      crc =
        (crc & 0x8000) !== 0
          ? ((crc << 1) ^ 0x8005) & 0xffff
          : (crc << 1) & 0xffff;
    }
    table[i] = crc;
  }
  return table;
}

const CRC8_TABLE = buildCrc8Table();
const CRC16_TABLE = buildCrc16Table();

/** Compute FLAC CRC-8 (polynomial `0x07`, MSB-first, init `0`). */
export function flacCrc8(data: Uint8Array): number {
  const bytes = validateBytesInput(data, "CRC-8 data");
  let crc = 0;
  for (let i = 0; i < bytes.byteLength; i++) {
    crc = CRC8_TABLE[crc ^ bytes[i]];
  }
  return crc;
}

/** Compute FLAC CRC-16 (polynomial `0x8005`, MSB-first, init `0`). */
export function flacCrc16(data: Uint8Array): number {
  const bytes = validateBytesInput(data, "CRC-16 data");
  let crc = 0;
  for (let i = 0; i < bytes.byteLength; i++) {
    const idx = ((crc >>> 8) ^ bytes[i]) & 0xff;
    crc = ((crc << 8) ^ CRC16_TABLE[idx]) & 0xffff;
  }
  return crc;
}

const MD5_S: readonly number[] = [
  7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
  5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
  4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
  6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

const MD5_K: readonly number[] = [
  0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee,
  0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
  0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be,
  0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
  0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa,
  0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
  0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
  0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
  0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c,
  0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
  0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05,
  0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
  0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039,
  0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
  0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1,
  0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

/** Pure TypeScript RFC 1321 MD5 hasher for `STREAMINFO` PCM digest verification. */
class Md5Hasher {
  private readonly state = new Uint32Array([
    0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476,
  ]);
  private countBytes = 0n;
  private readonly buffer = new Uint8Array(64);
  private bufLen = 0;
  private readonly m = new Uint32Array(16);

  update(input: Uint8Array, len: number = input.byteLength): void {
    this.countBytes += BigInt(len);
    let idx = 0;
    if (this.bufLen > 0) {
      const take = Math.min(64 - this.bufLen, len);
      this.buffer.set(input.subarray(0, take), this.bufLen);
      this.bufLen += take;
      idx += take;
      if (this.bufLen === 64) {
        this.transform(this.buffer, 0);
        this.bufLen = 0;
      }
    }
    while (idx + 64 <= len) {
      this.transform(input, idx);
      idx += 64;
    }
    if (idx < len) {
      const rem = len - idx;
      this.buffer.set(input.subarray(idx, len), 0);
      this.bufLen = rem;
    }
  }

  finalize(): Uint8Array {
    const bitLen = this.countBytes * 8n;
    const oneByte = new Uint8Array([0x80]);
    this.update(oneByte, 1);
    const padLen = this.bufLen <= 56 ? 56 - this.bufLen : 120 - this.bufLen;
    const zeros = new Uint8Array(64);
    let left = padLen;
    while (left > 0) {
      const chunk = Math.min(left, 64);
      this.update(zeros, chunk);
      left -= chunk;
    }
    const lenBuf = new Uint8Array(8);
    viewOf(lenBuf).setBigUint64(0, bitLen & 0xffff_ffff_ffff_ffffn, true);
    this.update(lenBuf, 8);

    const out = new Uint8Array(16);
    const ov = viewOf(out);
    for (let i = 0; i < 4; i++) {
      ov.setUint32(i * 4, this.state[i], true);
    }
    return out;
  }

  private transform(block: Uint8Array, offset: number): void {
    const m = this.m;
    for (let i = 0; i < 16; i++) {
      const o = offset + i * 4;
      m[i] =
        (block[o] |
          (block[o + 1] << 8) |
          (block[o + 2] << 16) |
          (block[o + 3] << 24)) >>>
        0;
    }
    let a = this.state[0];
    let b = this.state[1];
    let c = this.state[2];
    let d = this.state[3];

    for (let i = 0; i < 64; i++) {
      let f: number;
      let g: number;
      if (i < 16) {
        f = ((b & c) | (~b & d)) >>> 0;
        g = i;
      } else if (i < 32) {
        f = ((d & b) | (~d & c)) >>> 0;
        g = (5 * i + 1) % 16;
      } else if (i < 48) {
        f = (b ^ c ^ d) >>> 0;
        g = (3 * i + 5) % 16;
      } else {
        f = (c ^ (b | ~d)) >>> 0;
        g = (7 * i) % 16;
      }
      const temp = d;
      d = c;
      c = b;
      const sum = (a + f + MD5_K[i] + m[g]) >>> 0;
      const s = MD5_S[i];
      const rot = ((sum << s) | (sum >>> (32 - s))) >>> 0;
      b = (b + rot) >>> 0;
      a = temp;
    }

    this.state[0] = (this.state[0] + a) >>> 0;
    this.state[1] = (this.state[1] + b) >>> 0;
    this.state[2] = (this.state[2] + c) >>> 0;
    this.state[3] = (this.state[3] + d) >>> 0;
  }
}

function computePcmMd5(
  channels: readonly (readonly number[] | Int32Array | Float64Array)[],
  frameCount: number,
  bps: number,
): Uint8Array {
  const hasher = new Md5Hasher();
  const byteWidth = Math.ceil(bps / 8);
  const buf = new Uint8Array(4);
  for (let f = 0; f < frameCount; f++) {
    for (let c = 0; c < channels.length; c++) {
      const v = channels[c][f];
      buf[0] = v & 0xff;
      buf[1] = (v >> 8) & 0xff;
      buf[2] = (v >> 16) & 0xff;
      buf[3] = (v >> 24) & 0xff;
      hasher.update(buf, byteWidth);
    }
  }
  return hasher.finalize();
}

const validBitReaders = new WeakSet<BitReader>();

/**
 * Pure TypeScript MSB-first bounded bitstream reader (**CWE-125 / CWE-835**).
 */
export class BitReader {
  private readonly data: Uint8Array;
  private bytePosCursor = 0;
  private bitPos = 0;

  constructor(data: Uint8Array) {
    this.data = validateBytesInput(data, "FLAC bitstream");
    validBitReaders.add(this);
  }

  /** Current byte cursor (only meaningful when byte-aligned). */
  bytePos(): number {
    return this.bytePosCursor;
  }

  /** Remaining bits available in the buffer. */
  remainingBits(): number {
    const total = this.data.byteLength * 8;
    const used = this.bytePosCursor * 8 + this.bitPos;
    return Math.max(0, total - used);
  }

  /** Read one bit (`0` or `1`). */
  readBit(): number {
    if (this.bytePosCursor >= this.data.byteLength) {
      throw ContainerError.truncatedInput(
        "FLAC bitstream",
        this.bytePosCursor + 1,
        this.data.byteLength,
      );
    }
    const b = this.data[this.bytePosCursor];
    const bit = (b >>> (7 - this.bitPos)) & 1;
    this.bitPos++;
    if (this.bitPos === 8) {
      this.bitPos = 0;
      this.bytePosCursor++;
    }
    return bit;
  }

  /** Read `n` unsigned bits (`0..=53`, MSB-first) via `BigInt` (`Number.MAX_SAFE_INTEGER` exact domain). */
  readBits(n: number): number {
    const width = validateSignedSafeInt("bit_count", n);
    if (width < 0 || width > 53) {
      throw ContainerError.invalidParameter(
        "bit_count",
        `readBits width ${width} out of [0, 53]`,
      );
    }
    if (width === 0) return 0;
    let remaining = width;
    let acc = 0n;
    while (remaining > 0) {
      if (this.bytePosCursor >= this.data.byteLength) {
        throw ContainerError.truncatedInput(
          "FLAC bitstream",
          this.bytePosCursor + 1,
          this.data.byteLength,
        );
      }
      const b = this.data[this.bytePosCursor];
      const availInByte = 8 - this.bitPos;
      const take = remaining < availInByte ? remaining : availInByte;
      const shiftRight = availInByte - take;
      const mask = (1 << take) - 1;
      const bits = (b >>> shiftRight) & mask;
      acc = (acc << BigInt(take)) | BigInt(bits);
      this.bitPos += take;
      if (this.bitPos === 8) {
        this.bitPos = 0;
        this.bytePosCursor++;
      }
      remaining -= take;
    }
    return Number(acc);
  }

  /** Read `n` two's-complement signed bits (`1..=33`) via `BigInt`. */
  readSignedBits(n: number): number {
    const width = validateSignedSafeInt("signed_bit_count", n);
    if (width < 1 || width > 33) {
      throw ContainerError.invalidParameter(
        "signed_bit_count",
        `readSignedBits width ${width} out of [1, 33]`,
      );
    }
    const raw = BigInt(this.readBits(width));
    const signBit = 1n << BigInt(width - 1);
    if ((raw & signBit) !== 0n) {
      return Number(raw - (1n << BigInt(width)));
    }
    return Number(raw);
  }

  /** Read one byte-aligned `u8`; throws `MalformedChunk` if unaligned. */
  readAlignedU8(): number {
    if (this.bitPos !== 0) {
      throw ContainerError.malformedChunk("FLAC frame", "unaligned byte read");
    }
    if (this.bytePosCursor >= this.data.byteLength) {
      throw ContainerError.truncatedInput(
        "FLAC aligned byte",
        this.bytePosCursor + 1,
        this.data.byteLength,
      );
    }
    return this.data[this.bytePosCursor++];
  }

  /** Count unary leading `0` bits before `1`, capped at `maxZeros`. */
  readUnaryZeros(maxZeros: number): number {
    const cap = validateNonNegSafeInt("max_zeros", maxZeros);
    let count = 0;
    while (this.bitPos !== 0) {
      if (this.readBit() === 1) {
        return count;
      }
      count++;
      if (count > cap) {
        throw ContainerError.limitExceeded("MAX_RICE_QUOTIENT", count, cap);
      }
    }
    while (true) {
      if (this.bytePosCursor >= this.data.byteLength) {
        throw ContainerError.truncatedInput(
          "FLAC bitstream",
          this.bytePosCursor + 1,
          this.data.byteLength,
        );
      }
      const b = this.data[this.bytePosCursor];
      if (b === 0) {
        const nextCount = count + 8;
        if (nextCount > cap) {
          throw ContainerError.limitExceeded("MAX_RICE_QUOTIENT", cap + 1, cap);
        }
        count = nextCount;
        this.bytePosCursor++;
      } else {
        const lz = Math.clz32(b) - 24;
        const total = count + lz;
        if (total > cap) {
          throw ContainerError.limitExceeded("MAX_RICE_QUOTIENT", total, cap);
        }
        const consumed = lz + 1;
        if (consumed === 8) {
          this.bytePosCursor++;
        } else {
          this.bitPos = consumed;
        }
        return total;
      }
    }
  }

  /** Align to the next byte boundary, rejecting non-zero padding bits. */
  alignToByteZeroPad(): void {
    if (this.bitPos === 0) return;
    const rem = 8 - this.bitPos;
    const pad = this.readBits(rem);
    if (pad !== 0) {
      throw ContainerError.malformedChunk(
        "FLAC frame",
        `non-zero frame padding bits 0x${pad.toString(16)}`,
      );
    }
  }
}

/** Pure TypeScript MSB-first bitstream writer. */
export class BitWriter {
  private readonly buf: number[] = [];
  private acc = 0;
  private bitPos = 0;

  /** Total written bits so far. */
  bitLength(): number {
    return this.buf.length * 8 + this.bitPos;
  }

  /** Write `n` bits (`0..=53`, MSB-first) from `val` (`Number.MAX_SAFE_INTEGER` exact domain). */
  writeBits(val: number, n: number): void {
    const width = validateSignedSafeInt("bit_count", n);
    if (width < 0 || width > 53) {
      throw ContainerError.invalidParameter(
        "bit_count",
        `writeBits width ${width} out of [0, 53]`,
      );
    }
    const vNum = validateNonNegSafeInt("val", val);
    if (width === 0) {
      if (vNum !== 0) {
        throw ContainerError.invalidParameter(
          "val",
          "zero-width writeBits requires val == 0",
        );
      }
      return;
    }
    const v = BigInt(vNum);
    const maxVal = (1n << BigInt(width)) - 1n;
    if (v > maxVal) {
      throw ContainerError.invalidParameter(
        "val",
        `value ${vNum} out of range [0, ${maxVal}] for width ${width}`,
      );
    }
    let remaining = width;
    while (remaining > 0) {
      const space = 8 - this.bitPos;
      const take = remaining < space ? remaining : space;
      const shift = BigInt(remaining - take);
      const mask = (1n << BigInt(take)) - 1n;
      const chunk = Number((v >> shift) & mask);
      this.acc |= chunk << (space - take);
      this.bitPos += take;
      if (this.bitPos === 8) {
        this.buf.push(this.acc);
        this.acc = 0;
        this.bitPos = 0;
      }
      remaining -= take;
    }
  }

  /** Write `n` two's-complement signed bits (`1..=33`). */
  writeSignedBits(val: number, n: number): void {
    const width = validateSignedSafeInt("signed_bit_count", n);
    if (width < 1 || width > 33) {
      throw ContainerError.invalidParameter(
        "signed_bit_count",
        `writeSignedBits width ${width} out of [1, 33]`,
      );
    }
    const vNum = validateSignedSafeInt("val", val);
    const v = BigInt(vNum);
    const minVal = -(1n << BigInt(width - 1));
    const maxVal = (1n << BigInt(width - 1)) - 1n;
    if (v < minVal || v > maxVal) {
      throw ContainerError.invalidParameter(
        "val",
        `signed value ${vNum} out of [${minVal}, ${maxVal}] for width ${width}`,
      );
    }
    const mask = (1n << BigInt(width)) - 1n;
    this.writeBits(Number(v & mask), width);
  }

  /** Write a Rice unary quotient (`zeros` 0-bits followed by a 1-bit). */
  writeUnaryZeros(zeros: number): void {
    let left = validateNonNegSafeInt("zeros", zeros);
    while (left >= 32) {
      this.writeBits(0, 32);
      left -= 32;
    }
    if (left > 0) {
      this.writeBits(0, left);
    }
    this.writeBits(1, 1);
  }

  /** Pad with zero bits to the next byte boundary. */
  alignToByte(): void {
    if (this.bitPos !== 0) {
      this.buf.push(this.acc);
      this.acc = 0;
      this.bitPos = 0;
    }
  }

  /** Pad to byte boundary and return accumulated bytes as `Uint8Array`. */
  intoBytes(): Uint8Array {
    this.alignToByte();
    return new Uint8Array(this.buf);
  }
}

/** Construction options for `StreamInfo`. */
export interface StreamInfoOptions {
  readonly minBlockSize: number;
  readonly maxBlockSize: number;
  readonly minFrameSize: number;
  readonly maxFrameSize: number;
  readonly sampleRateHz: number;
  readonly channels: number;
  readonly bitsPerSample: number;
  readonly totalSamples: number;
  readonly md5: Uint8Array;
}

const streamInfoMd5Internal = new WeakMap<StreamInfo, Uint8Array>();
const validStreamInfos = new WeakSet<StreamInfo>();
const validFlacFiles = new WeakSet<FlacFile>();

/** Decoded immutable FLAC `STREAMINFO` metadata block. */
export class StreamInfo {
  readonly minBlockSize: number;
  readonly maxBlockSize: number;
  readonly minFrameSize: number;
  readonly maxFrameSize: number;
  readonly sampleRateHz: number;
  readonly channels: number;
  readonly bitsPerSample: number;
  readonly totalSamples: number;

  constructor(options: StreamInfoOptions) {
    const rec = assertPlainRecord(options, "StreamInfoOptions");
    const minBlockSize = validateSignedSafeInt(
      "min_block_size",
      readOwnProp(rec, "minBlockSize"),
    );
    const maxBlockSize = validateSignedSafeInt(
      "max_block_size",
      readOwnProp(rec, "maxBlockSize"),
    );
    if (minBlockSize < 16 || maxBlockSize < minBlockSize) {
      throw ContainerError.invalidParameter(
        "block_size",
        `invalid block size bounds min=${minBlockSize} max=${maxBlockSize}`,
      );
    }
    if (maxBlockSize > MAX_FLAC_BLOCK_SIZE) {
      throw ContainerError.limitExceeded(
        "MAX_FLAC_BLOCK_SIZE",
        maxBlockSize,
        MAX_FLAC_BLOCK_SIZE,
      );
    }
    const minFrameSize = validateU24(
      "min_frame_size",
      readOwnProp(rec, "minFrameSize"),
    );
    const maxFrameSize = validateU24(
      "max_frame_size",
      readOwnProp(rec, "maxFrameSize"),
    );
    const sampleRateHz = validateSampleRate(readOwnProp(rec, "sampleRateHz"));
    const channels = validateChannelCount(readOwnProp(rec, "channels"));
    if (channels > MAX_FLAC_CHANNELS) {
      throw ContainerError.limitExceeded(
        "MAX_FLAC_CHANNELS",
        channels,
        MAX_FLAC_CHANNELS,
      );
    }
    const bitsPerSample = validateSignedSafeInt(
      "bits_per_sample",
      readOwnProp(rec, "bitsPerSample"),
    );
    if (!SUPPORTED_FLAC_BPS.has(bitsPerSample)) {
      throw ContainerError.unsupportedFormat(
        `unsupported FLAC subset bits_per_sample ${bitsPerSample}`,
      );
    }
    const totalSamples = validateNonNegSafeInt(
      "total_samples",
      readOwnProp(rec, "totalSamples"),
    );
    if (totalSamples > MAX_FRAMES) {
      throw ContainerError.limitExceeded("MAX_FRAMES", totalSamples, MAX_FRAMES);
    }
    const rawMd5 = readOwnProp(rec, "md5");
    if (!isRealUint8Array(rawMd5) || rawMd5.byteLength !== 16) {
      throw ContainerError.invalidParameter(
        "md5",
        "STREAMINFO md5 must be exactly 16 bytes",
      );
    }
    const cleanMd5 = new Uint8Array(rawMd5.buffer, rawMd5.byteOffset, rawMd5.byteLength);

    this.minBlockSize = minBlockSize;
    this.maxBlockSize = maxBlockSize;
    this.minFrameSize = minFrameSize;
    this.maxFrameSize = maxFrameSize;
    this.sampleRateHz = sampleRateHz;
    this.channels = channels;
    this.bitsPerSample = bitsPerSample;
    this.totalSamples = totalSamples;
    streamInfoMd5Internal.set(this, cleanMd5.slice());
    validStreamInfos.add(this);
    Object.freeze(this);
  }

  /** Return a defensive 16-byte copy of the `STREAMINFO` MD5 digest. */
  get md5(): Uint8Array {
    const internal = streamInfoMd5Internal.get(this);
    return internal ? new Uint8Array(internal) : new Uint8Array(16);
  }
}

function validateU24(field: string, value: unknown): number {
  const v = validateSignedSafeInt(field, value);
  if (v < 0 || v > 0xff_ffff) {
    throw ContainerError.invalidParameter(field, "out of u24");
  }
  return v;
}

/** Decoded immutable FLAC subset container. */
export class FlacFile {
  readonly streamInfo: StreamInfo;
  readonly samples: AudioSamples;

  constructor(streamInfo: StreamInfo, samples: AudioSamples) {
    if (!(streamInfo instanceof StreamInfo) || !validStreamInfos.has(streamInfo)) {
      throw ContainerError.invalidParameter(
        "stream_info",
        `expected StreamInfo, got ${safeFormatValue(streamInfo)}`,
      );
    }
    this.streamInfo = streamInfo;
    this.samples = assertAudioSamples(samples);
    validFlacFiles.add(this);
    Object.freeze(this);
  }
}

function checkI64(val: bigint, context: string): bigint {
  if (val < I64_MIN || val > I64_MAX) {
    throw ContainerError.arithmeticOverflow(context);
  }
  return val;
}

function checkSampleRange(val: bigint, bps: number): number {
  const minV = -(1n << BigInt(bps - 1));
  const maxV = (1n << BigInt(bps - 1)) - 1n;
  if (val < minV || val > maxV) {
    throw ContainerError.arithmeticOverflow(
      "FLAC reconstructed sample exceeds bits_per_sample",
    );
  }
  return Number(val);
}

function parseStreamInfo(payload: Uint8Array): StreamInfo {
  if (payload.byteLength !== 34) {
    throw ContainerError.malformedChunk(
      "STREAMINFO",
      `STREAMINFO must be 34 bytes, got ${payload.byteLength}`,
    );
  }
  const view = viewOf(payload);
  const minBlockSize = view.getUint16(0, false);
  const maxBlockSize = view.getUint16(2, false);
  if (minBlockSize < 16 || maxBlockSize < minBlockSize) {
    throw ContainerError.malformedChunk(
      "STREAMINFO",
      `invalid block size bounds min=${minBlockSize} max=${maxBlockSize}`,
    );
  }
  if (maxBlockSize > MAX_FLAC_BLOCK_SIZE) {
    throw ContainerError.limitExceeded(
      "MAX_FLAC_BLOCK_SIZE",
      maxBlockSize,
      MAX_FLAC_BLOCK_SIZE,
    );
  }
  const minFrameSize = (payload[4] << 16) | (payload[5] << 8) | payload[6];
  const maxFrameSize = (payload[7] << 16) | (payload[8] << 8) | payload[9];
  const packed = view.getBigUint64(10, false);
  const sampleRateHz = validateSampleRate(Number((packed >> 44n) & 0xf_ffffn));
  const channels = Number((packed >> 41n) & 0x7n) + 1;
  validateChannelCount(channels);
  if (channels > MAX_FLAC_CHANNELS) {
    throw ContainerError.limitExceeded(
      "MAX_FLAC_CHANNELS",
      channels,
      MAX_FLAC_CHANNELS,
    );
  }
  const bps = Number((packed >> 36n) & 0x1fn) + 1;
  if (!SUPPORTED_FLAC_BPS.has(bps)) {
    throw ContainerError.unsupportedFormat(
      `unsupported FLAC subset bits_per_sample ${bps}`,
    );
  }
  const totalSamples = Number(packed & ((1n << 36n) - 1n));
  if (totalSamples > MAX_FRAMES) {
    throw ContainerError.limitExceeded("MAX_FRAMES", totalSamples, MAX_FRAMES);
  }
  const md5 = payload.subarray(18, 34);
  return new StreamInfo({
    minBlockSize,
    maxBlockSize,
    minFrameSize,
    maxFrameSize,
    sampleRateHz,
    channels,
    bitsPerSample: bps,
    totalSamples,
    md5,
  });
}

const UTF8_MIN_VALS = new Map<number, bigint>([
  [1, 1n << 7n],
  [2, 1n << 11n],
  [3, 1n << 16n],
  [4, 1n << 21n],
  [5, 1n << 26n],
  [6, 1n << 31n],
]);

/** Read FLAC UTF-8 coded frame/sample number (`u36` / `u64`). */
export function readFlacUtf8U64(r: BitReader): bigint {
  if (!(r instanceof BitReader) || !validBitReaders.has(r)) {
    throw ContainerError.invalidParameter(
      "reader",
      `expected BitReader, got ${safeFormatValue(r)}`,
    );
  }
  const first = r.readAlignedU8();
  if ((first & 0x80) === 0) {
    return BigInt(first);
  }
  let extra: number;
  if ((first & 0xe0) === 0xc0) extra = 1;
  else if ((first & 0xf0) === 0xe0) extra = 2;
  else if ((first & 0xf8) === 0xf0) extra = 3;
  else if ((first & 0xfc) === 0xf8) extra = 4;
  else if ((first & 0xfe) === 0xfc) extra = 5;
  else if (first === 0xfe) extra = 6;
  else {
    throw ContainerError.malformedChunk(
      "FLAC frame header",
      `invalid UTF-8 coded integer lead byte 0x${first.toString(16).padStart(2, "0")}`,
    );
  }
  const mask = extra === 6 ? 0x01 : (1 << (6 - extra)) - 1;
  let val = BigInt(first & mask);
  for (let i = 0; i < extra; i++) {
    const cont = r.readAlignedU8();
    if ((cont & 0xc0) !== 0x80) {
      throw ContainerError.malformedChunk(
        "FLAC frame header",
        `invalid UTF-8 continuation byte 0x${cont.toString(16).padStart(2, "0")}`,
      );
    }
    val = (val << 6n) | BigInt(cont & 0x3f);
  }
  const minVal = UTF8_MIN_VALS.get(extra) ?? 0n;
  if (val < minVal) {
    throw ContainerError.malformedChunk(
      "FLAC frame header",
      `overlong UTF-8 coded integer ${val} in ${extra + 1} bytes`,
    );
  }
  return val;
}

function writeUtf8U64(out: number[], val: number): void {
  if (val < 0x80) {
    out.push(val);
  } else if (val < 1 << 11) {
    out.push(0xc0 | (val >>> 6), 0x80 | (val & 0x3f));
  } else if (val < 1 << 16) {
    out.push(
      0xe0 | (val >>> 12),
      0x80 | ((val >>> 6) & 0x3f),
      0x80 | (val & 0x3f),
    );
  } else if (val < 1 << 21) {
    out.push(
      0xf0 | (val >>> 18),
      0x80 | ((val >>> 12) & 0x3f),
      0x80 | ((val >>> 6) & 0x3f),
      0x80 | (val & 0x3f),
    );
  } else if (val < 1 << 26) {
    out.push(
      0xf8 | (val >>> 24),
      0x80 | ((val >>> 18) & 0x3f),
      0x80 | ((val >>> 12) & 0x3f),
      0x80 | ((val >>> 6) & 0x3f),
      0x80 | (val & 0x3f),
    );
  } else {
    const bv = BigInt(val);
    if (bv < 1n << 31n) {
      out.push(
        0xfc | Number(bv >> 30n),
        0x80 | Number((bv >> 24n) & 0x3fn),
        0x80 | Number((bv >> 18n) & 0x3fn),
        0x80 | Number((bv >> 12n) & 0x3fn),
        0x80 | Number((bv >> 6n) & 0x3fn),
        0x80 | Number(bv & 0x3fn),
      );
    } else if (bv < 1n << 36n) {
      out.push(
        0xfe,
        0x80 | Number((bv >> 30n) & 0x3fn),
        0x80 | Number((bv >> 24n) & 0x3fn),
        0x80 | Number((bv >> 18n) & 0x3fn),
        0x80 | Number((bv >> 12n) & 0x3fn),
        0x80 | Number((bv >> 6n) & 0x3fn),
        0x80 | Number(bv & 0x3fn),
      );
    } else {
      throw ContainerError.limitExceeded("FLAC_UTF8_U36", bv, (1n << 36n) - 1n);
    }
  }
}

function decodeResidual(
  r: BitReader,
  blockSize: number,
  predictorOrder: number,
  work: WorkBudget,
): bigint[] {
  const codingMethod = r.readBits(2);
  let paramBits: number;
  if (codingMethod === 0) {
    paramBits = 4;
  } else if (codingMethod === 1) {
    paramBits = 5;
  } else {
    throw ContainerError.unsupportedFormat(
      `reserved FLAC residual coding method ${codingMethod}`,
    );
  }
  const escapeParam = (1 << paramBits) - 1;
  const partitionOrder = r.readBits(4);
  const partCount = Number(
    validateFlacRicePartition(
      BigInt(blockSize),
      BigInt(predictorOrder),
      BigInt(partitionOrder),
    ).partitions,
  );
  const samplesPerPart = blockSize / partCount;
  const residuals: bigint[] = new Array(blockSize - predictorOrder);
  let resIdx = 0;

  for (let p = 0; p < partCount; p++) {
    const count = p === 0 ? samplesPerPart - predictorOrder : samplesPerPart;
    work.charge(count + 1);
    const riceParam = r.readBits(paramBits);
    if (riceParam === escapeParam) {
      const unencodedBps = r.readBits(5);
      for (let i = 0; i < count; i++) {
        const v =
          unencodedBps === 0 ? 0n : BigInt(r.readSignedBits(unencodedBps));
        residuals[resIdx++] = v;
      }
    } else {
      const k = BigInt(riceParam);
      for (let i = 0; i < count; i++) {
        const q = r.readUnaryZeros(MAX_RICE_QUOTIENT);
        work.charge(q + 1);
        const rem = BigInt(r.readBits(riceParam));
        const folded = (BigInt(q) << k) | rem;
        if (folded > 0xffff_ffff_ffff_ffffn) {
          throw ContainerError.arithmeticOverflow("FLAC Rice quotient shift");
        }
        const signed =
          (folded & 1n) === 0n ? folded >> 1n : -(folded >> 1n) - 1n;
        residuals[resIdx++] = checkI64(signed, "FLAC Rice residual");
      }
    }
  }
  return residuals;
}

function decodeSubframe(
  r: BitReader,
  blockSize: number,
  channelBps: number,
  work: WorkBudget,
): number[] {
  if (r.readBit() !== 0) {
    throw ContainerError.malformedChunk(
      "FLAC subframe",
      "subframe header leading padding bit must be 0",
    );
  }
  const subframeType = r.readBits(6);
  const hasWasted = r.readBit();
  let wastedBits = 0;
  if (hasWasted === 1) {
    const w = r.readUnaryZeros(channelBps) + 1;
    if (w >= channelBps) {
      throw ContainerError.malformedChunk(
        "FLAC subframe",
        "wasted bits >= channel_bps",
      );
    }
    wastedBits = w;
  }
  const effBps = channelBps - wastedBits;
  if (effBps === 0 || effBps > 32) {
    throw ContainerError.unsupportedFormat(
      `invalid effective FLAC subframe bit depth ${effBps}`,
    );
  }

  let out: number[];
  if (subframeType === 0) {
    work.charge(blockSize);
    const val = r.readSignedBits(effBps);
    out = new Array<number>(blockSize).fill(val);
  } else if (subframeType === 1) {
    work.charge(blockSize);
    out = new Array<number>(blockSize);
    for (let i = 0; i < blockSize; i++) {
      out[i] = r.readSignedBits(effBps);
    }
  } else if (subframeType >= 8 && subframeType <= 12) {
    const order = subframeType - 8;
    validateFlacBlockBounds(BigInt(blockSize), BigInt(order));
    const buf: bigint[] = new Array(blockSize);
    for (let i = 0; i < order; i++) {
      buf[i] = BigInt(r.readSignedBits(effBps));
    }
    const res = decodeResidual(r, blockSize, order, work);
    work.charge((blockSize - order) * Math.max(1, order));
    out = new Array<number>(blockSize);
    for (let i = 0; i < order; i++) {
      out[i] = checkSampleRange(buf[i], effBps);
    }
    for (let k = 0; k < res.length; k++) {
      const i = order + k;
      let pred = 0n;
      if (order === 1) {
        pred = buf[i - 1];
      } else if (order === 2) {
        pred = checkI64(
          2n * buf[i - 1] - buf[i - 2],
          "FLAC FIXED order-2 predictor",
        );
      } else if (order === 3) {
        pred = checkI64(
          3n * (buf[i - 1] - buf[i - 2]) + buf[i - 3],
          "FLAC FIXED order-3 predictor",
        );
      } else if (order === 4) {
        pred = checkI64(
          4n * (buf[i - 1] + buf[i - 3]) - 6n * buf[i - 2] - buf[i - 4],
          "FLAC FIXED order-4 predictor",
        );
      }
      const sample = checkI64(pred + res[k], "FLAC FIXED reconstruction");
      checkSampleRange(sample, effBps);
      buf[i] = sample;
      out[i] = Number(sample);
    }
  } else if (subframeType >= 32 && subframeType <= 63) {
    const order = subframeType - 32 + 1;
    validateFlacBlockBounds(BigInt(blockSize), BigInt(order));
    const buf: bigint[] = new Array(blockSize);
    for (let i = 0; i < order; i++) {
      buf[i] = BigInt(r.readSignedBits(effBps));
    }
    const rawPrec = r.readBits(4);
    if (rawPrec === 15) {
      throw ContainerError.malformedChunk(
        "FLAC LPC",
        "invalid QLP precision 15 (0b1111)",
      );
    }
    const qlpPrec = rawPrec + 1;
    const qlpShift = r.readSignedBits(5);
    if (qlpShift < 0 || qlpShift > 31) {
      throw ContainerError.malformedChunk(
        "FLAC LPC",
        `invalid FLAC subset LPC shift ${qlpShift}`,
      );
    }
    const coeffs: bigint[] = new Array(order);
    for (let j = 0; j < order; j++) {
      coeffs[j] = BigInt(r.readSignedBits(qlpPrec));
    }
    const res = decodeResidual(r, blockSize, order, work);
    work.charge((blockSize - order) * Math.max(1, order));
    const shiftBig = BigInt(qlpShift);
    out = new Array<number>(blockSize);
    for (let i = 0; i < order; i++) {
      out[i] = checkSampleRange(buf[i], effBps);
    }
    for (let k = 0; k < res.length; k++) {
      const i = order + k;
      let acc = 0n;
      for (let j = 0; j < order; j++) {
        const prod = checkI64(coeffs[j] * buf[i - 1 - j], "FLAC LPC multiply");
        acc = checkI64(acc + prod, "FLAC LPC accumulate");
      }
      const pred = acc >> shiftBig;
      const sample = checkI64(pred + res[k], "FLAC LPC reconstruction");
      checkSampleRange(sample, effBps);
      buf[i] = sample;
      out[i] = Number(sample);
    }
  } else {
    throw ContainerError.unsupportedFormat(
      `reserved FLAC subframe type ${subframeType}`,
    );
  }

  if (wastedBits > 0) {
    work.charge(blockSize);
    const wShift = BigInt(wastedBits);
    for (let idx = 0; idx < out.length; idx++) {
      const shifted = checkI64(BigInt(out[idx]) << wShift, "FLAC wasted bits restore");
      out[idx] = checkSampleRange(shifted, channelBps);
    }
  }
  return out;
}

const SR_CODE_TABLE = new Map<number, number>([
  [1, 88_200],
  [2, 176_400],
  [3, 192_000],
  [4, 8_000],
  [5, 16_000],
  [6, 22_050],
  [7, 24_000],
  [8, 32_000],
  [9, 44_100],
  [10, 48_000],
  [11, 96_000],
]);

const BPS_CODE_MAP = new Map<number, number>([
  [1, 8],
  [2, 12],
  [4, 16],
  [5, 20],
  [6, 24],
]);

function decodeBlockSize(r: BitReader, bsCode: number): number {
  if (bsCode === 0) {
    throw ContainerError.malformedChunk(
      "FLAC frame header",
      "reserved block_size code 0",
    );
  }
  if (bsCode === 1) return 192;
  if (bsCode >= 2 && bsCode <= 5) return 576 * (1 << (bsCode - 2));
  if (bsCode === 6) return r.readAlignedU8() + 1;
  if (bsCode === 7) {
    const hi = r.readAlignedU8();
    const lo = r.readAlignedU8();
    return ((hi << 8) | lo) + 1;
  }
  return 256 * (1 << (bsCode - 8));
}

function decodeFrameSr(r: BitReader, srCode: number, streamSr: number): number {
  if (srCode === 0) return streamSr;
  const fixed = SR_CODE_TABLE.get(srCode);
  if (fixed !== undefined) return fixed;
  if (srCode === 12) return r.readAlignedU8() * 1_000;
  if (srCode === 13) {
    const hi = r.readAlignedU8();
    const lo = r.readAlignedU8();
    return (hi << 8) | lo;
  }
  if (srCode === 14) {
    const hi = r.readAlignedU8();
    const lo = r.readAlignedU8();
    return ((hi << 8) | lo) * 10;
  }
  throw ContainerError.malformedChunk(
    "FLAC frame header",
    "invalid sample_rate code 15",
  );
}

type ChannelMode = "independent" | "left_side" | "right_side" | "mid_side";

function decodeChannelAssignment(chCode: number): readonly [ChannelMode, number] {
  if (chCode >= 0 && chCode <= 7) return ["independent", chCode + 1];
  if (chCode === 8) return ["left_side", 2];
  if (chCode === 9) return ["right_side", 2];
  if (chCode === 10) return ["mid_side", 2];
  throw ContainerError.unsupportedFormat(
    `reserved FLAC channel assignment ${chCode}`,
  );
}

function decodeFrameBps(bpsCode: number, streamBps: number): number {
  if (bpsCode === 0) return streamBps;
  const mapped = BPS_CODE_MAP.get(bpsCode);
  if (mapped !== undefined) return mapped;
  throw ContainerError.unsupportedFormat(
    `reserved FLAC subset sample size code ${bpsCode}`,
  );
}

function decorrelateFrame(
  mode: ChannelMode,
  rawSubframes: number[][],
  decodedChannels: number[][],
  blockSize: number,
  frameBps: number,
): void {
  if (mode === "independent") {
    for (let chIdx = 0; chIdx < rawSubframes.length; chIdx++) {
      const sub = rawSubframes[chIdx];
      const dst = decodedChannels[chIdx];
      for (let i = 0; i < sub.length; i++) {
        dst.push(checkSampleRange(BigInt(sub[i]), frameBps));
      }
    }
  } else if (mode === "left_side") {
    const left = rawSubframes[0];
    const side = rawSubframes[1];
    for (let i = 0; i < blockSize; i++) {
      const l = BigInt(left[i]);
      const s = BigInt(side[i]);
      decodedChannels[0].push(checkSampleRange(l, frameBps));
      decodedChannels[1].push(checkSampleRange(l - s, frameBps));
    }
  } else if (mode === "right_side") {
    const side = rawSubframes[0];
    const right = rawSubframes[1];
    for (let i = 0; i < blockSize; i++) {
      const s = BigInt(side[i]);
      const r = BigInt(right[i]);
      decodedChannels[0].push(checkSampleRange(r + s, frameBps));
      decodedChannels[1].push(checkSampleRange(r, frameBps));
    }
  } else {
    const midArr = rawSubframes[0];
    const sideArr = rawSubframes[1];
    for (let i = 0; i < blockSize; i++) {
      const side = BigInt(sideArr[i]);
      const mid =
        checkI64(BigInt(midArr[i]) << 1n, "FLAC MID_SIDE shift") | (side & 1n);
      decodedChannels[0].push(checkSampleRange((mid + side) >> 1n, frameBps));
      decodedChannels[1].push(checkSampleRange((mid - side) >> 1n, frameBps));
    }
  }
}

/** Parse a lossless FLAC subset stream into a validated frozen `FlacFile`. */
export function parseFlac(data: Uint8Array, budget?: WorkBudget): FlacFile {
  const bytes = validateBytesInput(data, "FLAC container");
  const work = resolveWorkBudget(budget);
  validateContainerBytes(BigInt(bytes.byteLength));
  if (bytes.byteLength < 42) {
    throw ContainerError.truncatedInput("FLAC header", 42, bytes.byteLength);
  }
  if (fourccFromBytes(bytes, 0) !== FLAC_MAGIC) {
    throw ContainerError.invalidMagic(FLAC_MAGIC, bytes.subarray(0, 4));
  }

  let pos = 4;
  let blockCount = 0;
  let streamInfo: StreamInfo | null = null;

  while (true) {
    work.charge(1);
    blockCount = Number(validateChunkBudget(BigInt(blockCount), 1n).chunks);
    if (blockCount > MAX_CHUNKS) {
      throw ContainerError.limitExceeded("MAX_CHUNKS", blockCount, MAX_CHUNKS);
    }
    if (pos + 4 > bytes.byteLength) {
      throw ContainerError.truncatedInput(
        "FLAC metadata block header",
        pos + 4,
        bytes.byteLength,
      );
    }
    const header = bytes[pos];
    const isLast = (header & 0x80) !== 0;
    const blockType = header & 0x7f;
    if (blockType === 127) {
      throw ContainerError.malformedChunk(
        "FLAC metadata",
        "invalid metadata block type 127",
      );
    }
    const blockLen =
      (bytes[pos + 1] << 16) | (bytes[pos + 2] << 8) | bytes[pos + 3];
    const payloadStart = pos + 4;
    const payloadEnd = payloadStart + blockLen;
    if (payloadEnd > bytes.byteLength) {
      throw ContainerError.truncatedInput(
        "FLAC metadata block payload",
        payloadEnd,
        bytes.byteLength,
      );
    }
    if (blockType === 0) {
      if (streamInfo !== null) {
        throw ContainerError.duplicateChunk("STMI");
      }
      streamInfo = parseStreamInfo(bytes.subarray(payloadStart, payloadEnd));
    } else if (streamInfo === null) {
      throw ContainerError.malformedChunk(
        "STREAMINFO",
        "STREAMINFO must be the first FLAC metadata block",
      );
    }
    pos = payloadEnd;
    if (isLast) break;
  }

  if (streamInfo === null) {
    throw ContainerError.malformedChunk("FLAC", "missing STREAMINFO metadata block");
  }

  const channels = streamInfo.channels;
  const decodedChannels: number[][] = [];
  for (let c = 0; c < channels; c++) decodedChannels.push([]);
  let totalDecodedFrames = 0;

  while (pos < bytes.byteLength) {
    work.charge(1);
    const frameStart = pos;
    const r = new BitReader(bytes.subarray(frameStart));

    const sync = r.readBits(14);
    if (sync !== 0x3ffe) {
      const b1 = frameStart + 1 < bytes.byteLength ? bytes[frameStart + 1] : 0;
      throw ContainerError.invalidMagic(
        "FLAC sync 0x3FFE",
        new Uint8Array([bytes[frameStart], b1, 0, 0]),
      );
    }
    if (r.readBit() !== 0) {
      throw ContainerError.malformedChunk(
        "FLAC frame header",
        "frame header reserved bit must be 0",
      );
    }
    r.readBit(); // variable_block_size flag
    const bsCode = r.readBits(4);
    const srCode = r.readBits(4);
    const chCode = r.readBits(4);
    const bpsCode = r.readBits(3);
    if (r.readBit() !== 0) {
      throw ContainerError.malformedChunk(
        "FLAC frame header",
        "frame header trailing reserved bit must be 0",
      );
    }

    readFlacUtf8U64(r);
    const blockSize = decodeBlockSize(r, bsCode);
    if (blockSize > MAX_FLAC_BLOCK_SIZE) {
      throw ContainerError.limitExceeded(
        "MAX_FLAC_BLOCK_SIZE",
        blockSize,
        MAX_FLAC_BLOCK_SIZE,
      );
    }
    if (blockSize > streamInfo.maxBlockSize) {
      throw ContainerError.malformedChunk(
        "FLAC frame header",
        `frame block_size ${blockSize} exceeds STREAMINFO max_block_size ${streamInfo.maxBlockSize}`,
      );
    }

    const frameSr = decodeFrameSr(r, srCode, streamInfo.sampleRateHz);
    validateSampleRate(frameSr);
    if (frameSr !== streamInfo.sampleRateHz) {
      throw ContainerError.malformedChunk(
        "FLAC frame header",
        `frame sample_rate_hz ${frameSr} != STREAMINFO sample_rate_hz ${streamInfo.sampleRateHz}`,
      );
    }

    const [mode, frameCh] = decodeChannelAssignment(chCode);
    if (frameCh !== channels) {
      throw ContainerError.malformedChunk(
        "FLAC frame header",
        `frame channel count ${frameCh} != STREAMINFO channels ${channels}`,
      );
    }

    const frameBps = decodeFrameBps(bpsCode, streamInfo.bitsPerSample);
    if (frameBps !== streamInfo.bitsPerSample) {
      throw ContainerError.malformedChunk(
        "FLAC frame header",
        `frame bits_per_sample ${frameBps} != STREAMINFO bits_per_sample ${streamInfo.bitsPerSample}`,
      );
    }

    const headerEndRel = r.bytePos();
    const expectedCrc8 = flacCrc8(
      bytes.subarray(frameStart, frameStart + headerEndRel),
    );
    const actualCrc8 = r.readAlignedU8();
    if (expectedCrc8 !== actualCrc8) {
      throw ContainerError.crcMismatch("CRC-8", expectedCrc8, actualCrc8);
    }

    const nextFrames = totalDecodedFrames + blockSize;
    if (nextFrames > MAX_FRAMES) {
      throw ContainerError.limitExceeded("MAX_FRAMES", nextFrames, MAX_FRAMES);
    }

    const rawSubframes: number[][] = [];
    for (let chIdx = 0; chIdx < channels; chIdx++) {
      const isSideExtra =
        (mode === "left_side" && chIdx === 1) ||
        (mode === "right_side" && chIdx === 0) ||
        (mode === "mid_side" && chIdx === 1);
      const subBps = isSideExtra ? frameBps + 1 : frameBps;
      rawSubframes.push(decodeSubframe(r, blockSize, subBps, work));
    }

    r.alignToByteZeroPad();
    const bodyEndRel = r.bytePos();
    work.charge(bodyEndRel + 2);
    const expectedCrc16 = flacCrc16(
      bytes.subarray(frameStart, frameStart + bodyEndRel),
    );
    const hi = r.readAlignedU8();
    const lo = r.readAlignedU8();
    const actualCrc16 = (hi << 8) | lo;
    if (expectedCrc16 !== actualCrc16) {
      throw ContainerError.crcMismatch("CRC-16", expectedCrc16, actualCrc16);
    }

    decorrelateFrame(
      mode,
      rawSubframes,
      decodedChannels,
      blockSize,
      frameBps,
    );
    totalDecodedFrames = nextFrames;
    pos = frameStart + r.bytePos();
  }

  if (
    streamInfo.totalSamples !== 0 &&
    totalDecodedFrames !== streamInfo.totalSamples
  ) {
    throw ContainerError.malformedChunk(
      "FLAC",
      `decoded ${totalDecodedFrames} frames != STREAMINFO total_samples ${streamInfo.totalSamples}`,
    );
  }

  const streamMd5 = streamInfo.md5;
  let md5NonZero = false;
  for (let i = 0; i < 16; i++) {
    if (streamMd5[i] !== 0) {
      md5NonZero = true;
      break;
    }
  }
  if (md5NonZero) {
    const actualMd5 = computePcmMd5(
      decodedChannels,
      totalDecodedFrames,
      streamInfo.bitsPerSample,
    );
    let match = true;
    for (let i = 0; i < 16; i++) {
      if (actualMd5[i] !== streamMd5[i]) {
        match = false;
        break;
      }
    }
    if (!match) {
      const expU32 = viewOf(streamMd5).getUint32(0, false);
      const actU32 = viewOf(actualMd5).getUint32(0, false);
      throw ContainerError.crcMismatch("MD5", expU32, actU32);
    }
  }

  return new FlacFile(
    streamInfo,
    AudioSamples.intPcm(streamInfo.bitsPerSample, decodedChannels),
  );
}

function encodeRiceResiduals(
  w: BitWriter,
  residuals: readonly bigint[],
  blockSize: number,
  predictorOrder: number,
): void {
  validateFlacRicePartition(
    BigInt(blockSize),
    BigInt(predictorOrder),
    0n,
  );
  if (residuals.length === 0) {
    w.writeBits(0, 2);
    w.writeBits(0, 4);
    w.writeBits(0, 4);
    return;
  }

  let maxFolded = 0n;
  for (let i = 0; i < residuals.length; i++) {
    const rv = residuals[i];
    const folded = rv >= 0n ? rv * 2n : -rv * 2n - 1n;
    if (folded > maxFolded) maxFolded = folded;
  }

  let bestK = 0;
  while (bestK < 30 && maxFolded >> BigInt(bestK) > 2048n) {
    bestK++;
  }

  if (bestK <= 14) {
    w.writeBits(0, 2);
    w.writeBits(0, 4);
    w.writeBits(bestK, 4);
  } else if (bestK <= 30) {
    w.writeBits(1, 2);
    w.writeBits(0, 4);
    w.writeBits(bestK, 5);
  } else {
    let needBits = 1;
    for (let i = 0; i < residuals.length; i++) {
      let absVal = residuals[i] < 0n ? -residuals[i] : residuals[i];
      let bitLen = 0;
      while (absVal > 0n) {
        bitLen++;
        absVal >>= 1n;
      }
      if (bitLen + 1 > needBits) needBits = bitLen + 1;
    }
    const unencodedBps = Math.min(needBits, 31);
    w.writeBits(1, 2);
    w.writeBits(0, 4);
    w.writeBits(31, 5);
    w.writeBits(unencodedBps, 5);
    for (let i = 0; i < residuals.length; i++) {
      w.writeSignedBits(Number(residuals[i]), unencodedBps);
    }
    return;
  }

  const kBig = BigInt(bestK);
  const remMask = (1n << kBig) - 1n;
  for (let i = 0; i < residuals.length; i++) {
    const rv = residuals[i];
    const folded = rv >= 0n ? rv * 2n : -rv * 2n - 1n;
    w.writeUnaryZeros(Number(folded >> kBig));
    w.writeBits(Number(folded & remMask), bestK);
  }
}

function encodeSubframeInto(
  bw: BitWriter,
  samples: readonly number[],
  bps: number,
): void {
  const n = samples.length;
  const first = samples[0];
  let allSame = true;
  for (let i = 1; i < n; i++) {
    if (samples[i] !== first) {
      allSame = false;
      break;
    }
  }
  if (allSame) {
    bw.writeBits(0, 1);
    bw.writeBits(0, 6);
    bw.writeBits(0, 1);
    bw.writeSignedBits(first, bps);
    return;
  }

  let bestBits = n * bps + 8;
  let bestOrder: number | null = null;
  let bestRes: bigint[] = [];

  for (let order = 0; order <= 4; order++) {
    if (order > n) break;
    const res: bigint[] = [];
    let ok = true;
    for (let i = order; i < n; i++) {
      let pred = 0n;
      const si1 = i >= 1 ? BigInt(samples[i - 1]) : 0n;
      const si2 = i >= 2 ? BigInt(samples[i - 2]) : 0n;
      const si3 = i >= 3 ? BigInt(samples[i - 3]) : 0n;
      const si4 = i >= 4 ? BigInt(samples[i - 4]) : 0n;
      if (order === 1) {
        pred = si1;
      } else if (order === 2) {
        pred = 2n * si1 - si2;
      } else if (order === 3) {
        pred = 3n * (si1 - si2) + si3;
      } else if (order === 4) {
        pred = 4n * (si1 + si3) - 6n * si2 - si4;
      }
      const rVal = BigInt(samples[i]) - pred;
      if (pred < I64_MIN || pred > I64_MAX || rVal < I64_MIN || rVal > I64_MAX) {
        ok = false;
        break;
      }
      res.push(rVal);
    }
    if (!ok) continue;

    const probe = new BitWriter();
    probe.writeBits(0, 1);
    probe.writeBits(8 + order, 6);
    probe.writeBits(0, 1);
    for (let w = 0; w < order; w++) {
      probe.writeSignedBits(samples[w], bps);
    }
    encodeRiceResiduals(probe, res, n, order);
    const bits = probe.bitLength();
    if (bits < bestBits) {
      bestBits = bits;
      bestOrder = order;
      bestRes = res;
    }
  }

  if (bestOrder === null) {
    bw.writeBits(0, 1);
    bw.writeBits(1, 6);
    bw.writeBits(0, 1);
    for (let i = 0; i < n; i++) {
      bw.writeSignedBits(samples[i], bps);
    }
  } else {
    bw.writeBits(0, 1);
    bw.writeBits(8 + bestOrder, 6);
    bw.writeBits(0, 1);
    for (let w = 0; w < bestOrder; w++) {
      bw.writeSignedBits(samples[w], bps);
    }
    encodeRiceResiduals(bw, bestRes, n, bestOrder);
  }
}

const BS_EXACT_CODES = new Map<number, number>([
  [192, 1],
  [576, 2],
  [1152, 3],
  [2304, 4],
  [4608, 5],
  [256, 8],
  [512, 9],
  [1024, 10],
  [2048, 11],
  [4096, 12],
  [8192, 13],
  [16384, 14],
  [32768, 15],
]);

const SR_EXACT_CODES = new Map<number, number>([
  [88_200, 1],
  [176_400, 2],
  [192_000, 3],
  [8_000, 4],
  [16_000, 5],
  [22_050, 6],
  [24_000, 7],
  [32_000, 8],
  [44_100, 9],
  [48_000, 10],
  [96_000, 11],
]);

const ENCODE_BPS_CODES = new Map<number, number>([
  [8, 1],
  [12, 2],
  [16, 4],
  [20, 5],
  [24, 6],
]);

/** Encode integer `AudioSamples` into a lossless FLAC subset stream. */
export function encodeFlac(
  sampleRateHz: number,
  samples: AudioSamples,
  budget?: WorkBudget,
): Uint8Array {
  const work = resolveWorkBudget(budget);
  const sr = validateSampleRate(sampleRateHz);
  const smp = assertAudioSamples(samples);
  const [channels, frameCount] = smp.dimensions();
  if (channels > MAX_FLAC_CHANNELS) {
    throw ContainerError.limitExceeded(
      "MAX_FLAC_CHANNELS",
      channels,
      MAX_FLAC_CHANNELS,
    );
  }
  if (smp.kind !== "int") {
    throw ContainerError.unsupportedFormat(
      "FLAC subset only encodes integer PCM samples",
    );
  }
  const bps = smp.bitsPerSample;
  if (!SUPPORTED_FLAC_BPS.has(bps)) {
    throw ContainerError.unsupportedFormat(
      `FLAC subset supports 8/12/16/20/24-bit PCM, got ${bps}`,
    );
  }
  work.charge(frameCount * channels + 1);

  const chData = getAudioSamplesInternal(smp);
  for (let c = 0; c < channels; c++) {
    const ch = chData[c];
    for (let f = 0; f < frameCount; f++) {
      checkSampleRange(BigInt(ch[f]), bps);
    }
  }

  const md5 = computePcmMd5(chData, frameCount, bps);
  const blockSizeCfg = Math.min(4_096, Math.max(16, frameCount));
  const minBlockSize = Math.min(MAX_FLAC_BLOCK_SIZE, Math.max(16, blockSizeCfg));
  const maxBlockSize = minBlockSize;

  const framesBytes: number[] = [];
  let minFrameSz = 0xff_ffff;
  let maxFrameSz = 0;
  let frameIdx = 0;
  let offset = 0;
  const bpsCode = ENCODE_BPS_CODES.get(bps) ?? 4;

  while (offset < frameCount) {
    const bs = Math.min(frameCount - offset, blockSizeCfg);
    const frame: number[] = [0xff, 0xf8];

    const exactBs = BS_EXACT_CODES.get(bs);
    const bsCode = exactBs !== undefined ? exactBs : bs <= 256 ? 6 : 7;

    const exactSr = SR_EXACT_CODES.get(sr);
    let srCode: number;
    if (exactSr !== undefined) {
      srCode = exactSr;
    } else if (sr % 1000 === 0 && sr / 1000 <= 255) {
      srCode = 12;
    } else if (sr <= 65_535) {
      srCode = 13;
    } else if (sr % 10 === 0 && sr / 10 <= 65_535) {
      srCode = 14;
    } else {
      srCode = 0;
    }

    frame.push((bsCode << 4) | srCode);
    const useMidSide = channels === 2;
    const chCode = useMidSide ? 10 : channels - 1;
    frame.push((chCode << 4) | (bpsCode << 1));
    writeUtf8U64(frame, frameIdx);
    if (bsCode === 6) {
      frame.push(bs - 1);
    } else if (bsCode === 7) {
      const v = bs - 1;
      frame.push((v >>> 8) & 0xff, v & 0xff);
    }
    if (srCode === 12) {
      frame.push(sr / 1000);
    } else if (srCode === 13) {
      frame.push((sr >>> 8) & 0xff, sr & 0xff);
    } else if (srCode === 14) {
      const v = sr / 10;
      frame.push((v >>> 8) & 0xff, v & 0xff);
    }

    frame.push(flacCrc8(new Uint8Array(frame)));
    const bw = new BitWriter();
    if (useMidSide) {
      const mid = new Array<number>(bs);
      const side = new Array<number>(bs);
      for (let i = 0; i < bs; i++) {
        const l = chData[0][offset + i];
        const r = chData[1][offset + i];
        mid[i] = (l + r) >> 1;
        side[i] = l - r;
      }
      encodeSubframeInto(bw, mid, bps);
      encodeSubframeInto(bw, side, bps + 1);
    } else {
      for (let c = 0; c < channels; c++) {
        const slice = new Array<number>(bs);
        for (let i = 0; i < bs; i++) {
          slice[i] = chData[c][offset + i];
        }
        encodeSubframeInto(bw, slice, bps);
      }
    }
    const subBytes = bw.intoBytes();
    for (let i = 0; i < subBytes.byteLength; i++) {
      frame.push(subBytes[i]);
    }
    const crc16 = flacCrc16(new Uint8Array(frame));
    frame.push((crc16 >>> 8) & 0xff, crc16 & 0xff);

    const fsz = frame.length;
    if (fsz > 0xff_ffff) {
      throw ContainerError.arithmeticOverflow("FLAC frame size");
    }
    if (fsz < minFrameSz) minFrameSz = fsz;
    if (fsz > maxFrameSz) maxFrameSz = fsz;
    for (let i = 0; i < fsz; i++) {
      framesBytes.push(frame[i]);
    }
    offset += bs;
    frameIdx++;
  }

  if (frameCount === 0) {
    minFrameSz = 0;
    maxFrameSz = 0;
  }

  const totalLen = 42 + framesBytes.length;
  validateContainerBytes(BigInt(totalLen));
  const out = new Uint8Array(totalLen);
  writeFourcc(out, 0, FLAC_MAGIC);
  out[4] = 0x80; // is_last = true, block_type = 0 (STREAMINFO)
  out[5] = 0;
  out[6] = 0;
  out[7] = 34;

  const view = viewOf(out);
  view.setUint16(8, minBlockSize, false);
  view.setUint16(10, maxBlockSize, false);
  out[12] = (minFrameSz >>> 16) & 0xff;
  out[13] = (minFrameSz >>> 8) & 0xff;
  out[14] = minFrameSz & 0xff;
  out[15] = (maxFrameSz >>> 16) & 0xff;
  out[16] = (maxFrameSz >>> 8) & 0xff;
  out[17] = maxFrameSz & 0xff;

  const packed =
    (BigInt(sr) << 44n) |
    (BigInt(channels - 1) << 41n) |
    (BigInt(bps - 1) << 36n) |
    BigInt(frameCount);
  view.setBigUint64(18, packed, false);
  out.set(md5, 26);
  out.set(framesBytes, 42);

  return out;
}
