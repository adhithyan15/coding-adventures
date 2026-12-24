import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { checkProperty, SplitMix64 } from "@coding-adventures/test-bootstrap";
import {
  AudioDocument,
  AudioSource,
  CrossfadeCurve,
  FadeKind,
  MAX_SNAP_WINDOW,
  MAX_TOTAL_FRAMES,
  MAX_UNDO_DEPTH,
  MAX_XFADE_FRAMES,
  coalescePieces,
  cutLengthAfter,
  pasteLengthAfter,
  snapWindowBounds,
  splitPieceBounds,
  sumPieceFrames,
  validatePieceBudgetU64,
  validateRangeU64,
  validateUndoDepthU64,
  validateXfadeU64,
} from "../src/index.js";

describe("AUD01 Property-Based Tests (SplitMix64)", () => {
  it("PBT: validateRangeU64 and cutLengthAfter match exact Warrant v1 models", () => {
    const verdict = checkProperty(
      0x4155_4430_315f_5241n,
      { numTests: 500 },
      (rng) => {
        const total = BigInt(1 + rng.bounded(1_000_000));
        const start = BigInt(rng.bounded(1_200_000));
        const len = BigInt(rng.bounded(500_000));
        return { total, start, len };
      },
      ({ total, start, len }) => {
        if (len === 0n || start + len > total) {
          let threw = false;
          try {
            validateRangeU64(start, len, total);
          } catch {
            threw = true;
          }
          return threw;
        }
        const [s, e] = validateRangeU64(start, len, total);
        const cut = cutLengthAfter(total, start, len);
        return s === start && e === start + len && cut.frames === total - len;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: validateXfadeU64, validatePieceBudgetU64, validateUndoDepthU64 invariants hold", () => {
    const verdict = checkProperty(
      0x4155_4430_315f_5846n,
      { numTests: 500 },
      (rng) => {
        const xfade = BigInt(1 + rng.bounded(MAX_XFADE_FRAMES));
        const curPieces = BigInt(rng.bounded(65_537));
        const deltaPieces = BigInt(rng.bounded(64));
        const depth = BigInt(rng.bounded(MAX_UNDO_DEPTH + 1));
        return { xfade, curPieces, deltaPieces, depth };
      },
      ({ xfade, curPieces, deltaPieces, depth }) => {
        const xf = validateXfadeU64(xfade);
        if (xf.frames !== xfade) return false;

        if (curPieces + deltaPieces <= 65_536n) {
          const pc = validatePieceBudgetU64(curPieces, deltaPieces);
          if (pc.pieces !== curPieces + deltaPieces) return false;
        } else {
          let threw = false;
          try {
            validatePieceBudgetU64(curPieces, deltaPieces);
          } catch {
            threw = true;
          }
          if (!threw) return false;
        }

        const step = validateUndoDepthU64(depth);
        if (depth === BigInt(MAX_UNDO_DEPTH)) {
          return step.depthAfter === BigInt(MAX_UNDO_DEPTH) && step.evicted === 1n;
        }
        return step.depthAfter === depth + 1n && step.evicted === 0n;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: splitPieceBounds, pasteLengthAfter, and snapWindowBounds match Warrant v1 models", () => {
    const verdict = checkProperty(
      0x4155_4430_315f_5350n,
      { numTests: 500 },
      (rng) => {
        const pStart = BigInt(rng.bounded(10_000));
        const pLen = BigInt(2 + rng.bounded(10_000));
        const splitOffset = 1n + BigInt(rng.bounded(Number(pLen - 1n)));
        const total = BigInt(1 + rng.bounded(1_000_000));
        const at = BigInt(rng.bounded(Number(total) + 1));
        const clipLen = BigInt(1 + rng.bounded(100_000));
        const frame = BigInt(rng.bounded(Number(total)));
        const win = BigInt(rng.bounded(MAX_SNAP_WINDOW + 1));
        return { pStart, pLen, splitOffset, total, at, clipLen, frame, win };
      },
      ({ pStart, pLen, splitOffset, total, at, clipLen, frame, win }) => {
        const [left, right] = splitPieceBounds(pStart, pLen, pStart + splitOffset);
        if (left !== splitOffset || left + right !== pLen) return false;

        const pasted = pasteLengthAfter(total, at, clipLen);
        if (pasted.frames !== total + clipLen || pasted.frames > BigInt(MAX_TOTAL_FRAMES)) {
          return false;
        }

        const [lo, hi] = snapWindowBounds(frame, win, total);
        return lo <= frame && frame <= hi && hi < total;
      },
    );
    assert.equal(verdict.status, "pass");
  });

  it("PBT: random non-destructive edit sequences preserve frame invariants and involutions", () => {
    const verdict = checkProperty(
      0x4155_4430_315f_4544n,
      { numTests: 100 },
      (rng) => {
        const n = 32 + rng.bounded(64);
        const samples = new Float64Array(n);
        for (let i = 0; i < n; i++) {
          samples[i] = ((rng.bounded(2001) - 1000) / 1000.0);
        }
        const ops: Array<{ kind: number; a: number; b: number }> = [];
        for (let k = 0; k < 12; k++) {
          ops.push({
            kind: rng.bounded(6),
            a: rng.bounded(1000),
            b: rng.bounded(1000),
          });
        }
        return { samples, ops };
      },
      ({ samples, ops }) => {
        const doc = AudioDocument.fromSource(new AudioSource(48_000, [samples]));
        for (const op of ops) {
          const tot = doc.totalFrames();
          if (tot < 4) break;
          const s = op.a % (tot - 1);
          const ln = 1 + (op.b % (tot - s));
          if (op.kind === 0 && tot >= 2) {
            const at = 1 + (op.a % (tot - 1));
            doc.split(at);
          } else if (op.kind === 1) {
            const before = doc.renderRange(0, tot)[0];
            doc.reverse(s, ln);
            doc.reverse(s, ln);
            const after = doc.renderRange(0, tot)[0];
            for (let i = 0; i < tot; i++) {
              if (!Object.is(before[i], after[i])) return false;
            }
          } else if (op.kind === 2) {
            const before = doc.renderRange(0, tot)[0];
            doc.invert(s, ln);
            doc.invert(s, ln);
            const after = doc.renderRange(0, tot)[0];
            for (let i = 0; i < tot; i++) {
              if (!Object.is(before[i], after[i])) return false;
            }
          } else if (op.kind === 3) {
            doc.silence(s, ln);
          } else if (op.kind === 4) {
            doc.applyFade(s, ln, FadeKind.FadeIn, CrossfadeCurve.EqualPower);
          } else if (op.kind === 5 && doc.undoDepth() > 0) {
            doc.undo();
            if (doc.redoDepth() > 0) doc.redo();
          }
          if (sumPieceFrames(doc.pieces()) !== doc.totalFrames()) {
            return false;
          }
          if (doc.undoDepth() > MAX_UNDO_DEPTH) {
            return false;
          }
        }
        const coalesced = coalescePieces(doc.pieces());
        return sumPieceFrames(coalesced) === doc.totalFrames();
      },
    );
    assert.equal(verdict.status, "pass");

    // Verify deterministic SplitMix64 usage directly
    const rng = new SplitMix64(12345n);
    assert.equal(typeof rng.nextU64(), "bigint");
  });
});
