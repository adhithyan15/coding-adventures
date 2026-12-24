/**
 * @module warp
 *
 * Varispeed resampling, pitch-preserving tempo-ramp warping, and
 * beat-sync anchor warping (`AUD02`).
 *
 * Provides:
 * - `VarispeedResampler` / `varispeedResample` / `varispeedRamp`: linked
 *   time-and-pitch resampling via 16-tap Hann-windowed anti-aliased sinc
 *   interpolation returning `Float64Array`.
 * - `tempoRampWarp`: smooth frame-progressive time-stretching from
 *   `startRatio` to `endRatio` without changing pitch, threading ONE shared
 *   `WorkBudget` across all blocks.
 * - `BeatAnchor` / `beatSyncWarp`: piecewise-warped timeline alignment to
 *   strictly monotonic beat/frame anchors (`MAX_BEAT_ANCHORS = 4096`)
 *   without changing pitch, threading ONE shared `WorkBudget` across all
 *   segments.
 */

import {
  MAX_BEAT_ANCHORS,
  MAX_OUTPUT_FRAMES,
  MAX_TIME_RATIO,
  MIN_TIME_RATIO,
  TimePitchError,
  WorkBudget,
  assertPlainRecord,
  canonicalizeOutputSample,
  checkedInterleavedLen,
  checkedOutputFrames,
  deinterleaveAndValidate,
  interleaveCanonicalOutput,
  readOwnProp,
  snapshotValidatedInterleaved,
  validateChannels,
  validateFrameSize,
  validateIntNoBool,
  validateSampleRate,
  validateSearchWindow,
  validateTimeRatio,
} from "./error.js";
import { SINC_HALF_TAPS } from "./vocoder.js";
import { WsolaConfig, WsolaTimeStretcher } from "./wsola.js";

const validBeatAnchors = new WeakSet<BeatAnchor>();

/** Beat-sync warp anchor mapping `inputFrame` to `targetFrame`. */
export class BeatAnchor {
  readonly inputFrame: number;
  readonly targetFrame: number;

  constructor(inputFrame: number, targetFrame: number) {
    const inf = validateIntNoBool("input_frame", inputFrame);
    const tgf = validateIntNoBool("target_frame", targetFrame);
    if (inf < 0) {
      throw TimePitchError.outOfRange(
        "anchors",
        `input_frame (${inf}) must be >= 0`,
      );
    }
    if (tgf < 0 || tgf > MAX_OUTPUT_FRAMES) {
      throw TimePitchError.outOfRange(
        "anchors",
        `target_frame (${tgf}) out of [0, ${MAX_OUTPUT_FRAMES}]`,
      );
    }
    this.inputFrame = inf;
    this.targetFrame = tgf;
    Object.freeze(this);
    validBeatAnchors.add(this);
  }
}

/** Optional parameters for `tempoRampWarp` and `beatSyncWarp`. */
export interface WarpOptions {
  sampleRateHz?: number;
  frameSize?: number;
  searchWindow?: number;
}

function validateWarpOptions(opts: unknown): {
  sampleRateHz: number;
  frameSize: number;
  searchWindow: number;
} {
  if (opts === undefined) {
    return {
      sampleRateHz: 48_000.0,
      frameSize: 512,
      searchWindow: 128,
    };
  }
  const rec = assertPlainRecord(
    opts,
    "options",
    "warp options must be an object",
  );
  const rawSr = readOwnProp(rec, "sampleRateHz");
  const rawFs = readOwnProp(rec, "frameSize");
  const rawSw = readOwnProp(rec, "searchWindow");
  return {
    sampleRateHz: validateSampleRate(rawSr === undefined ? 48_000.0 : rawSr),
    frameSize: validateFrameSize(rawFs === undefined ? 512 : rawFs),
    searchWindow: validateSearchWindow(rawSw === undefined ? 128 : rawSw),
  };
}

/** Evaluate 16-tap Hann-windowed anti-aliased sinc sample at fractional `pos`. */
function sincSampleAt(
  channel: Float64Array,
  pos: number,
  speed: number,
  budget: WorkBudget,
): number {
  const n = channel.length;
  const center = Math.floor(pos);
  const frac = pos - center;
  const fc = speed > 1.0 ? Math.min(1.0, 1.0 / speed) : 1.0;

  let acc = 0.0;
  let wSum = 0.0;
  budget.charge(SINC_HALF_TAPS * 2);
  for (let k = -SINC_HALF_TAPS + 1; k <= SINC_HALF_TAPS; k++) {
    const idx = center + k;
    const s = idx >= 0 && idx < n ? channel[idx] : 0.0;
    const x = k - frac;
    const win =
      Math.abs(x) >= SINC_HALF_TAPS
        ? 0.0
        : 0.5 * (1.0 + Math.cos((Math.PI * x) / SINC_HALF_TAPS));
    const sinc =
      Math.abs(x) < 1.0e-12
        ? fc
        : Math.sin(Math.PI * fc * x) / (Math.PI * x);
    const w = sinc * win;
    acc += s * w;
    wSum += w;
  }

  const val = Math.abs(wSum) > 1.0e-12 ? acc / wSum : 0.0;
  return canonicalizeOutputSample(val);
}

