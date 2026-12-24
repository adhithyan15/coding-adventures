/**
 * Piece-table primitives, fade/crossfade curves, clipboard payload, and
 * iterative non-destructive piece transformations (`AUD01`).
 *
 * All tree traversals (`nodeCount`, `xfadeDepth`, `slice`, `reversed`,
 * `inverted`, `scaleGain`) execute via explicit bounded work stacks with zero
 * call-stack recursion (**CWE-674**) and enforce `MAX_XFADE_DEPTH` (`32`).
 */

import { copyDenseArray } from "./_internal.js";
import { BufferId } from "./buffer.js";
import {
  ArithmeticOverflowError,
  InvalidParameterError,
  LimitExceededError,
  MAX_GAIN,
  MAX_PIECES,
  MAX_TOTAL_FRAMES,
  MAX_XFADE_DEPTH,
  OutOfBoundsError,
  U64_MAX,
  safeFormatValue,
  validateBoolean,
  validateChannelCount,
  validateGain,
  validateNonNegSafeInt,
  validateSafeIntRange,
  validateSampleRate,
} from "./error.js";
import { validatePieceBudgetU64 } from "./warrant_ops.js";

const FRAC_PI_2 = Math.PI * 0.5;
const FLOAT_BITS_BUF = new ArrayBuffer(8);
const FLOAT_BITS_VIEW = new DataView(FLOAT_BITS_BUF);

function floatBitsEqual(a: number, b: number): boolean {
  FLOAT_BITS_VIEW.setFloat64(0, a, false);
  const hiA = FLOAT_BITS_VIEW.getUint32(0, false);
  const loA = FLOAT_BITS_VIEW.getUint32(4, false);
  FLOAT_BITS_VIEW.setFloat64(0, b, false);
  const hiB = FLOAT_BITS_VIEW.getUint32(0, false);
  const loB = FLOAT_BITS_VIEW.getUint32(4, false);
  return hiA === hiB && loA === loB;
}

/** Interpolation curve used by `applyFade` and `crossfadeJoin`. */
export enum CrossfadeCurve {
  Linear = "Linear",
  EqualPower = "EqualPower",
  SCurve = "SCurve",
}

/** Direction of a non-destructive fade envelope. */
export enum FadeKind {
  FadeIn = "FadeIn",
  FadeOut = "FadeOut",
}

/** Validate that `curve` is a valid `CrossfadeCurve` variant. */
export function validateCrossfadeCurve(curve: unknown): CrossfadeCurve {
  if (
    curve !== CrossfadeCurve.Linear &&
    curve !== CrossfadeCurve.EqualPower &&
    curve !== CrossfadeCurve.SCurve
  ) {
    throw new InvalidParameterError(
      "curve",
      `must be a CrossfadeCurve, got ${safeFormatValue(curve)}`,
    );
  }
  return curve;
}

/** Validate that `kind` is a valid `FadeKind` variant. */
export function validateFadeKind(kind: unknown): FadeKind {
  if (kind !== FadeKind.FadeIn && kind !== FadeKind.FadeOut) {
    throw new InvalidParameterError(
      "kind",
      `must be a FadeKind, got ${safeFormatValue(kind)}`,
    );
  }
  return kind;
}

/**
 * Evaluate `[leftGain, rightGain]` at frame index `pos` within `totalFrames`.
 *
 * Uses `t = 0.5` for single-frame fades (`totalFrames <= 1`) and
 * `t = min(pos, totalFrames - 1) / (totalFrames - 1)` otherwise.
 */
export function crossfadeGainsAt(
  curve: CrossfadeCurve,
  pos: number,
  totalFrames: number,
): [number, number] {
  const validCurve = validateCrossfadeCurve(curve);
  const validPos = validateNonNegSafeInt("pos", pos);
  const validTotal = validateNonNegSafeInt("total_frames", totalFrames);
  if (validTotal < 1) {
    throw new InvalidParameterError(
      "total_frames",
      "crossfade totalFrames must be >= 1",
    );
  }
  const t =
    validTotal === 1
      ? 0.5
      : Math.min(validPos, validTotal - 1) / (validTotal - 1);
  if (validCurve === CrossfadeCurve.Linear) {
    return [1.0 - t, t];
  }
  if (validCurve === CrossfadeCurve.EqualPower) {
    const angle = t * FRAC_PI_2;
    return [Math.cos(angle), Math.sin(angle)];
  }
  const s = t * t * (3.0 - 2.0 * t);
  return [1.0 - s, s];
}

