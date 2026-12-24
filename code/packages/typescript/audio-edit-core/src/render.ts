/**
 * Iterative chunked piece-table renderer and canonical 16-bit PCM RIFF/WAVE
 * byte exporter (`AUD01`).
 *
 * Every render call carries a `WorkBudget` (`MAX_RENDER_WORK_FRAMES`) charged
 * directly on every piece evaluation (leaf or crossfade node) so deeply nested
 * crossfades fail closed instead of amplifying CPU work (**CWE-400 / CWE-407**).
 * On exhaustion, `WorkBudget` sets `remaining` to `0` without rolling back.
 *
 * Zero call-stack recursion is used (**CWE-674**); nested crossfade trees are
 * evaluated via an explicit bounded task stack, and chunk scratch buffers are
 * zero-cleared before every step so prior chunks never bleed across boundaries.
 */

import { copyDenseArray, getSourceChannelsInternal } from "./_internal.js";
import { AudioSource } from "./buffer.js";
import {
  type AudioPieceNode,
  CrossfadePiece,
  SilencePiece,
  SourceSpan,
  crossfadeGainsAt,
  validatePieceNode,
} from "./edit.js";
import {
  ArithmeticOverflowError,
  InvalidParameterError,
  LimitExceededError,
  MAX_BUFFERS,
  MAX_CHANNELS,
  MAX_PIECES,
  MAX_RENDER_FRAMES,
  MAX_RENDER_WORK_FRAMES,
  MAX_TOTAL_FRAMES,
  MAX_XFADE_DEPTH,
  NotFoundError,
  OutOfBoundsError,
  PcmExportError,
  U64_MAX,
  canonicalizeSample,
  isRealFloat64Array,
  validateChannelCount,
  validateNonNegSafeInt,
  validateSampleRate,
} from "./error.js";

/** Bounded per-chunk scratch frame window inside crossfade rendering (**CWE-400**). */
export const RENDER_CHUNK_FRAMES = 4_096;

/** Canonical `pcm-audio` WAV export caps (matching `MUS01` Stage 5 / `AUD01`). */
export const PCM_MAX_CHANNELS = 8;
export const PCM_MAX_SAMPLE_RATE_HZ = 192_000;
export const PCM_MAX_SAMPLES = 2_880_000;
export const PCM_MAX_DURATION_SECONDS = 60.0;
export const PCM_MAX_WAV_BYTES = 67_108_864;

const PCM16_MIN = -32_768;
const PCM16_MAX = 32_767;
const WAV_HEADER_SIZE = 44;

/**
 * Per-call frame evaluation budget guarding against exponential work
 * amplification in deeply nested crossfade trees (**CWE-400 / CWE-407**).
 */
export class WorkBudget {
  readonly #maxWorkFrames: number;
  #remaining: number;

  constructor(maxWorkFrames: number = MAX_RENDER_WORK_FRAMES) {
    const validMax = validateNonNegSafeInt("max_work_frames", maxWorkFrames);
    if (validMax > MAX_RENDER_WORK_FRAMES) {
      throw new LimitExceededError(
        "MAX_RENDER_WORK_FRAMES",
        validMax,
        MAX_RENDER_WORK_FRAMES,
      );
    }
    this.#maxWorkFrames = validMax;
    this.#remaining = validMax;
  }

  /** Remaining frame evaluation budget. */
  get remaining(): number {
    return this.#remaining;
  }

  /**
   * Charge `frames` directly against the budget without rolling back.
   * On exhaustion, zeroes `#remaining` to `0` and throws `LimitExceededError`.
   */
  charge(frames: number): void {
    const validFrames = validateNonNegSafeInt("work_frames", frames);
    if (validFrames > this.#remaining) {
      const actual = this.#maxWorkFrames - this.#remaining + validFrames;
      this.#remaining = 0;
      throw new LimitExceededError(
        "MAX_RENDER_WORK_FRAMES",
        actual,
        this.#maxWorkFrames,
      );
    }
    this.#remaining -= validFrames;
  }
}

interface RenderCtx {
  readonly sources: readonly AudioSource[];
  readonly docChannels: number;
  readonly outChannels: number;
  readonly budget: WorkBudget;
}

