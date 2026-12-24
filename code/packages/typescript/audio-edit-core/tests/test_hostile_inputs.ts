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
  EditError,
  FadeKind,
  InvalidParameterError,
  LimitExceededError,
  MAX_BUFFERS,
  MAX_CHANNELS,
  MAX_GAIN,
  MAX_PIECES,
  MAX_RENDER_FRAMES,
  MAX_RENDER_WORK_FRAMES,
  MAX_SAMPLE_AMPLITUDE,
  MAX_TOTAL_FRAMES,
  MAX_XFADE_DEPTH,
  NotFoundError,
  OutOfBoundsError,
  PcmExportError,
  RENDER_CHUNK_FRAMES,
  SUBNORMAL_THRESHOLD,
  SilencePiece,
  SourceSpan,
  U64_MAX,
  WorkBudget,
  canonicalizeSample,
  checkXfadeDepth,
  coalescePieces,
  crossfadeGainsAt,
  encodeWavBytes,
  invertPieceAtDepth,
  invertPieceList,
  pasteLengthAfter,
  renderRangeFromPieces,
  reversePieceAtDepth,
  reversePieceList,
  safeFormatValue,
  safeText,
  scalePieceGainAtDepth,
  scalePieceListGain,
  slicePieceAtDepth,
  slicePieceList,
  slicePieceListAt,
  snapWindowBounds,
  splitPieceBounds,
  sumPieceFrames,
  validateBoolean,
  validateChannelCount,
  validateFiniteRange,
  validateGain,
  validateNonNegSafeInt,
  validatePieceBudgetU64,
  validatePieceListBudget,
  validateRangeU64,
  validateSampleRate,
  validateSignedInt,
  validateU64,
} from "../src/index.js";