/**
 * Descriptor referencing an immutable slice of a backing `AudioSource`.
 */
export class SourceSpan {
  readonly kind = "source" as const;
  readonly bufferId: BufferId;
  readonly startFrame: number;
  readonly lenFrames: number;
  readonly reversed: boolean;
  readonly inverted: boolean;
  readonly gain: number;

  constructor(
    bufferId: BufferId,
    startFrame: number,
    lenFrames: number,
    reversed = false,
    inverted = false,
    gain = 1.0,
  ) {
    if (!(bufferId instanceof BufferId)) {
      throw new InvalidParameterError("buffer_id", "must be a BufferId");
    }
    const s = validateNonNegSafeInt("start_frame", startFrame);
    const ln = validateNonNegSafeInt("len_frames", lenFrames);
    if (ln === 0) {
      throw new InvalidParameterError("len_frames", "span length must be >= 1");
    }
    const endU64 = BigInt(s) + BigInt(ln);
    if (endU64 > U64_MAX || !Number.isSafeInteger(s + ln)) {
      throw new ArithmeticOverflowError("source span end");
    }
    const rev = validateBoolean("reversed", reversed);
    const inv = validateBoolean("inverted", inverted);
    const cleanGain = validateGain(gain);

    this.bufferId = bufferId;
    this.startFrame = s;
    this.lenFrames = ln;
    this.reversed = rev;
    this.inverted = inv;
    this.gain = cleanGain;
    Object.freeze(this);
  }

  /** Return the number of timeline frames covered by this span. */
  pieceLen(): number {
    return this.lenFrames;
  }
}

/**
 * Pure digital silence (`+0.0` across all channels).
 */
export class SilencePiece {
  readonly kind = "silence" as const;
  readonly lenFrames: number;

  constructor(lenFrames: number) {
    const ln = validateSafeIntRange("len_frames", lenFrames, 1, MAX_TOTAL_FRAMES);
    this.lenFrames = ln;
    Object.freeze(this);
  }

  /** Return the number of silent frames. */
  pieceLen(): number {
    return this.lenFrames;
  }
}

/**
 * Non-destructive crossfade or fade node blending `left` and `right` branches.
 */
export class CrossfadePiece {
  readonly kind = "crossfade" as const;
  readonly left: readonly AudioPieceNode[];
  readonly right: readonly AudioPieceNode[];
  readonly lenFrames: number;
  readonly curve: CrossfadeCurve;
  readonly windowStart: number;
  readonly totalXfadeFrames: number;
  readonly reversed: boolean;

  constructor(
    left: readonly AudioPieceNode[],
    right: readonly AudioPieceNode[],
    lenFrames: number,
    curve: CrossfadeCurve,
    windowStart: number,
    totalXfadeFrames: number,
    reversed = false,
  ) {
    const validLeft = validatePieceList(left, "left");
    const validRight = validatePieceList(right, "right");

    const ln = validateSafeIntRange("len_frames", lenFrames, 1, MAX_TOTAL_FRAMES);
    const ws = validateNonNegSafeInt("window_start", windowStart);
    const tot = validateNonNegSafeInt("total_xfade_frames", totalXfadeFrames);
    const wEndU64 = BigInt(ws) + BigInt(ln);
    if (wEndU64 > U64_MAX || !Number.isSafeInteger(ws + ln)) {
      throw new ArithmeticOverflowError("crossfade window end");
    }
    if (ws + ln > tot) {
      throw new InvalidParameterError(
        "window_start",
        "crossfade window exceeds total_xfade_frames",
      );
    }
    const validCurve = validateCrossfadeCurve(curve);
    const rev = validateBoolean("reversed", reversed);

    if (sumPieceFrames(validLeft) !== ln || sumPieceFrames(validRight) !== ln) {
      throw new InvalidParameterError(
        "crossfade",
        "crossfade branch lengths must equal len_frames",
      );
    }

    this.left = Object.freeze(validLeft);
    this.right = Object.freeze(validRight);
    this.lenFrames = ln;
    this.curve = validCurve;
    this.windowStart = ws;
    this.totalXfadeFrames = tot;
    this.reversed = rev;

    AudioPiece.xfadeDepth(this);
    Object.freeze(this);
  }

  /** Return the number of timeline frames covered by this crossfade node. */
  pieceLen(): number {
    return this.lenFrames;
  }
}

/** Union of all validated piece-table node types. */
export type AudioPieceNode = SourceSpan | SilencePiece | CrossfadePiece;