type RenderTask =
  | {
      tag: "LIST";
      pieces: readonly AudioPieceNode[];
      startF: number;
      nFrames: number;
      outBuf: Float64Array[];
      outBase: number;
      depth: number;
    }
  | {
      tag: "SINGLE";
      piece: AudioPieceNode;
      localStart: number;
      localLen: number;
      outBuf: Float64Array[];
      outOffset: number;
      depth: number;
    }
  | {
      tag: "XFADE_STEP";
      xf: CrossfadePiece;
      localStart: number;
      localLen: number;
      done: number;
      leftChunk: Float64Array[];
      rightChunk: Float64Array[];
      outBuf: Float64Array[];
      outOffset: number;
      depth: number;
    }
  | {
      tag: "XFADE_COMBINE";
      xf: CrossfadePiece;
      chunkStart: number;
      step: number;
      leftChunk: Float64Array[];
      rightChunk: Float64Array[];
      outBuf: Float64Array[];
      dstBase: number;
    };

/**
 * Iteratively render `[startFrame, startFrame + numFrames)` across `pieces`
 * into `Float64Array[]` (`[channel][frame]`) with finite FTZ-canonicalized samples.
 */
export function renderRangeFromPieces(
  pieces: readonly AudioPieceNode[],
  sources: readonly AudioSource[],
  channelCount: number,
  outChannels: number,
  totalFrames: number,
  startFrame: number,
  numFrames: number,
  budget?: WorkBudget,
): Float64Array[] {
  if (budget !== undefined && !(budget instanceof WorkBudget)) {
    throw new InvalidParameterError("budget", "must be a WorkBudget");
  }

  const rawPieces = copyDenseArray(pieces, "pieces", MAX_PIECES, "MAX_PIECES");
  const validPieces: AudioPieceNode[] = new Array(rawPieces.length);
  for (let i = 0; i < rawPieces.length; i++) {
    validPieces[i] = validatePieceNode(rawPieces[i], "pieces");
  }

  const rawSources = copyDenseArray(sources, "sources", MAX_BUFFERS, "MAX_BUFFERS");
  const validSources: AudioSource[] = new Array(rawSources.length);
  for (let i = 0; i < rawSources.length; i++) {
    const src = rawSources[i];
    if (!(src instanceof AudioSource)) {
      throw new InvalidParameterError("sources", "must contain AudioSource");
    }
    validSources[i] = src;
  }

  const chCnt = validateChannelCount(channelCount);
  if (typeof outChannels !== "number" || !Number.isSafeInteger(outChannels)) {
    throw new InvalidParameterError("out_channels", "out_channels must be an integer");
  }
  if (outChannels <= 0 || outChannels > chCnt) {
    throw new InvalidParameterError(
      "out_channels",
      "rendered channel count must be in 1..=document channels",
    );
  }

  const totFrames = validateNonNegSafeInt("total_frames", totalFrames);
  if (totFrames > MAX_TOTAL_FRAMES) {
    throw new LimitExceededError("MAX_TOTAL_FRAMES", totFrames, MAX_TOTAL_FRAMES);
  }
  const sFrame = validateNonNegSafeInt("start_frame", startFrame);
  const nFrames = validateNonNegSafeInt("num_frames", numFrames);
  if (nFrames > MAX_RENDER_FRAMES) {
    throw new LimitExceededError("MAX_RENDER_FRAMES", nFrames, MAX_RENDER_FRAMES);
  }
  if (!Number.isSafeInteger(sFrame + nFrames) || BigInt(sFrame) + BigInt(nFrames) > U64_MAX) {
    throw new ArithmeticOverflowError("render range end");
  }
  if (sFrame + nFrames > totFrames) {
    throw new OutOfBoundsError("renderRange exceeds document totalFrames");
  }

  const out: Float64Array[] = new Array(outChannels);
  for (let ch = 0; ch < outChannels; ch++) {
    out[ch] = new Float64Array(nFrames);
  }
  if (nFrames === 0) {
    return out;
  }

  const ctx: RenderCtx = {
    sources: validSources,
    docChannels: chCnt,
    outChannels,
    budget: budget ?? new WorkBudget(MAX_RENDER_WORK_FRAMES),
  };
  renderPiecesIterative(ctx, validPieces, sFrame, nFrames, out, 0);
  return out;
}