/**
 * Resample audio at `speedRatio` (`> 1.0` plays faster and higher pitch).
 *
 * `speedRatio` in `[0.25, 4.0]` maps `N` input frames to
 * `max(1, round(N / speedRatio))` output frames (or empty `Float64Array` on
 * empty input).
 */
export function varispeedResample(
  inputSamples: Float64Array | readonly number[],
  channels: number,
  speedRatio: number,
  sampleRateHz: number = 48_000.0,
): Float64Array {
  validateSampleRate(sampleRateHz);
  const chCount = validateChannels(channels);
  const speed = validateTimeRatio(speedRatio);
  const budget = new WorkBudget();
  const planar = deinterleaveAndValidate(inputSamples, chCount, budget);
  const inFrames = planar.length > 0 ? planar[0].length : 0;
  if (inFrames === 0) {
    return new Float64Array(0);
  }
  const outRatio = 1.0 / speed;
  checkedOutputFrames(inFrames, outRatio);
  const outFrames = Math.max(1, Math.round(inFrames * outRatio));
  if (outFrames > MAX_OUTPUT_FRAMES) {
    throw TimePitchError.limitExceeded(
      "MAX_OUTPUT_FRAMES",
      outFrames,
      MAX_OUTPUT_FRAMES,
    );
  }

  const chOut: Float64Array[] = [];
  for (let c = 0; c < chCount; c++) {
    const src = planar[c];
    const dst = new Float64Array(outFrames);
    for (let i = 0; i < outFrames; i++) {
      budget.charge(1);
      const pos = i * speed;
      dst[i] = sincSampleAt(src, pos, speed, budget);
    }
    chOut.push(dst);
  }
  return interleaveCanonicalOutput(chOut, outFrames, chCount, budget);
}

/**
 * Resample with a linear varispeed ramp from `startSpeed` to `endSpeed`.
 */
export function varispeedRamp(
  inputSamples: Float64Array | readonly number[],
  channels: number,
  startSpeed: number,
  endSpeed: number,
  sampleRateHz: number = 48_000.0,
): Float64Array {
  validateSampleRate(sampleRateHz);
  const chCount = validateChannels(channels);
  const s0 = validateTimeRatio(startSpeed);
  const s1 = validateTimeRatio(endSpeed);
  const budget = new WorkBudget();
  const planar = deinterleaveAndValidate(inputSamples, chCount, budget);
  const inFrames = planar.length > 0 ? planar[0].length : 0;
  if (inFrames === 0) {
    return new Float64Array(0);
  }
  const avgSpeed = 0.5 * (s0 + s1);
  const estFrames = Math.max(1, Math.round(inFrames / avgSpeed));
  if (estFrames > MAX_OUTPUT_FRAMES) {
    throw TimePitchError.limitExceeded(
      "MAX_OUTPUT_FRAMES",
      estFrames,
      MAX_OUTPUT_FRAMES,
    );
  }

  const positions: number[] = [];
  const speeds: number[] = [];
  let pos = 0.0;
  const inF = inFrames;
  while (pos < inF && positions.length < MAX_OUTPUT_FRAMES) {
    budget.charge(1);
    const u = Math.min(1.0, pos / inF);
    const spd = s0 + (s1 - s0) * u;
    positions.push(pos);
    speeds.push(spd);
    pos += spd;
  }
  if (pos < inF) {
    throw TimePitchError.limitExceeded(
      "MAX_OUTPUT_FRAMES",
      MAX_OUTPUT_FRAMES + 1,
      MAX_OUTPUT_FRAMES,
    );
  }

  const outFrames = positions.length;
  const chOut: Float64Array[] = [];
  for (let c = 0; c < chCount; c++) {
    const src = planar[c];
    const dst = new Float64Array(outFrames);
    for (let i = 0; i < outFrames; i++) {
      budget.charge(1);
      dst[i] = sincSampleAt(src, positions[i], speeds[i], budget);
    }
    chOut.push(dst);
  }
  return interleaveCanonicalOutput(chOut, outFrames, chCount, budget);
}