/** Validate that `piece` is an instance of `SourceSpan`, `SilencePiece`, or `CrossfadePiece`. */
export function validatePieceNode(piece: unknown, field = "piece"): AudioPieceNode {
  if (
    !(piece instanceof SourceSpan) &&
    !(piece instanceof SilencePiece) &&
    !(piece instanceof CrossfadePiece)
  ) {
    throw new InvalidParameterError(
      field,
      "must be a SourceSpan, SilencePiece, or CrossfadePiece",
    );
  }
  return piece;
}

/** Validate that `pieces` is a dense plain `Array` within `MAX_PIECES` of valid `AudioPieceNode`s. */
function validatePieceList(pieces: unknown, field = "pieces"): AudioPieceNode[] {
  const raw = copyDenseArray(pieces, field, MAX_PIECES, "MAX_PIECES");
  const valid: AudioPieceNode[] = new Array(raw.length);
  for (let i = 0; i < raw.length; i++) {
    valid[i] = validatePieceNode(raw[i], field);
  }
  return valid;
}

/** Reject crossfade nesting deeper than `MAX_XFADE_DEPTH` (**CWE-674**). */
export function checkXfadeDepth(depth: number): void {
  const validDepth = validateNonNegSafeInt("depth", depth);
  if (validDepth > MAX_XFADE_DEPTH) {
    throw new LimitExceededError("MAX_XFADE_DEPTH", validDepth, MAX_XFADE_DEPTH);
  }
}

/** Namespace of constructors and iterative tree operations for piece-table nodes. */
export const AudioPiece = {
  /** Construct/validate a `SourceSpan` node. */
  source(span: SourceSpan): SourceSpan {
    if (!(span instanceof SourceSpan)) {
      throw new InvalidParameterError("span", "must be a SourceSpan");
    }
    return span;
  },

  /** Construct a `SilencePiece` node. */
  silence(lenFrames: number): SilencePiece {
    return new SilencePiece(lenFrames);
  },

  /** Construct a `CrossfadePiece` node. */
  crossfade(
    left: readonly AudioPieceNode[],
    right: readonly AudioPieceNode[],
    lenFrames: number,
    curve: CrossfadeCurve,
    windowStart: number,
    totalXfadeFrames: number,
    reversed = false,
  ): CrossfadePiece {
    return new CrossfadePiece(
      left,
      right,
      lenFrames,
      curve,
      windowStart,
      totalXfadeFrames,
      reversed,
    );
  },

  /** Return the timeline frame count of `piece`. */
  lenFrames(piece: AudioPieceNode): number {
    return validatePieceNode(piece).lenFrames;
  },

  /** Count all piece nodes in `piece` iteratively (`<= MAX_XFADE_DEPTH`, `<= MAX_PIECES`). */
  nodeCount(piece: AudioPieceNode): number {
    validatePieceNode(piece);
    const stack: Array<[AudioPieceNode, number]> = [[piece, 0]];
    let total = 0;
    while (stack.length > 0) {
      const [node, depth] = stack.pop()!;
      checkXfadeDepth(depth);
      total += 1;
      if (total > MAX_PIECES) {
        throw new LimitExceededError("MAX_PIECES", total, MAX_PIECES);
      }
      if (node instanceof CrossfadePiece) {
        for (let i = 0; i < node.right.length; i++) {
          stack.push([node.right[i], depth + 1]);
        }
        for (let i = 0; i < node.left.length; i++) {
          stack.push([node.left[i], depth + 1]);
        }
      }
    }
    return total;
  },

  /** Iteratively compute max crossfade nesting depth (`0` for leaves). */
  xfadeDepth(piece: AudioPieceNode): number {
    validatePieceNode(piece);
    const stack: Array<[AudioPieceNode, number]> = [[piece, 0]];
    let maxDepth = 0;
    while (stack.length > 0) {
      const [node, depth] = stack.pop()!;
      checkXfadeDepth(depth);
      if (node instanceof CrossfadePiece) {
        const nextD = depth + 1;
        checkXfadeDepth(nextD);
        if (nextD > maxDepth) {
          maxDepth = nextD;
        }
        for (let i = 0; i < node.right.length; i++) {
          stack.push([node.right[i], nextD]);
        }
        for (let i = 0; i < node.left.length; i++) {
          stack.push([node.left[i], nextD]);
        }
      }
    }
    return maxDepth;
  },

  /** Iteratively slice `[subStart, subStart + subLen)` from `piece`. */
  slice(piece: AudioPieceNode, subStart: number, subLen: number): AudioPieceNode {
    validatePieceNode(piece);
    return slicePieceAtDepth(piece, subStart, subLen, 0);
  },

  /** Iteratively reverse `piece` (bounded by `MAX_XFADE_DEPTH`). */
  reversed(piece: AudioPieceNode): AudioPieceNode {
    validatePieceNode(piece);
    return reversePieceAtDepth(piece, 0);
  },

  /** Iteratively phase-invert `piece` (bounded by `MAX_XFADE_DEPTH`). */
  inverted(piece: AudioPieceNode): AudioPieceNode {
    validatePieceNode(piece);
    return invertPieceAtDepth(piece, 0);
  },

  /** Iteratively scale linear gain of `piece` by `factor` (bounded by `MAX_XFADE_DEPTH`). */
  scaleGain(piece: AudioPieceNode, factor: number): AudioPieceNode {
    validatePieceNode(piece);
    return scalePieceGainAtDepth(piece, factor, 0);
  },
};