describe("AUD01 Hostile Inputs & VER15 Zero-CVE Security Hardening", () => {
  it("enforces raw-bounds-before-FTZ and canonicalizes -0.0 and subnormals (CWE-20)", () => {
    // -5e-324 and -1e-35 MUST be rejected on [0.0, MAX_GAIN], not flushed to +0.0!
    for (const negTiny of [-5.0e-324, -1.0e-35, -1.0e-31]) {
      assert.throws(() => validateGain(negTiny), InvalidParameterError);
      assert.throws(
        () => validateFiniteRange("v", negTiny, 0.0, 1.0),
        InvalidParameterError,
      );
      assert.throws(
        () => new SourceSpan(new BufferId(0), 0, 1, false, false, negTiny),
        InvalidParameterError,
      );
      assert.throws(
        () => new CompRegion(new BufferId(0), 0, 1, negTiny),
        InvalidParameterError,
      );
    }

    // Valid -0.0 and positive subnormals flush to +0.0
    for (const tiny of [-0.0, 0.0, 1.0e-35, 5.0e-324]) {
      const cleanGain = validateGain(tiny);
      assert.ok(Object.is(cleanGain, 0));
      const cleanSample = canonicalizeSample("s", tiny);
      assert.ok(Object.is(cleanSample, 0));
    }

    // Subnormal threshold boundary stays intact
    assert.equal(validateGain(SUBNORMAL_THRESHOLD), SUBNORMAL_THRESHOLD);
    assert.equal(canonicalizeSample("s", -SUBNORMAL_THRESHOLD), -SUBNORMAL_THRESHOLD);

    // Non-finite and non-number values fail closed
    for (const bad of [
      Number.NaN,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      true,
      false,
      "1.0",
      1n,
      null,
      undefined,
      {},
      [],
      Symbol("bad"),
    ]) {
      assert.throws(() => canonicalizeSample("x", bad), InvalidParameterError);
      assert.throws(() => validateGain(bad), InvalidParameterError);
    }

    // Out-of-range amplitudes and gains fail closed
    assert.throws(() => validateGain(MAX_GAIN + 0.001), InvalidParameterError);
    assert.throws(
      () =>
        new AudioSource(48_000, [
          new Float64Array([MAX_SAMPLE_AMPLITUDE + 1.0]),
        ]),
      InvalidParameterError,
    );
    assert.throws(
      () =>
        new AudioSource(48_000, [
          new Float64Array([-(MAX_SAMPLE_AMPLITUDE + 1.0)]),
        ]),
      InvalidParameterError,
    );

    // Normalize db / lufs raw bounds before FTZ
    const doc = AudioDocument.fromSource(
      AudioSource.fromArrays(48_000, [[0.5, -0.5, 0.25, -0.25]]),
    );
    assert.throws(() => doc.peakNormalize(0, 4, 24.1), InvalidParameterError);
    assert.throws(() => doc.peakNormalize(0, 4, -120.1), InvalidParameterError);
    assert.throws(() => doc.loudnessNormalize(0, 4, 1.0e-30), InvalidParameterError);
    assert.throws(() => doc.loudnessNormalize(0, 4, -70.1), InvalidParameterError);
  });

  it("rejects prototype-spoofed Float64Arrays, sparse arrays, and DataViews (CWE-20 / CWE-1321)", () => {
    const fakeArrayWithProto: unknown = [];
    Object.setPrototypeOf(fakeArrayWithProto, Float64Array.prototype);

    const realWithOwnLength = new Float64Array([0.1, 0.2]);
    Object.defineProperty(realWithOwnLength, "length", { value: 2 });

    const dv = new DataView(new ArrayBuffer(16));
    const i32 = new Int32Array([1, 2]);

    for (const hostileChannel of [
      fakeArrayWithProto,
      realWithOwnLength,
      dv,
      i32,
      [0.1, 0.2],
      "abc",
      null,
      undefined,
      {},
    ]) {
      assert.throws(
        () => new AudioSource(48_000, [hostileChannel as Float64Array]),
        InvalidParameterError,
      );
    }

    // Sparse array holes rejected
    const sparse: Float64Array[] = [];
    sparse.length = 1;
    assert.throws(() => new AudioSource(48_000, sparse), InvalidParameterError);

    // Empty channel / mismatched channel lengths rejected
    assert.throws(
      () => new AudioSource(48_000, [new Float64Array(0)]),
      InvalidParameterError,
    );
    assert.throws(
      () =>
        new AudioSource(48_000, [
          new Float64Array([0.1, 0.2]),
          new Float64Array([0.1]),
        ]),
      InvalidParameterError,
    );
    assert.throws(
      () => AudioSource.fromArrays(48_000, [[]]),
      InvalidParameterError,
    );
    assert.throws(
      () => AudioSource.fromArrays(48_000, [[0.1, 0.2], [0.1]]),
      InvalidParameterError,
    );

    // Hostile options in compTakes rejected
    const s = AudioSource.fromArrays(48_000, [[0.1, 0.2]]);
    assert.throws(
      () =>
        AudioDocument.compTakes(
          48_000,
          1,
          [s],
          [new CompRegion(new BufferId(0), 0, 2)],
          [] as unknown as { crossfadeFrames?: number },
        ),
      InvalidParameterError,
    );
  });

  it("rejects hostile scalar, bigint, and diagnostic inputs safely (CWE-190 / CWE-20)", () => {
    // safeFormatValue must never throw on hostile objects
    const nullProto = Object.create(null) as Record<string, unknown>;
    assert.equal(safeFormatValue(nullProto), "[object Object]");
    const throwingObj = {
      toString(): string {
        throw new Error("boom");
      },
      get [Symbol.toStringTag](): string {
        throw new Error("tag boom");
      },
    };
    assert.equal(safeFormatValue(throwingObj), "[object unknown]");
    const throwingSym = {
      toString(): string {
        throw new Error("boom");
      },
    };
    assert.equal(safeFormatValue(throwingSym), "[object Object]");
    assert.equal(safeFormatValue(null), "null");
    assert.equal(safeFormatValue(undefined), "undefined");
    assert.ok(safeFormatValue(Symbol("x")).includes("Symbol"));
    assert.ok(safeFormatValue("a".repeat(300)).endsWith("..."));
    assert.equal(safeText(42), "42");

    // validateU64 rejects non-bigints and out-of-range bigints
    for (const nonBig of [0, 1, true, "0", null, undefined, {}]) {
      assert.throws(() => validateU64(nonBig, "ctx"), InvalidParameterError);
    }
    assert.throws(() => validateU64(-1n, "ctx"), ArithmeticOverflowError);
    assert.throws(() => validateU64(U64_MAX + 1n, "ctx"), ArithmeticOverflowError);

    // Sample rate & channel count & safe int helpers
    for (const badSr of [7_999, 384_001, 48_000.5, true, "48000", null]) {
      assert.throws(() => validateSampleRate(badSr), InvalidParameterError);
    }
    assert.throws(() => validateChannelCount(0), InvalidParameterError);
    assert.throws(() => validateChannelCount("1"), InvalidParameterError);
    assert.throws(() => validateChannelCount(MAX_CHANNELS + 1), LimitExceededError);

    assert.throws(() => validateNonNegSafeInt("f", -1), InvalidParameterError);
    assert.throws(() => validateNonNegSafeInt("f", 1.5), InvalidParameterError);
    assert.throws(() => validateSignedInt(1.5, "f"), InvalidParameterError);
    assert.throws(() => validateBoolean("f", 1), InvalidParameterError);
    assert.throws(() => new BufferId(-1), InvalidParameterError);
    assert.throws(() => new BufferId(0x1_0000_0000), InvalidParameterError);
  });

  it("enforces MAX_XFADE_DEPTH=32 and MAX_RENDER_WORK_FRAMES against recursion & CPU bombs (CWE-674 / CWE-407)", () => {
    const src = AudioSource.fromArrays(48_000, [
      new Array<number>(4096).fill(0.5),
    ]);
    const leaf4k = new SourceSpan(new BufferId(0), 0, 4096, false, false, 1.0);
    const sil16 = new SilencePiece(16);

    // Binary crossfade tree of depth 13 (16,383 nodes <= MAX_PIECES):
    // rendering 4096 frames charges 16,383 * 4096 = 67M > MAX_RENDER_WORK_FRAMES!
    let binTree: AudioPieceNode = leaf4k;
    for (let d = 0; d < 13; d++) {
      binTree = new CrossfadePiece([binTree], [binTree], 4096, CrossfadeCurve.Linear, 0, 4096, false);
    }
    assert.equal(AudioPiece.xfadeDepth(binTree), 13);
    assert.throws(
      () => renderRangeFromPieces([binTree], [src], 1, 1, 4096, 0, 4096),
      LimitExceededError,
    );

    // Build unary chain up to depth 32 (max allowed), then depth 33 MUST fail closed!
    let deep32: AudioPieceNode = new SourceSpan(new BufferId(0), 0, 16, false, false, 1.0);
    for (let d = 0; d < MAX_XFADE_DEPTH; d++) {
      deep32 = new CrossfadePiece([deep32], [sil16], 16, CrossfadeCurve.Linear, 0, 16, false);
    }
    assert.equal(AudioPiece.xfadeDepth(deep32), MAX_XFADE_DEPTH);
    assert.throws(
      () => new CrossfadePiece([deep32], [sil16], 16, CrossfadeCurve.Linear, 0, 16, false),
      LimitExceededError,
    );
    assert.throws(() => slicePieceAtDepth(deep32, 0, 8, 1), LimitExceededError);
    assert.throws(() => scalePieceGainAtDepth(deep32, 0.5, 1), LimitExceededError);
  });

  it("maintains strict transactional atomicity on every failing edit operation", () => {
    const src = AudioSource.fromArrays(48_000, [
      [0.1, 0.2, 0.3, 0.4, 0.5, 0.6],
    ]);
    const doc = AudioDocument.fromSource(src);
    doc.split(3);

    const beforePieces = doc.pieces();
    const beforeFrames = doc.totalFrames();
    const beforeBuffers = doc.bufferCount();
    const beforeUndo = doc.undoDepth();
    const beforeRedo = doc.redoDepth();
    const beforeRendered = Array.from(doc.renderRange(0, 6)[0]);

    // Every failing operation must leave doc identical
    assert.throws(() => doc.appendSource(AudioSource.fromArrays(44_100, [[0.1]])), InvalidParameterError);
    assert.throws(() => doc.insertBufferSpan(0, new BufferId(99), 0, 1), NotFoundError);
    assert.throws(() => doc.cut(4, 10), OutOfBoundsError);
    assert.throws(() => doc.rippleDelete(4, 10), OutOfBoundsError);
    assert.throws(
      () =>
        doc.paste(
          0,
          new AudioClipboard(44_100, 1, 2, [new SilencePiece(2)]),
        ),
      InvalidParameterError,
    );
    assert.throws(
      () =>
        doc.paste(
          0,
          new AudioClipboard(48_000, 1, 2, [new SourceSpan(new BufferId(99), 0, 2)]),
        ),
      NotFoundError,
    );
    assert.throws(() => doc.split(0), InvalidParameterError);
    assert.throws(() => doc.trim(0, 100), OutOfBoundsError);
    assert.throws(() => doc.silence(0, 0), InvalidParameterError);
    assert.throws(() => doc.reverse(5, 2), OutOfBoundsError);
    assert.throws(() => doc.invert(5, 2), OutOfBoundsError);
    assert.throws(() => doc.slip(0, 6, 100), OutOfBoundsError);
    assert.throws(() => doc.slip(0, 6, -1), OutOfBoundsError);
    assert.throws(() => doc.rollEdit(3, 10), OutOfBoundsError);
    assert.throws(() => doc.rollEdit(0, 1), InvalidParameterError);
    assert.throws(() => doc.slide(0, 3, 1), OutOfBoundsError);
    assert.throws(() => doc.slide(3, 3, -1), OutOfBoundsError);
    assert.throws(
      () => doc.applyFade(0, 10, FadeKind.FadeIn, CrossfadeCurve.Linear),
      OutOfBoundsError,
    );
    assert.throws(
      () => doc.crossfadeJoin(1, 2, CrossfadeCurve.Linear),
      OutOfBoundsError,
    );
    assert.throws(
      () => doc.crossfadeJoin(5, 2, CrossfadeCurve.Linear),
      OutOfBoundsError,
    );
    assert.throws(() => doc.peakNormalize(0, 6, 200.0), InvalidParameterError);
    assert.throws(() => doc.loudnessNormalize(0, 6, 5.0), InvalidParameterError);
    assert.throws(() => doc.renderRange(0, MAX_RENDER_FRAMES + 1), LimitExceededError);
    assert.throws(() => doc.exportWavBytes(0, 0), InvalidParameterError);

    assert.equal(doc.pieces().length, beforePieces.length);
    assert.equal(doc.totalFrames(), beforeFrames);
    assert.equal(doc.bufferCount(), beforeBuffers);
    assert.equal(doc.undoDepth(), beforeUndo);
    assert.equal(doc.redoDepth(), beforeRedo);
    assert.deepEqual(Array.from(doc.renderRange(0, 6)[0]), beforeRendered);

    // Silence normalization fails closed without modifying state
    doc.silence(0, 6);
    assert.throws(() => doc.peakNormalize(0, 6, -1.0), InvalidParameterError);
    assert.throws(() => doc.loudnessNormalize(0, 6, -14.0), InvalidParameterError);
    assert.equal(doc.undoDepth(), 2);
  });

  it("enforces Error subclasses, code taxonomy, and resource caps", () => {
    const e1 = EditError.invalidParameter("f", "r");
    const e2 = EditError.arithmeticOverflow("c");
    const e3 = EditError.limitExceeded("L", 2, 1);
    const e4 = EditError.outOfBounds("c");
    const e5 = EditError.notFound("B", 1);
    const e6 = EditError.emptyUndoStack();
    const e7 = EditError.emptyRedoStack();
    const e8 = EditError.pcmExportError("r");

    assert.equal(e1.code, "INVALID_PARAMETER");
    assert.equal(e2.code, "ARITHMETIC_OVERFLOW");
    assert.equal(e3.code, "LIMIT_EXCEEDED");
    assert.equal(e4.code, "OUT_OF_BOUNDS");
    assert.equal(e5.code, "NOT_FOUND");
    assert.equal(e6.code, "EMPTY_UNDO_STACK");
    assert.equal(e7.code, "EMPTY_REDO_STACK");
    assert.equal(e8.code, "PCM_EXPORT_ERROR");
    for (const e of [e1, e2, e3, e4, e5, e6, e7, e8]) {
      assert.ok(e instanceof EditError);
    }

    assert.throws(() => new SilencePiece(0), InvalidParameterError);
    assert.throws(() => new SilencePiece(MAX_TOTAL_FRAMES + 1), InvalidParameterError);
    assert.throws(
      () => new EditCommand("", [], 0, [], 0),
      InvalidParameterError,
    );
    assert.throws(
      () => new EditCommand("x", [], MAX_TOTAL_FRAMES + 1, [], 0),
      LimitExceededError,
    );
    assert.throws(
      () => new AudioClipboard(48_000, 1, 5, [new SilencePiece(4)]),
      InvalidParameterError,
    );
    assert.throws(
      () => encodeWavBytes(48_000, 1, [new Float64Array([Number.NaN])], 1),
      InvalidParameterError,
    );

    // MAX_BUFFERS enforcement
    const doc = AudioDocument.create(48_000, 1);
    const small = AudioSource.fromArrays(48_000, [[0.1]]);
    for (let i = 0; i < MAX_BUFFERS; i++) {
      doc.addSource(small);
    }
    assert.throws(() => doc.addSource(small), LimitExceededError);
    assert.throws(() => doc.appendSource(small), LimitExceededError);
    assert.equal(MAX_PIECES, 65_536);
  });

  it("rejects malformed pieces, out-of-bounds indices, and hostile render/compTakes calls", () => {
    const src = AudioSource.fromArrays(48_000, [[0.1, 0.2, 0.3, 0.4]]);
    assert.throws(() => src.channel(-1), OutOfBoundsError);
    assert.throws(() => src.channel(1), OutOfBoundsError);
    assert.throws(() => src.sampleAt(-1, 0), OutOfBoundsError);
    assert.throws(() => src.sampleAt(0, 4), OutOfBoundsError);

    // Invalid SourceSpan / CrossfadePiece / AudioPiece / AudioClipboard
    assert.throws(
      () => new SourceSpan("bad" as unknown as BufferId, 0, 1),
      InvalidParameterError,
    );
    assert.throws(
      () => new SourceSpan(new BufferId(0), 0, 0),
      InvalidParameterError,
    );
    assert.throws(
      () => new SourceSpan(new BufferId(0), Number.MAX_SAFE_INTEGER, 2),
      ArithmeticOverflowError,
    );
    assert.throws(() => AudioPiece.source("bad" as unknown as SourceSpan), InvalidParameterError);
    const sil4 = new SilencePiece(4);
    assert.throws(
      () =>
        new CrossfadePiece(
          [sil4],
          [new SilencePiece(3)],
          4,
          CrossfadeCurve.Linear,
          0,
          4,
        ),
      InvalidParameterError,
    );
    assert.throws(
      () =>
        new CrossfadePiece(
          [sil4],
          [sil4],
          4,
          CrossfadeCurve.Linear,
          2,
          4,
        ),
      InvalidParameterError,
    );
    assert.throws(
      () =>
        new CrossfadePiece(
          [sil4],
          [sil4],
          4,
          "BadCurve" as unknown as CrossfadeCurve,
          0,
          4,
        ),
      InvalidParameterError,
    );
    assert.throws(
      () => slicePieceAtDepth(sil4, 0, 0),
      InvalidParameterError,
    );
    assert.throws(
      () => slicePieceAtDepth(sil4, 2, 3),
      OutOfBoundsError,
    );
    assert.throws(
      () => scalePieceGainAtDepth(new SourceSpan(new BufferId(0), 0, 2, false, false, 8.0), 4.0),
      InvalidParameterError,
    );

    // CrossfadePiece multi-child branch slice/reverse/invert/scale
    const xfMulti = new CrossfadePiece(
      [new SilencePiece(2), new SilencePiece(2)],
      [new SourceSpan(new BufferId(0), 0, 2), new SourceSpan(new BufferId(0), 2, 2)],
      4,
      CrossfadeCurve.SCurve,
      0,
      4,
    );
    assert.equal(AudioPiece.slice(xfMulti, 1, 2).lenFrames, 2);
    assert.equal(AudioPiece.reversed(xfMulti).lenFrames, 4);
    assert.equal(AudioPiece.inverted(xfMulti).lenFrames, 4);
    assert.equal(AudioPiece.scaleGain(xfMulti, 0.5).lenFrames, 4);

    // renderRangeFromPieces hostile arguments
    assert.throws(
      () => renderRangeFromPieces([sil4], ["bad" as unknown as AudioSource], 1, 1, 4, 0, 4),
      InvalidParameterError,
    );
    assert.throws(
      () => renderRangeFromPieces([sil4], [src], 1, 0, 4, 0, 4),
      InvalidParameterError,
    );
    assert.throws(
      () => renderRangeFromPieces([sil4], [src], 1, 2, 4, 0, 4),
      InvalidParameterError,
    );
    assert.throws(
      () => renderRangeFromPieces([sil4], [src], 1, 1, MAX_TOTAL_FRAMES + 1, 0, 1),
      LimitExceededError,
    );
    assert.throws(
      () => renderRangeFromPieces([sil4], [src], 1, 1, 4, 2, 3),
      OutOfBoundsError,
    );
    assert.throws(
      () => renderRangeFromPieces([new SourceSpan(new BufferId(5), 0, 2)], [src], 1, 1, 2, 0, 2),
      NotFoundError,
    );
    assert.throws(
      () => renderRangeFromPieces([new SourceSpan(new BufferId(0), 0, 10)], [src], 1, 1, 10, 0, 10),
      OutOfBoundsError,
    );
    const stereoSrc = AudioSource.fromArrays(48_000, [[0.1], [0.2]]);
    assert.throws(
      () => renderRangeFromPieces([new SourceSpan(new BufferId(0), 0, 1)], [stereoSrc], 1, 1, 1, 0, 1),
      InvalidParameterError,
    );

    // encodeWavBytes hostile channel arrays
    assert.throws(
      () => encodeWavBytes(48_000, 2, [new Float64Array([0.1])], 1),
      InvalidParameterError,
    );
    assert.throws(
      () => encodeWavBytes(48_000, 1, [new Float64Array(0)], 1),
      InvalidParameterError,
    );

    // Document compTakes, addSource, copy, rollEdit, slide, measurePeak/Lufs hostile arguments
    assert.throws(() => AudioDocument.fromSource("bad" as unknown as AudioSource), InvalidParameterError);
    assert.throws(
      () => AudioDocument.compTakes(48_000, 1, [src], []),
      InvalidParameterError,
    );
    assert.throws(
      () => AudioDocument.compTakes(48_000, 1, [src], [new CompRegion(new BufferId(9), 0, 1)]),
      NotFoundError,
    );
    assert.throws(
      () => AudioDocument.compTakes(48_000, 1, [src], ["bad" as unknown as CompRegion]),
      InvalidParameterError,
    );

    const doc = AudioDocument.fromSource(src);
    assert.throws(() => doc.addSource("bad" as unknown as AudioSource), InvalidParameterError);
    assert.throws(() => doc.addSource(stereoSrc), InvalidParameterError);
    assert.throws(() => doc.appendSource("bad" as unknown as AudioSource), InvalidParameterError);
    assert.throws(() => doc.getSource("bad" as unknown as BufferId), InvalidParameterError);
    assert.throws(() => doc.paste(0, "bad" as unknown as AudioClipboard), InvalidParameterError);
    assert.throws(
      () => doc.paste(0, new AudioClipboard(48_000, 2, 1, [new SilencePiece(1)])),
      InvalidParameterError,
    );
    assert.throws(
      () => doc.applyFade(0, 2, "bad" as unknown as FadeKind, CrossfadeCurve.Linear),
      InvalidParameterError,
    );
    assert.throws(() => doc.measurePeak(10), OutOfBoundsError);
    assert.throws(() => doc.measureLufs(10), OutOfBoundsError);
    const quietDoc = AudioDocument.fromSource(
      AudioSource.fromArrays(48_000, [[0.001, -0.001, 0.001, -0.001]]),
    );
    assert.throws(() => quietDoc.loudnessNormalize(0, 4, 0.0), InvalidParameterError);
    // rollEdit across CrossfadePiece boundary fails cleanly on both sides
    doc.applyFade(0, 2, FadeKind.FadeIn, CrossfadeCurve.Linear);
    assert.throws(() => doc.rollEdit(2, 1), InvalidParameterError);
    const docRightXf = AudioDocument.fromSource(src);
    docRightXf.applyFade(2, 2, FadeKind.FadeOut, CrossfadeCurve.Linear);
    assert.throws(() => docRightXf.rollEdit(2, -1), InvalidParameterError);

    // Warrant ops overflow edges
    assert.throws(
      () => validateRangeU64(U64_MAX - 1n, 5n, 100n),
      ArithmeticOverflowError,
    );
    assert.throws(
      () => validatePieceBudgetU64(U64_MAX, 1n),
      ArithmeticOverflowError,
    );
    assert.throws(() => splitPieceBounds(0n, 0n, 0n), InvalidParameterError);
    assert.throws(() => splitPieceBounds(U64_MAX - 1n, 5n, U64_MAX), ArithmeticOverflowError);
    assert.throws(() => pasteLengthAfter(BigInt(MAX_TOTAL_FRAMES + 1), 0n, 1n), LimitExceededError);
    assert.throws(() => pasteLengthAfter(10n, 0n, U64_MAX), ArithmeticOverflowError);
    assert.throws(() => snapWindowBounds(0n, 1n, BigInt(MAX_TOTAL_FRAMES + 1)), LimitExceededError);
  });

  it("blocks sparse 32M array bombs, non-plain arrays, and checks sampleRateHz first (Finding #1, CWE-400/CWE-770)", () => {
    const sparseBomb: unknown[] = [];
    sparseBomb.length = 32_000_000;

    const sparseWithHead: unknown[] = [];
    sparseWithHead.length = 32_000_000;
    sparseWithHead[0] = 0.25;

    const src = AudioSource.fromArrays(48_000, [[0.1, 0.2]]);
    const sil1 = new SilencePiece(1);

    // Sparse 32M bombs must fail closed in O(1) without allocating 32M slots
    assert.throws(
      () => new AudioSource(48_000, sparseBomb as Float64Array[]),
      LimitExceededError,
    );
    assert.throws(
      () => AudioSource.fromArrays(48_000, sparseBomb as number[][]),
      LimitExceededError,
    );
    assert.throws(
      () => AudioSource.fromArrays(48_000, [sparseBomb as number[]]),
      InvalidParameterError,
    );
    assert.throws(
      () => AudioSource.fromArrays(48_000, [sparseWithHead as number[]]),
      InvalidParameterError,
    );
    assert.throws(
      () => renderRangeFromPieces(sparseBomb as AudioPieceNode[], [], 1, 1, 0, 0, 0),
      LimitExceededError,
    );
    assert.throws(
      () => renderRangeFromPieces([], sparseBomb as AudioSource[], 1, 1, 0, 0, 0),
      LimitExceededError,
    );
    assert.throws(
      () => encodeWavBytes(48_000, 1, sparseBomb as Float64Array[], 1),
      LimitExceededError,
    );
    assert.throws(
      () => new EditCommand("x", sparseBomb as AudioPieceNode[], 0, [], 0),
      LimitExceededError,
    );
    assert.throws(
      () => new EditCommand("x", [], 0, sparseBomb as AudioPieceNode[], 0),
      LimitExceededError,
    );
    assert.throws(
      () =>
        AudioDocument.compTakes(48_000, 1, sparseBomb as AudioSource[], [
          new CompRegion(new BufferId(0), 0, 1),
        ]),
      LimitExceededError,
    );
    assert.throws(
      () => AudioDocument.compTakes(48_000, 1, [src], sparseBomb as CompRegion[]),
      LimitExceededError,
    );
    assert.throws(
      () =>
        new CrossfadePiece(
          sparseBomb as AudioPieceNode[],
          [sil1],
          1,
          CrossfadeCurve.Linear,
          0,
          1,
        ),
      LimitExceededError,
    );
    assert.throws(
      () => new AudioClipboard(48_000, 1, 1, sparseBomb as AudioPieceNode[]),
      LimitExceededError,
    );

    // Array subclasses / mutated prototypes rejected by copyDenseArray
    class SubArray<T> extends Array<T> {}
    const subSamples = new SubArray<number>(0.1, 0.2);
    assert.throws(
      () => AudioSource.fromArrays(48_000, [subSamples]),
      InvalidParameterError,
    );
    const reparented: unknown[] = [sil1];
    Object.setPrototypeOf(reparented, Object.create(Array.prototype));
    assert.throws(
      () => sumPieceFrames(reparented as AudioPieceNode[]),
      InvalidParameterError,
    );

    // AudioSource.fromArrays validates sampleRateHz BEFORE touching channels
    assert.throws(
      () => AudioSource.fromArrays(100, sparseBomb as number[][]),
      InvalidParameterError,
    );
    assert.throws(
      () => AudioSource.fromArrays(Number.NaN, "not-an-array" as unknown as number[][]),
      InvalidParameterError,
    );
  });

  it("threads one shared WorkBudget across measurePeak/measureLufs chunks and caps WorkBudget (Findings #2 & #3)", () => {
    // Finding #3: WorkBudget upper cap
    const maxBudget = new WorkBudget(MAX_RENDER_WORK_FRAMES);
    assert.equal(maxBudget.remaining, MAX_RENDER_WORK_FRAMES);
    assert.throws(() => new WorkBudget(MAX_RENDER_WORK_FRAMES + 1), LimitExceededError);
    assert.throws(() => new WorkBudget(Number.MAX_SAFE_INTEGER), LimitExceededError);
    assert.throws(() => new WorkBudget(-1), InvalidParameterError);
    assert.throws(() => new WorkBudget(1.5), InvalidParameterError);

    // renderRangeFromPieces rejects invalid WorkBudget argument even when numFrames === 0
    assert.throws(
      () =>
        renderRangeFromPieces(
          [],
          [],
          1,
          1,
          0,
          0,
          0,
          {} as unknown as WorkBudget,
        ),
      InvalidParameterError,
    );

    // Finding #2: Depth-11 binary crossfade tree across 2 chunks (8,192 frames):
    // 2^12 - 1 = 4,095 nodes -> 1 chunk (4,096 frames) charges 16,773,120 <= MAX_RENDER_WORK_FRAMES,
    // while 2 chunks (8,192 frames) charges 33,546,240 > MAX_RENDER_WORK_FRAMES!
    const chunk2 = RENDER_CHUNK_FRAMES * 2;
    const samples = new Array<number>(chunk2);
    for (let i = 0; i < chunk2; i++) {
      samples[i] = i % 2 === 0 ? 0.5 : -0.5;
    }
    const doc = AudioDocument.fromSource(AudioSource.fromArrays(48_000, [samples]));
    for (let d = 0; d < 11; d++) {
      const clip = doc.copy(0, chunk2);
      doc.paste(0, clip);
      doc.crossfadeJoin(chunk2, chunk2, CrossfadeCurve.Linear);
    }

    // Single chunk fits inside MAX_RENDER_WORK_FRAMES
    assert.equal(doc.renderRange(0, RENDER_CHUNK_FRAMES)[0].length, RENDER_CHUNK_FRAMES);
    assert.ok(doc.measurePeak(0, RENDER_CHUNK_FRAMES) > 0.0);

    // Multi-chunk measurePeak / measureLufs / normalize MUST share one budget and fail closed
    assert.throws(() => doc.measurePeak(0, chunk2), LimitExceededError);
    assert.throws(() => doc.measureLufs(0, chunk2), LimitExceededError);
    assert.throws(() => doc.peakNormalize(0, chunk2, -1.0), LimitExceededError);
    assert.throws(() => doc.loudnessNormalize(0, chunk2, -14.0), LimitExceededError);
  });

  it("rejects spoofed Float64Array in encodeWavBytes and invalid inputs to exported edit helpers (Finding #4)", () => {
    // Spoofed Float64Array instances in encodeWavBytes
    const protoSpoof = Object.create(Float64Array.prototype, {
      length: { value: 2 },
      0: { value: 0.1 },
      1: { value: 0.2 },
    }) as Record<string, unknown>;

    const arraySpoof: unknown = [0.1, 0.2];
    Object.setPrototypeOf(arraySpoof, Float64Array.prototype);

    const dvSpoof = new DataView(new ArrayBuffer(16));
    Object.setPrototypeOf(dvSpoof, Float64Array.prototype);

    const i32Spoof = new Int32Array([1, 2]);
    Object.setPrototypeOf(i32Spoof, Float64Array.prototype);

    const ownLengthSpoof = new Float64Array([0.1, 0.2]);
    Object.defineProperty(ownLengthSpoof, "length", { value: 2 });

    for (const badBuf of [protoSpoof, arraySpoof, dvSpoof, i32Spoof, ownLengthSpoof]) {
      assert.throws(
        () => encodeWavBytes(48_000, 1, [badBuf as Float64Array], 2),
        InvalidParameterError,
      );
    }

    // crossfadeGainsAt validation
    assert.deepEqual(crossfadeGainsAt(CrossfadeCurve.Linear, 0, 1), [0.5, 0.5]);
    assert.throws(
      () => crossfadeGainsAt("bad" as unknown as CrossfadeCurve, 0, 4),
      InvalidParameterError,
    );
    for (const badPos of [-1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, "0", null]) {
      assert.throws(
        () => crossfadeGainsAt(CrossfadeCurve.Linear, badPos as number, 4),
        InvalidParameterError,
      );
    }
    for (const badTot of [0, -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, "4", null]) {
      assert.throws(
        () => crossfadeGainsAt(CrossfadeCurve.Linear, 0, badTot as number),
        InvalidParameterError,
      );
    }

    // checkXfadeDepth validation
    checkXfadeDepth(0);
    checkXfadeDepth(MAX_XFADE_DEPTH);
    assert.throws(() => checkXfadeDepth(MAX_XFADE_DEPTH + 1), LimitExceededError);
    for (const badDepth of [-1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, "5", null, undefined]) {
      assert.throws(() => checkXfadeDepth(badDepth as number), InvalidParameterError);
    }

    // Exported piece-list helpers validation
    const sil = new SilencePiece(4);
    const sparse32M: unknown[] = [];
    sparse32M.length = 32_000_000;
    const sparseHole: unknown[] = [sil, undefined, sil];
    delete sparseHole[1];
    class SubArr<T> extends Array<T> {}

    const badPieceLists: Array<[unknown, typeof InvalidParameterError | typeof LimitExceededError]> = [
      [null, InvalidParameterError],
      [{}, InvalidParameterError],
      ["pieces", InvalidParameterError],
      [new SubArr(sil), InvalidParameterError],
      [sparseHole, InvalidParameterError],
      [["not-a-piece"], InvalidParameterError],
      [[sil, null], InvalidParameterError],
      [sparse32M, LimitExceededError],
    ];

    for (const [badList, errType] of badPieceLists) {
      const typed = badList as AudioPieceNode[];
      assert.throws(() => sumPieceFrames(typed), errType);
      assert.throws(() => reversePieceList(typed), errType);
      assert.throws(() => invertPieceList(typed), errType);
      assert.throws(() => scalePieceListGain(typed, 1.0), errType);
      assert.throws(() => coalescePieces(typed), errType);
      assert.throws(() => validatePieceListBudget(typed), errType);
      assert.throws(() => slicePieceList(typed, 0, 0), errType);
      assert.throws(() => slicePieceListAt(typed, 0, 0, 0), errType);
    }

    // slicePieceList / slicePieceListAt integer bounds
    for (const badInt of [-1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, "0", null]) {
      assert.throws(
        () => slicePieceList([sil], badInt as number, 1),
        InvalidParameterError,
      );
      assert.throws(
        () => slicePieceList([sil], 0, badInt as number),
        InvalidParameterError,
      );
      assert.throws(
        () => slicePieceListAt([sil], 0, 1, badInt as number),
        InvalidParameterError,
      );
    }
    assert.throws(() => slicePieceListAt([sil], 0, 1, MAX_XFADE_DEPTH + 1), LimitExceededError);

    // *PieceAtDepth direct calls reject invalid piece nodes
    assert.throws(() => slicePieceAtDepth("bad" as unknown as AudioPieceNode, 0, 1), InvalidParameterError);
    assert.throws(() => reversePieceAtDepth("bad" as unknown as AudioPieceNode), InvalidParameterError);
    assert.throws(() => invertPieceAtDepth("bad" as unknown as AudioPieceNode), InvalidParameterError);
    assert.throws(() => scalePieceGainAtDepth("bad" as unknown as AudioPieceNode, 1.0), InvalidParameterError);
  });
});

type AudioPieceNode = ReturnType<AudioDocument["pieces"]>[number];