function renderLeafPiece(
  ctx: RenderCtx,
  piece: SourceSpan | SilencePiece,
  localStart: number,
  localLen: number,
  out: Float64Array[],
  outOffset: number,
): void {
  const outChannels = ctx.outChannels;
  if (piece instanceof SilencePiece) {
    for (let ch = 0; ch < outChannels; ch++) {
      out[ch].fill(0.0, outOffset, outOffset + localLen);
    }
    return;
  }

  const bid = piece.bufferId.asU32();
  if (bid >= ctx.sources.length) {
    throw new NotFoundError("AudioSource", bid);
  }
  const src = ctx.sources[bid];
  if (src.channelCount() !== ctx.docChannels) {
    throw new InvalidParameterError("channel_count", "source channel count mismatch");
  }
  const srcEnd = piece.startFrame + piece.lenFrames;
  if (!Number.isSafeInteger(srcEnd) || BigInt(piece.startFrame) + BigInt(piece.lenFrames) > U64_MAX) {
    throw new ArithmeticOverflowError("source span end");
  }
  if (srcEnd > src.lenFrames()) {
    throw new OutOfBoundsError("source span exceeds backing buffer");
  }

  const srcChannels = getSourceChannelsInternal(src);
  const gain = piece.gain;
  const inverted = piece.inverted;

  if (piece.reversed) {
    const baseRev = srcEnd - 1 - localStart;
    for (let ch = 0; ch < outChannels; ch++) {
      const srcCh = srcChannels[ch];
      const dstCh = out[ch];
      for (let i = 0; i < localLen; i++) {
        const raw = srcCh[baseRev - i] * gain;
        const signed = inverted ? -raw : raw;
        dstCh[outOffset + i] = canonicalizeSample("rendered_sample", signed);
      }
    }
  } else {
    const baseFwd = piece.startFrame + localStart;
    for (let ch = 0; ch < outChannels; ch++) {
      const srcCh = srcChannels[ch];
      const dstCh = out[ch];
      for (let i = 0; i < localLen; i++) {
        const raw = srcCh[baseFwd + i] * gain;
        const signed = inverted ? -raw : raw;
        dstCh[outOffset + i] = canonicalizeSample("rendered_sample", signed);
      }
    }
  }
}