function sliceLeaf(
  piece: SourceSpan | SilencePiece,
  subStart: number,
  subLen: number,
): SourceSpan | SilencePiece {
  if (piece instanceof SilencePiece) {
    return new SilencePiece(subLen);
  }
  const subEnd = subStart + subLen;
  let newStart: number;
  if (piece.reversed) {
    const remainingHigh = piece.lenFrames - subEnd;
    if (remainingHigh < 0) {
      throw new ArithmeticOverflowError("reversed span offset");
    }
    newStart = piece.startFrame + remainingHigh;
    if (!Number.isSafeInteger(newStart) || BigInt(piece.startFrame) + BigInt(remainingHigh) > U64_MAX) {
      throw new ArithmeticOverflowError("reversed span start");
    }
  } else {
    newStart = piece.startFrame + subStart;
    if (!Number.isSafeInteger(newStart) || BigInt(piece.startFrame) + BigInt(subStart) > U64_MAX) {
      throw new ArithmeticOverflowError("span start");
    }
  }
  return new SourceSpan(
    piece.bufferId,
    newStart,
    subLen,
    piece.reversed,
    piece.inverted,
    piece.gain,
  );
}

interface ListOverlap {
  readonly piece: AudioPieceNode;
  readonly localStart: number;
  readonly localLen: number;
}

function findListOverlaps(
  pieces: readonly AudioPieceNode[],
  start: number,
  length: number,
): ListOverlap[] {
  if (length === 0) {
    return [];
  }
  const endU64 = BigInt(start) + BigInt(length);
  if (endU64 > U64_MAX || !Number.isSafeInteger(start + length)) {
    throw new ArithmeticOverflowError("slice range end");
  }
  const end = start + length;
  const overlaps: ListOverlap[] = [];
  let cursor = 0;

  for (let i = 0; i < pieces.length; i++) {
    const p = pieces[i];
    const pLen = p.lenFrames;
    const pEnd = cursor + pLen;
    if (!Number.isSafeInteger(pEnd) || BigInt(cursor) + BigInt(pLen) > U64_MAX) {
      throw new ArithmeticOverflowError("piece cursor advance");
    }
    if (pEnd > start && cursor < end) {
      const localStart = start > cursor ? start - cursor : 0;
      const localEnd = Math.min(end, pEnd) - cursor;
      overlaps.push({
        piece: p,
        localStart,
        localLen: localEnd - localStart,
      });
    }
    cursor = pEnd;
    if (cursor >= end) {
      break;
    }
  }
  if (cursor < end) {
    throw new OutOfBoundsError("slicePieceList range exceeds timeline");
  }
  return overlaps;
}

type SliceTask =
  | {
      tag: "SLICE";
      node: AudioPieceNode;
      ns: number;
      nlen: number;
      depth: number;
    }
  | {
      tag: "COLLECT";
      count: number;
    }
  | {
      tag: "BUILD_XFADE";
      nlen: number;
      curve: CrossfadeCurve;
      ws: number;
      totXf: number;
      rev: boolean;
    };

