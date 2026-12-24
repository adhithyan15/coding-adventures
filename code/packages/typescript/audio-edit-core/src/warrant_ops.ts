/**
 * Exact-domain integer validation and boundary operations matching
 * `code/specs/audio-edit-core.warrant` (`AUD01` / `VER04h`).
 *
 * All 8 functions operate purely in checked `bigint` `U64` arithmetic
 * (`0n..=0xFFFF_FFFF_FFFF_FFFFn`) with zero floating-point math and
 * deterministic failure modes matching the Warrant v1 formal model.
 */

import {
  ArithmeticOverflowError,
  InvalidParameterError,
  LimitExceededError,
  MAX_PIECES,
  MAX_SNAP_WINDOW,
  MAX_TOTAL_FRAMES,
  MAX_UNDO_DEPTH,
  MAX_XFADE_FRAMES,
  OutOfBoundsError,
  U64_MAX,
  validateU64,
} from "./error.js";

const MAX_TOTAL_FRAMES_U64 = BigInt(MAX_TOTAL_FRAMES);
const MAX_XFADE_FRAMES_U64 = BigInt(MAX_XFADE_FRAMES);
const MAX_PIECES_U64 = BigInt(MAX_PIECES);
const MAX_UNDO_DEPTH_U64 = BigInt(MAX_UNDO_DEPTH);
const MAX_SNAP_WINDOW_U64 = BigInt(MAX_SNAP_WINDOW);

/** Validated frame count returned by Warrant length-accounting operations. */
export interface FrameCount {
  readonly frames: bigint;
}

/** Validated piece count returned by `validatePieceBudgetU64`. */
export interface PieceCount {
  readonly pieces: bigint;
}

/** Result of pushing one snapshot onto a bounded undo stack. */
export interface UndoStep {
  readonly depthAfter: bigint;
  readonly evicted: bigint;
}

/**
 * Validate half-open range `[start, start + len)` against `totalFrames`.
 *
 * Returns `[start, start + len)` on success.
 */
export function validateRangeU64(
  start: bigint,
  len: bigint,
  totalFrames: bigint,
): [bigint, bigint] {
  const s = validateU64(start, "range start", "start");
  const ln = validateU64(len, "range length", "len");
  const tot = validateU64(totalFrames, "total_frames", "total_frames");

  if (ln === 0n) {
    throw new InvalidParameterError("len", "frame range length must be >= 1");
  }
  if (tot > MAX_TOTAL_FRAMES_U64) {
    throw new LimitExceededError("MAX_TOTAL_FRAMES", tot, MAX_TOTAL_FRAMES_U64);
  }
  const end = s + ln;
  if (end > U64_MAX) {
    throw new ArithmeticOverflowError("range end");
  }
  if (end > tot) {
    throw new OutOfBoundsError("frame range exceeds total_frames");
  }
  return [s, end];
}

/** Validate a crossfade or fade window length (`1n..=BigInt(MAX_XFADE_FRAMES)`). */
export function validateXfadeU64(lenFrames: bigint): FrameCount {
  const ln = validateU64(lenFrames, "len_frames", "len_frames");
  if (ln === 0n) {
    throw new InvalidParameterError("len_frames", "crossfade length must be >= 1");
  }
  if (ln > MAX_XFADE_FRAMES_U64) {
    throw new LimitExceededError("MAX_XFADE_FRAMES", ln, MAX_XFADE_FRAMES_U64);
  }
  return { frames: ln };
}

/** Validate adding `deltaPieces` to `currentPieces` within `MAX_PIECES`. */
export function validatePieceBudgetU64(
  currentPieces: bigint,
  deltaPieces: bigint,
): PieceCount {
  const cur = validateU64(currentPieces, "piece budget", "current_pieces");
  const delta = validateU64(deltaPieces, "piece budget", "delta_pieces");
  const total = cur + delta;
  if (total > U64_MAX) {
    throw new ArithmeticOverflowError("piece budget");
  }
  if (total > MAX_PIECES_U64) {
    throw new LimitExceededError("MAX_PIECES", total, MAX_PIECES_U64);
  }
  return { pieces: total };
}

