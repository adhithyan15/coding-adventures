/**
 * Multi-resolution waveform mipmap peak pyramid (`AUD07`).
 *
 * ## Literate Design
 *
 * `WaveformPyramid` maintains up to `MAX_LEVELS` (`20`) mipmap levels with
 * strides `2^k` (`k in 0..20`) for up to `MAX_CHANNELS` (`16`) audio channels
 * and `MAX_SOURCE_FRAMES` (`2^28`) frames per channel:
 *
 * - **Incremental construction (`pushChunk`)**: appends new chunks and stages
 *   only the newly appended slices plus at most one overwritten tail block per
 *   level across `1..MAX_LEVELS` (`O(chunk_frames)`, zero full-pyramid clone).
 * - **Incremental dirty-range recompute (`updateDirtyRange`)**: overwrites
 *   `[startFrame, endFrame)` and propagates only the dirty ancestor blocks
 *   upward (`O(dirty_len + MAX_LEVELS)`).
 * - **`O(log N)` zoom/pan queries (`queryPeaks`)**: selects the coarsest mip
 *   level whose `stride <= max(1, floor(span / numBuckets))` and performs a
 *   bounded iterative segment-tree reduction over `[bStart, bEnd)` (**CWE-674**),
 *   guaranteeing exact sample `min`/`max` extrema and non-negative
 *   FTZ-canonicalized `rms`.
 * - **Transactional atomicity**: all parameters, sequence types, cumulative
 *   `MAX_ALLOC_BYTES`, and `WorkBudget` checks complete before mutating state.
 */

import { WorkBudget, resolveWorkBudget } from "./budget.js";
import {
  MAX_CHANNELS,
  MAX_CHUNK_FRAMES,
  MAX_LEVELS,
  MAX_QUERY_BINS,
  MAX_SOURCE_FRAMES,
  PeaksError,
  SampleSequence,
  SequenceHeader,
  WAVEFORM_PEAK_BYTES,
  assertPlainRecord,
  canonicalizeSampleF32,
  canonicalizeSampleF64ToF32,
  checkedAllocCount,
  copyDenseArray,
  flushFtzF32,
  isRealInt32Array,
  readDenseElement,
  readOwnProp,
  safeFormatValue,
  validateChannelCount,
  validateNonNegSafeInt,
  validateSampleRate,
  validateSequenceHeader,
  validateSignedSafeInt,
  validateU64,
} from "./error.js";
import {
  computeBucketSpanU64,
  selectMipLevelU64,
  validateChunkBoundsU64,
  validateFrameRangeU64,
} from "./warrant_ops.js";

const validPyramids = new WeakSet<WaveformPyramid>();
const validWaveformPeaks = new WeakSet<WaveformPeak>();
const validPeakQueryResults = new WeakSet<PeakQueryResult>();
const hasOwn = Object.prototype.hasOwnProperty;

/** Structural interface accepted by `fromPcmAudio` (compatible with `PCMAudio` and mock buffers). */
export interface PcmFormatLike {
  readonly sampleRateHz?: number | (() => number);
  readonly sample_rate_hz?: number | (() => number);
  readonly channelCount?: number | (() => number);
  readonly channel_count?: number | (() => number);
}

/** Structural PCM16 buffer accepted by `fromPcmAudio`. */
export interface PcmAudioLike {
  readonly pcmFormat?: PcmFormatLike;
  readonly pcm_format?: PcmFormatLike;
  readonly format?: () => PcmFormatLike;
  readonly samples?: readonly number[] | Int32Array | (() => readonly number[] | Int32Array);
}

/** Immutable summary statistics for a contiguous span of audio samples. */
export class WaveformPeak {
  readonly min: number;
  readonly max: number;
  readonly rms: number;

  constructor(min: number, max: number, rms: number) {
    const rawMin = canonicalizeSampleF32("min", min);
    const rawMax = canonicalizeSampleF32("max", max);
    if (typeof rms !== "number" || !Number.isFinite(rms)) {
      throw PeaksError.invalidParameter(
        "rms",
        `must be a finite number, got ${safeFormatValue(rms)}`,
      );
    }
    if (rms < 0.0) {
      throw PeaksError.invalidParameter(
        "rms",
        `rms (${rms}) must be >= 0.0`,
      );
    }
    if (typeof min === "number" && typeof max === "number" && min > max) {
      throw PeaksError.invalidParameter(
        "min",
        `min (${min}) must be <= max (${max})`,
      );
    }
    const crms = canonicalizeSampleF32("rms", rms);
    if (rawMin > rawMax) {
      throw PeaksError.invalidParameter(
        "min",
        `min (${rawMin}) must be <= max (${rawMax})`,
      );
    }
    this.min = rawMin;
    this.max = rawMax;
    this.rms = crms;
    validWaveformPeaks.add(this);
    Object.freeze(this);
  }

  /** Value equality against another `WaveformPeak`. */
  equals(other: unknown): boolean {
    if (
      !(this instanceof WaveformPeak) ||
      !validWaveformPeaks.has(this) ||
      !(other instanceof WaveformPeak) ||
      !validWaveformPeaks.has(other)
    ) {
      return false;
    }
    return (
      Object.is(this.min, other.min) &&
      Object.is(this.max, other.max) &&
      Object.is(this.rms, other.rms)
    );
  }
}