/** Iteratively slice `[subStart, subStart + subLen)` from `piece` (**CWE-674**). */
export function slicePieceAtDepth(
  piece: AudioPieceNode,
  subStart: number,
  subLen: number,
  initialDepth = 0,
): AudioPieceNode {
  const validPiece = validatePieceNode(piece);
  const sStart = validateNonNegSafeInt("sub_start", subStart);
  const sLen = validateNonNegSafeInt("sub_len", subLen);

  const work: SliceTask[] = [
    { tag: "SLICE", node: validPiece, ns: sStart, nlen: sLen, depth: initialDepth },
  ];
  const valStack: AudioPieceNode[] = [];
  const listStack: AudioPieceNode[][] = [];

  while (work.length > 0) {
    const task = work.pop()!;
    if (task.tag === "SLICE") {
      const { node, ns, nlen, depth } = task;
      checkXfadeDepth(depth);
      if (nlen === 0) {
        throw new InvalidParameterError("sub_len", "slice length must be >= 1");
      }
      const nend = ns + nlen;
      if (!Number.isSafeInteger(nend) || BigInt(ns) + BigInt(nlen) > U64_MAX) {
        throw new ArithmeticOverflowError("piece slice end");
      }
      const total = node.lenFrames;
      if (nend > total) {
        throw new OutOfBoundsError("piece slice exceeds piece length");
      }
      if (ns === 0 && nlen === total) {
        if (node instanceof CrossfadePiece) {
          checkXfadeDepth(depth + AudioPiece.xfadeDepth(node));
        }
        valStack.push(node);
        continue;
      }
      if (!(node instanceof CrossfadePiece)) {
        valStack.push(sliceLeaf(node, ns, nlen));
        continue;
      }

      const newWs = node.reversed
        ? node.windowStart + (node.lenFrames - nend)
        : node.windowStart + ns;
      if (!Number.isSafeInteger(newWs)) {
        throw new ArithmeticOverflowError("crossfade window start");
      }

      const nextD = depth + 1;
      checkXfadeDepth(nextD);
      const leftOv = findListOverlaps(node.left, ns, nlen);
      const rightOv = findListOverlaps(node.right, ns, nlen);

      work.push({
        tag: "BUILD_XFADE",
        nlen,
        curve: node.curve,
        ws: newWs,
        totXf: node.totalXfadeFrames,
        rev: node.reversed,
      });
      work.push({ tag: "COLLECT", count: rightOv.length });
      for (let i = rightOv.length - 1; i >= 0; i--) {
        const ov = rightOv[i];
        work.push({
          tag: "SLICE",
          node: ov.piece,
          ns: ov.localStart,
          nlen: ov.localLen,
          depth: nextD,
        });
      }
      work.push({ tag: "COLLECT", count: leftOv.length });
      for (let i = leftOv.length - 1; i >= 0; i--) {
        const ov = leftOv[i];
        work.push({
          tag: "SLICE",
          node: ov.piece,
          ns: ov.localStart,
          nlen: ov.localLen,
          depth: nextD,
        });
      }
    } else if (task.tag === "COLLECT") {
      const items: AudioPieceNode[] = new Array(task.count);
      for (let i = task.count - 1; i >= 0; i--) {
        items[i] = valStack.pop()!;
      }
      listStack.push(items);
    } else {
      const rightList = listStack.pop()!;
      const leftList = listStack.pop()!;
      valStack.push(
        new CrossfadePiece(
          leftList,
          rightList,
          task.nlen,
          task.curve,
          task.ws,
          task.totXf,
          task.rev,
        ),
      );
    }
  }

  return valStack[0];
}

/** Iteratively extract `[start, start + length)` from `pieces`. */
export function slicePieceList(
  pieces: readonly AudioPieceNode[],
  start: number,
  length: number,
): AudioPieceNode[] {
  return slicePieceListAt(pieces, start, length, 0);
}

/** Depth-bounded iterative slice across `pieces` (**CWE-674**). */
export function slicePieceListAt(
  pieces: readonly AudioPieceNode[],
  start: number,
  length: number,
  depth: number,
): AudioPieceNode[] {
  checkXfadeDepth(depth);
  const validPieces = validatePieceList(pieces);
  const s = validateNonNegSafeInt("start", start);
  const ln = validateNonNegSafeInt("len", length);
  const overlaps = findListOverlaps(validPieces, s, ln);
  const out: AudioPieceNode[] = new Array(overlaps.length);
  for (let i = 0; i < overlaps.length; i++) {
    const ov = overlaps[i];
    out[i] = slicePieceAtDepth(ov.piece, ov.localStart, ov.localLen, depth);
  }
  return out;
}

type RevTask =
  | { tag: "REV"; node: AudioPieceNode; depth: number }
  | { tag: "BUILD_REV_XF"; node: CrossfadePiece; lCnt: number; rCnt: number };