function renderPiecesIterative(
  ctx: RenderCtx,
  rootPieces: readonly AudioPieceNode[],
  rootStart: number,
  rootLen: number,
  rootOut: Float64Array[],
  rootBase: number,
): void {
  const stack: RenderTask[] = [
    {
      tag: "LIST",
      pieces: rootPieces,
      startF: rootStart,
      nFrames: rootLen,
      outBuf: rootOut,
      outBase: rootBase,
      depth: 0,
    },
  ];
  const outChannels = ctx.outChannels;

  while (stack.length > 0) {
    const task = stack.pop()!;

    if (task.tag === "LIST") {
      const { pieces, startF, nFrames, outBuf, outBase, depth } = task;
      if (depth > MAX_XFADE_DEPTH) {
        throw new LimitExceededError("MAX_XFADE_DEPTH", depth, MAX_XFADE_DEPTH);
      }
      const endF = startF + nFrames;
      if (!Number.isSafeInteger(endF) || BigInt(startF) + BigInt(nFrames) > U64_MAX) {
        throw new ArithmeticOverflowError("render slice end");
      }

      let cursor = 0;
      const hits: Array<[AudioPieceNode, number, number, number]> = [];
      for (let i = 0; i < pieces.length; i++) {
        const piece = pieces[i];
        const pLen = piece.lenFrames;
        const pEnd = cursor + pLen;
        if (!Number.isSafeInteger(pEnd) || BigInt(cursor) + BigInt(pLen) > U64_MAX) {
          throw new ArithmeticOverflowError("render cursor advance");
        }
        if (pEnd > startF && cursor < endF) {
          const localStart = startF > cursor ? startF - cursor : 0;
          const localEnd = Math.min(endF, pEnd) - cursor;
          const localLen = localEnd - localStart;
          const outOffset = outBase + (Math.max(cursor, startF) - startF);
          hits.push([piece, localStart, localLen, outOffset]);
        }
        cursor = pEnd;
        if (cursor >= endF) {
          break;
        }
      }
      for (let i = hits.length - 1; i >= 0; i--) {
        const [piece, ls, ll, oo] = hits[i];
        stack.push({
          tag: "SINGLE",
          piece,
          localStart: ls,
          localLen: ll,
          outBuf,
          outOffset: oo,
          depth,
        });
      }
    } else if (task.tag === "SINGLE") {
      const { piece, localStart, localLen, outBuf, outOffset, depth } = task;
      ctx.budget.charge(localLen);
      if (!(piece instanceof CrossfadePiece)) {
        renderLeafPiece(ctx, piece, localStart, localLen, outBuf, outOffset);
      } else {
        const chunkCap = Math.min(RENDER_CHUNK_FRAMES, localLen);
        const leftChunk: Float64Array[] = new Array(outChannels);
        const rightChunk: Float64Array[] = new Array(outChannels);
        for (let ch = 0; ch < outChannels; ch++) {
          leftChunk[ch] = new Float64Array(chunkCap);
          rightChunk[ch] = new Float64Array(chunkCap);
        }
        stack.push({
          tag: "XFADE_STEP",
          xf: piece,
          localStart,
          localLen,
          done: 0,
          leftChunk,
          rightChunk,
          outBuf,
          outOffset,
          depth,
        });
      }
    } else if (task.tag === "XFADE_STEP") {
      const {
        xf,
        localStart,
        localLen,
        done,
        leftChunk,
        rightChunk,
        outBuf,
        outOffset,
        depth,
      } = task;
      if (done >= localLen) {
        continue;
      }
      const step = Math.min(localLen - done, RENDER_CHUNK_FRAMES);
      // Zero-clear chunk scratch buffers before each step so prior chunks never bleed.
      for (let ch = 0; ch < outChannels; ch++) {
        leftChunk[ch].fill(0.0, 0, step);
        rightChunk[ch].fill(0.0, 0, step);
      }
      const chunkStart = localStart + done;
      const nextDone = done + step;
      if (nextDone < localLen) {
        stack.push({
          tag: "XFADE_STEP",
          xf,
          localStart,
          localLen,
          done: nextDone,
          leftChunk,
          rightChunk,
          outBuf,
          outOffset,
          depth,
        });
      }
      stack.push({
        tag: "XFADE_COMBINE",
        xf,
        chunkStart,
        step,
        leftChunk,
        rightChunk,
        outBuf,
        dstBase: outOffset + done,
      });
      stack.push({
        tag: "LIST",
        pieces: xf.right,
        startF: chunkStart,
        nFrames: step,
        outBuf: rightChunk,
        outBase: 0,
        depth: depth + 1,
      });
      stack.push({
        tag: "LIST",
        pieces: xf.left,
        startF: chunkStart,
        nFrames: step,
        outBuf: leftChunk,
        outBase: 0,
        depth: depth + 1,
      });
    } else {
      const { xf, chunkStart, step, leftChunk, rightChunk, outBuf, dstBase } = task;
      const curve = xf.curve;
      const xfLen = xf.lenFrames;
      const ws = xf.windowStart;
      const totXf = xf.totalXfadeFrames;
      const rev = xf.reversed;

      for (let i = 0; i < step; i++) {
        const localIdx = chunkStart + i;
        let curvePos: number;
        if (rev) {
          const tail = xfLen - 1 - localIdx;
          if (tail < 0) {
            throw new ArithmeticOverflowError("reversed crossfade index");
          }
          curvePos = ws + tail;
        } else {
          curvePos = ws + localIdx;
        }
        const [lg, rg] = crossfadeGainsAt(curve, curvePos, totXf);
        for (let ch = 0; ch < outChannels; ch++) {
          const mixed = lg * leftChunk[ch][i] + rg * rightChunk[ch][i];
          outBuf[ch][dstBase + i] = canonicalizeSample("crossfade_sample", mixed);
        }
      }
    }
  }
}

/**
 * Validate every `pcm-audio` WAV export limit **before** rendering any sample
 * (**CWE-400 / CWE-190**).
 */
