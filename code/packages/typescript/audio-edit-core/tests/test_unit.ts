import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  ArithmeticOverflowError,
  AudioClipboard,
  AudioDocument,
  AudioPiece,
  AudioSource,
  BufferId,
  CompRegion,
  CrossfadeCurve,
  CrossfadePiece,
  EditCommand,
  EmptyRedoStackError,
  EmptyUndoStackError,
  FadeKind,
  InvalidParameterError,
  LimitExceededError,
  MAX_TOTAL_FRAMES,
  MAX_UNDO_DEPTH,
  MAX_XFADE_FRAMES,
  NotFoundError,
  OutOfBoundsError,
  PcmExportError,
  RENDER_CHUNK_FRAMES,
  SilencePiece,
  SourceSpan,
  UndoRedoCommandStack,
  WorkBudget,
  coalescePieces,
  crossfadeGainsAt,
  cutLengthAfter,
  encodeWavBytes,
  invertPieceList,
  pasteLengthAfter,
  renderRangeFromPieces,
  reversePieceList,
  scalePieceListGain,
  slicePieceList,
  snapWindowBounds,
  splitPieceBounds,
  sumPieceFrames,
  validatePieceBudgetU64,
  validatePieceListBudget,
  validateRangeU64,
  validateUndoDepthU64,
  validateWavExportLimits,
  validateXfadeU64,
} from "../src/index.js";

function rampSource(sr: number, frames: number, channels = 2): AudioSource {
  const chs: Float64Array[] = [];
  for (let c = 0; c < channels; c++) {
    const arr = new Float64Array(frames);
    for (let i = 0; i < frames; i++) {
      const v = -0.8 + (1.6 * i) / Math.max(1, frames - 1);
      arr[i] = c % 2 === 0 ? v : -v;
    }
    chs.push(arr);
  }
  return new AudioSource(sr, chs);
}

function sineSource(
  sr: number,
  frames: number,
  freqHz: number,
  amp = 0.5,
  channels = 1,
): AudioSource {
  const chs: Float64Array[] = [];
  for (let c = 0; c < channels; c++) {
    const arr = new Float64Array(frames);
    for (let i = 0; i < frames; i++) {
      arr[i] = amp * Math.sin((2.0 * Math.PI * freqHz * i) / sr);
    }
    chs.push(arr);
  }
  return new AudioSource(sr, chs);
}