/** Iteratively return a reversed copy of `piece` (**CWE-674**). */
export function reversePieceAtDepth(
  piece: AudioPieceNode,
  initialDepth = 0,
): AudioPieceNode {
  const validPiece = validatePieceNode(piece);
  const work: RevTask[] = [{ tag: "REV", node: validPiece, depth: initialDepth }];
  const valStack: AudioPieceNode[] = [];

  while (work.length > 0) {
    const task = work.pop()!;
    if (task.tag === "REV") {
      const { node, depth } = task;
      checkXfadeDepth(depth);
      if (node instanceof SourceSpan) {
        valStack.push(
          new SourceSpan(
            node.bufferId,
            node.startFrame,
            node.lenFrames,
            !node.reversed,
            node.inverted,
            node.gain,
          ),
        );
      } else if (node instanceof SilencePiece) {
        valStack.push(node);
      } else {
        const nextD = depth + 1;
        checkXfadeDepth(nextD);
        work.push({
          tag: "BUILD_REV_XF",
          node,
          lCnt: node.left.length,
          rCnt: node.right.length,
        });
        for (let i = 0; i < node.right.length; i++) {
          work.push({ tag: "REV", node: node.right[i], depth: nextD });
        }
        for (let i = 0; i < node.left.length; i++) {
          work.push({ tag: "REV", node: node.left[i], depth: nextD });
        }
      }
    } else {
      const { node, lCnt, rCnt } = task;
      const rightRev: AudioPieceNode[] = new Array(rCnt);
      for (let i = rCnt - 1; i >= 0; i--) {
        rightRev[i] = valStack.pop()!;
      }
      const leftRev: AudioPieceNode[] = new Array(lCnt);
      for (let i = lCnt - 1; i >= 0; i--) {
        leftRev[i] = valStack.pop()!;
      }
      valStack.push(
        new CrossfadePiece(
          leftRev,
          rightRev,
          node.lenFrames,
          node.curve,
          node.windowStart,
          node.totalXfadeFrames,
          !node.reversed,
        ),
      );
    }
  }

  return valStack[0];
}

type InvTask =
  | { tag: "INV"; node: AudioPieceNode; depth: number }
  | { tag: "BUILD_INV_XF"; node: CrossfadePiece; lCnt: number; rCnt: number };

/** Iteratively return a phase-inverted copy of `piece` (**CWE-674**). */
export function invertPieceAtDepth(
  piece: AudioPieceNode,
  initialDepth = 0,
): AudioPieceNode {
  const validPiece = validatePieceNode(piece);
  const work: InvTask[] = [{ tag: "INV", node: validPiece, depth: initialDepth }];
  const valStack: AudioPieceNode[] = [];

  while (work.length > 0) {
    const task = work.pop()!;
    if (task.tag === "INV") {
      const { node, depth } = task;
      checkXfadeDepth(depth);
      if (node instanceof SourceSpan) {
        valStack.push(
          new SourceSpan(
            node.bufferId,
            node.startFrame,
            node.lenFrames,
            node.reversed,
            !node.inverted,
            node.gain,
          ),
        );
      } else if (node instanceof SilencePiece) {
        valStack.push(node);
      } else {
        const nextD = depth + 1;
        checkXfadeDepth(nextD);
        work.push({
          tag: "BUILD_INV_XF",
          node,
          lCnt: node.left.length,
          rCnt: node.right.length,
        });
        for (let i = node.right.length - 1; i >= 0; i--) {
          work.push({ tag: "INV", node: node.right[i], depth: nextD });
        }
        for (let i = node.left.length - 1; i >= 0; i--) {
          work.push({ tag: "INV", node: node.left[i], depth: nextD });
        }
      }
    } else {
      const { node, lCnt, rCnt } = task;
      const rightInv: AudioPieceNode[] = new Array(rCnt);
      for (let i = rCnt - 1; i >= 0; i--) {
        rightInv[i] = valStack.pop()!;
      }
      const leftInv: AudioPieceNode[] = new Array(lCnt);
      for (let i = lCnt - 1; i >= 0; i--) {
        leftInv[i] = valStack.pop()!;
      }
      valStack.push(
        new CrossfadePiece(
          leftInv,
          rightInv,
          node.lenFrames,
          node.curve,
          node.windowStart,
          node.totalXfadeFrames,
          node.reversed,
        ),
      );
    }
  }

  return valStack[0];
}

type ScaleTask =
  | { tag: "SCALE"; node: AudioPieceNode; depth: number }
  | { tag: "BUILD_SCALE_XF"; node: CrossfadePiece; lCnt: number; rCnt: number };