export function validateWavExportLimits(
  sampleRateHz: number,
  channelCount: number,
  numFrames: number,
): void {
  if (typeof numFrames !== "number" || !Number.isSafeInteger(numFrames) || numFrames <= 0) {
    throw new InvalidParameterError(
      "num_frames",
      "exportWavBytes requires at least 1 frame",
    );
  }
  if (numFrames > MAX_RENDER_FRAMES) {
    throw new LimitExceededError("MAX_RENDER_FRAMES", numFrames, MAX_RENDER_FRAMES);
  }
  const sr = validateSampleRate(sampleRateHz);
  const ch = validateChannelCount(channelCount);

  if (ch > PCM_MAX_CHANNELS) {
    throw new PcmExportError(
      `channel count ${ch} exceeds pcm-audio MAX_CHANNELS (${PCM_MAX_CHANNELS})`,
    );
  }
  if (sr > PCM_MAX_SAMPLE_RATE_HZ) {
    throw new PcmExportError(
      `sample rate ${sr} Hz exceeds pcm-audio MAX_SAMPLE_RATE_HZ (${PCM_MAX_SAMPLE_RATE_HZ})`,
    );
  }

  const totalSamples = numFrames * ch;
  if (!Number.isSafeInteger(totalSamples)) {
    throw new ArithmeticOverflowError("interleaved PCM sample count");
  }
  if (totalSamples > PCM_MAX_SAMPLES) {
    throw new PcmExportError(
      `interleaved sample count ${totalSamples} exceeds pcm-audio MAX_SAMPLES (${PCM_MAX_SAMPLES})`,
    );
  }
  const duration = totalSamples / sr;
  if (duration > PCM_MAX_DURATION_SECONDS) {
    throw new PcmExportError(
      `duration ${duration} s exceeds pcm-audio MAX_DURATION_SECONDS (${PCM_MAX_DURATION_SECONDS})`,
    );
  }
  const dataBytes = totalSamples * 2;
  const wavBytes = WAV_HEADER_SIZE + dataBytes;
  if (wavBytes > PCM_MAX_WAV_BYTES) {
    throw new PcmExportError(
      `WAV byte size ${wavBytes} exceeds MAX_WAV_BYTES (${PCM_MAX_WAV_BYTES})`,
    );
  }
}

function quantizePcm16(sample: number): number {
  const clean = canonicalizeSample("pcm_sample", sample);
  const bounded = Math.min(1.0, Math.max(-1.0, clean));
  const raw =
    bounded >= 0.0
      ? Math.round(bounded * PCM16_MAX)
      : Math.round(bounded * Math.abs(PCM16_MIN));
  return Math.max(PCM16_MIN, Math.min(PCM16_MAX, raw));
}

function writeAscii4(view: DataView, offset: number, text: string): void {
  for (let i = 0; i < 4; i++) {
    view.setUint8(offset + i, text.charCodeAt(i));
  }
}

/**
 * Encode `[channel][frame]` `Float64Array` samples into canonical little-endian
 * 16-bit PCM RIFF/WAVE bytes (`Uint8Array`).
 */
export function encodeWavBytes(
  sampleRateHz: number,
  channelCount: number,
  rendered: readonly Float64Array[],
  numFrames: number,
): Uint8Array {
  validateWavExportLimits(sampleRateHz, channelCount, numFrames);

  const chList = copyDenseArray(rendered, "rendered", MAX_CHANNELS, "MAX_CHANNELS");
  if (chList.length < channelCount) {
    throw new InvalidParameterError(
      "rendered",
      `expected at least ${channelCount} channels, got ${chList.length}`,
    );
  }
  const validChannels: Float64Array[] = new Array(channelCount);
  for (let ch = 0; ch < channelCount; ch++) {
    const buf = chList[ch];
    if (!isRealFloat64Array(buf) || buf.length < numFrames) {
      throw new InvalidParameterError(
        "rendered",
        `channel ${ch} must be a Float64Array of at least ${numFrames} frames`,
      );
    }
    validChannels[ch] = buf;
  }

  const dataBytes = numFrames * channelCount * 2;
  const riffChunkSize = 36 + dataBytes;
  const blockAlign = channelCount * 2;
  const byteRate = sampleRateHz * blockAlign;

  const out = new Uint8Array(WAV_HEADER_SIZE + dataBytes);
  const view = new DataView(out.buffer);

  writeAscii4(view, 0, "RIFF");
  view.setUint32(4, riffChunkSize, true);
  writeAscii4(view, 8, "WAVE");
  writeAscii4(view, 12, "fmt ");
  view.setUint32(16, 16, true); // PCM fmt chunk size
  view.setUint16(20, 1, true); // PCM audio format
  view.setUint16(22, channelCount, true);
  view.setUint32(24, sampleRateHz, true);
  view.setUint32(28, byteRate, true);
  view.setUint16(32, blockAlign, true);
  view.setUint16(34, 16, true); // bits per sample
  writeAscii4(view, 36, "data");
  view.setUint32(40, dataBytes, true);

  let offset = WAV_HEADER_SIZE;
  for (let frame = 0; frame < numFrames; frame++) {
    for (let ch = 0; ch < channelCount; ch++) {
      const sample = validChannels[ch][frame];
      view.setInt16(offset, quantizePcm16(sample), true);
      offset += 2;
    }
  }
  return out;
}