/** Validate `value` is a genuine `WaveformPeak` via `instanceof` + `WeakSet`. */
export function assertWaveformPeak(value: unknown): WaveformPeak {
  if (!(value instanceof WaveformPeak) || !validWaveformPeaks.has(value)) {
    throw PeaksError.invalidParameter(
      "peak",
      `expected WaveformPeak, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

/** Immutable output returned by `WaveformPyramid.queryPeaks`. */
export class PeakQueryResult {
  readonly channel: number;
  readonly startFrame: number;
  readonly endFrame: number;
  readonly mipLevel: number;
  readonly stride: number;
  readonly peaks: readonly WaveformPeak[];

  constructor(
    channel: number,
    startFrame: number,
    endFrame: number,
    mipLevel: number,
    stride: number,
    peaks: readonly WaveformPeak[],
  ) {
    const ch = validateSignedSafeInt("channel", channel);
    if (ch < 0 || ch >= MAX_CHANNELS) {
      throw PeaksError.outOfBounds("channel out of bounds");
    }
    const [s, e] = validateFrameRangeU64(
      BigInt(validateNonNegSafeInt("start_frame", startFrame)),
      BigInt(validateNonNegSafeInt("end_frame", endFrame)),
      BigInt(MAX_SOURCE_FRAMES),
    );
    const lvl = validateNonNegSafeInt("mip_level", mipLevel);
    if (lvl >= MAX_LEVELS) {
      throw PeaksError.limitExceeded("MAX_LEVELS", lvl + 1, MAX_LEVELS);
    }
    const st = validateNonNegSafeInt("stride", stride);
    if (st !== 1 << lvl) {
      throw PeaksError.invalidParameter(
        "stride",
        `stride ${st} must equal 2^${lvl}`,
      );
    }
    const rawPeaks = copyDenseArray(
      peaks,
      "MAX_QUERY_BINS",
      MAX_QUERY_BINS,
      "MAX_QUERY_BINS",
    );
    const validatedPeaks: WaveformPeak[] = new Array(rawPeaks.length);
    for (let i = 0; i < rawPeaks.length; i++) {
      validatedPeaks[i] = assertWaveformPeak(rawPeaks[i]);
    }

    this.channel = ch;
    this.startFrame = Number(s);
    this.endFrame = Number(e);
    this.mipLevel = lvl;
    this.stride = st;
    this.peaks = Object.freeze(validatedPeaks);
    validPeakQueryResults.add(this);
    Object.freeze(this);
  }
}

/** Validate `value` is a genuine `PeakQueryResult` via `instanceof` + `WeakSet`. */
export function assertPeakQueryResult(value: unknown): PeakQueryResult {
  if (
    !(value instanceof PeakQueryResult) ||
    !validPeakQueryResults.has(value)
  ) {
    throw PeaksError.invalidParameter(
      "peak_query_result",
      `expected PeakQueryResult, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}

function ceilDiv(num: number, den: number): number {
  return Math.floor((num + den - 1) / den);
}

/** Check cumulative pyramid allocation across all `MAX_LEVELS` against `MAX_ALLOC_BYTES`. */
export function checkCumulativePyramidAlloc(
  channels: number,
  totalFrames: number,
): void {
  let sumBlocks = 0;
  for (let lvl = 0; lvl < MAX_LEVELS; lvl++) {
    const stride = 1 << lvl;
    sumBlocks += ceilDiv(totalFrames, stride);
  }
  const totalPeaks = BigInt(sumBlocks) * BigInt(channels);
  checkedAllocCount(
    totalPeaks,
    WAVEFORM_PEAK_BYTES,
    "WaveformPyramid cumulative levels",
  );
}

function computeDirtyWork(
  channels: number,
  dirtyStart: number,
  dirtyEnd: number,
): number {
  let perCh = Math.max(0, dirtyEnd - dirtyStart);
  let lo = dirtyStart;
  let hi = dirtyEnd;
  for (let lvl = 1; lvl < MAX_LEVELS; lvl++) {
    const loK = Math.floor(lo / 2);
    const hiK = Math.floor((hi + 1) / 2);
    perCh += Math.max(0, hiK - loK);
    lo = loK;
    hi = hiK;
  }
  return perCh * channels;
}

function blockFrameCount(
  blockIdx: number,
  level: number,
  totalFrames: number,
): number {
  const stride = 1 << level;
  const start = blockIdx * stride;
  if (start >= totalFrames) {
    return 0;
  }
  return Math.min(totalFrames - start, stride);
}

function combinePair(
  left: WaveformPeak,
  leftCount: number,
  rightPeak: WaveformPeak | null,
  rightCount: number,
): WaveformPeak {
  if (rightPeak === null) {
    return left;
  }
  const lo = Math.min(left.min, rightPeak.min);
  const hi = Math.max(left.max, rightPeak.max);
  const total = leftCount + rightCount;
  const sumSq =
    left.rms * left.rms * leftCount +
    rightPeak.rms * rightPeak.rms * rightCount;
  const rms = flushFtzF32(Math.sqrt(sumSq / total));
  return new WaveformPeak(lo, hi, rms);
}

interface DirtyLevelPatch {
  readonly level: number;
  readonly loIdx: number;
  readonly vals: WaveformPeak[];
}

function computeDirtyPatches(
  chLevels: readonly (readonly WaveformPeak[])[],
  dirtyStart: number,
  dirtyEnd: number,
  totalFrames: number,
  l0Base: number,
  l0Slice: readonly WaveformPeak[],
  budget: WorkBudget,
): DirtyLevelPatch[] {
  const patches: DirtyLevelPatch[] = [];
  let lo = dirtyStart;
  let hi = dirtyEnd;

  for (let lvl = 1; lvl < MAX_LEVELS; lvl++) {
    const loK = Math.floor(lo / 2);
    const hiK = Math.floor((hi + 1) / 2);
    const prevTotalBlocks = ceilDiv(totalFrames, 1 << (lvl - 1));

    let prevBase: number;
    let prevSlice: readonly WaveformPeak[];
    if (lvl === 1) {
      prevBase = l0Base;
      prevSlice = l0Slice;
    } else {
      const prevPatch = patches[lvl - 2];
      prevBase = prevPatch.loIdx;
      prevSlice = prevPatch.vals;
    }

    const prevEnd = prevBase + prevSlice.length;
    const prevLevel = chLevels[lvl - 1];
    const updated: WaveformPeak[] = [];

    for (let b = loK; b < hiK; b++) {
      budget.charge(1);
      const c0Idx = b * 2;
      const c0 =
        c0Idx >= prevBase && c0Idx < prevEnd
          ? prevSlice[c0Idx - prevBase]
          : prevLevel[c0Idx];
      const cnt0 = blockFrameCount(c0Idx, lvl - 1, totalFrames);

      const c1Idx = c0Idx + 1;
      let c1Peak: WaveformPeak | null = null;
      let cnt1 = 0;
      if (c1Idx < prevTotalBlocks) {
        c1Peak =
          c1Idx >= prevBase && c1Idx < prevEnd
            ? prevSlice[c1Idx - prevBase]
            : prevLevel[c1Idx];
        cnt1 = blockFrameCount(c1Idx, lvl - 1, totalFrames);
      }

      updated.push(combinePair(c0, cnt0, c1Peak, cnt1));
    }

    patches.push({ level: lvl, loIdx: loK, vals: updated });
    lo = loK;
    hi = hiK;
  }

  return patches;
}

function reduceRangeIterative(
  chLevels: readonly (readonly WaveformPeak[])[],
  totalFrames: number,
  bStart: number,
  bEnd: number,
  budget: WorkBudget,
): WaveformPeak {
  let left = bStart;
  let right = bEnd;
  let lvl = 0;
  let accMin = Number.POSITIVE_INFINITY;
  let accMax = Number.NEGATIVE_INFINITY;
  let accSumSq = 0.0;
  let accCount = 0;

  while (left < right) {
    budget.charge(1);
    const levelBlocks = chLevels[lvl];
    if (lvl + 1 === MAX_LEVELS) {
      for (let idx = left; idx < right; idx++) {
        budget.charge(1);
        const p = levelBlocks[idx];
        const cnt = blockFrameCount(idx, lvl, totalFrames);
        if (p.min < accMin) accMin = p.min;
        if (p.max > accMax) accMax = p.max;
        accSumSq += p.rms * p.rms * cnt;
        accCount += cnt;
      }
      break;
    }
    if ((left & 1) === 1) {
      const p = levelBlocks[left];
      const cnt = blockFrameCount(left, lvl, totalFrames);
      if (p.min < accMin) accMin = p.min;
      if (p.max > accMax) accMax = p.max;
      accSumSq += p.rms * p.rms * cnt;
      accCount += cnt;
      left += 1;
    }
    if ((right & 1) === 1 && left < right) {
      right -= 1;
      const p = levelBlocks[right];
      const cnt = blockFrameCount(right, lvl, totalFrames);
      if (p.min < accMin) accMin = p.min;
      if (p.max > accMax) accMax = p.max;
      accSumSq += p.rms * p.rms * cnt;
      accCount += cnt;
    }
    left = Math.floor(left / 2);
    right = Math.floor(right / 2);
    lvl += 1;
  }

  if (accCount === 0) {
    throw PeaksError.zeroDivision("reduceRangeIterative (empty bucket)");
  }
  const rms = flushFtzF32(Math.sqrt(accSumSq / accCount));
  return new WaveformPeak(accMin, accMax, rms);
}

const PCM_FORBIDDEN = new Set(["__proto__", "constructor", "prototype"]);
const MAX_PROTO_HOPS = 32;

function validatePcmObject(obj: object, field: string): void {
  const proto = Object.getPrototypeOf(obj);
  if (proto === Object.prototype || proto === null) {
    assertPlainRecord(obj, field);
    return;
  }
  for (const forbidden of PCM_FORBIDDEN) {
    if (hasOwn.call(obj, forbidden)) {
      throw PeaksError.invalidParameter(
        field,
        `forbidden prototype-pollution key '${forbidden}'`,
      );
    }
  }
}

function safeGetFieldOrMethod(
  obj: object,
  key: string,
  field = "pcm",
): unknown {
  if (PCM_FORBIDDEN.has(key)) {
    return undefined;
  }
  const proto = Object.getPrototypeOf(obj);
  if (proto === Object.prototype || proto === null) {
    const rec = assertPlainRecord(obj, field);
    return readOwnProp(rec, key);
  }
  for (const forbidden of PCM_FORBIDDEN) {
    if (hasOwn.call(obj, forbidden)) {
      throw PeaksError.invalidParameter(
        field,
        `forbidden prototype-pollution key '${forbidden}'`,
      );
    }
  }
  let cur: object | null = obj;
  for (
    let hop = 0;
    hop < MAX_PROTO_HOPS && cur !== null && cur !== Object.prototype;
    hop++
  ) {
    if (hasOwn.call(cur, key)) {
      const desc = Object.getOwnPropertyDescriptor(cur, key);
      if (desc === undefined) {
        return undefined;
      }
      if (desc.get !== undefined) {
        return desc.get.call(obj);
      }
      return desc.value;
    }
    cur = Object.getPrototypeOf(cur);
  }
  return undefined;
}

function resolveAttrOrCall(
  obj: object,
  keys: readonly string[],
  field: string,
): unknown {
  for (let i = 0; i < keys.length; i++) {
    const val = safeGetFieldOrMethod(obj, keys[i], field);
    if (val !== undefined) {
      if (typeof val === "function") {
        return (val as () => unknown).call(obj);
      }
      return val;
    }
  }
  return undefined;
}

/**
 * Extract `(channelCount, sampleRateHz, samples, length)` from a `PCMAudio` or
 * compatible structural PCM16 buffer in O(1) without copying Array elements
 * (**CWE-20 / CWE-400 / CWE-1321**).
 */
export function extractPcmHeader(
  pcm: unknown,
): readonly [number, number, Int32Array | readonly unknown[], number] {
  if (
    pcm === null ||
    pcm === undefined ||
    typeof pcm !== "object" ||
    Array.isArray(pcm) ||
    ArrayBuffer.isView(pcm)
  ) {
    throw PeaksError.pcmFailure(
      "expected PCM object with pcmFormat, pcm_format, or format()",
    );
  }
  validatePcmObject(pcm, "pcm");
  const fmt = resolveAttrOrCall(
    pcm,
    ["pcmFormat", "pcm_format", "format"],
    "pcm",
  );
  if (
    fmt === null ||
    fmt === undefined ||
    typeof fmt !== "object" ||
    Array.isArray(fmt) ||
    ArrayBuffer.isView(fmt)
  ) {
    throw PeaksError.pcmFailure(
      "expected PCM object with pcmFormat, pcm_format, or format()",
    );
  }
  validatePcmObject(fmt, "pcm_format");

  const chRaw = resolveAttrOrCall(
    fmt,
    ["channelCount", "channel_count"],
    "pcm_format",
  );
  const srRaw = resolveAttrOrCall(
    fmt,
    ["sampleRateHz", "sample_rate_hz"],
    "pcm_format",
  );
  const samplesRaw = resolveAttrOrCall(pcm, ["samples"], "pcm");

  const chCount = validateSignedSafeInt("channel_count", chRaw);
  if (
    typeof srRaw !== "number" ||
    !Number.isFinite(srRaw) ||
    srRaw <= 0.0 ||
    srRaw > 4_294_967_296.0
  ) {
    throw PeaksError.pcmFailure(
      `invalid PCM sample rate ${safeFormatValue(srRaw)}`,
    );
  }

  const maxTotalPcm = MAX_SOURCE_FRAMES * MAX_CHANNELS;
  if (isRealInt32Array(samplesRaw)) {
    const clean = new Int32Array(
      samplesRaw.buffer,
      samplesRaw.byteOffset,
      samplesRaw.length,
    );
    if (clean.length > maxTotalPcm) {
      throw PeaksError.limitExceeded(
        "MAX_SOURCE_FRAMES",
        clean.length,
        maxTotalPcm,
      );
    }
    return [chCount, srRaw, clean, clean.length] as const;
  }
  let isPlainArr = false;
  let lenDesc: PropertyDescriptor | undefined;
  try {
    if (
      Array.isArray(samplesRaw) &&
      Object.getPrototypeOf(samplesRaw) === Array.prototype
    ) {
      isPlainArr = true;
      lenDesc = Object.getOwnPropertyDescriptor(samplesRaw, "length");
    }
  } catch {
    isPlainArr = false;
  }
  if (isPlainArr) {
    if (
      lenDesc === undefined ||
      lenDesc.get !== undefined ||
      typeof lenDesc.value !== "number" ||
      !Number.isSafeInteger(lenDesc.value) ||
      lenDesc.value < 0
    ) {
      throw PeaksError.invalidParameter("samples", "invalid array length");
    }
    if (lenDesc.value > maxTotalPcm) {
      throw PeaksError.limitExceeded(
        "MAX_SOURCE_FRAMES",
        lenDesc.value,
        maxTotalPcm,
      );
    }
    return [
      chCount,
      srRaw,
      samplesRaw as readonly unknown[],
      lenDesc.value,
    ] as const;
  }
  throw PeaksError.pcmFailure("PCM samples must be a dense Array or Int32Array");
}

/**
 * Extract `(channelCount, sampleRateHz, samples)` from a `PCMAudio` or
 * compatible structural PCM16 buffer (**CWE-20 / CWE-1321**).
 */
export function extractPcmFields(
  pcm: unknown,
): readonly [number, number, Int32Array | unknown[]] {
  const [chCount, srRaw, samples] = extractPcmHeader(pcm);
  if (samples instanceof Int32Array) {
    return [chCount, srRaw, samples] as const;
  }
  const copied = copyDenseArray(
    samples,
    "samples",
    MAX_SOURCE_FRAMES * MAX_CHANNELS,
    "MAX_SOURCE_FRAMES",
  );
  return [chCount, srRaw, copied] as const;
}

/** Convert a signed 16-bit integer PCM sample in `[-32768, 32767]` to normalized `[-1.0, 1.0]`. */
export function pcm16ToF32(sample: unknown): number {
  const iv = validateSignedSafeInt("sample", sample);
  if (iv < -32_768 || iv > 32_767) {
    throw PeaksError.pcmFailure(`PCM16 sample ${iv} out of range [-32768, 32767]`);
  }
  return iv >= 0 ? iv / 32_767.0 : iv / 32_768.0;
}

/** Headless multi-channel mipmap waveform peak pyramid (`AUD07`). */
export class WaveformPyramid {
  readonly #channels: number;
  readonly #sampleRateHz: number;
  #totalFrames: number;
  #levels: WaveformPeak[][][];

  constructor(channels: number, sampleRateHz: number) {
    this.#channels = validateChannelCount(channels);
    this.#sampleRateHz = validateSampleRate(sampleRateHz);
    this.#totalFrames = 0;
    this.#levels = [];
    for (let c = 0; c < this.#channels; c++) {
      const chLevels: WaveformPeak[][] = [];
      for (let lvl = 0; lvl < MAX_LEVELS; lvl++) {
        chLevels.push([]);
      }
      this.#levels.push(chLevels);
    }
    validPyramids.add(this);
  }

  /** Construct an empty `WaveformPyramid`. */
  static new(channels: number, sampleRateHz: number): WaveformPyramid {
    return new WaveformPyramid(channels, sampleRateHz);
  }

  /** Construct a `WaveformPyramid` from `[channel][frame]` f32 samples. */
  static fromSamples(
    sampleRateHz: number,
    channels: readonly SampleSequence[],
  ): WaveformPyramid {
    return WaveformPyramid.fromSamplesWithBudget(
      sampleRateHz,
      channels,
      WorkBudget.defaultMax(),
    );
  }

  /** Construct a `WaveformPyramid` from `[channel][frame]` samples charging `budget`. */
  static fromSamplesWithBudget(
    sampleRateHz: number,
    channels: readonly SampleSequence[],
    budget: WorkBudget,
  ): WaveformPyramid {
    const resolved = resolveWorkBudget(budget);
    const chs = copyDenseArray(
      channels,
      "MAX_CHANNELS",
      MAX_CHANNELS,
      "MAX_CHANNELS",
    );
    const pyr = new WaveformPyramid(chs.length, sampleRateHz);
    pyr.pushChunkWithBudget(chs as readonly SampleSequence[], resolved);
    return pyr;
  }

  /** Construct a `WaveformPyramid` from `[channel][frame]` f64 samples. */
  static fromSamplesF64(
    sampleRateHz: number,
    channels: readonly SampleSequence[],
  ): WaveformPyramid {
    return WaveformPyramid.fromSamplesF64WithBudget(
      sampleRateHz,
      channels,
      WorkBudget.defaultMax(),
    );
  }

  /** Construct a `WaveformPyramid` from f64 samples charging `budget`. */
  static fromSamplesF64WithBudget(
    sampleRateHz: number,
    channels: readonly SampleSequence[],
    budget: WorkBudget,
  ): WaveformPyramid {
    const resolved = resolveWorkBudget(budget);
    const chs = copyDenseArray(
      channels,
      "MAX_CHANNELS",
      MAX_CHANNELS,
      "MAX_CHANNELS",
    );
    const pyr = new WaveformPyramid(chs.length, sampleRateHz);
    pyr.pushChunkF64WithBudget(chs as readonly SampleSequence[], resolved);
    return pyr;
  }

  /** Construct a `WaveformPyramid` from an interleaved PCM16 buffer. */
  static fromPcmAudio(pcm: PcmAudioLike): WaveformPyramid {
    return WaveformPyramid.fromPcmAudioWithBudget(pcm, WorkBudget.defaultMax());
  }

  /** Construct a `WaveformPyramid` from PCM16 charging `budget`. */
  static fromPcmAudioWithBudget(
    pcm: PcmAudioLike,
    budget: WorkBudget,
  ): WaveformPyramid {
    const resolved = resolveWorkBudget(budget);
    const [chCount, srF64, samples, nSamples] = extractPcmHeader(pcm);
    const sr = Math.round(srF64);
    const pyr = new WaveformPyramid(chCount, sr);
    if (nSamples === 0) {
      return pyr;
    }
    if (nSamples % chCount !== 0) {
      throw PeaksError.pcmFailure(
        "PCM sample buffer length is not divisible by channel count",
      );
    }
    const total = nSamples / chCount;
    if (total > MAX_SOURCE_FRAMES) {
      throw PeaksError.limitExceeded(
        "MAX_SOURCE_FRAMES",
        total,
        MAX_SOURCE_FRAMES,
      );
    }
    checkCumulativePyramidAlloc(chCount, total);

    const isArr = Array.isArray(samples);
    let offset = 0;
    while (offset < total) {
      const chunkFrames = Math.min(total - offset, MAX_CHUNK_FRAMES);
      const nextTotal = Number(
        validateChunkBoundsU64(BigInt(pyr.#totalFrames), BigInt(chunkFrames))
          .frames,
      );
      checkCumulativePyramidAlloc(pyr.#channels, nextTotal);
      const work = computeDirtyWork(pyr.#channels, pyr.#totalFrames, nextTotal);
      resolved.checkAvailable(work + chunkFrames * chCount);

      const perCh: number[][] = [];
      for (let c = 0; c < chCount; c++) {
        perCh.push(new Array<number>(chunkFrames));
      }
      for (let f = 0; f < chunkFrames; f++) {
        const base = (offset + f) * chCount;
        for (let c = 0; c < chCount; c++) {
          const idx = base + c;
          const raw = isArr
            ? readDenseElement(samples as readonly unknown[], idx, "samples")
            : (samples as Int32Array)[idx];
          resolved.charge(1);
          perCh[c][f] = pcm16ToF32(raw);
        }
      }
      pyr.pushChunkWithBudget(perCh, resolved);
      offset += chunkFrames;
    }
    return pyr;
  }

  /** Return number of audio channels in this pyramid. */
  channels(): number {
    return this.#channels;
  }

  /** Return sample rate in Hertz. */
  sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Return total frames currently stored per channel. */
  totalFrames(): number {
    return this.#totalFrames;
  }

  /** Return number of mipmap levels (`MAX_LEVELS = 20`). */
  numLevels(): number {
    return MAX_LEVELS;
  }

  /** Return read-only frozen array of blocks at `level` for `channel`. */
  levelPeaks(channel: number, level: number): readonly WaveformPeak[] {
    const ch = validateSignedSafeInt("channel", channel);
    const lvl = validateSignedSafeInt("level", level);
    if (ch < 0 || ch >= this.#channels) {
      throw PeaksError.outOfBounds("channel index exceeds pyramid channels");
    }
    if (lvl < 0 || lvl >= MAX_LEVELS) {
      throw PeaksError.outOfBounds("mip level index >= MAX_LEVELS");
    }
    return Object.freeze(this.#levels[ch][lvl].slice());
  }

  /** Return an independent deep copy of this pyramid. */
  clone(): WaveformPyramid {
    const copy = new WaveformPyramid(this.#channels, this.#sampleRateHz);
    copy.#totalFrames = this.#totalFrames;
    for (let c = 0; c < this.#channels; c++) {
      for (let lvl = 0; lvl < MAX_LEVELS; lvl++) {
        copy.#levels[c][lvl] = this.#levels[c][lvl].slice();
      }
    }
    return copy;
  }

  /** Structural equality comparison against another `WaveformPyramid`. */
  equals(other: unknown): boolean {
    if (!(other instanceof WaveformPyramid) || !validPyramids.has(other)) {
      return false;
    }
    if (
      this.#channels !== other.#channels ||
      this.#sampleRateHz !== other.#sampleRateHz ||
      this.#totalFrames !== other.#totalFrames
    ) {
      return false;
    }
    for (let c = 0; c < this.#channels; c++) {
      for (let lvl = 0; lvl < MAX_LEVELS; lvl++) {
        const a = this.#levels[c][lvl];
        const b = other.#levels[c][lvl];
        if (a.length !== b.length) return false;
        for (let i = 0; i < a.length; i++) {
          if (!a[i].equals(b[i])) return false;
        }
      }
    }
    return true;
  }

  /** Append a chunk of `[channel][frame]` f32 samples. */
  pushChunk(channels: readonly SampleSequence[]): void {
    this.pushChunkWithBudget(channels, WorkBudget.defaultMax());
  }

  /** Append a chunk of `[channel][frame]` f64 samples. */
  pushChunkF64(channels: readonly SampleSequence[]): void {
    this.pushChunkF64WithBudget(channels, WorkBudget.defaultMax());
  }

  /** Append a chunk charging `budget` upfront and per inner loop. */
  pushChunkWithBudget(
    channels: readonly SampleSequence[],
    budget: WorkBudget,
  ): void {
    this.#pushChunkImpl(channels, budget, canonicalizeSampleF32);
  }

  /** Append an f64 chunk charging `budget` upfront and per inner loop. */
  pushChunkF64WithBudget(
    channels: readonly SampleSequence[],
    budget: WorkBudget,
  ): void {
    this.#pushChunkImpl(channels, budget, canonicalizeSampleF64ToF32);
  }

  #pushChunkImpl(
    channels: readonly SampleSequence[],
    budget: WorkBudget,
    canonFn: (field: string, x: unknown) => number,
  ): void {
    const resolved = resolveWorkBudget(budget);
    const [chHeaders, chunkFrames, nextTotal] = this.#validateChunkLayout(channels);
    const work = computeDirtyWork(this.#channels, this.#totalFrames, nextTotal);
    resolved.checkAvailable(work);

    const clean = this.#copyCanonicalizedChannels(
      chHeaders,
      chunkFrames,
      resolved,
      canonFn,
    );
    this.#applyPushClean(clean, nextTotal, resolved);
  }

  /** Incrementally update `[startFrame, startFrame + len)` across all channels. */
  updateDirtyRange(
    startFrame: number,
    channels: readonly SampleSequence[],
  ): void {
    this.updateDirtyRangeWithBudget(
      startFrame,
      channels,
      WorkBudget.defaultMax(),
    );
  }

  /** Incrementally update `[startFrame, startFrame + len)` with f64 samples. */
  updateDirtyRangeF64(
    startFrame: number,
    channels: readonly SampleSequence[],
  ): void {
    this.updateDirtyRangeF64WithBudget(
      startFrame,
      channels,
      WorkBudget.defaultMax(),
    );
  }

  /** Incrementally update dirty range charging `budget`. */
  updateDirtyRangeWithBudget(
    startFrame: number,
    channels: readonly SampleSequence[],
    budget: WorkBudget,
  ): void {
    this.#updateDirtyImpl(startFrame, channels, budget, canonicalizeSampleF32);
  }

  /** Incrementally update dirty range with f64 charging `budget`. */
  updateDirtyRangeF64WithBudget(
    startFrame: number,
    channels: readonly SampleSequence[],
    budget: WorkBudget,
  ): void {
    this.#updateDirtyImpl(
      startFrame,
      channels,
      budget,
      canonicalizeSampleF64ToF32,
    );
  }

  #updateDirtyImpl(
    startFrame: number,
    channels: readonly SampleSequence[],
    budget: WorkBudget,
    canonFn: (field: string, x: unknown) => number,
  ): void {
    const resolved = resolveWorkBudget(budget);
    const sBig = validateU64(
      "start_frame",
      BigInt(validateNonNegSafeInt("start_frame", startFrame)),
    );
    const sFrame = Number(sBig);
    const [chHeaders, dirtyFrames, endFrame] = this.#validateDirtyLayout(
      sFrame,
      channels,
    );
    const work = computeDirtyWork(this.#channels, sFrame, endFrame);
    resolved.checkAvailable(work);

    const clean = this.#copyCanonicalizedChannels(
      chHeaders,
      dirtyFrames,
      resolved,
      canonFn,
    );
    this.#applyDirtyClean(sFrame, endFrame, dirtyFrames, clean, resolved);
  }

  /** Query `numBuckets` peak buckets across `[startFrame, endFrame)` for `channel`. */
  queryPeaks(
    channel: number,
    startFrame: number,
    endFrame: number,
    numBuckets: number,
  ): PeakQueryResult {
    return this.queryPeaksWithBudget(
      channel,
      startFrame,
      endFrame,
      numBuckets,
      WorkBudget.defaultMax(),
    );
  }

  /** Query `numBuckets` peak buckets across `[startFrame, endFrame)` charging `budget`. */
  queryPeaksWithBudget(
    channel: number,
    startFrame: number,
    endFrame: number,
    numBuckets: number,
    budget: WorkBudget,
  ): PeakQueryResult {
    const resolved = resolveWorkBudget(budget);
    const ch = validateSignedSafeInt("channel", channel);
    if (ch < 0 || ch >= this.#channels) {
      throw PeaksError.outOfBounds("channel index exceeds pyramid channels");
    }
    const nb = validateSignedSafeInt("num_buckets", numBuckets);
    if (nb < 0) {
      throw PeaksError.invalidParameter(
        "num_buckets",
        "num_buckets must be >= 1",
      );
    }
    if (nb === 0) {
      throw PeaksError.zeroDivision("queryPeaks (num_buckets == 0)");
    }
    if (nb > MAX_QUERY_BINS) {
      throw PeaksError.limitExceeded("MAX_QUERY_BINS", nb, MAX_QUERY_BINS);
    }

    const sInt = validateNonNegSafeInt("start_frame", startFrame);
    const eInt = validateNonNegSafeInt("end_frame", endFrame);
    const [sBig, eBig] = validateFrameRangeU64(
      BigInt(sInt),
      BigInt(eInt),
      BigInt(this.#totalFrames),
    );
    const s = Number(sBig);
    const e = Number(eBig);
    const span = e - s;
    const bucketFrames = Math.max(1, Math.floor(span / nb));
    const mip = selectMipLevelU64(BigInt(bucketFrames), BigInt(MAX_LEVELS));

    checkedAllocCount(nb, WAVEFORM_PEAK_BYTES, "PeakQueryResult peaks");
    resolved.checkAvailable(nb);

    const chLevels = this.#levels[ch];
    const peaks: WaveformPeak[] = new Array(nb);
    const nbBig = BigInt(nb);
    for (let b = 0; b < nb; b++) {
      const [bStartBig, bEndBig] = computeBucketSpanU64(
        sBig,
        eBig,
        nbBig,
        BigInt(b),
      );
      peaks[b] = reduceRangeIterative(
        chLevels,
        this.#totalFrames,
        Number(bStartBig),
        Number(bEndBig),
        resolved,
      );
    }

    return new PeakQueryResult(
      ch,
      s,
      e,
      Number(mip.level),
      Number(mip.stride),
      peaks,
    );
  }

  #copyCanonicalizedChannels(
    chHeaders: readonly SequenceHeader[],
    frameCount: number,
    budget: WorkBudget,
    canonFn: (field: string, x: unknown) => number,
  ): number[][] {
    const clean: number[][] = [];
    for (let c = 0; c < chHeaders.length; c++) {
      const hdr = chHeaders[c];
      const buf = new Array<number>(frameCount);
      if (hdr.kind === "array") {
        const arr = hdr.rawArray!;
        for (let idx = 0; idx < frameCount; idx++) {
          budget.charge(1);
          buf[idx] = canonFn(
            "sample",
            readDenseElement(arr, idx, "MAX_CHUNK_FRAMES"),
          );
        }
      } else {
        const view = hdr.typedView!;
        for (let idx = 0; idx < frameCount; idx++) {
          budget.charge(1);
          buf[idx] = canonFn("sample", view[idx]);
        }
      }
      clean.push(buf);
    }
    return clean;
  }

  #validateChannelHeaders(
    channels: readonly SampleSequence[],
    mismatchMsg: string,
  ): readonly [readonly SequenceHeader[], number] {
    const chs = copyDenseArray(
      channels,
      "MAX_CHANNELS",
      MAX_CHANNELS,
      "MAX_CHANNELS",
    );
    if (chs.length !== this.#channels) {
      throw PeaksError.invalidParameter(
        "channels",
        `expected ${this.#channels} channels, got ${chs.length}`,
      );
    }
    const headers: SequenceHeader[] = [];
    let frameCount = -1;
    for (let c = 0; c < chs.length; c++) {
      const hdr = validateSequenceHeader(
        chs[c],
        "MAX_CHUNK_FRAMES",
        MAX_CHUNK_FRAMES,
      );
      if (frameCount < 0) {
        frameCount = hdr.length;
      } else if (hdr.length !== frameCount) {
        throw PeaksError.invalidParameter("channels", mismatchMsg);
      }
      headers.push(hdr);
    }
    return [headers, frameCount] as const;
  }

  #validateChunkLayout(
    channels: readonly SampleSequence[],
  ): readonly [readonly SequenceHeader[], number, number] {
    const [chHeaders, chunkFrames] = this.#validateChannelHeaders(
      channels,
      "all channels in chunk must have identical frame length",
    );
    const nextTotal = Number(
      validateChunkBoundsU64(BigInt(this.#totalFrames), BigInt(chunkFrames))
        .frames,
    );
    checkCumulativePyramidAlloc(this.#channels, nextTotal);
    return [chHeaders, chunkFrames, nextTotal] as const;
  }

  #validateDirtyLayout(
    startFrame: number,
    channels: readonly SampleSequence[],
  ): readonly [readonly SequenceHeader[], number, number] {
    const [chHeaders, dirtyFrames] = this.#validateChannelHeaders(
      channels,
      "all channels in dirty update must have identical frame length",
    );
    if (dirtyFrames === 0) {
      throw PeaksError.invalidParameter(
        "dirty_frames",
        "dirty range length must be >= 1",
      );
    }
    const endBig = BigInt(startFrame) + BigInt(dirtyFrames);
    validateFrameRangeU64(
      BigInt(startFrame),
      endBig,
      BigInt(this.#totalFrames),
    );
    return [chHeaders, dirtyFrames, Number(endBig)] as const;
  }

  #applyPushClean(
    clean: readonly (readonly number[])[],
    nextTotal: number,
    budget: WorkBudget,
  ): void {
    const oldTotal = this.#totalFrames;
    const l0Tails: WaveformPeak[][] = [];
    const patchesByCh: DirtyLevelPatch[][] = [];

    for (let ch = 0; ch < clean.length; ch++) {
      const chSamples = clean[ch];
      const l0New: WaveformPeak[] = new Array(chSamples.length);
      for (let i = 0; i < chSamples.length; i++) {
        const s = chSamples[i];
        l0New[i] = new WaveformPeak(s, s, flushFtzF32(Math.abs(s)));
      }
      const patch = computeDirtyPatches(
        this.#levels[ch],
        oldTotal,
        nextTotal,
        nextTotal,
        oldTotal,
        l0New,
        budget,
      );
      l0Tails.push(l0New);
      patchesByCh.push(patch);
    }

    for (let ch = 0; ch < this.#channels; ch++) {
      const l0 = this.#levels[ch][0];
      const tail = l0Tails[ch];
      for (let i = 0; i < tail.length; i++) {
        l0.push(tail[i]);
      }
      const patches = patchesByCh[ch];
      for (let pIdx = 0; pIdx < patches.length; pIdx++) {
        const { level, loIdx, vals } = patches[pIdx];
        const target = this.#levels[ch][level];
        for (let j = 0; j < vals.length; j++) {
          target[loIdx + j] = vals[j];
        }
      }
    }
    this.#totalFrames = nextTotal;
  }

  #applyDirtyClean(
    startFrame: number,
    endFrame: number,
    dirtyFrames: number,
    clean: readonly (readonly number[])[],
    budget: WorkBudget,
  ): void {
    const stagedL0: WaveformPeak[][] = [];
    const patchesByCh: DirtyLevelPatch[][] = [];

    for (let ch = 0; ch < clean.length; ch++) {
      const chSamples = clean[ch];
      const slicePeaks: WaveformPeak[] = new Array(chSamples.length);
      for (let i = 0; i < chSamples.length; i++) {
        const s = chSamples[i];
        slicePeaks[i] = new WaveformPeak(s, s, flushFtzF32(Math.abs(s)));
      }
      const patch = computeDirtyPatches(
        this.#levels[ch],
        startFrame,
        endFrame,
        this.#totalFrames,
        startFrame,
        slicePeaks,
        budget,
      );
      stagedL0.push(slicePeaks);
      patchesByCh.push(patch);
    }

    for (let ch = 0; ch < this.#channels; ch++) {
      const l0 = this.#levels[ch][0];
      const slice = stagedL0[ch];
      for (let i = 0; i < dirtyFrames; i++) {
        l0[startFrame + i] = slice[i];
      }
      const patches = patchesByCh[ch];
      for (let pIdx = 0; pIdx < patches.length; pIdx++) {
        const { level, loIdx, vals } = patches[pIdx];
        const target = this.#levels[ch][level];
        for (let j = 0; j < vals.length; j++) {
          target[loIdx + j] = vals[j];
        }
      }
    }
  }
}

/** Validate `pyramid` is a genuine `WaveformPyramid` via `instanceof` + `WeakSet`. */
export function assertWaveformPyramid(value: unknown): WaveformPyramid {
  if (!(value instanceof WaveformPyramid) || !validPyramids.has(value)) {
    throw PeaksError.invalidParameter(
      "pyramid",
      `expected WaveformPyramid, got ${safeFormatValue(value)}`,
    );
  }
  return value;
}