describe("AUD01 Warrant v1 Examples & Core Unit Tests", () => {
  it("satisfies all Warrant v1 known examples", () => {
    assert.deepEqual(validateRangeU64(100n, 250n, 1000n), [100n, 350n]);
    assert.throws(() => validateRangeU64(100n, 0n, 1000n), InvalidParameterError);
    assert.throws(
      () => validateRangeU64(18446744073709551615n, 1n, 1000n),
      ArithmeticOverflowError,
    );
    assert.throws(() => validateRangeU64(900n, 101n, 1000n), OutOfBoundsError);
    assert.throws(() => validateRangeU64(0n, 1n, 268435457n), LimitExceededError);

    assert.deepEqual(validateXfadeU64(4800n), { frames: 4800n });
    assert.throws(() => validateXfadeU64(0n), InvalidParameterError);
    assert.throws(() => validateXfadeU64(1048577n), LimitExceededError);

    assert.deepEqual(validatePieceBudgetU64(100n, 3n), { pieces: 103n });
    assert.deepEqual(validatePieceBudgetU64(65535n, 1n), { pieces: 65536n });
    assert.throws(() => validatePieceBudgetU64(65536n, 1n), LimitExceededError);
    assert.throws(
      () => validatePieceBudgetU64(18446744073709551615n, 1n),
      ArithmeticOverflowError,
    );

    assert.deepEqual(validateUndoDepthU64(0n), { depthAfter: 1n, evicted: 0n });
    assert.deepEqual(validateUndoDepthU64(256n), { depthAfter: 256n, evicted: 1n });
    assert.throws(() => validateUndoDepthU64(257n), LimitExceededError);

    assert.deepEqual(splitPieceBounds(100n, 500n, 250n), [150n, 350n]);
    assert.throws(() => splitPieceBounds(100n, 500n, 100n), InvalidParameterError);
    assert.throws(() => splitPieceBounds(100n, 500n, 600n), InvalidParameterError);
    assert.throws(
      () => splitPieceBounds(18446744073709551610n, 10n, 18446744073709551612n),
      ArithmeticOverflowError,
    );

    assert.deepEqual(cutLengthAfter(1000n, 200n, 300n), { frames: 700n });
    assert.deepEqual(cutLengthAfter(1000n, 0n, 1000n), { frames: 0n });
    assert.throws(() => cutLengthAfter(1000n, 800n, 201n), OutOfBoundsError);

    assert.deepEqual(pasteLengthAfter(1000n, 500n, 250n), { frames: 1250n });
    assert.deepEqual(pasteLengthAfter(1000n, 1000n, 250n), { frames: 1250n });
    assert.throws(() => pasteLengthAfter(1000n, 1001n, 250n), OutOfBoundsError);
    assert.throws(() => pasteLengthAfter(268435456n, 0n, 1n), LimitExceededError);

    assert.deepEqual(snapWindowBounds(500n, 64n, 1000n), [436n, 564n]);
    assert.deepEqual(snapWindowBounds(10n, 64n, 50n), [0n, 49n]);
    assert.throws(() => snapWindowBounds(0n, 64n, 0n), OutOfBoundsError);
    assert.throws(() => snapWindowBounds(10n, 16385n, 1000n), LimitExceededError);
  });

  it("validates BufferId and AudioSource immutability and accessors", () => {
    const id0 = new BufferId(0);
    const id0b = new BufferId(0);
    const id1 = new BufferId(1);
    assert.equal(id0.asU32(), 0);
    assert.equal(id0.raw, 0);
    assert.equal(id0.equals(id0b), true);
    assert.equal(id0.equals(id1), false);
    assert.equal(id0.equals("0"), false);
    assert.equal(id0.toString(), "BufferId(0)");

    const rawCh = new Float64Array([0.1, -0.2, 0.3]);
    const src = new AudioSource(48_000, [rawCh]);
    rawCh[0] = 0.99; // Mutating caller array must not affect AudioSource.
    assert.equal(src.sampleAt(0, 0), 0.1);
    assert.equal(src.sampleRateHz(), 48_000);
    assert.equal(src.channelCount(), 1);
    assert.equal(src.lenFrames(), 3);

    const chCopy = src.channel(0);
    chCopy[1] = 0.77; // Mutating returned copy must not affect AudioSource.
    assert.equal(src.sampleAt(0, 1), -0.2);

    const allCopy = src.channels();
    allCopy[0][2] = -0.88;
    assert.equal(src.sampleAt(0, 2), 0.3);

    const src2 = AudioSource.fromArrays(48_000, [[0.1, -0.2, 0.3]]);
    assert.equal(src.equals(src2), true);
    assert.equal(src.equals(AudioSource.fromArrays(44_100, [[0.1, -0.2, 0.3]])), false);
    assert.equal(src.equals(AudioSource.fromArrays(48_000, [[0.1, -0.2, 0.4]])), false);
    assert.equal(src.equals({}), false);
    assert.ok(src.toString().includes("sampleRateHz=48000"));
  });

  it("supports cut, copy, paste, rippleDelete, rippleInsert, split, trim, undo/redo", () => {
    const src = rampSource(48_000, 100, 2);
    const orig = src.channels();
    const doc = AudioDocument.fromSource(src);
    assert.equal(doc.totalFrames(), 100);
    assert.equal(doc.pieceCount(), 1);
    assert.equal(doc.nodeCount(), 1);
    assert.equal(doc.bufferCount(), 1);
    assert.equal(doc.sampleRateHz(), 48_000);
    assert.equal(doc.channelCount(), 2);

    doc.split(40);
    assert.equal(doc.pieceCount(), 2);
    assert.equal(doc.totalFrames(), 100);
    assert.deepEqual(doc.undoHistory(), ["split"]);

    const clip = doc.copy(10, 20);
    assert.equal(clip.lenFrames(), 20);
    assert.equal(clip.sampleRateHz(), 48_000);
    assert.equal(clip.channelCount(), 2);
    assert.equal(clip.pieces().length, 1);

    const cutClip = doc.cut(20, 30);
    assert.equal(cutClip.lenFrames(), 30);
    assert.equal(doc.totalFrames(), 70);

    doc.paste(10, clip);
    assert.equal(doc.totalFrames(), 90);

    doc.rippleInsert(0, clip);
    assert.equal(doc.totalFrames(), 110);
    doc.rippleDelete(0, 20);
    assert.equal(doc.totalFrames(), 90);

    doc.trim(5, 50);
    assert.equal(doc.totalFrames(), 50);

    // Undo back to initial state
    for (let i = 0; i < 6; i++) {
      doc.undo();
    }
    assert.equal(doc.totalFrames(), 100);
    assert.equal(doc.pieceCount(), 1);
    assert.equal(doc.undoDepth(), 0);
    assert.equal(doc.redoDepth(), 6);
    assert.throws(() => doc.undo(), EmptyUndoStackError);

    // Redo forward, then silence clears redo stack
    doc.redo();
    doc.redo();
    assert.equal(doc.totalFrames(), 70);
    assert.equal(doc.redoHistory().length, 4);

    doc.silence(0, 10);
    assert.equal(doc.redoDepth(), 0);
    assert.throws(() => doc.redo(), EmptyRedoStackError);

    const renderedSilence = doc.renderRange(0, 10);
    for (let i = 0; i < 10; i++) {
      assert.equal(renderedSilence[0][i], 0.0);
      assert.equal(renderedSilence[1][i], 0.0);
    }

    // Backing source untouched
    const stored = doc.getSource(new BufferId(0));
    assert.ok(stored !== undefined);
    assert.deepEqual(stored.channels(), orig);
    assert.equal(doc.getSource(new BufferId(99)), undefined);
  });

  it("supports reverse, invert, fades, crossfadeJoin, and WAV export", () => {
    const s1 = AudioSource.fromArrays(48_000, [[0.2, 0.4, 0.6, 0.8]]);
    const s2 = AudioSource.fromArrays(48_000, [[-0.8, -0.6, -0.4, -0.2]]);
    const doc = AudioDocument.fromSource(s1);
    const id2 = doc.appendSource(s2);
    assert.equal(id2.asU32(), 1);
    assert.equal(doc.totalFrames(), 8);

    doc.invert(0, 4);
    assert.deepEqual(Array.from(doc.renderRange(0, 4)[0]), [-0.2, -0.4, -0.6, -0.8]);

    doc.reverse(0, 4);
    assert.deepEqual(Array.from(doc.renderRange(0, 4)[0]), [-0.8, -0.6, -0.4, -0.2]);

    doc.applyFade(0, 4, FadeKind.FadeIn, CrossfadeCurve.Linear);
    const rFade = doc.renderRange(0, 4)[0];
    assert.equal(rFade[0], 0.0);
    assert.ok(Math.abs(rFade[3] - -0.2) < 1e-12);

    doc.applyFade(4, 4, FadeKind.FadeOut, CrossfadeCurve.SCurve);
    const rOut = doc.renderRange(4, 4)[0];
    assert.equal(rOut[3], 0.0);

    // Single-frame fade uses t = 0.5
    const [lg, rg] = crossfadeGainsAt(CrossfadeCurve.EqualPower, 0, 1);
    assert.ok(Math.abs(lg - Math.SQRT1_2) < 1e-12);
    assert.ok(Math.abs(rg - Math.SQRT1_2) < 1e-12);

    doc.crossfadeJoin(4, 2, CrossfadeCurve.EqualPower);
    assert.equal(doc.totalFrames(), 6);

    const wav = doc.exportWavBytes(0, 6);
    assert.equal(wav.length, 44 + 6 * 2);
    assert.equal(String.fromCharCode(wav[0], wav[1], wav[2], wav[3]), "RIFF");
    assert.equal(String.fromCharCode(wav[8], wav[9], wav[10], wav[11]), "WAVE");
  });

  it("supports slip, rollEdit, slide, compTakes, and insertBufferSpan", () => {
    const s1 = AudioSource.fromArrays(48_000, [
      [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9],
    ]);
    const s2 = AudioSource.fromArrays(48_000, [
      [0.9, 0.8, 0.7, 0.6, 0.5, 0.4, 0.3, 0.2, 0.1, 0.0],
    ]);

    const doc = AudioDocument.create(48_000, 1);
    const b0 = doc.addSource(s1);
    const b1 = doc.addSource(s2);
    doc.insertBufferSpan(0, b0, 2, 4, 1.0); // [0.2, 0.3, 0.4, 0.5]
    doc.insertBufferSpan(4, b1, 2, 4, 1.0); // [0.7, 0.6, 0.5, 0.4]
    assert.equal(doc.totalFrames(), 8);

    // Slip left region +1 frame -> [0.3, 0.4, 0.5, 0.6]
    doc.slip(0, 4, 1);
    assert.ok(Math.abs(doc.renderRange(0, 1)[0][0] - 0.3) < 1e-12);
    // Slip zero delta is a no-op
    doc.slip(0, 4, 0);

    // Roll edit boundary at 4 by +1 and -1
    doc.rollEdit(4, 1);
    assert.equal(doc.totalFrames(), 8);
    assert.ok(Math.abs(doc.renderRange(4, 1)[0][0] - 0.7) < 1e-12);
    doc.rollEdit(5, -1);
    assert.equal(doc.totalFrames(), 8);
    doc.rollEdit(4, 0);

    // Slide middle span [2, 4) right by +1 and left by -1
    doc.split(2);
    doc.slide(2, 2, 1);
    assert.equal(doc.totalFrames(), 8);
    doc.slide(3, 2, -1);
    assert.equal(doc.totalFrames(), 8);
    doc.slide(2, 2, 0);

    // Comp takes with crossfade: two 5-frame takes overlapping by 2 frames -> 5 + 5 - 2 = 8 frames
    const comped = AudioDocument.compTakes(
      48_000,
      1,
      [s1, s2],
      [new CompRegion(b0, 0, 5, 1.0), new CompRegion(b1, 0, 5, 0.5)],
      { crossfadeFrames: 2, curve: CrossfadeCurve.Linear },
    );
    assert.equal(comped.totalFrames(), 8);
    assert.equal(comped.pieceCount(), 3);
    const compRendered = comped.renderRange(0, 8);
    assert.equal(compRendered[0].length, 8);

    // Comp takes without crossfade
    const compPlain = AudioDocument.compTakes(
      48_000,
      1,
      [s1, s2],
      [new CompRegion(b0, 0, 4, 1.0), new CompRegion(b1, 4, 4, 1.0)],
    );
    assert.equal(compPlain.totalFrames(), 8);
  });

  it("supports reversed rollEdit/slide, silence extension, and crossfade/silence slip & paste", () => {
    const s1 = AudioSource.fromArrays(48_000, [[0.1, 0.2, 0.3, 0.4, 0.5, 0.6]]);
    const s2 = AudioSource.fromArrays(48_000, [[0.6, 0.5, 0.4, 0.3, 0.2, 0.1]]);
    const doc = AudioDocument.create(48_000, 1);
    const b0 = doc.addSource(s1);
    const b1 = doc.addSource(s2);
    doc.insertBufferSpan(0, b0, 1, 3, 1.0); // [0.2, 0.3, 0.4]
    doc.insertBufferSpan(3, b1, 1, 3, 1.0); // [0.5, 0.4, 0.3]
    doc.reverse(0, 6); // [b1 rev (start=1,len=3), b0 rev (start=1,len=3)]
    doc.rollEdit(3, 1);
    assert.equal(doc.totalFrames(), 6);
    doc.rollEdit(4, -1);
    assert.equal(doc.totalFrames(), 6);

    // Slide reversed pieces right and left
    doc.split(2);
    doc.slide(2, 2, 1);
    assert.equal(doc.totalFrames(), 6);
    doc.slide(3, 2, -1);
    assert.equal(doc.totalFrames(), 6);

    // Silence pieces at boundary extend cleanly in rollEdit and slide
    doc.silence(0, 3);
    doc.rollEdit(3, 1);
    assert.equal(doc.renderRange(3, 1)[0][0], 0.0);
    doc.silence(4, 2);
    doc.rollEdit(4, -1);
    assert.equal(doc.renderRange(3, 1)[0][0], 0.0);
    doc.slide(1, 2, 1);
    doc.slide(2, 2, -1);

    // Slip & copy/paste with CrossfadePiece and SilencePiece
    const doc2 = AudioDocument.fromSource(s1);
    doc2.applyFade(0, 4, FadeKind.FadeIn, CrossfadeCurve.EqualPower);
    doc2.silence(4, 2);
    doc2.slip(0, 6, 0);
    // Slipping across crossfade + silence with offset inside backing headroom
    const doc3 = AudioDocument.create(48_000, 1);
    const sb = doc3.addSource(s1);
    doc3.insertBufferSpan(0, sb, 1, 4, 1.0);
    doc3.applyFade(0, 2, FadeKind.FadeIn, CrossfadeCurve.Linear);
    doc3.silence(2, 2);
    doc3.slip(0, 4, 1);
    const clipWithXfAndSil = doc3.copy(0, 4);
    doc3.paste(4, clipWithXfAndSil);
    assert.equal(doc3.totalFrames(), 8);
  });

  it("performs ITU-R BS.1770-4 LUFS metering, peak measurement, and normalization", () => {
    // Long multi-block signal (>= 400ms @ 8000 Hz = 3200 frames -> test 8000 frames)
    const sr = 8_000;
    const tone = sineSource(sr, 8_000, 1_000, 0.25, 2);
    const doc = AudioDocument.fromSource(tone);

    const peakBefore = doc.measurePeak();
    assert.ok(Math.abs(peakBefore - 0.25) < 0.02);

    const lufsBefore = doc.measureLufs();
    assert.ok(lufsBefore > -25.0 && lufsBefore < -5.0);

    const gainPeak = doc.peakNormalize(0, 8_000, -1.0);
    assert.ok(gainPeak > 1.0);
    const peakAfter = doc.measurePeak();
    const expectedPeak = Math.pow(10.0, -1.0 / 20.0);
    assert.ok(Math.abs(peakAfter - expectedPeak) < 1e-6);

    // Loudness normalize to -14 LUFS
    const gainLufs = doc.loudnessNormalize(0, 8_000, -14.0);
    assert.ok(gainLufs > 0.0);
    const lufsAfter = doc.measureLufs();
    assert.ok(Math.abs(lufsAfter - -14.0) < 0.1);

    // Short signal (< 400ms) and pure silence return valid LUFS
    const shortTone = sineSource(48_000, 200, 1_000, 0.5, 5); // tests 5ch surround weighting
    const shortDoc = AudioDocument.fromSource(shortTone);
    const shortLufs = shortDoc.measureLufs();
    assert.ok(Number.isFinite(shortLufs) && shortLufs > -40.0);

    shortDoc.silence(0, 200);
    assert.equal(shortDoc.measureLufs(), -120.0);

    const longSilentDoc = AudioDocument.fromSource(
      new AudioSource(sr, [new Float64Array(8_000)]),
    );
    assert.equal(longSilentDoc.measureLufs(), -120.0);
  });

  it("snaps to zero crossings deterministically with tie breaking and fallback", () => {
    const src = AudioSource.fromArrays(48_000, [
      [0.5, 0.5, 0.5, -0.5, -0.5, -0.5, -0.5, 0.0, 0.4],
    ]);
    const doc = AudioDocument.fromSource(src);
    assert.equal(doc.snapToZeroCrossing(4, 4), 3);
    assert.equal(doc.snapToZeroCrossing(6, 4), 7);
    // Lookbehind detects sign change right at lo=3 when searching from 4 with window=1
    assert.equal(doc.snapToZeroCrossing(4, 1), 3);

    // Symmetric tie breaks to smaller frame index
    const sym = AudioSource.fromArrays(48_000, [[0.5, 0.0, 0.5, 0.5, 0.5, 0.0, 0.5]]);
    const symDoc = AudioDocument.fromSource(sym);
    assert.equal(symDoc.snapToZeroCrossing(3, 4), 1);

    // No zero crossing fallback selects minimum |sample|
    const dc = AudioSource.fromArrays(48_000, [[0.8, 0.3, 0.2, 0.6]]);
    const dcDoc = AudioDocument.fromSource(dc);
    assert.equal(dcDoc.snapToZeroCrossing(1, 4), 2);
  });

  it("evicts oldest undo entries in O(1) beyond MAX_UNDO_DEPTH and supports UndoRedoCommandStack", () => {
    const src = rampSource(48_000, 16, 1);
    const doc = AudioDocument.fromSource(src);
    for (let i = 0; i < MAX_UNDO_DEPTH + 10; i++) {
      doc.invert(0, 16);
    }
    assert.equal(doc.undoDepth(), MAX_UNDO_DEPTH);

    const stack = new UndoRedoCommandStack();
    assert.equal(stack.canUndo(), false);
    assert.equal(stack.canRedo(), false);
    assert.throws(() => stack.popUndo(), EmptyUndoStackError);
    assert.throws(() => stack.popRedo(), EmptyRedoStackError);

    const p0 = [new SilencePiece(4)];
    const p1 = [new SilencePiece(8)];
    for (let i = 0; i < MAX_UNDO_DEPTH + 5; i++) {
      stack.push(new EditCommand(`cmd_${i}`, p0, 4, p1, 8));
    }
    assert.equal(stack.undoDepth(), MAX_UNDO_DEPTH);
    assert.equal(stack.canUndo(), true);
    assert.equal(stack.undoNames()[0], "cmd_5");

    const undone = stack.popUndo();
    assert.equal(undone.name, `cmd_${MAX_UNDO_DEPTH + 4}`);
    assert.equal(stack.redoDepth(), 1);
    assert.equal(stack.canRedo(), true);
    assert.deepEqual(stack.redoNames(), [undone.name]);

    const redone = stack.popRedo();
    assert.equal(redone.name, undone.name);
    assert.equal(stack.redoDepth(), 0);
  });

  it("renders multi-chunk crossfades without scratch bleed and validates piece helpers", () => {
    const n = RENDER_CHUNK_FRAMES + 500;
    const a = new Float64Array(n).fill(0.5);
    const b = new Float64Array(n).fill(0.25);
    const sA = new AudioSource(48_000, [a]);
    const sB = new AudioSource(48_000, [b]);
    const doc = AudioDocument.fromSource(sA);
    doc.appendSource(sB);
    doc.crossfadeJoin(n, n, CrossfadeCurve.Linear);
    assert.equal(doc.totalFrames(), n);

    const rendered = doc.renderRange(0, n);
    assert.equal(rendered[0].length, n);
    assert.ok(Math.abs(rendered[0][0] - 0.5) < 1e-12);
    assert.ok(Math.abs(rendered[0][n - 1] - 0.25) < 1e-12);
    // Verify frame right at chunk boundary 4096 has exact linear interpolation
    const tBoundary = 4096 / (n - 1);
    const expectedBoundary = (1 - tBoundary) * 0.5 + tBoundary * 0.25;
    assert.ok(Math.abs(rendered[0][4096] - expectedBoundary) < 1e-12);

    // Piece helpers
    const span = new SourceSpan(new BufferId(0), 0, 10, false, false, 1.0);
    assert.equal(span.pieceLen(), 10);
    assert.equal(AudioPiece.source(span), span);
    assert.equal(AudioPiece.silence(5).pieceLen(), 5);
    assert.equal(AudioPiece.lenFrames(span), 10);
    assert.equal(AudioPiece.nodeCount(span), 1);
    assert.equal(AudioPiece.xfadeDepth(span), 0);

    const sliced = AudioPiece.slice(span, 2, 4) as SourceSpan;
    assert.equal(sliced.startFrame, 2);
    assert.equal(sliced.lenFrames, 4);

    const rev = AudioPiece.reversed(sliced) as SourceSpan;
    assert.equal(rev.reversed, true);
    const revSliced = AudioPiece.slice(rev, 1, 2) as SourceSpan;
    assert.equal(revSliced.startFrame, 3);

    const inv = AudioPiece.inverted(span) as SourceSpan;
    assert.equal(inv.inverted, true);

    const scaled = AudioPiece.scaleGain(span, 2.0) as SourceSpan;
    assert.equal(scaled.gain, 2.0);

    const xf = AudioPiece.crossfade([span], [new SilencePiece(10)], 10, CrossfadeCurve.Linear, 0, 10);
    assert.equal(xf.pieceLen(), 10);
    assert.equal(AudioPiece.nodeCount(xf), 3);
    assert.equal(AudioPiece.xfadeDepth(xf), 1);
    assert.equal(AudioPiece.reversed(xf).lenFrames, 10);
    assert.equal(AudioPiece.inverted(xf).lenFrames, 10);
    assert.equal(AudioPiece.scaleGain(xf, 0.5).lenFrames, 10);
    assert.equal(AudioPiece.slice(xf, 2, 4).lenFrames, 4);

    // Coalescing and list helpers
    const splitA = slicePieceList([span], 0, 4);
    const splitB = slicePieceList([span], 4, 6);
    const coalesced = coalescePieces([...splitA, ...splitB]);
    assert.equal(coalesced.length, 1);
    assert.equal(sumPieceFrames(coalesced), 10);
    assert.equal(validatePieceListBudget(coalesced), 1);

    // Reversed coalescing
    const revCoalesced = coalescePieces([
      new SourceSpan(new BufferId(0), 5, 5, true, false, 1.0),
      new SourceSpan(new BufferId(0), 0, 5, true, false, 1.0),
    ]);
    assert.equal(revCoalesced.length, 1);
    assert.equal((revCoalesced[0] as SourceSpan).startFrame, 0);
    assert.equal((revCoalesced[0] as SourceSpan).lenFrames, 10);

    // Silence coalescing
    const silCoalesced = coalescePieces([new SilencePiece(3), new SilencePiece(7)]);
    assert.equal(silCoalesced.length, 1);
    assert.equal(silCoalesced[0].lenFrames, 10);

    // List transforms
    assert.equal(reversePieceList([xf]).length, 1);
    assert.equal(invertPieceList([xf]).length, 1);
    assert.equal(scalePieceListGain([xf], 0.5).length, 1);
  });

  it("enforces WorkBudget exhaustion and WAV export limits before rendering", () => {
    const wb = new WorkBudget(100);
    assert.equal(wb.remaining, 100);
    wb.charge(40);
    assert.equal(wb.remaining, 60);
    assert.throws(() => wb.charge(61), LimitExceededError);
    assert.equal(wb.remaining, 0);

    // Quantization & WAV bounds
    const wav = encodeWavBytes(
      48_000,
      1,
      [new Float64Array([0.0, 1.0, -1.0, 2.0, -2.0])],
      5,
    );
    const view = new DataView(wav.buffer);
    assert.equal(view.getInt16(44, true), 0);
    assert.equal(view.getInt16(46, true), 32_767);
    assert.equal(view.getInt16(48, true), -32_768);
    assert.equal(view.getInt16(50, true), 32_767);
    assert.equal(view.getInt16(52, true), -32_768);

    // PCM limits checked upfront
    assert.throws(() => validateWavExportLimits(48_000, 9, 10), PcmExportError);
    assert.throws(() => validateWavExportLimits(384_000, 1, 10), PcmExportError);
    assert.throws(() => validateWavExportLimits(192_000, 8, 400_000), PcmExportError);
    assert.throws(() => validateWavExportLimits(8_000, 1, 500_000), PcmExportError);
    assert.throws(() => validateWavExportLimits(48_000, 1, 0), InvalidParameterError);
    assert.throws(() => validateWavExportLimits(48_000, 1, MAX_XFADE_FRAMES + 1), LimitExceededError);
    assert.equal(MAX_TOTAL_FRAMES, 268_435_456);

    // Empty renderRange(0, 0) works cleanly
    const empty = renderRangeFromPieces([], [], 1, 1, 0, 0, 0);
    assert.equal(empty.length, 1);
    assert.equal(empty[0].length, 0);
  });
});