/** Compute next undo stack depth and eviction count (`0n` or `1n`). */
export function validateUndoDepthU64(currentDepth: bigint): UndoStep {
  const depth = validateU64(currentDepth, "undo depth", "current_depth");
  if (depth > MAX_UNDO_DEPTH_U64) {
    throw new LimitExceededError("MAX_UNDO_DEPTH", depth, MAX_UNDO_DEPTH_U64);
  }
  if (depth === MAX_UNDO_DEPTH_U64) {
    return { depthAfter: MAX_UNDO_DEPTH_U64, evicted: 1n };
  }
  return { depthAfter: depth + 1n, evicted: 0n };
}

/** Compute `[leftLen, rightLen]` when splitting `[pieceStart, pieceStart + pieceLen)` at `splitAt`. */
export function splitPieceBounds(
  pieceStart: bigint,
  pieceLen: bigint,
  splitAt: bigint,
): [bigint, bigint] {
  const pStart = validateU64(pieceStart, "piece start", "piece_start");
  const pLen = validateU64(pieceLen, "piece len", "piece_len");
  const sAt = validateU64(splitAt, "split_at", "split_at");

  if (pLen === 0n) {
    throw new InvalidParameterError("piece_len", "piece length must be >= 1");
  }
  const pieceEnd = pStart + pLen;
  if (pieceEnd > U64_MAX) {
    throw new ArithmeticOverflowError("piece end");
  }
  if (sAt <= pStart || sAt >= pieceEnd) {
    throw new InvalidParameterError(
      "split_at",
      "split_at must lie strictly inside (piece_start, piece_end)",
    );
  }
  return [sAt - pStart, pieceEnd - sAt];
}

/** Compute total frame count after cutting `[start, start + len)` from `totalFrames`. */
export function cutLengthAfter(
  totalFrames: bigint,
  start: bigint,
  len: bigint,
): FrameCount {
  const [, ] = validateRangeU64(start, len, totalFrames);
  return { frames: totalFrames - len };
}

/** Compute total frame count after pasting `clipLen` frames at `at`. */
export function pasteLengthAfter(
  totalFrames: bigint,
  at: bigint,
  clipLen: bigint,
): FrameCount {
  const tot = validateU64(totalFrames, "paste total frames", "total_frames");
  const pos = validateU64(at, "paste position", "at");
  const clen = validateU64(clipLen, "clip_len", "clip_len");

  if (clen === 0n) {
    throw new InvalidParameterError("clip_len", "pasted clip length must be >= 1");
  }
  if (tot > MAX_TOTAL_FRAMES_U64) {
    throw new LimitExceededError("MAX_TOTAL_FRAMES", tot, MAX_TOTAL_FRAMES_U64);
  }
  if (pos > tot) {
    throw new OutOfBoundsError("paste position exceeds total_frames");
  }
  const nextTotal = tot + clen;
  if (nextTotal > U64_MAX) {
    throw new ArithmeticOverflowError("paste total frames");
  }
  if (nextTotal > MAX_TOTAL_FRAMES_U64) {
    throw new LimitExceededError("MAX_TOTAL_FRAMES", nextTotal, MAX_TOTAL_FRAMES_U64);
  }
  return { frames: nextTotal };
}

/** Compute inclusive `[lo, hi]` zero-crossing search window around `frame`. */
export function snapWindowBounds(
  frame: bigint,
  maxSearchFrames: bigint,
  totalFrames: bigint,
): [bigint, bigint] {
  const f = validateU64(frame, "snap frame", "frame");
  const win = validateU64(maxSearchFrames, "snap window", "max_search_frames");
  const tot = validateU64(totalFrames, "total_frames", "total_frames");

  if (tot > MAX_TOTAL_FRAMES_U64) {
    throw new LimitExceededError("MAX_TOTAL_FRAMES", tot, MAX_TOTAL_FRAMES_U64);
  }
  if (win > MAX_SNAP_WINDOW_U64) {
    throw new LimitExceededError("MAX_SNAP_WINDOW", win, MAX_SNAP_WINDOW_U64);
  }
  if (tot === 0n || f >= tot) {
    throw new OutOfBoundsError("snap frame out of bounds");
  }
  const lo = f >= win ? f - win : 0n;
  const rawHi = f + win;
  const maxHi = tot - 1n;
  const hi = rawHi < maxHi ? rawHi : maxHi;
  return [lo, hi];
}