/** Configurable varispeed resampler helper. */
export class VarispeedResampler {
  private readonly _sampleRateHz: number;
  private readonly _channels: number;
  private _speedRatio: number;

  constructor(
    sampleRateHz: number = 48_000.0,
    channels: number = 1,
    speedRatio: number = 1.0,
  ) {
    this._sampleRateHz = validateSampleRate(sampleRateHz);
    this._channels = validateChannels(channels);
    this._speedRatio = validateTimeRatio(speedRatio);
  }

  /** Configured sample rate in Hertz. */
  sampleRateHz(): number {
    return this._sampleRateHz;
  }

  /** Configured interleaved channel count. */
  channels(): number {
    return this._channels;
  }

  /** Configured speed multiplier. */
  speedRatio(): number {
    return this._speedRatio;
  }

  /** Atomically update speed ratio. */
  setSpeedRatio(speedRatio: number): void {
    this._speedRatio = validateTimeRatio(speedRatio);
  }

  /** Resample `inputSamples` at `this._speedRatio`. */
  process(inputSamples: Float64Array | readonly number[]): Float64Array {
    return varispeedResample(
      inputSamples,
      this._channels,
      this._speedRatio,
      this._sampleRateHz,
    );
  }
}

function concatFloat64Chunks(
  chunks: readonly Float64Array[],
  totalLen: number,
): Float64Array {
  const out = new Float64Array(totalLen);
  let offset = 0;
  for (let i = 0; i < chunks.length; i++) {
    const chunk = chunks[i];
    out.set(chunk, offset);
    offset += chunk.length;
  }
  return out;
}

/**
 * Pitch-preserving time-stretch ramp from `startRatio` to `endRatio`.
 * Threads ONE shared `WorkBudget` across all blocks directly without rollback.
 */
export function tempoRampWarp(
  inputSamples: Float64Array | readonly number[],
  channels: number,
  startRatio: number,
  endRatio: number,
  options?: WarpOptions,
): Float64Array {
  const { sampleRateHz, frameSize, searchWindow } =
    validateWarpOptions(options);
  const chCount = validateChannels(channels);
  const r0 = validateTimeRatio(startRatio);
  const r1 = validateTimeRatio(endRatio);

  const budget = new WorkBudget();
  const clean = snapshotValidatedInterleaved(inputSamples, chCount, budget);
  const inFrames = clean.length / chCount;
  if (inFrames === 0) {
    return new Float64Array(0);
  }
  checkedOutputFrames(inFrames, Math.max(r0, r1));

  const proc = new WsolaTimeStretcher(
    new WsolaConfig({
      sampleRateHz,
      channels: chCount,
      timeRatio: r0,
      frameSize,
      searchWindow,
    }),
  );
  const blockFrames = Math.max(frameSize >> 1, 128);
  const numBlocks = Math.floor((inFrames + blockFrames - 1) / blockFrames);
  const chunks: Float64Array[] = [];
  let totalOutLen = 0;

  for (let b = 0; b < numBlocks; b++) {
    budget.charge(1);
    const u = numBlocks > 1 ? b / Math.max(1, numBlocks - 1) : 0.0;
    proc.setTimeRatio(r0 + (r1 - r0) * u);
    const startIdx = b * blockFrames * chCount;
    const endIdx = Math.min(clean.length, (b + 1) * blockFrames * chCount);
    const chunk = proc.processWithBudget(
      clean.subarray(startIdx, endIdx),
      budget,
    );
    totalOutLen += chunk.length;
    chunks.push(chunk);
  }
  const tail = proc.flushWithBudget(budget);
  totalOutLen += tail.length;
  chunks.push(tail);
  return concatFloat64Chunks(chunks, totalOutLen);
}

/**
 * Warp segments between strictly monotonic `BeatAnchor` markers without
 * altering pitch. Enforces `MAX_BEAT_ANCHORS = 4096` and threads ONE shared
 * `WorkBudget` across all segments.
 */