/** Iteratively multiply linear gain on all leaf `SourceSpan` nodes by `factor` (**CWE-674**). */
export function scalePieceGainAtDepth(
  piece: AudioPieceNode,
  factor: number,
  initialDepth = 0,
): AudioPieceNode {
  const validPiece = validatePieceNode(piece);
  const cleanFactor = validateGain(factor);
  const work: ScaleTask[] = [{ tag: "SCALE", node: validPiece, depth: initialDepth }];
  const valStack: AudioPieceNode[] = [];

  while (work.length > 0) {
    const task = work.pop()!;
    if (task.tag === "SCALE") {
      const { node, depth } = task;
      checkXfadeDepth(depth);
      if (node instanceof SourceSpan) {
        const scaled = node.gain * cleanFactor;
        if (!Number.isFinite(scaled) || scaled > MAX_GAIN) {
          throw new InvalidParameterError(
            "gain",
            `scaled gain ${scaled} exceeds MAX_GAIN (${MAX_GAIN})`,
          );
        }
        valStack.push(
          new SourceSpan(
            node.bufferId,
            node.startFrame,
            node.lenFrames,
            node.reversed,
            node.inverted,
            scaled,
          ),
        );
      } else if (node instanceof SilencePiece) {
        valStack.push(node);
      } else {
        const nextD = depth + 1;
        checkXfadeDepth(nextD);
        work.push({
          tag: "BUILD_SCALE_XF",
          node,
          lCnt: node.left.length,
          rCnt: node.right.length,
        });
        for (let i = node.right.length - 1; i >= 0; i--) {
          work.push({ tag: "SCALE", node: node.right[i], depth: nextD });
        }
        for (let i = node.left.length - 1; i >= 0; i--) {
          work.push({ tag: "SCALE", node: node.left[i], depth: nextD });
        }
      }
    } else {
      const { node, lCnt, rCnt } = task;
      const rightScaled: AudioPieceNode[] = new Array(rCnt);
      for (let i = rCnt - 1; i >= 0; i--) {
        rightScaled[i] = valStack.pop()!;
      }
      const leftScaled: AudioPieceNode[] = new Array(lCnt);
      for (let i = lCnt - 1; i >= 0; i--) {
        leftScaled[i] = valStack.pop()!;
      }
      valStack.push(
        new CrossfadePiece(
          leftScaled,
          rightScaled,
          node.lenFrames,
          node.curve,
          node.windowStart,
          node.totalXfadeFrames,
          node.reversed,
        ),
      );
    }
  }

  return valStack[0];
}

/** Reverse playback order of `pieces` iteratively. */
export function reversePieceList(pieces: readonly AudioPieceNode[]): AudioPieceNode[] {
  const validPieces = validatePieceList(pieces);
  const out: AudioPieceNode[] = new Array(validPieces.length);
  for (let i = 0; i < validPieces.length; i++) {
    out[i] = reversePieceAtDepth(validPieces[validPieces.length - 1 - i], 0);
  }
  return out;
}

/** Phase-invert every piece in `pieces` iteratively. */
export function invertPieceList(pieces: readonly AudioPieceNode[]): AudioPieceNode[] {
  const validPieces = validatePieceList(pieces);
  const out: AudioPieceNode[] = new Array(validPieces.length);
  for (let i = 0; i < validPieces.length; i++) {
    out[i] = invertPieceAtDepth(validPieces[i], 0);
  }
  return out;
}

/** Scale linear gain across every piece in `pieces` iteratively. */
export function scalePieceListGain(
  pieces: readonly AudioPieceNode[],
  factor: number,
): AudioPieceNode[] {
  const cleanFactor = validateGain(factor);
  const validPieces = validatePieceList(pieces);
  const out: AudioPieceNode[] = new Array(validPieces.length);
  for (let i = 0; i < validPieces.length; i++) {
    out[i] = scalePieceGainAtDepth(validPieces[i], cleanFactor, 0);
  }
  return out;
}

function tryMergeSourceSpans(prev: SourceSpan, nxt: SourceSpan): SourceSpan | null {
  if (
    !prev.bufferId.equals(nxt.bufferId) ||
    prev.reversed !== nxt.reversed ||
    prev.inverted !== nxt.inverted ||
    !floatBitsEqual(prev.gain, nxt.gain)
  ) {
    return null;
  }
  const combinedLen = prev.lenFrames + nxt.lenFrames;
  if (!Number.isSafeInteger(combinedLen) || BigInt(prev.lenFrames) + BigInt(nxt.lenFrames) > U64_MAX) {
    return null;
  }
  if (!prev.reversed) {
    if (prev.startFrame + prev.lenFrames === nxt.startFrame) {
      return new SourceSpan(
        prev.bufferId,
        prev.startFrame,
        combinedLen,
        false,
        prev.inverted,
        prev.gain,
      );
    }
  } else if (nxt.startFrame + nxt.lenFrames === prev.startFrame) {
    return new SourceSpan(
      prev.bufferId,
      nxt.startFrame,
      combinedLen,
      true,
      prev.inverted,
      prev.gain,
    );
  }
  return null;
}