export function beatSyncWarp(
  inputSamples: Float64Array | readonly number[],
  channels: number,
  anchors: readonly BeatAnchor[],
  options?: WarpOptions,
): Float64Array {
  const { sampleRateHz, frameSize, searchWindow } =
    validateWarpOptions(options);
  const chCount = validateChannels(channels);

  if (
    !Array.isArray(anchors) ||
    Object.getPrototypeOf(anchors) !== Array.prototype
  ) {
    throw TimePitchError.invalidParameter(
      "anchors",
      "anchors must be an Array of BeatAnchor",
    );
  }
  if (anchors.length < 2) {
    throw TimePitchError.invalidParameter(
      "anchors",
      "beatSyncWarp requires at least 2 BeatAnchor points",
    );
  }
  if (anchors.length > MAX_BEAT_ANCHORS) {
    throw TimePitchError.limitExceeded(
      "MAX_BEAT_ANCHORS",
      anchors.length,
      MAX_BEAT_ANCHORS,
    );
  }

  const budget = new WorkBudget();
  const clean = snapshotValidatedInterleaved(inputSamples, chCount, budget);
  const inFrames = clean.length / chCount;
  if (inFrames === 0) {
    return new Float64Array(0);
  }

  budget.charge(anchors.length);
  const validated: BeatAnchor[] = [];
  for (let idx = 0; idx < anchors.length; idx++) {
    if (!Object.prototype.hasOwnProperty.call(anchors, idx)) {
      throw TimePitchError.invalidParameter("anchors", "must be BeatAnchor");
    }
    const a = anchors[idx];
    if (!(a instanceof BeatAnchor) || !validBeatAnchors.has(a)) {
      throw TimePitchError.invalidParameter("anchors", "must be BeatAnchor");
    }
    const inf = validateIntNoBool(`anchors[${idx}].inputFrame`, a.inputFrame);
    const tgf = validateIntNoBool(
      `anchors[${idx}].targetFrame`,
      a.targetFrame,
    );
    if (inf < 0 || inf > inFrames) {
      throw TimePitchError.outOfRange(
        "anchors",
        `anchors[${idx}].inputFrame (${inf}) out of [0, ${inFrames}]`,
      );
    }
    if (tgf < 0 || tgf > MAX_OUTPUT_FRAMES) {
      throw TimePitchError.outOfRange(
        "anchors",
        `anchors[${idx}].targetFrame (${tgf}) out of [0, ${MAX_OUTPUT_FRAMES}]`,
      );
    }
    if (idx > 0) {
      const prev = validated[idx - 1];
      if (inf <= prev.inputFrame || tgf <= prev.targetFrame) {
        throw TimePitchError.invalidParameter(
          "anchors",
          "anchors must be strictly monotonic",
        );
      }
      const segIn = inf - prev.inputFrame;
      const segOut = tgf - prev.targetFrame;
      const segRatio = segOut / segIn;
      if (segRatio < MIN_TIME_RATIO || segRatio > MAX_TIME_RATIO) {
        throw TimePitchError.outOfRange(
          "time_ratio",
          `segment ratio ${segRatio} out of [${MIN_TIME_RATIO}, ${MAX_TIME_RATIO}]`,
        );
      }
    }
    validated.push(a);
  }

  if (validated[0].inputFrame !== 0 || validated[0].targetFrame !== 0) {
    throw TimePitchError.invalidParameter(
      "anchors",
      "first anchor must start at BeatAnchor(0, 0)",
    );
  }
  if (validated[validated.length - 1].inputFrame !== inFrames) {
    throw TimePitchError.invalidParameter(
      "anchors",
      `last anchor inputFrame must equal ${inFrames}`,
    );
  }

  const expectedLen = checkedInterleavedLen(
    validated[validated.length - 1].targetFrame,
    chCount,
  );

  const proc = new WsolaTimeStretcher(
    new WsolaConfig({
      sampleRateHz,
      channels: chCount,
      timeRatio: 1.0,
      frameSize,
      searchWindow,
    }),
  );
  const chunks: Float64Array[] = [];
  let totalLen = 0;

  for (let idx = 0; idx < validated.length - 1; idx++) {
    budget.charge(1);
    const a0 = validated[idx];
    const a1 = validated[idx + 1];
    const ratio =
      (a1.targetFrame - a0.targetFrame) / (a1.inputFrame - a0.inputFrame);
    proc.setTimeRatio(ratio);
    const chunk = proc.processWithBudget(
      clean.subarray(a0.inputFrame * chCount, a1.inputFrame * chCount),
      budget,
    );
    totalLen += chunk.length;
    chunks.push(chunk);
  }
  const tail = proc.flushWithBudget(budget);
  totalLen += tail.length;
  chunks.push(tail);

  const out = new Float64Array(expectedLen);
  let offset = 0;
  for (let i = 0; i < chunks.length && offset < expectedLen; i++) {
    const chunk = chunks[i];
    const take = Math.min(chunk.length, expectedLen - offset);
    out.set(chunk.subarray(0, take), offset);
    offset += take;
  }
  return out;
}