/** Coalesce adjacent compatible `SourceSpan` and `SilencePiece` nodes. */
export function coalescePieces(pieces: readonly AudioPieceNode[]): AudioPieceNode[] {
  const validPieces = validatePieceList(pieces);
  const out: AudioPieceNode[] = [];
  for (let i = 0; i < validPieces.length; i++) {
    const piece = validPieces[i];
    if (piece.lenFrames === 0) {
      continue;
    }
    if (out.length > 0) {
      const last = out[out.length - 1];
      if (last instanceof SilencePiece && piece instanceof SilencePiece) {
        const combined = last.lenFrames + piece.lenFrames;
        if (combined <= MAX_TOTAL_FRAMES) {
          out[out.length - 1] = new SilencePiece(combined);
          continue;
        }
      } else if (last instanceof SourceSpan && piece instanceof SourceSpan) {
        const merged = tryMergeSourceSpans(last, piece);
        if (merged !== null) {
          out[out.length - 1] = merged;
          continue;
        }
      }
    }
    out.push(piece);
  }
  return out;
}

/** Count total frames across `pieces` with overflow and `MAX_TOTAL_FRAMES` checking. */
export function sumPieceFrames(pieces: readonly AudioPieceNode[]): number {
  const validPieces = validatePieceList(pieces);
  let total = 0;
  let totalU64 = 0n;
  for (let i = 0; i < validPieces.length; i++) {
    const ln = validPieces[i].lenFrames;
    totalU64 += BigInt(ln);
    if (totalU64 > U64_MAX) {
      throw new ArithmeticOverflowError("total timeline frames");
    }
    total += ln;
    if (total > MAX_TOTAL_FRAMES) {
      throw new LimitExceededError("MAX_TOTAL_FRAMES", total, MAX_TOTAL_FRAMES);
    }
  }
  return total;
}

/** Count all piece nodes (including nested crossfade children) `<= MAX_PIECES`. */
export function validatePieceListBudget(pieces: readonly AudioPieceNode[]): number {
  const validPieces = validatePieceList(pieces);
  let total = 0n;
  for (let i = 0; i < validPieces.length; i++) {
    const sub = AudioPiece.nodeCount(validPieces[i]);
    const res = validatePieceBudgetU64(total, BigInt(sub));
    total = res.pieces;
  }
  return Number(total);
}

/**
 * Non-destructive clipboard payload produced by `AudioDocument.copy` or `cut`.
 */
export class AudioClipboard {
  readonly #sampleRateHz: number;
  readonly #channelCount: number;
  readonly #lenFrames: number;
  readonly #pieces: readonly AudioPieceNode[];

  constructor(
    sampleRateHz: number,
    channelCount: number,
    lenFrames: number,
    pieces: readonly AudioPieceNode[],
  ) {
    const sr = validateSampleRate(sampleRateHz);
    const ch = validateChannelCount(channelCount);
    const ln = validateSafeIntRange("len_frames", lenFrames, 1, MAX_TOTAL_FRAMES);
    const validPieces = validatePieceList(pieces, "pieces");
    if (sumPieceFrames(validPieces) !== ln) {
      throw new InvalidParameterError(
        "clipboard",
        "clipboard piece lengths do not sum to len_frames",
      );
    }
    validatePieceListBudget(validPieces);

    this.#sampleRateHz = sr;
    this.#channelCount = ch;
    this.#lenFrames = ln;
    this.#pieces = Object.freeze(validPieces);
    Object.freeze(this);
  }

  /** Return clipboard sample rate in Hertz. */
  sampleRateHz(): number {
    return this.#sampleRateHz;
  }

  /** Return clipboard channel count. */
  channelCount(): number {
    return this.#channelCount;
  }

  /** Return total frame count in this clipboard payload. */
  lenFrames(): number {
    return this.#lenFrames;
  }

  /** Return a defensive shallow copy of the clipboard piece list. */
  pieces(): AudioPieceNode[] {
    return [...this.#pieces];
  }
}
